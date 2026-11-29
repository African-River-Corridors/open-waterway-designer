//! What the app shells hold besides the design session: [`state::AppState`] and the stage runner.
//! No Tauri types. Shared by the desktop app and the web build (spec 0011).

pub mod design_line;
pub mod import;
pub mod input;
pub mod kept;
pub mod plan_cut;
pub mod project;
pub mod projects;
pub mod qa;
pub mod reach;
pub mod report;
pub mod run;
pub mod sheets;
pub mod state;
