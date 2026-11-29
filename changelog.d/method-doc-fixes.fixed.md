- **The method document and help text match the code.** `owd optimise --method` help gave windows of
  1 to 2 km; it now prints the stage's own defaults (800 to 2,500 m, aiming at 1,500 m). The window
  optimiser's page gave the polish radius margin as at most 20 m; it is 6 % of R_min, at least 20 m.
  The stage-record schemas in `schema/stages/` now say they describe a stage's contract, not the
  stored stage, which keeps its output as `results` and its version as `engine_version`. No schema
  rule changed. Section 8.5 of the optimisation document now explains the example's short windows
  from the run, and drops the limit on R_min that the window optimiser's fix closed.
