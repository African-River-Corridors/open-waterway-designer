- **A structure's model is never overwritten by another's (spec 0030).** A model added under the file
  name of another structure's model, with other bytes, now takes a free name (`barge-2.glb`), so the
  first structure's recorded hash still holds. The same bytes keep the same file. When the page says
  it wrote a structure, the shell now checks that the layer, and each model it names, is inside the
  project, as adding a structure does.
