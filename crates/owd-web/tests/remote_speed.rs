//! Speed of a project read over the web: requests, bytes and time for what a viewer
//! does, against a server on this machine that answers byte ranges and adds a wait to every request
//! (`range_server`, shared with the command line's tests). The DEM is synthetic: about 1 GiB, 16,384
//! cells a side at 5 m, f32, DEFLATE with the floating-point predictor, 512-cell tiles and overviews
//! (`owd dem prepare`'s layout), with a little noise in every cell so it does not compress away.
//!
//! The requests here are made one at a time, as the browser's worker makes them. The work is the
//! engine's own: the quick check at open, the hillshade and the 3D view's terrain tiles (the code the
//! browser runs, built natively), and the full-resolution reads of the volume stage along a 100 km
//! line (stations every 25 m, sections 300 m wide read every 2 m).
//!
//! Not run by default (it writes a 1 GiB file): `cargo test -p owd-web --test remote_speed --
//! --ignored --nocapture`. The figures are in docs/remote-projects.md.

#[path = "../../owd-cli/tests/range_server/mod.rs"]
mod range_server;

use owd_format::sectioned::http::{HttpOptions, HttpSource, Request, Response, Transport};
use owd_format::sectioned::write::{Compression, Spec, Spool, write};
use owd_format::sectioned::{ByteSource, SectionedDem, Terrain, TerrainRef};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// HTTP/1.1 over a plain socket, one request a connection: enough for a server on this machine.
struct Plain;

impl Transport for Plain {
    fn get(&self, req: &Request) -> Result<Response, String> {
        let rest = req.url.strip_prefix("http://").ok_or("http only")?;
        let (hostport, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let mut s = std::net::TcpStream::connect(hostport).map_err(|e| e.to_string())?;
        let mut head = format!("GET {path} HTTP/1.1\r\nHost: {hostport}\r\nConnection: close\r\n");
        if let Some((a, b)) = req.range {
            head.push_str(&format!("Range: bytes={a}-{b}\r\n"));
        }
        head.push_str("\r\n");
        s.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line).map_err(|e| e.to_string())?;
        let status: u16 = line
            .split_whitespace()
            .nth(1)
            .and_then(|x| x.parse().ok())
            .unwrap_or(0);
        let mut headers = Vec::new();
        let mut len = 0usize;
        loop {
            let mut h = String::new();
            r.read_line(&mut h).map_err(|e| e.to_string())?;
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
                if k == "content-length" {
                    len = v.parse().unwrap_or(0);
                }
                headers.push((k, v));
            }
        }
        let mut body = vec![0u8; len.min(req.max_body as usize)];
        r.read_exact(&mut body).map_err(|e| e.to_string())?;
        Ok(Response {
            status,
            headers,
            body,
        })
    }
    fn pause(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

const N: usize = 16_384;
const CELL: f64 = 5.0;
const X0: f64 = 400_000.0;
const Y0: f64 = 1_100_000.0;

fn height(r: usize, c: usize) -> f64 {
    let (x, y) = (c as f64, r as f64);
    let h = (r as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (c as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    let noise = ((h >> 40) as f64 / f64::from(1u32 << 24)) - 0.5;
    60.0 + 25.0 * (x / 900.0).sin()
        + 18.0 * (y / 1300.0).cos()
        + 0.01 * (x - y).abs().sqrt()
        + 0.6 * noise
}

/// The synthetic DEM, written once into the target folder.
fn dem_file() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("remote-speed");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("dem-1gib.tif");
    if path.is_file() {
        return path;
    }
    let spec = Spec {
        width: N,
        height: N,
        tile: 512,
        sample: owd_format::sectioned::layout::SampleType::F32,
        compression: Compression::Deflate,
        predictor: 3,
        big: None,
        overviews: None,
        nodata: Some(-9999.0),
        geotransform: [CELL, 0.0, X0, 0.0, -CELL, Y0],
        epsg: Some(32633),
        gap: 0,
    };
    let tmp = dir.join("dem-1gib.tif.part");
    let mut out = std::fs::File::create(&tmp).unwrap();
    let spools = dir.clone();
    write(
        &spec,
        |r0, r1| {
            Ok((r0..r1)
                .flat_map(|r| (0..N).map(move |c| height(r, c)))
                .collect())
        },
        |level| {
            let f = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(spools.join(format!("spool-{level}")))?;
            Ok(Box::new(f) as Box<dyn Spool>)
        },
        &mut out,
        |_, _| {},
    )
    .unwrap();
    drop(out);
    std::fs::rename(&tmp, &path).unwrap();
    for l in 0..8 {
        let _ = std::fs::remove_file(dir.join(format!("spool-{l}")));
    }
    path
}

struct Run {
    requests: usize,
    bytes: u64,
    secs: f64,
}

fn measure(server: &range_server::Server, f: impl FnOnce()) -> Run {
    server.clear();
    let t = Instant::now();
    f();
    let (requests, bytes) = server.totals();
    Run {
        requests,
        bytes,
        secs: t.elapsed().as_secs_f64(),
    }
}

fn mb(b: u64) -> f64 {
    b as f64 / 1_048_576.0
}

fn line(label: &str, r: &Run) {
    println!(
        "| {label} | {} | {:.1} MB | {:.1} s |",
        r.requests,
        mb(r.bytes),
        r.secs
    );
}

/// The points the volume stage reads along a 100 km line: stations every 25 m, sections 300 m wide
/// read every 2 m, at full resolution.
fn volume_points() -> (Vec<f64>, Vec<f64>) {
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    // A line that winds across the DEM: 100 km of it.
    let path = |s: f64| {
        let t = s / 100_000.0;
        let x = X0 + 3_000.0 + t * 70_000.0;
        let y = Y0 - 3_000.0 - t * 70_000.0 + 2_500.0 * (t * 9.0).sin();
        (x, y)
    };
    let mut s = 0.0;
    while s <= 100_000.0 {
        let (x, y) = path(s);
        let (x2, y2) = path(s + 1.0);
        let (dx, dy) = (x2 - x, y2 - y);
        let n = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = (-dy / n, dx / n);
        let mut o = -150.0;
        while o <= 150.0 {
            xs.push(x + nx * o);
            ys.push(y + ny * o);
            o += 2.0;
        }
        s += 25.0;
    }
    (xs, ys)
}

/// The tiles of zoom `z` that cover the DEM's box, from its corners in degrees.
fn tiles_over(info: &serde_json::Value, z: u32) -> Vec<(u32, u32)> {
    let b = info["bounds"].as_array().unwrap();
    let (w, s, e, n) = (
        b[0].as_f64().unwrap(),
        b[1].as_f64().unwrap(),
        b[2].as_f64().unwrap(),
        b[3].as_f64().unwrap(),
    );
    let k = f64::from(1u32 << z);
    let tx = |lon: f64| ((lon + 180.0) / 360.0 * k).floor() as u32;
    let ty = |lat: f64| {
        let r = lat.to_radians();
        ((1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * k).floor() as u32
    };
    let mut v = Vec::new();
    for x in tx(w)..=tx(e) {
        for y in ty(n)..=ty(s) {
            v.push((x, y));
        }
    }
    v
}

fn open(url: &str, opts: HttpOptions, cache: u64) -> (Arc<HttpSource>, TerrainRef) {
    let http = Arc::new(HttpSource::open(Arc::new(Plain), url, opts).unwrap());
    let file = owd_format::sectioned::DemFile::new(http.clone());
    let dem: TerrainRef = Arc::new(SectionedDem::open(file.source().clone(), cache).unwrap());
    // What opening a project does as well: the quick check against the one the design recorded.
    owd_format::sectioned::identity::quick_check(&file).unwrap();
    (http, dem)
}

#[test]
#[ignore = "writes a 1 GiB DEM; run by hand for the figures"]
fn the_figures_of_a_project_read_over_the_web() {
    let path = dem_file();
    let size = std::fs::metadata(&path).unwrap().len();
    let server = range_server::Server::start(path.parent().unwrap().to_path_buf());
    let url = format!("{}/files/dem-1gib.tif", server.origin);
    println!("DEM: {} x {} cells, {:.0} MB", N, N, mb(size));
    {
        let src = owd_format::sectioned::source::FileSource::open(&path).unwrap();
        let l = owd_format::sectioned::layout::Layout::read(&src).unwrap();
        let s: u64 = l.structure.iter().map(|x| x.0 + x.1).max().unwrap();
        println!(
            "levels: {}; header and tables end at byte {s} ({:.0} KB)",
            l.images.len(),
            s as f64 / 1024.0
        );
        for (k, img) in l.images.iter().enumerate() {
            let b: u64 = img.counts.iter().sum();
            println!(
                "  level {k}: {} x {}, {} blocks, {:.1} MB",
                img.width,
                img.height,
                img.offsets.len(),
                mb(b)
            );
        }
    }
    let (xs, ys) = volume_points();
    for latency in [0u64, 50, 200] {
        server
            .state
            .latency_ms
            .store(latency, std::sync::atomic::Ordering::Relaxed);
        println!(
            "\n### {latency} ms a request\n\n| What | Requests | Bytes | Time |\n|---|---|---|---|"
        );
        let mut held = None;
        let r = measure(&server, || {
            held = Some(open(&url, HttpOptions::default(), 128 << 20));
        });
        line("Open: the header and tables, and the quick check", &r);
        let (_, dem) = held.unwrap();
        let mut tiles = owd_web::terrain::TerrainTiles::default();
        let mut info = serde_json::Value::Null;
        let r = measure(&server, || {
            info = tiles.info(Some(dem.clone())).unwrap();
            owd_format::design::hillshade::hillshade(&*dem).unwrap();
            for (x, y) in tiles_over(&info, 9) {
                let _ = tiles.tile(Some(dem.clone()), 9, x, y);
            }
        });
        line(
            "First whole-river view (summary, hillshade, z9 3D tiles)",
            &r,
        );
        let r = measure(&server, || {
            let over = tiles_over(&info, 12);
            for &(x, y) in over.iter().take(12) {
                let _ = tiles.tile(Some(dem.clone()), 12, x, y);
            }
        });
        line("3D view: 12 terrain tiles at z12", &r);
        let r = measure(&server, || {
            let over = tiles_over(&info, 16);
            let mid = over.len() / 2;
            for &(x, y) in over.iter().skip(mid).take(9) {
                let _ = tiles.tile(Some(dem.clone()), 16, x, y);
            }
        });
        line("Zoomed-in view: 9 tiles at z16 (full resolution)", &r);
        let r = measure(&server, || {
            let v = dem.sample_many(&xs, &ys);
            assert!(v.iter().filter(|h| h.is_finite()).count() > v.len() / 2);
        });
        line("Volumes: a 100 km line at full resolution", &r);
        if latency == 0 {
            // The same without merging (one request for each block) and with a small cache.
            let nomerge = HttpOptions {
                span_budget: 0,
                ..HttpOptions::default()
            };
            let mut held = None;
            let r = measure(&server, || held = Some(open(&url, nomerge, 128 << 20)));
            line("Open, no merging", &r);
            let (_, dem2) = held.unwrap();
            let r = measure(&server, || {
                dem2.sample_many(&xs, &ys);
            });
            line("Volumes, no merging (one request a block)", &r);
            let (_, small) = open(&url, HttpOptions::default(), 16 << 20);
            let r = measure(&server, || {
                small.sample_many(&xs, &ys);
                small.sample_many(&xs, &ys);
            });
            line("Volumes twice, decoded-block cache 16 MB", &r);
            let (_, big) = open(&url, HttpOptions::default(), 512 << 20);
            let r = measure(&server, || {
                big.sample_many(&xs, &ys);
                big.sample_many(&xs, &ys);
            });
            line("Volumes twice, decoded-block cache 512 MB", &r);
            // What reading every overview but the two finest at open would cost.
            let sec = dem.sectioned().unwrap();
            let n = dem.levels().len();
            let ranges: Vec<(u64, u64)> = (2..n)
                .flat_map(|l| {
                    let img = sec.image(l);
                    img.offsets
                        .iter()
                        .zip(&img.counts)
                        .map(|(&o, &c)| (o, c))
                        .collect::<Vec<_>>()
                })
                .collect();
            let fresh = HttpSource::open(Arc::new(Plain), &url, HttpOptions::default()).unwrap();
            let r = measure(&server, || fresh.prefetch(&ranges).unwrap());
            line("Prefetch at open: every overview but the two finest", &r);
        }
    }
}
