# Survey points fixtures

Synthetic soundings for the survey points layer (spec 0035): the tests of the command line and the web
app read them, and a user can try the layer on them. They lie on the synthetic river of `examples/web/`
(UTM zone 30N), so they load over the web example's design and DEM.

4951 points: 2047 measured on cross tracks every 25 m along the centreline, one point every 2 m across;
2904 interpolated between the tracks on a 4 m grid. A measured level is the example DEM at the point
(bilinear between pixel centres); an interpolated level is the DEM plus 0.50 m. So the DEM minus the
measured points is 0.00 m, and minus the interpolated points −0.50 m.

The same points in six files, one for each way a file can mark, or not mark, the kind of a point:

| File | Format | Kind | CRS |
|---|---|---|---|
| `soundings.laz` | LAZ, LAS 1.4, point format 6 | Synthetic flag on interpolated points; point source id 1 measured, 2 interpolated | WKT |
| `soundings-geokeys.las` | LAS 1.2, point format 1, uncompressed | Synthetic bit on interpolated points | GeoTIFF keys |
| `soundings-source-id.laz` | LAZ, LAS 1.2, point format 1 | point source id 1 and 2 only: the file does not say | none |
| `soundings.csv` | text, header, comma | `kind` column | none (EPSG:32630) |
| `soundings-measured.txt` | text, no header, spaces, a comment line | the whole file is measured | none (EPSG:32630) |
| `soundings-interpolated.txt` | the same | the whole file is interpolated | none (EPSG:32630) |

Every point has class 2. `expected.json` holds what laspy reads back from each file, the counts, two
probe points and the SHA-256 of each file.

Made by `tools/make_survey_point_fixtures.py` with laspy 2.7.0 and lazrs 0.8.2, a writer separate from
the reader under test. Rebuild them:

```bash
uv run --no-project --with 'laspy[lazrs]==2.7.0' --with tifffile==2026.11.26 python -I \
    tools/make_survey_point_fixtures.py
```

Synthetic data only; Apache-2.0, as the repository.
