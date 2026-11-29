- **The window optimiser's result no longer fails R_min where the starting line held it.** The
  radius check reads the line on samples a fixed step apart from each end. A window that changes the
  line's length moves every sample after it, so a coarse stretch far from any window could read under
  R_min on the joined line. The join check only warned about such a place, and it stopped at the
  first new failure, so one such place hid every failure after it. A crossing no window held also
  skipped the radius check. Now every new failure is read, the window that moved the samples is
  undone, a window that makes a start's own failure tighter counts, and the second pass answers to
  the starting line. A result that still fails R_min says so in its warnings.
