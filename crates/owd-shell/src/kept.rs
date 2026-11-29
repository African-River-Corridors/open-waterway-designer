//! The terrain kept between stage runs (spec 0034, part 3).
//!
//! A stage reads the ground through a terrain sampler, a batch of points at a time. The heights of
//! each batch are kept, keyed on the DEM's fingerprint (what the design records of it: its path and
//! hash), the project CRS, the grid cell asked for and the points themselves. A later run that asks
//! for the same ground of the same DEM takes the kept heights and reads nothing from the DEM. A new
//! DEM has a new fingerprint, so it is read again.
//!
//! The kept heights count against the terrain memory limit: when a new batch would pass it, the
//! oldest go first, and are read again when they are needed. A batch larger than the whole limit is
//! not kept. A batch is the sampler's own answer,
//! so a run that uses the kept terrain gives the same numbers as one that reads it.
//!
//! A sectioned DEM puts its decoded blocks in the same memory ([`KeptTerrain::take_in`]): the
//! blocks and the kept heights share the one limit, and the oldest of either go first.

use owd_core::types::grid;
use owd_format::sectioned::SectionedDem;
use owd_format::sectioned::cache::CacheStats;
#[cfg(test)]
use owd_format::sectioned::memory::HEIGHTS_ENTRY_BYTES as ENTRY_BYTES;
use owd_format::sectioned::memory::{Held, Memory};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// What the progress line says on a run that reads nothing new.
pub const KEPT_LINE: &str = "using the terrain already read";

/// The DEM a design records, and the project CRS its points are in: which terrain a batch is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    /// The fingerprint of the DEM record `dem` (the document's `inputs.dem`) for points in the
    /// project CRS `epsg`. `None` when the design records no DEM.
    pub fn of(dem: &Value, epsg: Option<u32>) -> Option<Fingerprint> {
        if !dem.is_object() {
            return None;
        }
        let mut h = Sha256::new();
        h.update(owd_format::design::hash::canonical(dem).as_bytes());
        h.update(epsg.map_or([0xff; 4], u32::to_le_bytes));
        Some(Fingerprint(h.finalize().into()))
    }
}

/// The key of a batch: a hash of its terrain, the grid cell asked for and its points.
fn key(of: &Fingerprint, cell: Option<f64>, xs: &[f64], ys: &[f64]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(of.0);
    h.update(cell.map_or([0xff; 8], |c| c.to_bits().to_le_bytes()));
    h.update((xs.len() as u64).to_le_bytes());
    let mut buf = Vec::with_capacity(8 * 1024);
    for part in [xs, ys] {
        for chunk in part.chunks(1024) {
            buf.clear();
            buf.extend(chunk.iter().flat_map(|v| v.to_bits().to_le_bytes()));
            h.update(&buf);
        }
    }
    h.finalize().into()
}

/// The kept terrain: shared by a shell's runs, and by the designs it opens one after another.
#[derive(Debug)]
pub struct KeptTerrain {
    /// Each batch's heights, and the coarser cell they were read at (a grid of a sectioned DEM may
    /// read an overview: see [`grid::note_grid_read`]); with a sectioned DEM's blocks.
    memory: Arc<Memory>,
}

impl Default for KeptTerrain {
    fn default() -> Self {
        KeptTerrain::new(owd_format::geotiff::grid_limit())
    }
}

impl KeptTerrain {
    /// Kept terrain within `budget` bytes.
    pub fn new(budget: u64) -> KeptTerrain {
        KeptTerrain {
            memory: Memory::new(budget),
        }
    }

    /// The memory the kept terrain may take, in bytes (with a sectioned DEM's blocks).
    pub fn budget(&self) -> u64 {
        self.memory.budget()
    }

    /// Set the memory the kept terrain may take; the oldest entries over it go at once.
    pub fn set_budget(&self, bytes: u64) {
        self.memory.set_budget(bytes);
    }

    /// Forget every kept batch: the next run reads its terrain again. The most held at once is
    /// counted afresh from here.
    pub fn clear(&self) {
        self.memory.forget_heights();
        self.memory.reset_peak();
    }

    /// What the kept terrain has done, and the bytes it holds (with a sectioned DEM's blocks).
    pub fn stats(&self) -> CacheStats {
        self.memory.stats()
    }

    /// The bytes the blocks of a sectioned DEM hold, and those the kept heights hold.
    pub fn held(&self) -> Held {
        self.memory.held()
    }

    /// Put the decoded blocks of the sectioned DEM `dem` in this memory, so the blocks and the
    /// kept heights keep to one limit: this memory's budget, the terrain memory limit.
    pub fn take_in(&self, dem: &SectionedDem) {
        dem.share_memory(&self.memory);
    }

    /// The heights at the points `(xs[i], ys[i])` of the terrain `of`: kept ones when this batch was
    /// read before, else `read(xs, ys)`. `read` also says whether its heights may be kept (not when
    /// the DEM failed to read). The second value is `true` when the heights were kept ones.
    pub fn sample(
        &self,
        of: &Fingerprint,
        xs: &[f64],
        ys: &[f64],
        read: impl FnOnce(&[f64], &[f64]) -> (Vec<f64>, bool),
    ) -> (Vec<f64>, bool) {
        let k = key(of, grid::asked_cell(), xs, ys);
        if let Some(b) = self.memory.heights(&k) {
            if let Some(c) = b.1 {
                grid::note_grid_read(c);
            }
            return (b.0.clone(), true);
        }
        // The coarser cell this batch reads at, apart from any noted before it.
        let before = grid::take_grid_read();
        let (z, keep) = read(xs, ys);
        let coarser = grid::take_grid_read();
        for c in [before, coarser].into_iter().flatten() {
            grid::note_grid_read(c);
        }
        if keep {
            self.memory.keep_heights(k, Arc::new((z.clone(), coarser)));
        }
        (z, false)
    }
}

#[cfg(test)]
mod tests {
    //! Label: example
    use super::*;
    use serde_json::json;
    use std::cell::Cell;

    fn dem(sha: &str) -> Fingerprint {
        Fingerprint::of(&json!({"path": "dem.tif", "sha256": sha}), Some(32630)).unwrap()
    }

    /// A reader that counts the points it is asked for: the ground is `x + y`.
    struct Counting(Cell<usize>);
    impl Counting {
        fn read(&self, xs: &[f64], ys: &[f64]) -> (Vec<f64>, bool) {
            self.0.set(self.0.get() + xs.len());
            (xs.iter().zip(ys).map(|(x, y)| x + y).collect(), true)
        }
    }

    #[test]
    fn the_same_ground_of_the_same_dem_is_read_once() {
        let kept = KeptTerrain::new(1 << 20);
        let reader = Counting(Cell::new(0));
        let (xs, ys) = ([1.0, 2.0, 3.0], [10.0, 20.0, 30.0]);
        let (a, was) = kept.sample(&dem("a"), &xs, &ys, |x, y| reader.read(x, y));
        assert_eq!((a.as_slice(), was), ([11.0, 22.0, 33.0].as_slice(), false));
        let (b, was) = kept.sample(&dem("a"), &xs, &ys, |x, y| reader.read(x, y));
        assert_eq!((b, was), (a, true));
        assert_eq!(reader.0.get(), 3, "the second batch read nothing");
        // Other points, or the same points of a changed DEM: read.
        kept.sample(&dem("a"), &[1.0], &[10.0], |x, y| reader.read(x, y));
        kept.sample(&dem("b"), &xs, &ys, |x, y| reader.read(x, y));
        assert_eq!(reader.0.get(), 7);
        // A grid at another cell reads another level: read too.
        grid::sample_grid(
            &|x: &[f64], y: &[f64]| kept.sample(&dem("a"), x, y, |x, y| reader.read(x, y)).0,
            &xs,
            &ys,
            30.0,
        );
        assert_eq!(reader.0.get(), 10);
    }

    #[test]
    fn the_fingerprint_is_of_the_dem_record_and_the_crs() {
        let rec = json!({"path": "dem.tif", "sha256": "a"});
        assert_eq!(Fingerprint::of(&Value::Null, Some(32630)), None);
        assert_eq!(Fingerprint::of(&rec, Some(32630)), Some(dem("a")));
        assert_ne!(Fingerprint::of(&rec, Some(32631)), Some(dem("a")));
        let moved = json!({"path": "terrain/dem.tif", "sha256": "a"});
        assert_ne!(Fingerprint::of(&moved, Some(32630)), Some(dem("a")));
    }

    #[test]
    fn a_new_terrain_that_would_pass_the_limit_drops_the_oldest() {
        let pts: Vec<f64> = (0..100).map(f64::from).collect();
        let one = 8 * 100 + ENTRY_BYTES;
        // Room for one batch, not two.
        let kept = KeptTerrain::new(one + one / 2);
        let reader = Counting(Cell::new(0));
        kept.sample(&dem("old"), &pts, &pts, |x, y| reader.read(x, y));
        kept.sample(&dem("new"), &pts, &pts, |x, y| reader.read(x, y));
        assert_eq!(kept.stats().bytes, one, "within the limit");
        assert_eq!(kept.stats().evictions, 1);
        kept.sample(&dem("new"), &pts, &pts, |x, y| reader.read(x, y));
        assert_eq!(reader.0.get(), 200, "the newer terrain is kept");
        kept.sample(&dem("old"), &pts, &pts, |x, y| reader.read(x, y));
        assert_eq!(
            reader.0.get(),
            300,
            "the older one was dropped, and is read again"
        );
        assert!(kept.stats().peak_bytes <= kept.budget());
    }

    #[test]
    fn a_batch_larger_than_the_limit_is_not_kept() {
        let pts: Vec<f64> = (0..100).map(f64::from).collect();
        let kept = KeptTerrain::new(8 * 100 + ENTRY_BYTES - 1);
        let reader = Counting(Cell::new(0));
        kept.sample(&dem("a"), &[1.0], &[1.0], |x, y| reader.read(x, y));
        kept.sample(&dem("a"), &pts, &pts, |x, y| reader.read(x, y));
        kept.sample(&dem("a"), &pts, &pts, |x, y| reader.read(x, y));
        assert_eq!(reader.0.get(), 201, "the large batch is read each time");
        let (_, was) = kept.sample(&dem("a"), &[1.0], &[1.0], |x, y| reader.read(x, y));
        assert!(was, "the small one stays kept");
        assert!(kept.stats().peak_bytes <= kept.budget());
    }

    #[test]
    fn a_batch_that_failed_to_read_is_not_kept_and_clear_forgets_all() {
        let kept = KeptTerrain::new(1 << 20);
        let reader = Counting(Cell::new(0));
        let failed = |x: &[f64], _: &[f64]| (vec![f64::NAN; x.len()], false);
        kept.sample(&dem("a"), &[1.0], &[1.0], failed);
        kept.sample(&dem("a"), &[1.0], &[1.0], |x, y| reader.read(x, y));
        assert_eq!(reader.0.get(), 1, "the failed batch was read again");
        kept.clear();
        kept.sample(&dem("a"), &[1.0], &[1.0], |x, y| reader.read(x, y));
        assert_eq!(reader.0.get(), 2, "read again after clear");
    }

    #[test]
    fn a_kept_batch_says_again_which_coarser_cell_it_was_read_at() {
        let kept = KeptTerrain::new(1 << 20);
        let coarse = |x: &[f64], _: &[f64]| {
            grid::note_grid_read(40.0);
            (vec![1.0; x.len()], true)
        };
        grid::take_grid_read();
        kept.sample(&dem("a"), &[1.0], &[1.0], coarse);
        assert_eq!(grid::take_grid_read(), Some(40.0));
        let (_, was) = kept.sample(&dem("a"), &[1.0], &[1.0], |_, _| unreachable!());
        assert!(was);
        assert_eq!(
            grid::take_grid_read(),
            Some(40.0),
            "said again from the kept batch"
        );
    }
}
