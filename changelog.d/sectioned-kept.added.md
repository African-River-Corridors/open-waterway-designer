- **A sectioned DEM is kept between runs too.** A large DEM read in blocks puts its decoded blocks
  in the same memory as the kept terrain, so both keep to one limit: the terrain memory limit. A
  second run on the same sectioned DEM reads no blocks while it fits, and its progress says "using
  the terrain already read". A changed DEM is read again. When memory runs short, the oldest blocks
  or kept heights go first, and the run still finishes (spec 0034, part 3).
