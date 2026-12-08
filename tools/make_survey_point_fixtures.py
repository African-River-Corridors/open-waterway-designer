"""Build the synthetic survey-point fixtures for the survey points layer (spec 0035), and what laspy reads.

    uv run --no-project --with 'laspy[lazrs]==2.7.0' --with tifffile==2026.11.26 python -I \
        tools/make_survey_point_fixtures.py
    uv run ... tools/make_survey_point_fixtures.py --big 5000000 <out.laz>

The points lie on the synthetic river of `examples/web/` (UTM zone 30N). Measured points run on cross
tracks every 25 m along the centreline, one point every 2 m across. Interpolated points fill between the
tracks on a 4 m grid. Each measured level is the example terrain (`river-dem.tif`, bilinear between
pixel centres); each interpolated level is the terrain plus 0.50 m, so a comparison of the terrain with
the points has a known answer: 0.00 m for measured points, -0.50 m for interpolated ones.

Writes `examples/survey-points/`: the same points in six files, one for each way a file can mark, or
not mark, which points were measured (see the spec), and `expected.json`, what laspy reads back from
each file plus the known answers. The Rust and browser tests hold the reader to that file, so the
writer (laspy, Python) and the reader under test (the Rust `las` crate) are separate code.

`--big N OUT` writes one LAZ of about N points on the same pattern, spread along a longer straight
reach, for the by-hand speed and memory measurement. It is not committed.

Synthetic data only; Apache-2.0, as the repository.
"""
from __future__ import annotations

import datetime
import hashlib
import json
import math
import struct
import sys
from pathlib import Path

import laspy
import numpy as np
import tifffile

ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "examples/web"
OUT = ROOT / "examples/survey-points"
EPSG = 32630
TRACK_EVERY_M = 25.0
ACROSS_MEASURED_M = 2.0
ACROSS_INTERPOLATED_M = 4.0
INTERPOLATED_BIAS_M = 0.50

# OGC WKT 1 for WGS 84 / UTM zone 30N, as LAS 1.4 stores it (a WKT coordinate system VLR).
WKT_UTM30N = (
    'PROJCS["WGS 84 / UTM zone 30N",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,'
    '298.257223563,AUTHORITY["EPSG","7030"]],AUTHORITY["EPSG","6326"]],PRIMEM["Greenwich",0,'
    'AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],'
    'AUTHORITY["EPSG","4326"]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],'
    'PARAMETER["central_meridian",-3],PARAMETER["scale_factor",0.9996],PARAMETER["false_easting",500000],'
    'PARAMETER["false_northing",0],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Easting",EAST],'
    'AXIS["Northing",NORTH],AUTHORITY["EPSG","32630"]]'
)


class Terrain:
    """The example terrain, read with tifffile: float32, north-up, pixel-is-area."""

    def __init__(self, path: Path):
        with tifffile.TiffFile(path) as t:
            page = t.pages[0]
            self.z = page.asarray().astype("float64")
            self.dx, self.dy, _ = page.tags["ModelPixelScaleTag"].value
            tie = page.tags["ModelTiepointTag"].value
        self.x0, self.y0 = tie[3], tie[4]

    def level(self, x: np.ndarray, y: np.ndarray) -> np.ndarray:
        """Bilinear between pixel centres."""
        c = (x - self.x0) / self.dx - 0.5
        r = (self.y0 - y) / self.dy - 0.5
        c0 = np.clip(np.floor(c).astype(int), 0, self.z.shape[1] - 2)
        r0 = np.clip(np.floor(r).astype(int), 0, self.z.shape[0] - 2)
        fc, fr = c - c0, r - r0
        z = self.z
        top = z[r0, c0] * (1 - fc) + z[r0, c0 + 1] * fc
        bot = z[r0 + 1, c0] * (1 - fc) + z[r0 + 1, c0 + 1] * fc
        return top * (1 - fr) + bot * fr


def along(line: np.ndarray, s: float):
    """Point and unit left normal at arc length s along a polyline."""
    seg = np.diff(line, axis=0)
    length = np.hypot(seg[:, 0], seg[:, 1])
    cum = np.concatenate([[0.0], np.cumsum(length)])
    i = int(np.clip(np.searchsorted(cum, s) - 1, 0, len(seg) - 1))
    t = (s - cum[i]) / length[i]
    p = line[i] + t * seg[i]
    d = seg[i] / length[i]
    return p, np.array([-d[1], d[0]]), cum[-1]


def soundings(line: np.ndarray, half_width: float, start: float, stop: float):
    """Measured cross tracks and interpolated fill. Returns x, y, kind (1 measured, 2 interpolated)."""
    xs, ys, kinds = [], [], []
    s = start
    while s <= stop + 1e-9:
        p, n, _ = along(line, s)
        for o in np.arange(-half_width, half_width + 1e-9, ACROSS_MEASURED_M):
            q = p + o * n
            xs.append(q[0]), ys.append(q[1]), kinds.append(1)
        if s + TRACK_EVERY_M <= stop + 1e-9:
            for k in (1, 2, 3):
                p2, n2, _ = along(line, s + k * TRACK_EVERY_M / 4)
                for o in np.arange(-half_width + 2.0, half_width - 2.0 + 1e-9, ACROSS_INTERPOLATED_M):
                    q = p2 + o * n2
                    xs.append(q[0]), ys.append(q[1]), kinds.append(2)
        s += TRACK_EVERY_M
    return np.round(np.array(xs), 3), np.round(np.array(ys), 3), np.array(kinds, dtype=np.uint8)


def write_las(path: Path, x, y, z, kind, *, version: str, fmt: int, synthetic: bool, source_ids: bool,
              crs: str | None):
    """One LAS or LAZ file. `synthetic` sets the Synthetic flag on interpolated points; `source_ids`
    writes point_source_id 1 (measured) and 2 (interpolated), else 1 for all."""
    header = laspy.LasHeader(point_format=fmt, version=version)
    header.creation_date = datetime.date(2026, 12, 7)  # fixed, so a rebuild gives the same bytes
    header.offsets = np.array([math.floor(x.min()), math.floor(y.min()), 0.0])
    header.scales = np.array([0.001, 0.001, 0.001])
    if crs == "wkt":
        header.global_encoding.wkt = True
        header.vlrs.append(laspy.VLR("LASF_Projection", 2112, "OGC WKT coordinate system",
                                     WKT_UTM30N.encode() + b"\0"))
    elif crs == "geokeys":
        keys = struct.pack("<16H", 1, 1, 0, 3, 1024, 0, 1, 1, 1025, 0, 1, 1, 3072, 0, 1, EPSG)
        header.vlrs.append(laspy.VLR("LASF_Projection", 34735, "GeoTIFF GeoKeyDirectoryTag", keys))
    las = laspy.LasData(header)
    las.x, las.y, las.z = x, y, z
    las.classification = np.full(len(x), 2, dtype=np.uint8)
    las.synthetic = (kind == 2) if synthetic else np.zeros(len(x), dtype=bool)
    las.point_source_id = kind.astype(np.uint16) if source_ids else np.ones(len(x), dtype=np.uint16)
    las.write(path, laz_backend=laspy.LazBackend.Lazrs if path.suffix == ".laz" else None)


def read_back(path: Path) -> dict:
    """What laspy reads: the reference the Rust reader is held to."""
    las = laspy.read(path)
    h = las.header
    return {
        "version": f"{h.version.major}.{h.version.minor}",
        "point_format": h.point_format.id,
        "compressed": path.suffix == ".laz",
        "point_count": int(h.point_count),
        "synthetic_count": int(np.count_nonzero(las.synthetic)),
        "point_source_ids": {str(int(v)): int(n) for v, n in zip(*np.unique(las.point_source_id, return_counts=True))},
        "bounds": [round(float(v), 3) for v in (las.x.min(), las.y.min(), las.z.min(),
                                                las.x.max(), las.y.max(), las.z.max())],
        "sum_level_mm": int(np.round(np.asarray(las.z) * 1000).sum()),
    }


def write_text(path: Path, rows, header: str | None, sep: str, comment: str | None = None):
    with path.open("w", newline="\n") as f:
        if comment:
            f.write(f"# {comment}\n")
        if header:
            f.write(header + "\n")
        for r in rows:
            f.write(sep.join(r) + "\n")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main(argv):
    doc = json.loads((WEB / "river-example.owd").read_text())
    line = np.array(doc["inputs"]["centreline"]["coordinates"], dtype="float64")
    edge = np.array(doc["inputs"]["river_polygon"]["coordinates"][0][0], dtype="float64")
    half_width = math.floor(float(np.hypot(*(edge - line[0]))) / 2.0) * 2.0 - 2.0
    terrain = Terrain(WEB / "river-dem.tif")

    if argv[:1] == ["--big"]:
        n, out = int(argv[1]), Path(argv[2])
        reach = 1000.0
        for _ in range(2):  # scale the reach to the count asked for, then once more to correct it
            straight = np.array([[500000.0, 600000.0], [500000.0 + reach + 50.0, 600000.0]])
            x, y, kind = soundings(straight, half_width, 0.0, reach)
            reach *= n / len(x)
        # Noise as a real survey has, so the file compresses (about 7 bytes a point) and decodes as one would.
        rng = np.random.default_rng(583)
        x = np.round(x + rng.uniform(-0.2, 0.2, len(x)), 3)
        y = np.round(y + rng.uniform(-0.2, 0.2, len(y)), 3)
        z = -2.0 - np.sin((x - 500000.0) / 50.0) + rng.uniform(-0.1, 0.1, len(x))
        z = np.round(z + np.where(kind == 2, INTERPOLATED_BIAS_M, 0.0), 3)
        write_las(out, x, y, z, kind, version="1.4", fmt=6, synthetic=True, source_ids=True, crs="wkt")
        print(f"wrote {out}: {len(x)} points")
        return

    x, y, kind = soundings(line, half_width, 100.0, 2300.0)
    z = np.round(terrain.level(x, y) + np.where(kind == 2, INTERPOLATED_BIAS_M, 0.0), 3)
    OUT.mkdir(parents=True, exist_ok=True)

    las_files = {
        # LAS 1.4, the Synthetic flag on interpolated points, point_source_id 1 and 2, CRS as WKT.
        "soundings.laz": dict(version="1.4", fmt=6, synthetic=True, source_ids=True, crs="wkt"),
        # LAS 1.2, uncompressed, the legacy Synthetic bit, CRS as GeoTIFF keys.
        "soundings-geokeys.las": dict(version="1.2", fmt=1, synthetic=True, source_ids=False, crs="geokeys"),
        # LAS 1.2, no Synthetic flag, point_source_id 1 and 2 only, no CRS: the file does not say.
        "soundings-source-id.laz": dict(version="1.2", fmt=1, synthetic=False, source_ids=True, crs=None),
    }
    expected = {"crs_epsg": EPSG, "interpolated_bias_m": INTERPOLATED_BIAS_M,
                "measured": int(np.count_nonzero(kind == 1)), "interpolated": int(np.count_nonzero(kind == 2)),
                "files": {}}
    for name, opts in las_files.items():
        write_las(OUT / name, x, y, z, kind, **opts)
        expected["files"][name] = read_back(OUT / name)

    fmt = lambda v: f"{v:.3f}"
    word = {1: "measured", 2: "interpolated"}
    write_text(OUT / "soundings.csv", ((fmt(a), fmt(b), fmt(c), word[k]) for a, b, c, k in zip(x, y, z, kind)),
               "easting,northing,level,kind", ",")
    for k, name in ((1, "soundings-measured.txt"), (2, "soundings-interpolated.txt")):
        m = kind == k
        write_text(OUT / name, ((fmt(a), fmt(b), fmt(c)) for a, b, c in zip(x[m], y[m], z[m])), None, " ",
                   comment=f"synthetic {word[k]} soundings, easting northing level, EPSG:{EPSG}")
    for name in ("soundings.csv", "soundings-measured.txt", "soundings-interpolated.txt"):
        sel = {"soundings.csv": slice(None), "soundings-measured.txt": kind == 1,
               "soundings-interpolated.txt": kind == 2}[name]
        expected["files"][name] = {"point_count": int(np.size(x[sel])),
                                   "sum_level_mm": int(np.round(z[sel] * 1000).sum())}

    # Probes: one measured and one interpolated point, by index, to read back on a click.
    i_m = int(np.flatnonzero(kind == 1)[len(np.flatnonzero(kind == 1)) // 2])
    i_i = int(np.flatnonzero(kind == 2)[len(np.flatnonzero(kind == 2)) // 2])
    expected["probes"] = [{"easting": float(x[i]), "northing": float(y[i]), "level": float(z[i]),
                           "kind": word[int(kind[i])]} for i in (i_m, i_i)]
    expected["sha256"] = {p.name: sha256(p) for p in sorted(OUT.iterdir())
                          if p.suffix in (".laz", ".las", ".csv", ".txt")}
    (OUT / "expected.json").write_text(json.dumps(expected, indent=2) + "\n")
    print(f"wrote {OUT}: {len(x)} points, {expected['measured']} measured, {expected['interpolated']} interpolated")


if __name__ == "__main__":
    main(sys.argv[1:])
