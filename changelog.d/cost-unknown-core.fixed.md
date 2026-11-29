- **A pool line over a hole in the ground model says how much of it is not costed.** A move of the
  pool search is laid when enough of its fairway is on known ground, and its cost is read on that
  known ground only, so a line could cross a hole and pay nothing there without a word. The pool
  lattice now counts, along the whole line, the cross-sections with too little known ground
  (`cost_unknown_m` in the pool's details), and a used pool with any gets the unknown-ground
  warning. Before, only a gate's re-cut last piece was counted.
