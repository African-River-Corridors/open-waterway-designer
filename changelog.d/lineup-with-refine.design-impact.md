- **Refine the line on: the water level along the refined line steps at the locks.** A design with
  Refine the line on now has a line-up on the refined line: its checks gain `lock_on_straight` and
  `weir_in_river`, and the water stage and the volumes step the level at each lock, not where the
  line crosses the river. So the volumes of such a design move. On a synthetic one-weir meander the
  lock stands on a 170 m straight of the refined line. With Refine the line off (the default),
  nothing moves: the saved design is byte for byte the same.
