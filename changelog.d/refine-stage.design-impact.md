- **A design made with `method: "windows"` is not moved to the refine stage.** It is a format 0.5
  file, and format 0.6 refuses 0.5 files with no upgrade (spec 0033). Rebuild the design in 0.6 and
  switch on the refine stage with `owd refine`. The refine stage starts from the optimise stage's
  line, so the refined line and its volumes can differ from the old window method's.
