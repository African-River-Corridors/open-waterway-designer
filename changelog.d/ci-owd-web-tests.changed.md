- **The pull-request gate now runs the web session's native tests.** `tools/gates.sh` excluded `owd-web` from
  the Rust test step, so its tests in `crates/owd-web/tests` ran only in the nightly workflow. They now run
  in the `gate-rust` jobs on every pull request. Clippy still leaves `owd-web` to the wasm32 build.
