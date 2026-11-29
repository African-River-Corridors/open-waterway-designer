- **A second run on the same DEM reads no terrain.** The app keeps the ground each stage run read,
  keyed on the DEM's fingerprint (its path and hash, as the design records it). A later run that asks
  for the same ground takes it from memory and its progress says "using the terrain already read". A
  changed DEM, or a new terrain memory limit, is read again. The kept ground counts against the
  terrain memory limit: the oldest goes first when a new run would pass it. The web app and the
  desktop app both get it, and a design opened after another on the same DEM uses it too (spec 0034,
  part 3). The numbers do not change: the kept heights are the ones the DEM gave.
