//! The `eval` seam the Python package calls (`owd._core`), and the `.owd` document.

pub mod design;
pub mod drawing;
mod eval;
mod eval_rules;
pub mod geotiff;
pub mod host;
pub mod project;
pub mod remote;
pub mod sectioned;
pub mod stage;
pub mod types;

pub use eval::{ENTRY_POINTS, EvalError, eval};
