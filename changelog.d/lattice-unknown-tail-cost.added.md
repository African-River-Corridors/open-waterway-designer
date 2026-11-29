- **A pool whose last piece lies on unknown ground says so.** When a line ends on a gate, the
  lattice cuts its last piece again where the line really is. If that piece lies on too little known
  ground to be costed, its cost is 0. The pool lattice now gives its length (`cost_unknown_m` in the
  pool's details), and a used pool with such a piece gets a warning: its cost leaves that piece out.
