- **Window optimiser lines can keep fewer windows, and hold R_min where the starting line did.** A
  window whose length change moves the radius check onto a failure elsewhere, or that tightens a
  bend the start already had under R_min, is now undone (`radius`). So a design line made with
  the window optimiser can cost the same or more than before, and its measured minimum radius stays at
  or above the start's. On a synthetic reach (R_min 300 m), a window that shortened the line by
  2.8 m moved the check onto a coarse bend 1.5 km on: the result read 286 m (failed) against 297 m
  for the start. The window is now undone and the result reads 297 m (holds). With the bend 4 m
  further on, the window is kept and nothing moves. Lines whose joins read no new R_min failure do
  not move.
