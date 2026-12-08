//! A project read over the web on the command line: an address wherever a project folder is
//! taken, read only, against a server on this machine that answers byte ranges as an object store
//! does (`range_server`). The data is the synthetic web example, its DEM made sectioned (tiled, and
//! padded past the size OWD reads in sections) so the DEM is read by range, never whole.
//!
//! Label: property

mod range_server;

use owd_format::sectioned::ByteSource;
use range_server::Server;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

fn owd(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_owd"))
        .args(args)
        .output()
        .expect("owd runs")
}
fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn code(o: &Output) -> i32 {
    o.status.code().expect("exited normally")
}

fn example(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/web")
        .join(file)
}

/// The size from which OWD reads a tiled DEM in sections.
const SECTIONED: u64 = owd_format::sectioned::SECTIONED_FROM_BYTES;

/// A project folder whose DEM is a sectioned copy of the example's, padded past the size OWD reads
/// in sections, recorded in the design. Made once per name.
fn project(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("owd-web-project-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("design")).unwrap();
    std::fs::create_dir_all(d.join("terrain")).unwrap();
    std::fs::copy(example("river-example.owd"), d.join("design/reach-a.owd")).unwrap();
    let tif = d.join("terrain/reach-a-dem.tif");
    let o = owd(&[
        "dem",
        "prepare",
        example("river-dem.tif").to_str().unwrap(),
        "-o",
        tif.to_str().unwrap(),
        "--force",
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    // Zeros after the end: the TIFF reads the same, and it is now large enough to be sectioned.
    let f = std::fs::OpenOptions::new().write(true).open(&tif).unwrap();
    f.set_len(SECTIONED + 4096).unwrap();
    drop(f);
    let design = d.join("design/reach-a.owd");
    let o = owd(&[
        "import",
        design.to_str().unwrap(),
        "--dem",
        tif.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = owd(&["project", "init", d.to_str().unwrap(), "--title", "Reach A"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    d
}

fn json(o: &Output) -> Value {
    serde_json::from_str(&out(o)).unwrap_or_else(|e| panic!("{e}: {}", out(o)))
}

#[test]
fn range_reads_over_the_web_equal_the_file_byte_for_byte() {
    let d = project("bytes");
    let server = Server::start(d.clone());
    let url = format!("{}/files/terrain/reach-a-dem.tif", server.origin);
    let web = owd_cli::remote::http_source(&url).unwrap();
    let bytes = std::fs::read(d.join("terrain/reach-a-dem.tif")).unwrap();
    assert_eq!(web.len(), bytes.len() as u64);
    assert!(web.etag().is_some_and(|e| e.starts_with('"')));
    for &(o, n) in &[
        (0u64, 8usize),
        (100_000, 70_000),
        (3_000_000, 1),
        (SECTIONED, 4096),
    ] {
        assert_eq!(
            web.read_vec(o, n).unwrap(),
            bytes[o as usize..o as usize + n],
            "at {o}"
        );
    }
    // The quick check reads the same over the web as from the file, and not the whole file.
    let local = owd_format::sectioned::source::FileSource::open(&d.join("terrain/reach-a-dem.tif"))
        .unwrap();
    server.clear();
    let q_web = owd_format::sectioned::identity::quick_check(&web).unwrap();
    assert_eq!(
        q_web,
        owd_format::sectioned::identity::quick_check(&local).unwrap()
    );
    let (_, sent) = server.totals();
    assert!(
        sent < bytes.len() as u64 / 4,
        "the quick check read {sent} bytes"
    );
    // No request ever asked for the whole file.
    assert!(server.seen().iter().all(|s| s.range.is_some()));
}

#[test]
fn each_refusal_over_the_web_is_said_plainly() {
    let d = project("refusals");
    let server = Server::start(d.clone());
    let at = |mode: &str| format!("{}/{mode}/terrain/reach-a-dem.tif", server.origin);
    let e = owd_cli::remote::http_source(&at("norange")).unwrap_err();
    assert!(e.contains("ignores Range requests"), "{e}");
    // The whole file was not read to its end.
    let sent: u64 = server.seen().iter().map(|s| s.bytes).sum();
    assert!(sent <= 70 << 20);
    let e = owd_cli::remote::http_source(&at("nocr")).unwrap_err();
    assert!(e.contains("no Content-Range"), "{e}");
    let e = owd_cli::remote::http_source(&at("expired")).unwrap_err();
    assert!(
        e.starts_with("this share link has expired: ask for a new one"),
        "{e}"
    );
    let e = owd_cli::remote::http_source(&format!("{}/files/terrain/none.tif", server.origin))
        .unwrap_err();
    assert!(e.contains("is not there (404)"), "{e}");
    // Plain http to another machine is refused before any request.
    let e = owd_cli::remote::http_source("http://example.org/a.tif").unwrap_err();
    assert!(e.contains("only over https"), "{e}");
    // A port nothing listens on: tried again, then said.
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let e = owd_cli::remote::http_source(&format!("http://127.0.0.1:{dead}/a.tif")).unwrap_err();
    assert!(e.contains("could not reach 127.0.0.1 after 4 tries"), "{e}");
}

#[test]
fn a_file_that_changes_on_the_server_while_open_is_said_and_reading_stops() {
    let d = project("changed");
    let server = Server::start(d.clone());
    let url = format!("{}/files/terrain/reach-a-dem.tif", server.origin);
    let web = owd_cli::remote::http_source(&url).unwrap();
    web.read_vec(1_000_000, 10).unwrap();
    *server.state.etag_suffix.lock().unwrap() = "-v2".into();
    let e = web.read_vec(2_000_000, 10).unwrap_err();
    assert!(e.contains("changed on the server while it was open"), "{e}");
    assert_eq!(web.problem().as_deref(), Some(e.as_str()));
}

#[test]
fn a_project_from_an_address_gives_the_same_volumes_and_sections_as_from_its_folder() {
    let d = project("same");
    let server = Server::start(d.clone());
    let address = format!("{}/files/", server.origin);
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let (a, b) = (tmp.join("web-same-local.owd"), tmp.join("web-same-web.owd"));
    let local = owd(&[
        "volumes",
        d.to_str().unwrap(),
        "-o",
        a.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(code(&local), 0, "{}", err(&local));
    server.clear();
    let web = owd(&["volumes", &address, "-o", b.to_str().unwrap(), "--json"]);
    assert_eq!(code(&web), 0, "{}", err(&web));
    assert_eq!(json(&local)["design_line"], json(&web)["design_line"]);
    assert!(json(&web)["design_line"].is_object(), "{}", out(&web));
    let doc =
        |p: &Path| -> Value { serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap() };
    assert_eq!(
        doc(&a)["stages"]["volumes"]["results"],
        doc(&b)["stages"]["volumes"]["results"]
    );
    // The DEM was read by range: never the whole file, and far less than it.
    let seen = server.seen();
    let dem: Vec<_> = seen.iter().filter(|s| s.path.ends_with(".tif")).collect();
    assert!(!dem.is_empty() && dem.iter().all(|s| s.range.is_some()));
    let dem_bytes: u64 = dem.iter().map(|s| s.bytes).sum();
    assert!(
        dem_bytes < SECTIONED / 4,
        "{dem_bytes} bytes of the DEM read"
    );
    // Nothing but GETs: nothing is ever sent.
    assert!(seen.iter().all(|s| s.method == "GET"), "{seen:?}");

    // The sections: the same from the file on disk as from the file over the web.
    let text = std::fs::read_to_string(&b).unwrap();
    let design = d.join("design/reach-a.owd");
    let open = |dem: owd_format::sectioned::DemFile| {
        owd_shell::state::AppState::open_with_file(&design, &text, Some(dem)).unwrap()
    };
    let disk = open(owd_format::sectioned::DemFile::new(Arc::new(
        owd_format::sectioned::source::FileSource::open(&d.join("terrain/reach-a-dem.tif"))
            .unwrap(),
    )));
    let over = open(owd_format::sectioned::DemFile::new(Arc::new(
        owd_cli::remote::http_source(&format!("{address}terrain/reach-a-dem.tif")).unwrap(),
    )));
    let table = disk.option_table();
    let option = table["rows"][0]["id"]
        .as_str()
        .expect("the design has an option")
        .to_string();
    let section = |s: &owd_shell::state::AppState| {
        let w = s
            .begin_walk(&option)
            .with_profiles_at(&[300.0])
            .run()
            .unwrap();
        (
            w.session.long_section(&option, &w.walk).unwrap(),
            w.session.cross_section(&w.walk, 300.0).unwrap(),
        )
    };
    assert_eq!(section(&disk), section(&over));
}

#[test]
fn the_command_line_takes_an_address_read_only_and_never_shows_the_token() {
    let d = project("token");
    let server = Server::start(d.clone());
    *server.state.token.lock().unwrap() = Some("SECRET-T0KEN".into());
    let address = format!("{}/files/?sv=1&tok=SECRET-T0KEN", server.origin);

    // `owd project status <address>`: what is named and whether each is there, and the DEM checked.
    let o = owd(&["project", "status", &address, "--json"]);
    assert_eq!(code(&o), 0, "{}\n{}", out(&o), err(&o));
    let v = json(&o);
    assert_eq!(v["title"], "Reach A");
    assert_eq!(v["dem"]["hash"], "matches");
    assert_eq!(v["dem"]["method"], "quick");
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["state"] == "there")
    );
    let o = owd(&["project", "status", &address]);
    assert!(out(&o).contains("DEM hash: matches"), "{}", out(&o));

    // A command that would write the design back is refused: give -o.
    let o = owd(&["volumes", &address]);
    assert_eq!(code(&o), 2);
    assert!(
        err(&o).contains("is read only: nothing is sent to it"),
        "{}",
        err(&o)
    );
    assert!(err(&o).contains("Give -o FILE"), "{}", err(&o));
    let copy = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-token-copy.owd");
    let o = owd(&["volumes", &address, "-o", copy.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let saved = std::fs::read_to_string(&copy).unwrap();
    assert!(!saved.contains("SECRET") && !saved.contains("127.0.0.1"));

    // `owd dem info <address of a tif>`: read by range, its ETag shown.
    let o = owd(&[
        "dem",
        "info",
        &format!(
            "{}/files/terrain/reach-a-dem.tif?tok=SECRET-T0KEN",
            server.origin
        ),
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(
        out(&o).contains("read in sections by OWD: yes"),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains("ETag \""), "{}", out(&o));

    // The token reaches no output, error or message.
    for args in [
        vec!["project", "status", address.as_str()],
        vec!["status", address.as_str(), "--json"],
        vec!["volumes", address.as_str()],
    ] {
        let o = owd(&args);
        assert!(
            !out(&o).contains("SECRET") && !err(&o).contains("SECRET"),
            "{args:?}"
        );
    }
    // Without the token: one plain line.
    let o = owd(&["project", "status", &format!("{}/files/", server.origin)]);
    assert_eq!(code(&o), 2);
    assert!(
        err(&o).contains("this share link has expired: ask for a new one"),
        "{}",
        err(&o)
    );
    // Every request of this test carried the token: it is added to each file of the folder.
    assert!(
        server
            .seen()
            .iter()
            .filter(|s| s.status != 403)
            .all(|s| s.query.contains("tok=SECRET-T0KEN"))
    );
}

#[test]
fn a_project_from_an_address_lists_its_options_and_writes_none_back() {
    let d = project("options");
    let design = d.join("design/reach-a.owd");
    let o = owd(&["option", "new", design.to_str().unwrap(), "Wider bed"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let server = Server::start(d.clone());
    let address = format!("{}/files/", server.origin);

    // Every option, the active one marked.
    let o = owd(&["option", "list", &address, "--json"]);
    assert_eq!(code(&o), 0, "{}\n{}", out(&o), err(&o));
    let v = json(&o);
    let text = v.to_string();
    assert!(
        text.contains("Option 1") && text.contains("Wider bed"),
        "{text}"
    );

    // A switch, or a run, would write the design back: refused, with -o offered.
    for args in [
        vec!["option", "activate", address.as_str(), "Wider bed"],
        vec!["run", address.as_str()],
    ] {
        let o = owd(&args);
        assert_eq!(code(&o), 2, "{args:?}: {}", err(&o));
        assert!(err(&o).contains("is read only"), "{args:?}: {}", err(&o));
    }
    let copy = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-options-copy.owd");
    let o = owd(&[
        "option",
        "activate",
        &address,
        "Wider bed",
        "-o",
        copy.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(server.seen().iter().all(|s| s.method == "GET"));
}

/// The project's `owd-project.json` with a `files` map: each path read from the address given.
fn map_files(d: &Path, files: &[(&str, String)]) {
    let p = d.join("owd-project.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    v["files"] = files
        .iter()
        .map(|(k, u)| (k.to_string(), Value::from(u.as_str())))
        .collect::<serde_json::Map<_, _>>()
        .into();
    std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap()).unwrap();
}

/// A port on this machine nothing listens on.
fn dead_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

#[test]
fn a_design_address_that_cannot_be_read_never_shows_its_token() {
    let d = project("wrong-token");
    let server = Server::start(d.clone());
    *server.state.token.lock().unwrap() = Some("RIGHT-T0KEN".into());
    let copy = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-wrong-token.owd");
    // A wrong token, and a host that is down: the command line says why, never the token.
    for (address, why) in [
        (
            format!("{}/files/?sv=1&tok=WRONG-T0KEN", server.origin),
            "this share link has expired: ask for a new one",
        ),
        (
            format!(
                "http://127.0.0.1:{}/files/?sv=1&tok=WRONG-T0KEN",
                dead_port()
            ),
            "could not reach 127.0.0.1",
        ),
    ] {
        let o = owd(&["volumes", &address, "-o", copy.to_str().unwrap()]);
        assert_eq!(code(&o), 2, "{}", err(&o));
        assert!(err(&o).contains(why), "{}", err(&o));
        assert!(!err(&o).contains("WRONG-T0KEN"), "{}", err(&o));
        assert!(!out(&o).contains("WRONG-T0KEN"), "{}", out(&o));
    }
    // Any other refusal of the arguments that names an address: shown without its token.
    let o = owd(&[&format!("{}/files/?tok=WRONG-T0KEN", server.origin)]);
    assert_eq!(code(&o), 2, "{}", err(&o));
    assert!(err(&o).contains("unrecognized subcommand"), "{}", err(&o));
    assert!(!err(&o).contains("WRONG-T0KEN"), "{}", err(&o));
}

/// The text of the Word file: its `word/document.xml`.
fn docx_text(bytes: Vec<u8>) -> String {
    let url = "file:///report.docx";
    let r = owd_reach::ReplayFetch::new().with_response(url, bytes.clone());
    let z = owd_reach::zip::RemoteZip::open(&r, url, bytes.len() as u64).unwrap();
    String::from_utf8(z.read(&r, z.member("word/document.xml").unwrap()).unwrap()).unwrap()
}

#[test]
fn the_run_report_of_a_web_project_records_the_address_without_its_token() {
    let d = project("report-token");
    let server = Server::start(d.clone());
    *server.state.token.lock().unwrap() = Some("SECRET-T0KEN".into());
    let address = format!("{}/files/?sv=1&tok=SECRET-T0KEN", server.origin);
    let out_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-report-token");
    let _ = std::fs::remove_dir_all(&out_dir);
    for format in ["html", "docx"] {
        let o = owd(&[
            "report",
            &address,
            "--kind",
            "run",
            "--format",
            format,
            "--out",
            out_dir.to_str().unwrap(),
            "--json",
        ]);
        assert_eq!(code(&o), 0, "{}", err(&o));
        let v = json(&o);
        let stem = v["reports"][0]["number"].as_str().unwrap().to_lowercase();
        let file = out_dir.join(format!("{stem}.{format}"));
        let text = match format {
            "docx" => docx_text(std::fs::read(&file).unwrap()),
            _ => std::fs::read_to_string(&file).unwrap(),
        };
        assert!(text.contains("Asked for by"), "{format}: {text}");
        assert!(
            text.contains(&format!("{}/files/", server.origin)),
            "{format}"
        );
        assert!(!text.contains("SECRET-T0KEN"), "{format}");
        assert!(!err(&o).contains("SECRET-T0KEN") && !out(&o).contains("SECRET-T0KEN"));
    }
}

#[test]
fn a_token_holding_a_quote_mark_never_shows_its_tail() {
    let d = project("quote-token");
    let server = Server::start(d.clone());
    let doc = d.join("design/reach-a.owd");
    let doc = doc.to_str().unwrap();
    let out_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-quote-token");
    for q in ['\'', '"', '`', '<', '>'] {
        let tok = format!("tok=AB{q}QTAILSECRET");
        let clean = |o: &Output, what: &str| {
            assert!(!err(o).contains("QTAILSECRET"), "{q} {what}: {}", err(o));
            assert!(!out(o).contains("QTAILSECRET"), "{q} {what}: {}", out(o));
        };
        // The run report's "Asked for by" line.
        let _ = std::fs::remove_dir_all(&out_dir);
        let address = format!("{}/files/?{tok}", server.origin);
        let o = owd(&[
            "report",
            &address,
            "--kind",
            "run",
            "--format",
            "html",
            "--out",
            out_dir.to_str().unwrap(),
            "--json",
        ]);
        clean(&o, "report");
        // The web reader refuses `"`, `<` and `>` in an address (each must be written with %):
        // the refusal is checked above; a token it sends is checked in the report.
        if matches!(q, '"' | '<' | '>') {
            assert_eq!(code(&o), 2, "{q}: {}", err(&o));
        } else {
            assert_eq!(code(&o), 0, "{q}: {}", err(&o));
            let stem = json(&o)["reports"][0]["number"]
                .as_str()
                .unwrap()
                .to_lowercase();
            let text = std::fs::read_to_string(out_dir.join(format!("{stem}.html"))).unwrap();
            assert!(text.contains("Asked for by"), "{q}");
            assert!(!text.contains("QTAILSECRET"), "{q}: report");
        }
        // clap's refusal of an unknown subcommand.
        let o = owd(&[&address]);
        assert_eq!(code(&o), 2, "{q}: {}", err(&o));
        assert!(err(&o).contains("unrecognized subcommand"), "{}", err(&o));
        clean(&o, "subcommand");
        // A --dem that cannot be read.
        let o = owd(&[
            "volumes",
            doc,
            "--dem",
            &format!("http://127.0.0.1:{}/p/x.tif?{tok}", dead_port()),
        ]);
        assert_eq!(code(&o), 2, "{q}: {}", err(&o));
        assert!(err(&o).contains("127.0.0.1"), "{q}: {}", err(&o));
        clean(&o, "--dem");
    }
}

#[test]
fn a_report_or_a_dem_fetch_beside_a_web_design_is_refused() {
    let d = project("beside");
    let server = Server::start(d.clone());
    let address = format!("{}/files/", server.origin);
    // No --out: the reports would go beside the design, which is read only.
    let o = owd(&["report", &address, "--kind", "run", "--format", "html"]);
    assert_eq!(code(&o), 2, "{}\n{}", out(&o), err(&o));
    assert!(err(&o).contains("is read only"), "{}", err(&o));
    assert!(err(&o).contains("--out"), "{}", err(&o));
    assert!(!out(&o).contains("wrote"), "{}", out(&o));

    // fetch-dem writes the DEM beside the design: refused before any tile is asked for.
    struct NoTiles(std::sync::atomic::AtomicUsize);
    impl owd_cli::fetch::Fetcher for NoTiles {
        fn get(
            &self,
            _: owd_format::design::dem_source::TileId,
            _: &str,
        ) -> Result<Vec<u8>, owd_cli::fetch::GetError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Err(owd_cli::fetch::GetError::Withheld)
        }
    }
    let tiles = NoTiles(Default::default());
    let doc = owd_cli::project::design_arg(&address).unwrap();
    let e = owd_cli::commands::fetch_dem_with(&doc, 500.0, None, None, true, &tiles).unwrap_err();
    owd_cli::remote::clean_up();
    assert!(e.message.contains("is read only"), "{}", e.message);
    assert_eq!(tiles.0.load(std::sync::atomic::Ordering::Relaxed), 0);
    let o = owd(&["fetch-dem", &address]);
    assert_eq!(code(&o), 2, "{}", err(&o));
    assert!(err(&o).contains("is read only"), "{}", err(&o));
}

#[test]
fn a_dem_that_cannot_be_read_over_the_web_is_said_as_the_server_answered() {
    let d = project("dem-fails");
    let server = Server::start(d.clone());
    let address = format!("{}/files/", server.origin);
    let copy = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-dem-fails.owd");
    let dem = "terrain/reach-a-dem.tif";
    for (url, why) in [
        (
            format!("http://127.0.0.1:{}/{dem}", dead_port()),
            "could not reach 127.0.0.1",
        ),
        (
            format!("{}/fail500/{dem}", server.origin),
            "failed (HTTP 500)",
        ),
        (
            format!("{}/redirect/{dem}", server.origin),
            "which OWD does not follow",
        ),
    ] {
        map_files(&d, &[(dem, url)]);
        let o = owd(&["volumes", &address, "-o", copy.to_str().unwrap()]);
        assert_eq!(code(&o), 2, "{}", err(&o));
        assert!(err(&o).contains(why), "{why}: {}", err(&o));
        assert!(!err(&o).contains("Put the file back"), "{}", err(&o));
        assert!(!err(&o).contains("is missing"), "{}", err(&o));
        // `project status` says the same: the DEM could not be read, not that it is missing.
        let o = owd(&["project", "status", &address, "--json"]);
        assert_eq!(code(&o), 1, "{}", err(&o));
        let v = json(&o);
        let item = v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["key"] == "dem")
            .unwrap()
            .clone();
        assert_eq!(item["state"], "unreadable", "{v}");
        assert_eq!(v["dem"]["hash"], "unreadable", "{v}");
        let problems = v["problems"].to_string();
        assert!(problems.contains(why), "{why}: {problems}");
        assert!(!problems.contains("is missing"), "{problems}");
    }
}

#[test]
fn an_address_given_to_any_other_argument_never_shows_its_token_and_is_never_written_to() {
    let d = project("arguments");
    let doc = d.join("design/reach-a.owd");
    let doc = doc.to_str().unwrap();
    let tif = d.join("terrain/reach-a-dem.tif");
    let tif = tif.to_str().unwrap();
    let address = "http://127.0.0.1:9/p/x.tif?tok=ARG-T0KEN";
    // A refusal of a value: said with the address as shown (one case of each kind the sweep found).
    for args in [
        vec!["volumes", doc, "--terrain-limit-gib", address],
        vec!["option", "list", doc, "--rule-set-file", address],
        vec!["volumes", doc, "--dem", address],
        vec!["report", doc, "--kind", address],
        vec!["option", "delete", doc, address],
    ] {
        let o = owd(&args);
        assert_eq!(code(&o), 2, "{args:?}: {}", err(&o));
        assert!(
            err(&o).contains("http://127.0.0.1:9/p/x.tif"),
            "{args:?}: {}",
            err(&o)
        );
        assert!(!err(&o).contains("ARG-T0KEN"), "{args:?}: {}", err(&o));
        assert!(!out(&o).contains("ARG-T0KEN"), "{args:?}: {}", out(&o));
    }
    // An address as an output, on every argument that writes a file or folder: refused before
    // anything runs, as OWD never writes to one; the token is on neither stream; nothing is made.
    let here = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-arguments-cwd");
    let _ = std::fs::remove_dir_all(&here);
    std::fs::create_dir_all(&here).unwrap();
    for args in [
        vec!["volumes", doc, "-o", address],
        vec![
            "report", doc, "--kind", "run", "--format", "html", "--out", address,
        ],
        vec!["project", "init", address],
        vec!["new", address, "--title", "T"],
        vec![
            "reach",
            address,
            "--river",
            "R",
            "--start",
            "0,0",
            "--end",
            "1,1",
            "--overpass",
            "http://127.0.0.1:9/",
        ],
        vec!["export", doc, "--geojson", "-o", address],
        vec!["export", doc, "--banks", address],
        vec!["draw", doc, "--out", address],
        vec!["draw", doc, "--out", "sheets", "--imagery-cache", address],
        vec!["envelope", doc, "--png", address],
        vec![
            "qa-overlay",
            doc,
            "--png",
            address,
            "--stac",
            "http://127.0.0.1:9/",
        ],
        vec![
            "qa-overlay",
            doc,
            "--png",
            "overlay.png",
            "--kmz",
            address,
            "--stac",
            "http://127.0.0.1:9/",
        ],
        vec!["plan-cut", doc, "--geojson", address],
        vec!["dem", "prepare", tif, "-o", address],
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_owd"))
            .args(&args)
            .current_dir(&here)
            .output()
            .unwrap();
        assert_eq!(code(&o), 2, "{args:?}: {}", err(&o));
        assert!(
            err(&o).contains("never writes to one"),
            "{args:?}: {}",
            err(&o)
        );
        assert!(!err(&o).contains("ARG-T0KEN"), "{args:?}: {}", err(&o));
        assert!(!out(&o).contains("ARG-T0KEN"), "{args:?}: {}", out(&o));
        let made: Vec<_> = std::fs::read_dir(&here).unwrap().flatten().collect();
        assert!(made.is_empty(), "{args:?}: made {made:?}");
    }
}

#[test]
fn a_token_holding_a_space_a_tab_or_a_no_break_space_never_shows_its_tail() {
    let d = project("space-token");
    let doc = d.join("design/reach-a.owd");
    let doc = doc.to_str().unwrap();
    for ws in [' ', '\t', '\u{a0}'] {
        let address = format!("http://127.0.0.1:9/p/x.tif?tok=AB{ws}WSTAILSECRET");
        let password = format!("http://me:pa{ws}PWTAILSECRET@127.0.0.1:9/p/");
        let clean = |o: &Output, what: &str| {
            for s in ["WSTAILSECRET", "PWTAILSECRET"] {
                assert!(!err(o).contains(s), "{ws:?} {what}: {}", err(o));
                assert!(!out(o).contains(s), "{ws:?} {what}: {}", out(o));
            }
        };
        // An address that holds a space is a bad address, refused at once, on every path.
        let dem = format!("--dem={address}");
        for args in [
            vec![address.as_str()],
            vec![password.as_str()],
            vec!["schema", &address],
            vec!["volumes", doc, "--terrain-limit-gib", &address],
            vec!["option", "list", doc, "--rule-set-file", &address],
            vec!["volumes", doc, "--dem", &address],
            vec!["volumes", doc, &dem],
            vec!["report", doc, "--kind", &address],
            vec!["option", "delete", doc, &address],
            vec!["report", &address, "--kind", "run"],
        ] {
            let o = owd(&args);
            assert_eq!(code(&o), 2, "{ws:?} {args:?}: {}", err(&o));
            assert!(
                err(&o).contains("is not a whole web address"),
                "{ws:?} {args:?}: {}",
                err(&o)
            );
            assert!(
                err(&o).contains("127.0.0.1:9/p/"),
                "{ws:?} {args:?}: {}",
                err(&o)
            );
            clean(&o, &format!("{args:?}"));
        }
        // An address inside other words is not refused, and is still hidden to the end of its
        // argument wherever the argument is echoed.
        let words = format!("see {address}");
        let pw_words = format!("see {password}");
        for args in [
            vec![words.as_str()],
            vec![pw_words.as_str()],
            vec!["schema", &words],
            vec!["option", "delete", doc, &words],
            vec!["report", doc, "--kind", &words],
        ] {
            let o = owd(&args);
            assert_eq!(code(&o), 2, "{ws:?} {args:?}: {}", err(&o));
            assert!(
                err(&o).contains("127.0.0.1:9/p/"),
                "{ws:?} {args:?}: {}",
                err(&o)
            );
            clean(&o, &format!("{args:?}"));
        }
    }
}
