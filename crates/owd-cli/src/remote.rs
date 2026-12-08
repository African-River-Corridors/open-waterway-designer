//! A project read over the web, on the command line: an address wherever a project folder is
//! taken, read only.
//!
//! The rules of the reading are in `owd_format::sectioned::http` and the addresses in
//! `owd_format::remote`; here is the request itself, through `ureq` (already the command line's
//! HTTP client, for `owd fetch-dem` and the reach steps: nothing new is added), and the glue that
//! lets every command read a design over the web:
//!
//! - [`design_arg`] fetches `owd-project.json` and the design it names into a private folder of this
//!   run (a mirror of the project's layout: `design/<name>.owd`), and notes where that folder's files
//!   are on the web. Every command then opens that design as it opens any other.
//! - The DEM the design names is then found by its path, as always ([`dem_for`]): a path inside the
//!   mirror is the project's file over the web, read by range. It is never downloaded whole.
//! - A command that would write the design back is refused ([`refuse_write`]): give `-o` to save a
//!   copy on this computer. Nothing is ever sent to the address.

use owd_format::project::{PROJECT_FILE, Project};
use owd_format::remote::{Address, Files, check_address, is_address, shown};
use owd_format::sectioned::http::{HttpOptions, HttpSource, Request, Response, Transport};
use owd_format::sectioned::{DemFile, SharedSource};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The most of a small file (a text file, a design, an input) OWD reads whole: 512 MiB.
pub const MAX_WHOLE: u64 = 512 << 20;

/// The native request: `ureq`, redirects given back (the reader follows them by its own rules),
/// every status given back as an answer.
pub struct Ureq {
    agent: ureq::Agent,
    parallel: usize,
}

impl Ureq {
    pub fn new() -> Ureq {
        let limits = crate::reach_fetch::LIMITS;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_resolve(Some(limits.connect))
            .timeout_connect(Some(limits.connect))
            .timeout_recv_response(Some(std::time::Duration::from_secs(120)))
            .timeout_recv_body(Some(std::time::Duration::from_secs(600)))
            .http_status_as_error(false)
            .max_redirects(0)
            .user_agent(concat!(
                "open-waterway-designer/",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
            .into();
        Ureq { agent, parallel: 4 }
    }
}

impl Default for Ureq {
    fn default() -> Self {
        Ureq::new()
    }
}

/// A reason from the client, with the address as it may be shown: a token never reaches a message.
fn clean(reason: String, url: &str) -> String {
    let mut r = reason.replace(url, &shown(url));
    if let Some((_, q)) = url.split_once('?') {
        r = r.replace(q, "…");
    }
    r
}

impl Transport for Ureq {
    fn get(&self, req: &Request) -> Result<Response, String> {
        let mut r = self.agent.get(req.url);
        if let Some((a, b)) = req.range {
            r = r.header("Range", format!("bytes={a}-{b}"));
        }
        let resp = r.call().map_err(|e| clean(e.to_string(), req.url))?;
        let status = resp.status().as_u16();
        let headers = resp
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_ascii_lowercase(),
                    v.to_str().unwrap_or("").to_string(),
                )
            })
            .collect();
        let mut body = Vec::new();
        resp.into_body()
            .into_reader()
            .take(req.max_body)
            .read_to_end(&mut body)
            .map_err(|e| clean(e.to_string(), req.url))?;
        Ok(Response {
            status,
            headers,
            body,
        })
    }
    fn pause(&self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    fn parallel(&self) -> usize {
        self.parallel
    }
}

/// The one native transport of the process.
pub fn transport() -> Arc<dyn Transport> {
    static T: std::sync::OnceLock<Arc<Ureq>> = std::sync::OnceLock::new();
    T.get_or_init(|| Arc::new(Ureq::new())).clone()
}

/// The options of every web file the command line opens: the defaults, or those of
/// `OWD_HTTP_OPTIONS` (`head,min_fetch,merge_gap,max_request,span_budget` in bytes) for a
/// measurement.
pub fn options() -> HttpOptions {
    let mut o = HttpOptions::default();
    if let Ok(v) = std::env::var("OWD_HTTP_OPTIONS") {
        let n: Vec<u64> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if n.len() == 5 {
            (
                o.head_bytes,
                o.min_fetch,
                o.merge_gap,
                o.max_request,
                o.span_budget,
            ) = (n[0], n[1], n[2], n[3], n[4]);
        }
    }
    o
}

/// A file over the web, read by range.
pub fn http_source(url: &str) -> Result<HttpSource, String> {
    HttpSource::open(transport(), url, options())
}

/// A DEM (or any raster) at a path or an address: a file on disk, or over the web read by range.
pub fn source(path: &str) -> Result<SharedSource, String> {
    if is_address(path) {
        Ok(Arc::new(http_source(path)?))
    } else {
        owd_format::sectioned::source::FileSource::open(Path::new(path))
            .map(|f| Arc::new(f) as SharedSource)
    }
}

/// A project mirrored for this run: its folder here, and the address its files are read from.
struct Mirror {
    dir: PathBuf,
    address: Address,
}

static MIRRORS: Mutex<Vec<Mirror>> = Mutex::new(Vec::new());

/// A path with `.` and `..` worked out, without asking the disk.
fn tidy(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// The address and the path from the project folder of a file inside a mirror, if it is one.
fn in_mirror(path: &Path) -> Option<(Address, String)> {
    let path = tidy(&std::path::absolute(path).ok()?);
    let mirrors = MIRRORS.lock().unwrap_or_else(|e| e.into_inner());
    mirrors.iter().find_map(|m| {
        let rel = path.strip_prefix(&m.dir).ok()?;
        let rel = rel.to_string_lossy().replace('\\', "/");
        Some((m.address.clone(), rel))
    })
}

/// The project at `text` and its text file, read over the web.
pub fn read_project(text: &str) -> Result<(Address, Project), String> {
    let address = Address::project(text)?;
    let url = address.project_file();
    let bytes =
        owd_format::sectioned::http::get_file(&*transport(), &url, 16 << 20)?.ok_or_else(|| {
            format!(
                "there is no {PROJECT_FILE} at {}: give the address of the project folder (it \
                 ends with /) or of its {PROJECT_FILE}",
                shown(&url)
            )
        })?;
    let text = String::from_utf8(bytes).map_err(|_| format!("{} is not text", shown(&url)))?;
    let project = Project::parse(&text).map_err(|e| format!("{}: {e}", shown(&url)))?;
    let files = Files::of(&project).map_err(|e| format!("{}: {e}", shown(&url)))?;
    Ok((address.with_files(files), project))
}

/// A small file of a web project, whole: `None` when it is not there.
pub fn read_file(address: &Address, path: &str) -> Result<Option<Vec<u8>>, String> {
    owd_format::sectioned::http::get_file(&*transport(), &address.file(path)?, MAX_WHOLE)
}

/// The design argument of a command given an address: the design the project names, fetched into a
/// mirror of the project folder for this run. Its DEM is then read over the web by range.
pub fn design_arg(given: &str) -> Result<String, String> {
    let (address, project) = read_project(given)?;
    let Some(design) = project.design() else {
        return Err(format!(
            "the project at {} names no design: its {PROJECT_FILE} needs `\"design\": \"design/<name>.owd\"`",
            address.shown()
        ));
    };
    let text = read_file(&address, design)?.ok_or_else(|| {
        format!(
            "the project at {} names a design (its `design` key), but it is not there",
            address.shown()
        )
    })?;
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "owd-web-project-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let file = dir.join(design);
    std::fs::create_dir_all(file.parent().unwrap_or(&dir))
        .and_then(|_| std::fs::write(&file, &text))
        .map_err(|e| format!("cannot keep the design for this run: {e}"))?;
    let dir = tidy(&std::path::absolute(&dir).map_err(|e| e.to_string())?);
    MIRRORS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(Mirror { dir, address });
    Ok(file.to_string_lossy().into_owned())
}

/// Why each web DEM this run could not open was refused, by its path in the mirror.
static REFUSALS: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

/// The DEM at `path` when it is a file of a web project's mirror: the project's file over the web,
/// read by range. `None` for any other path. A refusal is kept for [`dem_refusal`].
pub fn dem_for(path: &Path) -> Option<std::io::Result<DemFile>> {
    let (address, rel) = in_mirror(path)?;
    let got = address.file(&rel).and_then(|url| http_source(&url));
    if let (Err(why), Ok(at)) = (&got, std::path::absolute(path)) {
        REFUSALS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((tidy(&at), why.clone()));
    }
    Some(
        got.map(|s| DemFile::new(Arc::new(s)))
            .map_err(std::io::Error::other),
    )
}

/// Why the web DEM at `path` could not be opened, in the reader's own plain words (a host that is
/// down, a server error, a redirect OWD does not follow), when it was tried and refused. A message
/// says this rather than that the file is missing.
pub fn dem_refusal(path: &Path) -> Option<String> {
    let at = tidy(&std::path::absolute(path).ok()?);
    let refusals = REFUSALS.lock().unwrap_or_else(|e| e.into_inner());
    refusals
        .iter()
        .rev()
        .find(|(p, _)| *p == at)
        .map(|(_, why)| why.clone())
}

/// A small file beside a web project's design (a multiplier raster), whole.
pub fn file_for(path: &Path) -> Option<std::io::Result<Vec<u8>>> {
    let (address, rel) = in_mirror(path)?;
    Some(match read_file(&address, &rel) {
        Ok(Some(b)) => Ok(b),
        Ok(None) => Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{rel} is not in the project"),
        )),
        Err(e) => Err(std::io::Error::other(e)),
    })
}

/// A write to a web project's design is refused: it is read only.
pub fn refuse_write(path: &str) -> Option<String> {
    read_only(path, "Give -o FILE to save a copy on this computer")
}

/// The refusal of a write beside a web project's design, with what to do instead (`fix`). `None`
/// when `path` is not the design of a web project.
pub fn read_only(path: &str, fix: &str) -> Option<String> {
    let (address, _) = in_mirror(Path::new(path))?;
    Some(format!(
        "this project is read from {} and is read only: nothing is sent to it. {fix}",
        address.shown()
    ))
}

/// The refusal of a web address given as a file or folder to write: OWD never writes to one.
pub fn refuse_output(path: &str) -> Option<String> {
    is_address(path).then(|| {
        format!(
            "`{}` is a web address, and OWD never writes to one: give a file or folder on this computer",
            shown(path)
        )
    })
}

/// A file or folder to write, as an argument: refused when it is a web address, before anything
/// runs, so no output names the address and nothing is made here.
pub fn output_arg(given: &str) -> Result<String, String> {
    match refuse_output(given) {
        Some(no) => Err(no),
        None => Ok(given.to_string()),
    }
}

/// Remove the mirrors this run made.
pub fn clean_up() {
    let mut mirrors = MIRRORS.lock().unwrap_or_else(|e| e.into_inner());
    for m in mirrors.drain(..) {
        let _ = std::fs::remove_dir_all(&m.dir);
    }
}

/// Check an address before anything is asked of it.
pub fn check(text: &str) -> Result<(), String> {
    check_address(text)
}
