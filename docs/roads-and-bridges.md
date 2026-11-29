# Roads and bridges

A design can name a roads file: the lines of the road network, with OpenStreetMap-like tags. OWD
draws them on the map, and a road tagged as a bridge where it crosses the river becomes a bridge. Each
bridge's card gives the clearance from the pool water to the underside of its deck: the check a river
engineer reads first.

## The file

`inputs.roads` in `owd-project.json`, or `owd import DESIGN --roads FILE`, or the Roads row's Load…
in the app. GeoJSON (or a GeoPackage), in WGS84 or WGS84 / UTM, LineStrings or MultiLineStrings. A
point or a polygon is refused. The design records the file by path, SHA-256, count and CRS, as it
records the buildings (see [Buildings, places and settlements](buildings-and-places.md)); it never
holds a copy. Loading roads changes no stage.

The properties read are those OpenStreetMap writes:

- `highway`: the class the map draws it in. `motorway`, `trunk` and `primary` (and their `_link`
  roads) are main roads, widest and yellow; `secondary` and `tertiary` are minor roads; `track`,
  `path`, `footway`, `bridleway`, `cycleway`, `steps` and `pedestrian` are tracks, thin and dashed;
  anything else is a local road.
- `name`, else `ref`: the label, along the line from zoom 14.
- `bridge`: any value but `no` (`yes`, `viaduct`, …) marks the line as a bridge.
- `width` (metres, a number or text such as `"7 m"`): the bridge's width; 8 m when not given.

Every other property is kept and shown on a click.

```json
{"type": "FeatureCollection", "features": [
  {"type": "Feature", "properties": {"highway": "secondary", "name": "Mill Road", "bridge": "yes"},
   "geometry": {"type": "LineString", "coordinates": [[-3.0000, 5.4250], [-3.0000, 5.4313]]}}]}
```

## Bridges

A bridge comes from one of two places:

- A place of kind `bridge` in the points of interest, with `length_m`, `width_m`, `bearing_deg` and
  `deck_level_m` (see [Places, later: 3D models](buildings-and-places.md#places-later-3d-models)).
- A road tagged `bridge` whose line crosses the river polygon (a point of it on the water, or a
  piece of it across the polygon's edge). OpenStreetMap draws a bridge as its own short way, from
  one approach to the other, so the bridge is that whole line. Its **deck level is the mean of the
  ground at the line's two ends**: the road runs onto the deck at about the level of the ground it
  leaves. With only one end on the terrain, that end's level; with neither, the deck level is
  unknown and the bridge is drawn flat. A tagged road that crosses no river (a gully, a railway) is
  not a bridge here.

Each bridge is a **placeholder model, not a design**, like the weirs and locks: a deck 1.5 m deep at
its level, an abutment 4 m long at each end, and piers, the abutments and piers standing on the
ground up to the deck's underside. On the flat map the deck shows; in the 3D view every part stands
up. The label gives the name (or "Bridge") and the deck level.

**The deck spans the whole river.** The map measures the river polygon along the bridge's bearing,
through the deck's middle. When the given deck (a place's `length_m`, or a road bridge's line) does
not reach 10 m past each bank, the deck becomes the river's width plus 10 m onto each bank, centred
on the water; a longer given deck keeps its length. The piers stand in the water only, 30 m apart
and centred on it, so no span in the water is longer than 30 m. The abutments sit on the banks. A
span from an end of the deck to its nearest pier crosses the bank, and it can be longer: up to 40 m
on a deck lengthened to the river, more on a long given deck over a narrow river. A bridge with no
river under it, or within 10 m of its ends, is drawn as given, with a pier every 30 m from the first
end (none nearer the far end than 15 m).

**Lengths.** The map measures a bridge on the WGS 84 ellipsoid at its latitude, so its lengths read
within 0.1% of the project's projected length. (A flat 111,320 m to the degree reads a north–south
bridge near 5° latitude about 0.7% long.)

**One bridge per crossing.** Where a bridge place and a road bridge cross the river within 30 m of
each other (the middles of their water), the map draws the place's bridge only.

The card gives the **river width under the bridge** (along the deck) and the **deck length**, and
says whether the deck was lengthened to span the river. Its **spans** row gives the longest span in
the water and the longest from an end of the deck to its nearest pier, and says when that one is
longer. A road that crosses the river in several bridge parts gives the total deck length and one
row per part: its length, the river under it and its spans.

## The clearance

On a bridge's card, when the design has pools:

**Clearance under the deck** = deck level − 1.5 m (the deck's depth) − the level of the pool the
bridge stands in.

The pool is the one at the chainage of the design line's nearest point to the bridge (the place's
point, or the middle of the road bridge). A negative clearance says the underside is under the water.
The card also gives the deck level and where it came from, and the underside. With no pools, the card
gives the deck level and no clearance.

## Limits

- The deck level from the road's ends is the ground in the DEM, not the road. A road on an
  embankment, or a DEM that smooths the banks, gives a lower deck than the real one.
- The deck depth (1.5 m), the pier spacing (30 m) and the 10 m onto each bank are fixed. A real
  bridge's soffit and spans come from its drawings.
- The river is measured along one straight line through the deck's middle. An island splits the
  river: the deck spans the channel under its middle (or the nearest one).
- The clearance reads the pool's flat level. It does not add a flood rise or the air draught a
  vessel class needs; compare it with those yourself.
