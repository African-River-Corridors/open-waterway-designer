//! Running options (spec 0033 section 6, task B4; spec 0028).
//!
//! Each option is one run. Its status is worked out on its own run view, without making it active.
//! [`Session::run_option_with`] runs the due stages of one option, by the session's one run loop,
//! [`Session::run_stale_with`]. [`Session::run_options_with`] runs every due option, one after
//! another, in file order: it stops at the first option that fails, keeps what ran before it, and
//! names the option. Running moves no choice: the active option stays the one it was.

use super::session::{DesignError, Session, Stage, Status};
use crate::types::TerrainSampler;

/// One option's part of a run: the option, and the stages that ran in it, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionRun {
    pub id: String,
    pub name: String,
    pub ran: Vec<Stage>,
    /// Whether the refine stage (spec 0034) ran before the volumes. It is not one of the four.
    pub refined: bool,
}

/// The option a run stopped at, and why. The option is left as it was before its run.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionFailure {
    /// Empty when no option has the id or name asked for; `name` is then the one asked for.
    pub id: String,
    pub name: String,
    pub error: DesignError,
}

impl core::fmt::Display for OptionFailure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "option {:?}: {}", self.name, self.error)
    }
}

impl std::error::Error for OptionFailure {}

/// What running every due option did: the options that ran, in order, and the one that failed,
/// if one did. No option after a failed one runs.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionsRun {
    pub ran: Vec<OptionRun>,
    pub failed: Option<OptionFailure>,
}

impl Session {
    /// Call `f` on the run view of the option named by `option`, its id or its name, without
    /// making it active. An unknown option is refused with the names listed.
    fn on_option<R>(&self, option: &str, f: impl FnOnce(&Session) -> R) -> Result<R, DesignError> {
        let at = self.option_at(option)?;
        if self.options[at].id == self.active {
            return Ok(f(self));
        }
        let (shared, _) = super::options::split(&self.doc)?;
        let doc = super::options::view(&shared, &self.options[at].data)?;
        Ok(f(&self.on_view(doc)))
    }

    /// The status of each stage of an option, by its id or name.
    pub fn option_status(&self, option: &str) -> Result<Status, DesignError> {
        self.on_option(option, Session::status)
    }

    /// The stages due now in an option, by its id or name, in order.
    pub fn option_due_stages(&self, option: &str) -> Result<Vec<Stage>, DesignError> {
        self.on_option(option, Session::due_stages)
    }

    /// The ids of the options with a stage due, in file order.
    pub fn due_options(&self) -> Vec<String> {
        self.options
            .iter()
            .filter(|o| {
                self.on_option(&o.id, |s| !s.due_stages().is_empty())
                    .unwrap_or(false)
            })
            .map(|o| o.id.clone())
            .collect()
    }

    /// Run the due stages of one option, by its id or name, on `terrain`. The active option does
    /// not change. A stage that cannot run leaves the option as it was, and the error names it.
    pub fn run_option_with(
        &mut self,
        option: &str,
        terrain: Option<TerrainSampler>,
    ) -> Result<OptionRun, OptionFailure> {
        let at = self.option_at(option).map_err(|error| OptionFailure {
            id: String::new(),
            name: option.to_string(),
            error,
        })?;
        let (id, name) = (self.options[at].id.clone(), self.options[at].name.clone());
        let failure = |error| OptionFailure {
            id: id.clone(),
            name: name.clone(),
            error,
        };
        let was_active = self.active.clone();
        self.activate_option(&id).map_err(failure)?;
        let before = self.doc.clone();
        let refine_before = before["stages"][super::refine::STAGE]["depends_on"].clone();
        let ran = self.run_stale_with(terrain);
        if ran.is_err() {
            self.doc = before;
        }
        let refined = self.doc["stages"][super::refine::STAGE]["depends_on"] != refine_before;
        self.activate_option(&was_active).map_err(failure)?;
        Ok(OptionRun {
            ran: ran.map_err(failure)?,
            refined,
            id,
            name,
        })
    }

    /// Run every option that is due, one after another, in file order, on `terrain`. It stops at
    /// the first option that fails: the options before it keep what ran, and it is named.
    pub fn run_options_with(&mut self, terrain: Option<TerrainSampler>) -> OptionsRun {
        let mut ran = Vec::new();
        for id in self.due_options() {
            match self.run_option_with(&id, terrain) {
                Ok(r) => ran.push(r),
                Err(f) => {
                    return OptionsRun {
                        ran,
                        failed: Some(f),
                    };
                }
            }
        }
        OptionsRun { ran, failed: None }
    }
}
