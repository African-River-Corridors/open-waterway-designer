- **The optimisation document describes the river-following line and the window optimiser.** Section 8 of
  `docs/optimisation/` no longer holds a planned method. It says, for a river engineer, what
  `owd align --method river-following` and `owd refine` (the window optimiser) do, their settings and defaults,
  what each guarantees (R_min, the minimum straight, no self-crossing), their known limits, and how the two
  hand over through `details.permitted_stretches`. A worked example runs both on the synthetic river of the
  document, and its numbers are held by tests like the others. Appendix B has a settings table for each method,
  held to the code. A browser test drives the river-following controls of the web app.
