# Sea chart layers: the terms of each source

The map's **Sea marks** and **Sea-bed depth** layers (spec 0025) draw tiles from two outside servers. This
note records what each source allows, as read from its own site on 27 November 2026. Read it again before
changing either layer.

Both layers start off. The browser asks a server for tiles only while its tick is on. A request names the
tile and nothing else: no API key, no design, no project data.

Neither layer is for navigation.

## Sea marks: OpenSeaMap

**What it is.** OpenSeaMap's sea-mark overlay: buoys, beacons, lights and harbours on a clear tile, drawn
over the imagery.

**Tiles.** `https://tiles.openseamap.org/seamark/{z}/{x}/{y}.png`. This is the address the OpenSeaMap wiki
gives for its tile server ([Server](https://wiki.openseamap.org/wiki/OpenSeaMap-dev:Server)). The layer asks
for levels up to 18 and enlarges level 18 nearer in.

**Licence.**

- The sea-mark data is OpenStreetMap data, under the Open Database License (ODbL)
  ([OpenStreetMap copyright](https://www.openstreetmap.org/copyright);
  [OpenSeaMap on the OSM wiki](https://wiki.openstreetmap.org/wiki/OpenSeaMap): "All data in the
  OpenStreetMap data bank, so also those of OpenSeaMap, stand under the licence ODbL").
- The rendered tiles are under CC BY-SA 2.0 (the same OSM wiki page: "Chart tiles are available under
  CC-BY-SA").
- OpenSeaMap's own map licence page (`map.openseamap.org/legend.php?lang=en&page=license`) still says
  CC BY-SA 2.0 for the OSM data. That predates the move of OSM to the ODbL. The layer credits both.

**Attribution.** OpenSeaMap states no exact wording. OSM asks for credit to "OpenStreetMap contributors"
and a note that the data is under the ODbL. CC BY-SA asks for credit to the tile maker. While the layer is
on, the map's attribution line shows:

> Sea marks © OpenSeaMap contributors, data © OpenStreetMap contributors (ODbL)

**Tile server use.** OpenSeaMap publishes no usage policy, no rate limit and no key. Its wiki invites other
websites to use the server: the page
[OpenSeaMap in Website](https://wiki.openseamap.org/wiki/h:En:OpenSeaMap_in_Website) says "You can include
OpenSeaMap in various ways to the website" and gives the tile server addresses for that use. The server
answers with `Access-Control-Allow-Origin: *`. The OSM Foundation's tile policy does not apply: it covers
`tile.openstreetmap.org` only, and names third-party layers as out of its scope
([tile usage policy](https://operations.osmfoundation.org/policies/tiles/)).

The servers are run by volunteers. As a courtesy, the app follows the spirit of the OSMF policy: it asks for
tiles only while the layer is on, keeps the browser's normal cache and referrer, and has no bulk or offline
download.

**May an open-source app call the server directly?** Yes, on what is published: the wiki invites it, and no
term forbids it. Nothing written grants it in so many words.

## Sea-bed depth: GEBCO

**What it is.** The GEBCO grid (the global sea-bed and land height grid), as GEBCO's web map service draws
it. The layer clears the land from each picture, so it draws over the sea only.

**Service.** `https://wms.gebco.net/mapserv`, layer `GEBCO_LATEST_2` (colour shaded by height), in web
Mercator (`EPSG:3857`), 256 px PNG pictures. This WMS is the only map service GEBCO offers for the grid
([GEBCO web services](https://www.gebco.net/data-products/gebco-web-services)). The layer asks for levels up
to 10 (the grid's cells are about 460 m) and enlarges level 10 nearer in.

**Licence.** From the [terms of use](https://www.gebco.net/data-products/gridded-bathymetry/terms-of-use):

- "The GEBCO Grid is placed in the public domain and may be used free of charge."
- Users may copy, publish, adapt and commercially exploit it, including "in their own product or
  application".
- Users must acknowledge the source, must not suggest that GEBCO, the IHO or the IOC endorses an
  application, and must not misrepresent the grid.
- "The GEBCO Grid should NOT be used for navigation or for any other purpose involving safety at sea."

**Attribution.** The WMS (its service abstract) asks that imagery used in web sites carries this credit. While
the layer is on, the map's attribution line shows it, with the terms' warning:

> Imagery reproduced from the GEBCO_2026 Grid, GEBCO Compilation Group (2026) GEBCO 2026 Grid
> (doi:10.5285/4f68d5c7-45eb-f999-e063-7086abc036fa). Not for navigation

The `LATEST` layers move to each new grid; GEBCO gives notice first. When they move, change the year and the
DOI in `app/src/lib/seaCharts.ts`.

**Service use.** The [WMS page](https://www.gebco.net/data_and_products/gebco_web_services/web_map_service/)
says the maps "can be viewed in a web browser or Geographic Information System (GIS) and incorporated in
your own web application." The service's access constraints say the imagery "is not to be used for
navigation or any purpose relating to safety at sea", and give no warranty that the service will continue.
GEBCO states no rate limit and no key. The service answers with `Access-Control-Allow-Origin: *`.

**May an open-source app call the service directly?** Yes: the WMS page invites its use in your own web
application.

## Not built, and why

The spec also asks for depth contours and the depth in metres under the cursor. GEBCO's WMS has no contour
layer. Its GetFeatureInfo request returned no value for any layer when tried on 27 November 2026. A depth
read from the picture's colour would be a guess, so the layer shows neither. Both need the grid's numbers:
for example GEBCO's downloads or its OPeNDAP service, which this note has not checked.
