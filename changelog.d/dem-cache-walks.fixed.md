- **A test of the sectioned DEM's shared terrain limit passes again.** Since the volume totals
  became the mean of 25 walks, one volumes run of the test design keeps about 24 MiB of heights,
  more than the test's 1 MiB limit, so its second run read the DEM again. The test's limit is now
  32 MiB, and it checks that the first run evicts nothing. The product's own limit (6 GiB, 1 GiB in
  the browser) is unchanged.
