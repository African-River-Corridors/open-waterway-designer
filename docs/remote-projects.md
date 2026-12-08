# Sharing a project from an object store

You can put a [project folder](project-folder.md) in an object store (an S3 bucket, or any store that speaks the same protocol) or behind a CDN, and open it from its web address. The person who opens it needs no copy of the files. OWD reads the design, then reads the DEM **a part at a time**, only the parts the map and the stages need. It never downloads the DEM whole: in the measured case below, opening a 710 MB DEM read 75 MB of it.

A project opened from an address is **read only**. OWD only reads from the address. It never writes, uploads or deletes anything there.

- **Save** offers *Save a copy to this computer* and says why.
- Exports (GeoJSON, CSV, sheets, reports) go to your computer, as downloads.
- The option picker lists every option of the design and shows the active one. Pick another to look at it: its steps, line and results. Nothing is sent.
- **Run** is refused, for one option or all: a run changes the design. To run the project, copy its folder to your computer and open it with **Open project**.
- The status line says where the project is read from: *Reading from data.example.org; nothing is sent to it.*

This page covers reading. Writing a project to a bucket comes later.

## Open a project from an address

**In the web app.** Press **Open from address** and paste the address of the project folder or of its `owd-project.json`:

```
https://data.example.org/rivers/reach-a/
https://data.example.org/rivers/reach-a/owd-project.json
```

Both open the same project. OWD then:

1. reads `owd-project.json`;
2. reads the design it names, showing how far it has got (a design can be tens of megabytes);
3. opens the DEM by range: it reads the header and the tables first, then the blocks as they are needed;
4. checks which other files the project names are there, with one small request each, and reads an input in full only when you press its **Load** button.

**A link to share.** Add the address to the app's own address after `#project=`:

```
https://www.africanrivercorridors.com/owd/app#project=https://data.example.org/rivers/reach-a/
```

Whoever opens the link gets the project, read only. The address goes after `#`, in the part of a link the browser keeps to itself: it is never sent to the app's host, in the page request or in any other. Encode the address (`encodeURIComponent`) if you like; an address with its own query string (a token) also works as it is.

**Old links with `?project=`.** A link made before this release puts the address after `?project=`. It still opens the project, but the browser has already sent the whole address, token and all, to the app's host with the page request, so the token can land in that host's access logs. OWD then moves the address to `#project=`, without its token, at once. Share links in the `#project=` form, and make a new token for an old link that held one.

**On the command line.** Give the address wherever a project folder is taken. The command line reads the same way, and never writes to the address:

```
owd project status https://data.example.org/rivers/reach-a/
owd volumes https://data.example.org/rivers/reach-a/ -o reach-a-local.owd
owd dem info https://data.example.org/rivers/reach-a/terrain/reach-a-dem.tif
```

A command that would write the design back is refused: give `-o FILE` to save a copy on your computer. So is a command that would write beside the design: give `owd report` an `--out DIR` folder on your computer, and copy the project folder to your computer before `owd fetch-dem`. An address given as any file or folder to write (`-o`, `--out`, `--png`, `--kmz`, `--geojson`, `--banks`, `--imagery-cache`, or the file `owd new` and `owd reach` make) is refused before the command runs: OWD never writes to an address. `owd dem info` on an address shows the file's `ETag` and how many requests it took.

If a file cannot be read (an expired token, a host that is down, a server error), the command says why in one line. It shows the address without its token.

## Addresses OWD accepts

- Only `https:` addresses. Plain `http:` is accepted only to your own computer (`localhost`, `127.0.0.1`), for tests.
- No user name or password in the address. Use a token or pre-signed addresses (below).
- No space, tab or line break in the address: it is refused at once as a bad address. Write a space as `%20`.
- A redirect is followed only to an `https:` address, and only as the server gave it. A redirect from `https:` to plain `http:` is refused, whatever the host, so a server on the web cannot send OWD to your own computer. A test server on your own computer over plain `http:` may send OWD on to another such address. OWD never adds your token to an address on another host.

## Three ways to share

### (a) A public bucket or a CDN

The simplest. Anyone with the address can read the project.

```
https://data.example.org/rivers/reach-a/
```

Every file is the folder's address and the file's path: `https://data.example.org/rivers/reach-a/terrain/reach-a-dem.tif`.

The bucket needs **read access for everyone** on the project's folder (or a CDN in front of it) and the **CORS rule** below.

### (b) A token that every request carries

A store that grants access by a query string (a shared-access token, or a CDN token) works. Give the address with its query string:

```
https://data.example.org/rivers/reach-a/?sv=2025-01-05&sp=r&sig=AbC123
```

OWD adds the same query string to every file it reads from that folder:

```
https://data.example.org/rivers/reach-a/terrain/reach-a-dem.tif?sv=2025-01-05&sp=r&sig=AbC123
```

**The token stays private.** OWD keeps it in memory for as long as the page is open. It never writes it into the design, an export, a log line, an error message or the page title. Every message shows the address without its query string. On the command line, any argument that holds an address is hidden whole from its first `?` or `#` to the end of the argument, even when the token holds a space. A link opened with `#project=…` and a token is replaced in the address bar and the history at once, without the token. The app's page sends only its origin as the `Referer` (`https://host/`, never its path, query or fragment), so no request it makes names the page's own address, and an imagery key limited to the app's site still works.

**Remember on this computer.** Tick it in the dialog, and OWD keeps the address, token and all, in this browser for **Reopen**. Without the tick, an address with a token is not remembered at all, and a reload asks for the link again.

**Signed cookies.** A store that grants access by a cookie needs no query string. This works when the project is served from the same site as the OWD web app. Across sites, OWD does not send cookies.

### (c) Pre-signed addresses, one for each file

A pre-signed address is signed for one file, and expires. List each file's address in `owd-project.json` under `files`:

```json
{
  "owd_project": 1,
  "title": "Reach A screening",
  "design": "design/reach-a.owd",
  "dem": "terrain/reach-a-dem.tif",
  "inputs": { "centreline": "inputs/centreline.geojson" },
  "files": {
    "design/reach-a.owd": "https://data.example.org/rivers/reach-a/design/reach-a.owd?X-Amz-Expires=86400&X-Amz-Signature=…",
    "terrain/reach-a-dem.tif": "https://data.example.org/rivers/reach-a/terrain/reach-a-dem.tif?X-Amz-Expires=86400&X-Amz-Signature=…",
    "inputs/centreline.geojson": "https://data.example.org/rivers/reach-a/inputs/centreline.geojson?X-Amz-Expires=86400&X-Amz-Signature=…"
  }
}
```

OWD uses each address exactly as given. It never adds the folder's token to them. `owd-project.json` itself is read from the address you give (it can be pre-signed too).

**When a link expires.** The store then refuses with 403. OWD says one plain line: *This share link has expired: ask for a new one.* It does not show a map with holes in it. The design and what was already read stay open. Ask the person who shared the project for a new link, and open it.

## Set up an S3-compatible bucket

### The CORS rule

The browser reads the project from the bucket's address, which is another site than the OWD web app. The bucket must allow that. Without the rule, the browser hides every answer from the page, and OWD says: *the server did not allow this page to read it: the bucket needs a CORS rule that allows GET and HEAD from this origin with the Range header, and exposes Content-Range, Content-Length, Accept-Ranges and ETag.*

Copy this and apply it to the bucket. The origin in `AllowedOrigins` is the hosted OWD web app's. The app is at `https://www.africanrivercorridors.com/owd/app`, so its origin is `https://www.africanrivercorridors.com`. Use it as it is to open the project in the hosted app. If you serve the web app from your own site, put that site's origin there instead, or as well.

```json
{
  "CORSRules": [
    {
      "AllowedOrigins": ["https://www.africanrivercorridors.com"],
      "AllowedMethods": ["GET", "HEAD"],
      "AllowedHeaders": ["Range"],
      "ExposeHeaders": ["Content-Range", "Content-Length", "Accept-Ranges", "ETag"],
      "MaxAgeSeconds": 3000
    }
  ]
}
```

```
aws s3api put-bucket-cors --bucket <your-bucket> --cors-configuration file://cors.json
```

Other S3-compatible stores take the same rule, in their own console or tool. A CDN in front of the bucket must pass the `Range` header to the bucket and pass these headers back.

The command line needs no CORS rule.

### Public read (set-up a)

Allow anyone to read the project's folder, and nothing else. For an S3 bucket, a bucket policy:

```json
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Effect": "Allow",
      "Principal": "*",
      "Action": "s3:GetObject",
      "Resource": "arn:aws:s3:::<your-bucket>/rivers/reach-a/*"
    }
  ]
}
```

The bucket's "block public access" setting must allow this policy. Keep listing (`s3:ListBucket`) off: OWD never lists a bucket.

### Pre-signed addresses (set-up c)

Make one for each file the project names, for as long as you want the link to last:

```
aws s3 presign s3://<your-bucket>/rivers/reach-a/terrain/reach-a-dem.tif --expires-in 86400
```

Write them into the `files` map of a copy of `owd-project.json`, put that copy in the bucket (or pre-sign it too), and share its address.

### What a store must support

- **Range requests:** `Range: bytes=a-b` answered with `206 Partial Content` and a `Content-Range` header. OWD refuses a server that ignores the range and sends the whole file (status 200), with what to do.
- **`ETag`** on each answer. OWD notes it when it opens the DEM. If the `ETag` or the length changes while the project is open, OWD stops reading and says the file changed: open the project again.
- **`GET`** (and `HEAD` for tools). OWD sends nothing else.

S3 and the stores that copy its protocol support all three. So do the common CDNs, if they pass `Range` on.

## Make the DEM cloud-optimised

OWD reads the DEM's header and tables first, then the blocks. Run `owd dem prepare` before you upload, so the file is in the order that suits this:

```
owd dem prepare terrain.tif -o terrain/reach-a-dem.tif
```

It writes the header, every directory and every table of where each block is at the start of the file, the small overviews next, and the full-resolution blocks last. OWD then reads all the tables in its first request: in the measured DEM below, they end at the 12th kilobyte. See [Large DEMs](large-dems.md).

A GeoTIFF made elsewhere may keep its tables at the end, or spread them through the file. OWD still reads it, but asks for the tables piece by piece: more requests before the first view. A GeoTIFF in strips, not tiles, cannot be read in parts at all: OWD refuses a large one and names `owd dem prepare`.

## What it costs

These figures come from one run of `crates/owd-web/tests/remote_speed.rs` on one computer. Take them as a guide, not a promise.

**The case.** A synthetic DEM, 16,384 cells a side at 5 m, 32-bit floats, in the layout `owd dem prepare` writes: 710 MB on disk, seven levels, its header and tables in the first 12 KB. A server on the same computer answers byte ranges and waits a fixed time before each answer, as a store far away does. OWD asks one request at a time, as the web app's worker does. The volumes are those of a 100 km line: a station every 25 m, each section 300 m wide, read every 2 m at full resolution.

| What | Requests | Data read | No wait | 50 ms a request | 200 ms a request |
|---|---|---|---|---|---|
| Open: the header, the tables and the quick check | 72 | 75.4 MB | 0.1 s | 12.0 s | 22.7 s |
| First view of the whole river: hillshade, 3D tiles at zoom 9 | 0 | 0 MB | 0.7 s | 0.6 s | 1.0 s |
| 3D view: 12 terrain tiles at zoom 12 | 0 | 0 MB | 0.4 s | 0.3 s | 0.7 s |
| Zoomed in: 9 tiles at zoom 16, full resolution | 6 | 2.9 MB | 0.2 s | 1.3 s | 2.1 s |
| Volumes: the 100 km line at full resolution | 55 | 31.3 MB | 1.1 s | 9.8 s | 18.6 s |

What this shows:

- **The DEM is never read whole.** Open, the views and the volumes together read about 110 MB of the 710 MB file.
- **The wait on each request sets the time.** With no wait, open takes 0.1 s; at 50 ms a request, 12 s; at 200 ms, 23 s.
- **After open, the whole river and the 3D view at zoom 12 need no request:** open has already read the overviews they show.
- **Merging matters at open.** OWD asks for neighbouring blocks in one request. Without that, open took 151 requests, not 72, and read 75.5 MB, not 75.4 MB. The volumes took 63, not 55.
- **The memory for decoded blocks matters little here.** Running the volumes twice took 58 requests (33.2 MB) with 16 MB of memory for decoded blocks, and the same with 512 MB. With no wait, it took 2.6 s and 1.6 s.

## Things to know

- **The browser's own network log and console** (the developer tools) list the addresses the browser asked for, and the address the page was opened at, token included. That is the browser, not OWD. Do not share a screenshot of them.
- **A reload** forgets an address with a token unless you ticked *Remember on this computer*.
- **Feature and structure layers beside the design are not read over the web yet.** The command line reads one file the design names beside it over the web: the cut-rate multiplier raster. It does not read the feature layers (buildings, roads, points of interest, settlements) or the structures layer: a command says each is missing, and a stage that needs one refuses by name. The web app reads neither the layers nor the multiplier over the web yet.
- **Browsers.** OWD's tests of this run in Chrome only. Edge is built on the same engine as Chrome. Firefox and Safari are not tested.
