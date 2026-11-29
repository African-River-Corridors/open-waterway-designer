# OWD Structures Layer standard, version 1.0

Status: published with Open Waterway Designer, 2026-11-27 (spec 0030). Schema:
`schema/owd-structures-layer.schema.json`. Example: `examples/structures-layer/`.

## What it is for

A waterway study must show structures that are already there or that are planned: bridges, quays,
existing weirs, navigation aids, a transshipment point offshore. This standard is one way to give
them to OWD, and to share them between designs, projects and other tools. Any tool can write a file
to it.

## The files

One **layer file** holds every structure of a study. It sits in the project folder, with the 3D
models beside it:

```text
<project folder>/
  structures/structures.geojson    the layer file
  models/                          the glTF models (.glb or .gltf)
```

The design references the layer file by its path and its hash, as it references the DEM. It never
copies the structures in. Every option of a design shows the same layer.

## The layer file

The layer file is a GeoJSON `FeatureCollection`. One feature is one structure.

| Member | Meaning |
|---|---|
| `type` | `FeatureCollection` |
| `owd_structures_layer` | The version of this standard: `"1.0"` |
| `crs` | Optional. WGS 84 (the default) or a WGS 84 / UTM zone, as a GeoJSON 2008 named CRS, for example `urn:ogc:def:crs:EPSG::32630` |
| `features` | The structures |

### One structure

The geometry is one of:

- a `Point`, with `heading_deg` for the direction of its long axis;
- a `LineString`, for a bridge axis or a quay face;
- a `Polygon`, for a footprint.

Its `properties`:

| Field | Required | Meaning |
|---|---|---|
| `id` | yes | Its key. Each id is used once in the file |
| `name` | yes | Its name |
| `kind` | yes | One of the six kinds below |
| `status` | yes | `existing` or `proposed` |
| `source` | yes | Where the data came from: `name`, and `date` as `YYYY-MM-DD` |
| `checked` | yes | Always `false` in version 1.0: OWD shows the structure; it does not check it |
| `heading_deg` | no | The long axis, degrees clockwise from north. For a point; a line has its own direction |
| `level_m` | no | The level of its top where it has one (a bridge deck, a quay top, a crest), metres in the design's vertical datum |
| `dimensions` | no | `length_m`, `width_m`, `height_m`; for a bridge, also `span_m`, and `clearance_m` above the level named in `clearance_above` |
| `model` | no | A glTF model: see below |

### The kinds

| Kind | For |
|---|---|
| `bridge` | A bridge over the waterway |
| `quay` | A quay, a jetty or a landing |
| `control_structure` | An existing weir, lock, barrage or culvert |
| `navigation_aid` | A buoy, a beacon, a marker or a light |
| `transshipment_point` | A place where cargo moves between vessels, onshore or offshore |
| `other` | Any other structure |

### The model

| Field | Required | Meaning |
|---|---|---|
| `path` | yes | The glTF file (`.glb` or `.gltf`), from the layer file's folder, for example `../models/quay.glb` |
| `at` | no | Where the model's origin goes, in the file's CRS. Absent: the point, the middle of the line, or the centre of the footprint |
| `heading_deg` | no | The turn of the model about its up axis, degrees clockwise from north. Absent: the structure's heading |
| `scale` | no | Model units to metres. Absent: 1, as glTF is in metres |
| `base_m` | no | The level of the model's origin, metres. Absent: the ground |
| `sha256` | no | The SHA-256 of the model file |

A glTF model has its y axis up and its −z axis forward. With a heading of 0, its −z axis points
north.

## Rules for a tool

1. A file follows the standard when the schema validates it and each id is used once.
2. A member or a field this standard does not name is **kept**. A tool that reads the file and
   writes it again passes it through unchanged.
3. A tool that adds a structure writes its positions in the file's CRS, and leaves every other
   structure as it was.

## What OWD does with it

- The design records the layer's path, hash, structure count, CRS and the standard's version.
- OWD reads and writes the layer, and the models it names, only inside the project folder. A path
  that leaves the folder is refused with a message; the rest of the project still opens.
- In version 1.0, no step of the design reads the layer. So the layer changes no result and
  makes no step stale. When the layer file changes outside OWD, the design says "the structures
  changed" when it opens, and shows the new structures.
- The map draws each structure in 2D (its footprint and name) and in 3D (its model at true size,
  or a plain box from its dimensions when it has no model). Each row in the results says "shown,
  not checked".
- A structure added in OWD is written to the layer file, and its model is copied into `models/`.

## Later versions

Checks against structures will come later: a bridge's clearance against a vessel's air draught,
and an existing control structure as a given weir. The fields above are chosen so that these
checks need no new version of this standard.
