- **The window optimiser is its own stage, Refine the line (spec 0034).** `owd refine` runs it after
  `owd optimise` and switches it on; `owd refine --off` switches it off and keeps its result. It
  starts from the optimise stage's line: the weirs stay where the weir search put them and the pool
  levels do not change. It never changes the optimise stage, so a flood cost, a bank limit or the
  flood report no longer blocks it. Switched on, its line is the one the volumes measure.
  `owd optimise` is always the weir cascade and the pool lattice: `--method windows` is refused with
  "use `owd refine`".
