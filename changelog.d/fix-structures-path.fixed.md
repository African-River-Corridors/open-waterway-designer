- **The structures layer stays inside the project, and a failed write changes nothing.** The first
  structure added starts the layer at `structures/structures.geojson` in the project folder, for a
  design in `design/` and for a design at the top level too; it never climbs out of the project. A
  layer, or a model it names, outside the project folder is refused with a message, and the rest of
  the project still opens. The design records a new structure only after the model and then the
  layer are written, so a write that fails leaves the design as it was.
