//! Running one stage off the main thread, with a Cancel that stops it (spec 0003, ticket 70).
//!
//! The engine has no cancel hook, but every stage that takes time reads the DEM through a terrain
//! sampler. The job wraps that sampler: once Cancel is set, the next read stops the stage by
//! unwinding out of it, and the job's copy of the design is dropped. The design the app holds is
//! only replaced when a stage finishes, so a cancelled or failed run leaves it unchanged.
//!
//! The job reads the ground through the shell's kept terrain (spec 0034, part 3): ground an earlier
//! run read of the same DEM is not read again, and the progress says so.
//!
//! No Tauri types here, so it is tested like any other Rust.

use crate::kept::{Fingerprint, KEPT_LINE, KeptTerrain};
use owd_format::design::terrain::dem_sampler;
use owd_format::design::{AlignMethod, Session, Stage};
use owd_format::sectioned::{Terrain, TerrainRef};
use owd_format::types::TerrainSampler;
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The marker a cancelled read unwinds with.
struct Cancelled;

/// What a run runs: a stage of the chain of four, or the refine stage (spec 0034), which is a stage
/// of its own after the optimise stage and not one of the four.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStage {
    Chain(Stage),
    Refine,
}

impl RunStage {
    pub fn name(self) -> &'static str {
        match self {
            RunStage::Chain(s) => s.name(),
            RunStage::Refine => owd_format::design::refine::STAGE,
        }
    }

    pub fn from_name(name: &str) -> Option<RunStage> {
        if name == owd_format::design::refine::STAGE {
            return Some(RunStage::Refine);
        }
        Stage::from_name(name).map(RunStage::Chain)
    }
}

/// What the user and the job share.
#[derive(Debug, Default)]
pub struct RunControl {
    pub cancel: AtomicBool,
    /// How many terrain points the stage has read from the DEM: the only progress the engine gives.
    pub samples: AtomicU64,
    /// How many terrain points it took from the terrain kept from an earlier run.
    pub kept: AtomicU64,
}

/// How far a run has got: the terrain points read from the DEM, and those taken from the terrain
/// kept from an earlier run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub read: u64,
    pub kept: u64,
}

/// `n` with a comma between each three digits: `1,383,992`.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Progress {
    /// The progress line: how many points were read, or that the run uses the terrain already read
    /// when it has read none; empty before the first read.
    pub fn line(&self) -> String {
        match (self.read, self.kept) {
            (0, 0) => String::new(),
            (0, _) => KEPT_LINE.to_string(),
            (n, _) => format!("{} DEM points read", grouped(n)),
        }
    }

    /// `{read, kept, line}`, for a surface to show.
    pub fn to_json(&self) -> Value {
        json!({"read": self.read, "kept": self.kept, "line": self.line()})
    }
}

/// What a stage run ended as.
#[derive(Debug)]
pub enum Outcome {
    Done(Box<Session>),
    Cancelled,
    Failed(String),
}

/// One stage to run on a copy of the design.
#[derive(Debug)]
pub struct RunJob {
    pub session: Session,
    pub stage: RunStage,
    /// For alignment: which method to add or rerun. `None` reruns the methods run before.
    pub method: Option<AlignMethod>,
    /// The DEM, when it is the file whose hash the design recorded.
    pub dem: Option<TerrainRef>,
    pub project_epsg: Option<u32>,
    pub control: Arc<RunControl>,
    /// The shell's kept terrain and the fingerprint of this DEM in it; `None`: read every point.
    pub kept: Option<(Arc<KeptTerrain>, Fingerprint)>,
}

impl RunJob {
    /// Run the stage. `progress` is called after each batch of terrain points, from the worker.
    pub fn execute(self, progress: &(dyn Fn(Progress) + Sync)) -> Outcome {
        let RunJob {
            mut session,
            stage,
            method,
            dem,
            project_epsg,
            control,
            kept,
        } = self;
        // A sectioned DEM's blocks go in the kept terrain's memory: one limit for both.
        if let (Some((store, _)), Some(sec)) = (&kept, dem.as_deref().and_then(|d| d.sectioned())) {
            store.take_in(sec);
        }
        let base = match dem.as_deref().map(|d| dem_sampler(d, project_epsg)) {
            Some(Ok(s)) => Some(s),
            Some(Err(e)) => return Outcome::Failed(e.to_string()),
            None => None,
        };
        let now = || Progress {
            read: control.samples.load(Ordering::Relaxed),
            kept: control.kept.load(Ordering::Relaxed),
        };
        // A batch read from the DEM, and whether its heights may be kept.
        let read = |xs: &[f64], ys: &[f64]| -> (Vec<f64>, bool) {
            control
                .samples
                .fetch_add(xs.len() as u64, Ordering::Relaxed);
            progress(now());
            let z = (base
                .as_ref()
                .expect("a sampler is only called when there is a DEM"))(xs, ys);
            (z, dem.as_ref().is_none_or(|d| d.read_error().is_none()))
        };
        let wrapped = |xs: &[f64], ys: &[f64]| -> Vec<f64> {
            if control.cancel.load(Ordering::Relaxed) {
                resume_unwind(Box::new(Cancelled));
            }
            let Some((store, of)) = &kept else {
                return read(xs, ys).0;
            };
            let (z, was_kept) = store.sample(of, xs, ys, read);
            if was_kept {
                control.kept.fetch_add(xs.len() as u64, Ordering::Relaxed);
                progress(now());
            }
            z
        };
        let terrain: Option<TerrainSampler> = base.is_some().then_some(&wrapped as TerrainSampler);
        let ran = catch_unwind(AssertUnwindSafe(|| match (stage, method) {
            (RunStage::Chain(Stage::Alignment), Some(m)) => session.align(m, &Value::Null, terrain),
            (RunStage::Chain(s), _) => session.run_stage_with(s, terrain),
            (RunStage::Refine, _) => session.run_refine(&Value::Null, terrain),
        }));
        // A sectioned DEM that could not read a block gave NaN there: say so plainly rather than
        // keep numbers made with ground missing (the file may have changed, or the browser lost it).
        if let Some(e) = dem.as_ref().and_then(|d| d.read_error()) {
            return Outcome::Failed(format!(
                "the DEM file could not be read ({e}): load it again"
            ));
        }
        match ran {
            Ok(Ok(())) => Outcome::Done(Box::new(session)),
            Ok(Err(e)) => Outcome::Failed(e.to_string()),
            Err(payload) if payload.is::<Cancelled>() => Outcome::Cancelled,
            Err(_) => Outcome::Failed("the stage stopped unexpectedly".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    //! Label: example
    use super::*;

    #[test]
    fn the_progress_line_says_what_was_read_or_that_nothing_new_was() {
        let p = |read, kept| Progress { read, kept }.line();
        assert_eq!(p(0, 0), "");
        assert_eq!(p(0, 12), "using the terrain already read");
        assert_eq!(p(1_383_992, 0), "1,383,992 DEM points read");
        assert_eq!(p(999, 5), "999 DEM points read");
        assert_eq!(p(1_000, 0), "1,000 DEM points read");
        let j = Progress { read: 0, kept: 7 }.to_json();
        assert_eq!(
            j,
            json!({"read": 0, "kept": 7, "line": "using the terrain already read"})
        );
    }
}
