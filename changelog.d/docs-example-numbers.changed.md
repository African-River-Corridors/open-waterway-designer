- **The optimisation document's worked example is run again, on today's tool.** The lock and the weir lined up
  with the channel (spec 0050, with amendment A1) moved the example's volumes: the design line's level now steps
  at each lock, not at the weir site. A lock goes in a cut only for a site on the cut's loop. No site of the
  example is on the loop, so every lock stands beside its weir, on a straight, and the base run's line passes
  its checks. Weir 3's lock and weir stand at 2,645 m, about 350 m below site S3, and weir 4's lock at 3,605 m of
  design line, so the pool at 6.0 m holds on the line from 2,645 m to 3,605 m. The base run's total cut is
  375,836 m³ (it was 383,263 m³), and each run of section 9 moves the same way. The weirs, the pool levels, the
  lines and the flooded land do not move. Sections 3, 4, 5, 7 and 9 now say where the locks stand and why the
  dry cut is what it is. The run with free seams and no weir straight now cuts 1,408 m³ more than the base run,
  not less: its locks stand at their sites, higher up the line. At a cost per metre of 300 the line fails
  `lock_on_straight` at weir 4, and section 9 says so. The run of section 8 now uses `owd optimise`, then
  `owd refine` (spec 0034), and section 8.4 describes it: one window of 13 adopted, and the window's saving
  does not survive the measure of the whole line (`totals.agree` is false). `run.py` reads the window optimiser
  from the refine stage and keeps where each lock and weir stand. The example's scripts read a format 0.6
  design file through its active option.
