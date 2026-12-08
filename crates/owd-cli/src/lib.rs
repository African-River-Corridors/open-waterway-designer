//! The commands of `owd` as a library, so the desktop app can run the same ones (for example
//! `fetch-dem`) instead of keeping a second copy. The argument parser is in `cli`; the `owd` binary and the `owd` alias both call it.

pub mod bed;
pub mod check_banks;
pub mod cli;
pub mod commands;
pub mod constraints;
pub mod cost;
pub mod dem;
pub mod design_line;
pub mod envelope;
pub mod fetch;
pub mod fits;
pub mod level;
pub mod option;
pub mod plan_cut;
pub mod project;
pub mod qa_overlay;
pub mod reach_fetch;
pub mod remote;
pub mod report;
pub mod run_inputs;
