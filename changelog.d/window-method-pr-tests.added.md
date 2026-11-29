- **The window method is tested on every pull request.** Short twins of the nightly window tests
  now run in the pull-request job, each in about 6 to 25 s. Two owd-core runs (`window_pr`) and
  one optimise-stage run on a 1.6 km synthetic river hold the four guarantees: R_min where the start
  held it, no new short straight between opposite curves, no self-crossing, never dearer. One of the
  owd-core runs makes two windows meet in an S-bend at a weir, so it fails if the short-straight
  undo breaks. The method document gets a twin of its number checks: the shared setup (import,
  sizing, the rolling circle) is run again and gives the document's sizing and alignment numbers.
  The long runs stay nightly.
