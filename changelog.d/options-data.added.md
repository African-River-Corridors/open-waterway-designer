- **Design options as data (spec 0033, task B2).** A new `design::options` module holds the partition
  table: which parts of a design are shared project data (step 1) and which belong to each option
  (steps 2 to 6). It builds an option's run view, the 0.5-shaped document the session works on, and
  writes a run view back into its option. Rates, constraints, waterway reaches, fits and the
  envelope belong to the option. The file on disk does not change, and no stage hash moves.
