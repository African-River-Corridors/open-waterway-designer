- **A structures layer, to a published standard.** The *OWD Structures Layer standard* 1.0
  (`docs/standards/structures-layer.md`, with its JSON schema) holds bridges, quays, existing control
  structures, navigation aids, transshipment points and others in one GeoJSON file, each with an
  optional glTF model in the project's `models/` folder. The design names the layer by path and hash;
  it is in no stage hash, so loading or editing it leaves every step fresh, and a layer edited outside
  OWD says "the structures changed". The web app loads it in step 1, draws each structure in 2D and in
  3D (its model at true size, or a box), lists it in a Structures tab, and adds a structure at a point
  with its model. Every structure is shown, not checked.
