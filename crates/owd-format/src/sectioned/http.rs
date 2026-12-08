//! A file read over the web by byte range: the fourth [`ByteSource`].
//!
//! Every rule is here, once, for the command line and the browser alike: what to ask for, how to
//! merge reads, when to try again, and which answers to refuse and with what words. Only the
//! request itself is the caller's: a [`Transport`] (natively a blocking HTTP client; in the browser a
//! synchronous request inside the Web Worker, never on the page's own thread).
//!
//! - **Opening** asks for the first [`HttpOptions::head_bytes`] by `Range: bytes=0-…`. The answer's
//!   `Content-Range` gives the file's length; its `ETag`, when there is one, is kept. A file made by
//!   `owd dem prepare` has every directory and table in that first part.
//! - **Reading** serves each read from the parts already fetched; a miss asks for at least
//!   [`HttpOptions::min_fetch`] bytes, so the small reads of a directory do not each cost a request.
//! - **Merging**: [`ByteSource::prefetch`] gets the byte ranges of the blocks a reader is about to
//!   decode; ranges closer than [`HttpOptions::merge_gap`] are fetched in one request, and no request
//!   is larger than [`HttpOptions::max_request`]. Natively up to [`Transport::parallel`] requests run
//!   at once, so at most `parallel * max_request` bytes are in flight.
//! - **Trying again**: a request that got no answer, or a 408, 429 or 5xx, is tried again up to
//!   [`HttpOptions::retries`] times, waiting `backoff_ms`, then 4 and 16 times that.
//! - **Refusing** in plain words, saying what to do: a server that ignores `Range` and sends the
//!   whole file; an answer with no `Content-Range`; a refusal the browser hides (CORS); a 403
//!   (an expired or missing signature); a 404; and a file that changed while it was open (its
//!   `ETag` or length differs from the first answer's).
//!
//! An address is never shown with its query string (see [`crate::remote::shown`]).

use super::source::ByteSource;
use crate::remote::{check_address, host_of, shown};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// One GET. `range` is `(first, last)`, both included; `None` asks for the whole file.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub url: &'a str,
    pub range: Option<(u64, u64)>,
    /// Read at most this many bytes of the body: a server that ignores the range is not read to
    /// its end. The transport may stop reading there and give what it has.
    pub max_body: u64,
}

/// The answer to a [`Request`]: status, headers (names in lower case) and body.
#[derive(Debug, Clone, Default)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// A header's value, by its name in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// The request itself: the one thing a surface gives. `get` returns `Err` only when no answer came
/// (the network, a refused connection, or in the browser a request the page was not allowed to read).
/// A redirect may be followed by the transport (a browser always does) or given back as a 3xx
/// answer with its `Location`, which [`HttpSource`] then follows.
pub trait Transport: Send + Sync {
    fn get(&self, req: &Request) -> Result<Response, String>;
    /// Wait `ms` milliseconds before trying again.
    fn pause(&self, ms: u64);
    /// Whether this is the browser, which hides why a request failed (a CORS refusal looks the same
    /// as no network), so the message names both.
    fn browser(&self) -> bool {
        false
    }
    /// How many requests may run at once (1 in the browser's worker).
    fn parallel(&self) -> usize {
        1
    }
}

/// How a [`HttpSource`] reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HttpOptions {
    /// The first request: the header, and every directory of a file in the cloud-optimised order.
    pub head_bytes: u64,
    /// The least a read that misses asks for.
    pub min_fetch: u64,
    /// Ranges at most this far apart are fetched in one request.
    pub merge_gap: u64,
    /// The most one request asks for.
    pub max_request: u64,
    /// Tries after the first, for a request with no answer or a 408, 429 or 5xx.
    pub retries: u32,
    /// The first wait before trying again, in milliseconds (then 4 and 16 times it).
    pub backoff_ms: u64,
    /// The memory for fetched bytes not yet decoded. The decoded blocks have their own cache.
    pub span_budget: u64,
}

impl Default for HttpOptions {
    fn default() -> Self {
        HttpOptions {
            head_bytes: 256 << 10,
            min_fetch: 64 << 10,
            merge_gap: 64 << 10,
            max_request: 8 << 20,
            retries: 3,
            backoff_ms: 250,
            span_budget: 64 << 20,
        }
    }
}

/// What a [`HttpSource`] has done: for the tests, the measurements and the status line.
#[derive(Debug, Default)]
pub struct HttpStats {
    pub requests: AtomicU64,
    pub bytes: AtomicU64,
    pub retries: AtomicU64,
}

impl HttpStats {
    pub fn get(&self) -> (u64, u64, u64) {
        (
            self.requests.load(Relaxed),
            self.bytes.load(Relaxed),
            self.retries.load(Relaxed),
        )
    }
}

/// The words of each refusal, kept together so a test can check each and the docs can quote them.
pub mod say {
    use crate::remote::{host_of, shown};

    pub const CORS: &str = "the server did not allow this page to read it: the bucket needs a CORS \
        rule that allows GET and HEAD from this origin with the Range header, and exposes \
        Content-Range, Content-Length, Accept-Ranges and ETag";
    pub const EXPIRED: &str = "this share link has expired: ask for a new one";

    pub fn expired(url: &str, status: u16) -> String {
        format!(
            "{EXPIRED} (the server refused {} with {status}: its signature or token is out of \
             date or missing)",
            shown(url)
        )
    }
    pub fn not_found(url: &str) -> String {
        format!(
            "{} is not there (404): check the address, and that the file is in the project folder",
            shown(url)
        )
    }
    pub fn whole_file(url: &str) -> String {
        format!(
            "the server at {} ignores Range requests: it sent the whole of {} when OWD asked for a \
             part (status 200). OWD reads a large file in parts: serve it from a host that answers \
             Range requests (any S3-compatible store or CDN does)",
            host_of(url),
            shown(url)
        )
    }
    pub fn no_ranges(url: &str) -> String {
        format!(
            "the server at {} does not answer Range requests (Accept-Ranges: none) for {}: OWD \
             reads a large file in parts: serve it from a host that does",
            host_of(url),
            shown(url)
        )
    }
    pub fn no_content_range(url: &str) -> String {
        format!(
            "the answer for {} did not say which bytes it holds (no Content-Range header): OWD \
             needs it to read the file in parts. On an object store, the CORS rule must expose \
             Content-Range, Content-Length, Accept-Ranges and ETag",
            shown(url)
        )
    }
    pub fn changed(url: &str, what: &str) -> String {
        format!(
            "the file {} changed on the server while it was open ({what}): OWD stopped reading \
             it. Open the project again to read the new version",
            shown(url)
        )
    }
    pub fn unreachable(url: &str, tries: u32, reason: &str, browser: bool) -> String {
        if browser {
            format!(
                "could not read {}: {} (or the network is down)",
                shown(url),
                super::say::CORS
            )
        } else {
            format!(
                "could not reach {} after {tries} tries ({reason}): check the network and the address",
                host_of(url)
            )
        }
    }
    pub fn failed(url: &str, status: u16, tries: u32) -> String {
        format!(
            "the server at {} failed (HTTP {status}) after {tries} tries reading {}: try again later",
            host_of(url),
            shown(url)
        )
    }
    pub fn refused(url: &str, status: u16) -> String {
        format!("the server refused {} (HTTP {status})", shown(url))
    }
    pub fn redirect(url: &str, to: &str, why: &str) -> String {
        format!(
            "{} sends OWD on to {}, which OWD does not follow: {why}",
            shown(url),
            shown(to),
        )
    }
}

/// The parts of a `Content-Range: bytes first-last/total` header.
fn content_range(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().strip_prefix("bytes")?.trim();
    let (span, total) = v.split_once('/')?;
    let (a, b) = span.split_once('-')?;
    Some((
        a.trim().parse().ok()?,
        b.trim().parse().ok()?,
        total.trim().parse().ok()?,
    ))
}

fn retryable(status: u16) -> bool {
    matches!(status, 408 | 429 | 500..=599)
}

/// One GET with the rules every request of a web project keeps: redirects followed only to an
/// address OWD may read, never from https to plain http (as the server gave it, never with a token
/// added), no answer and a busy
/// server tried again, 403 and 404 said plainly. Returns the final answer, any status.
pub fn get_with_retries(
    transport: &dyn Transport,
    opts: &HttpOptions,
    url: &str,
    range: Option<(u64, u64)>,
    max_body: u64,
    stats: Option<&HttpStats>,
) -> Result<Response, String> {
    let mut at = url.to_string();
    let mut tries = 0u32;
    let mut hops = 0;
    loop {
        if let Some(s) = stats {
            s.requests.fetch_add(1, Relaxed);
        }
        let got = transport.get(&Request {
            url: &at,
            range,
            max_body,
        });
        let wait = match got {
            Err(reason) => {
                if tries >= opts.retries {
                    return Err(say::unreachable(
                        &at,
                        tries + 1,
                        &reason,
                        transport.browser(),
                    ));
                }
                true
            }
            Ok(r) if retryable(r.status) => {
                if tries >= opts.retries {
                    return Err(say::failed(&at, r.status, tries + 1));
                }
                true
            }
            Ok(r) if matches!(r.status, 301 | 302 | 303 | 307 | 308) => {
                let to = r.header("location").unwrap_or("").to_string();
                let to = if to.starts_with('/') {
                    format!("{}{to}", crate::remote::origin_of(&at))
                } else {
                    to
                };
                hops += 1;
                let why = match crate::remote::check_redirect(url, &at, &to) {
                    Err(e) => Some(e),
                    Ok(()) if hops > 5 => Some("too many redirects".into()),
                    Ok(()) => None,
                };
                if let Some(why) = why {
                    return Err(say::redirect(&at, &to, &why));
                }
                at = to;
                continue;
            }
            Ok(r) => {
                if let Some(s) = stats {
                    s.bytes.fetch_add(r.body.len() as u64, Relaxed);
                }
                return match r.status {
                    401 | 403 => Err(say::expired(&at, r.status)),
                    404 | 410 => Err(say::not_found(&at)),
                    _ => Ok(r),
                };
            }
        };
        if wait {
            if let Some(s) = stats {
                s.retries.fetch_add(1, Relaxed);
            }
            transport.pause(opts.backoff_ms.saturating_mul(1 << (2 * tries.min(10))));
            tries += 1;
        }
    }
}

/// A whole small file of a web project (its text file, a design, an input): `None` when it is not
/// there (404). `max` is the most OWD reads.
pub fn get_file(transport: &dyn Transport, url: &str, max: u64) -> Result<Option<Vec<u8>>, String> {
    check_address(url)?;
    let opts = HttpOptions::default();
    match get_with_retries(transport, &opts, url, None, max + 1, None) {
        Ok(r) if r.status == 200 => {
            if r.body.len() as u64 > max {
                return Err(format!(
                    "{} is larger than OWD reads whole ({} MB)",
                    shown(url),
                    max >> 20
                ));
            }
            Ok(Some(r.body))
        }
        Ok(r) => Err(say::refused(url, r.status)),
        Err(e) if e.contains("(404)") => Ok(None),
        Err(e) => Err(e),
    }
}

/// The fetched parts of the file, by where they start, with when each was last used.
#[derive(Default)]
struct Spans {
    map: BTreeMap<u64, (Arc<[u8]>, u64)>,
    bytes: u64,
    clock: u64,
}

impl Spans {
    /// The part that holds `len` bytes from `off`, if one does.
    fn find(&mut self, off: u64, len: u64) -> Option<(u64, Arc<[u8]>)> {
        self.clock += 1;
        let now = self.clock;
        // The parts that start at or before `off`, nearest first; a part that ends before `off`
        // may still be followed (further back) by a longer one that covers it.
        for (&start, (data, used)) in self.map.range_mut(..=off).rev().take(8) {
            if start + data.len() >= off + len {
                *used = now;
                return Some((start, data.clone()));
            }
        }
        None
    }

    fn covers(&mut self, off: u64, len: u64) -> bool {
        self.find(off, len).is_some()
    }

    fn put(&mut self, start: u64, data: Arc<[u8]>, budget: u64) {
        self.clock += 1;
        let n = data.len();
        if let Some((old, _)) = self.map.insert(start, (data, self.clock)) {
            self.bytes -= old.len();
        }
        self.bytes += n;
        while self.bytes > budget && self.map.len() > 1 {
            let oldest = self
                .map
                .iter()
                .filter(|(s, _)| **s != start)
                .min_by_key(|(_, (_, used))| *used)
                .map(|(s, _)| *s);
            let Some(s) = oldest else { break };
            if let Some((d, _)) = self.map.remove(&s) {
                self.bytes -= d.len();
            }
        }
    }
}

/// A file read over HTTP by range.
pub struct HttpSource {
    transport: Arc<dyn Transport>,
    /// The address as given (it may carry a token: never shown).
    url: String,
    len: u64,
    etag: Option<String>,
    opts: HttpOptions,
    spans: Mutex<Spans>,
    /// The first refusal: once the file changed, every later read fails the same way.
    stopped: Mutex<Option<String>>,
    /// The last read that failed, for a surface to say once, plainly.
    failed: Mutex<Option<String>>,
    stats: HttpStats,
}

impl core::fmt::Debug for HttpSource {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("HttpSource")
            .field("url", &shown(&self.url))
            .field("len", &self.len)
            .field("etag", &self.etag)
            .finish()
    }
}

impl HttpSource {
    /// Open the file at `url`: one request, for its first part. Refused, in plain words, when the
    /// server does not answer by range.
    pub fn open(
        transport: Arc<dyn Transport>,
        url: &str,
        opts: HttpOptions,
    ) -> Result<HttpSource, String> {
        check_address(url)?;
        let stats = HttpStats::default();
        let want = opts.head_bytes.max(1);
        let r = get_with_retries(
            &*transport,
            &opts,
            url,
            Some((0, want - 1)),
            want.max(opts.max_request) + 1,
            Some(&stats),
        )?;
        let etag = r.header("etag").map(str::to_string);
        let (len, body) = match r.status {
            206 => {
                if r.header("accept-ranges")
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("none"))
                {
                    return Err(say::no_ranges(url));
                }
                let Some((first, last, total)) = r.header("content-range").and_then(content_range)
                else {
                    return Err(say::no_content_range(url));
                };
                if first != 0 || last < first || r.body.len() as u64 != last - first + 1 {
                    return Err(say::no_content_range(url));
                }
                (total, r.body)
            }
            // A whole file no larger than the first part: a small file, read whole, which is fine.
            200 if (r.body.len() as u64) < want
                && r.header("content-length")
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .is_none_or(|n| n == r.body.len() as u64) =>
            {
                (r.body.len() as u64, r.body)
            }
            200 => return Err(say::whole_file(url)),
            416 => (0, Vec::new()),
            s => return Err(say::refused(url, s)),
        };
        let src = HttpSource {
            transport,
            url: url.to_string(),
            len,
            etag,
            opts,
            spans: Mutex::new(Spans::default()),
            stopped: Mutex::new(None),
            failed: Mutex::new(None),
            stats,
        };
        if !body.is_empty() {
            src.spans.lock().unwrap_or_else(|e| e.into_inner()).put(
                0,
                body.into(),
                opts.span_budget,
            );
        }
        Ok(src)
    }

    /// The file's `ETag`, when the server gave one.
    pub fn etag(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    /// The address as it may be shown.
    pub fn shown(&self) -> String {
        shown(&self.url)
    }

    pub fn host(&self) -> String {
        host_of(&self.url)
    }

    pub fn stats(&self) -> &HttpStats {
        &self.stats
    }

    pub fn options(&self) -> HttpOptions {
        self.opts
    }

    fn stop(&self, why: String) -> String {
        let mut s = self.stopped.lock().unwrap_or_else(|e| e.into_inner());
        s.get_or_insert(why).clone()
    }

    /// What stopped the reading, or the last read that failed, in plain words; `None` while every
    /// read has worked. A surface shows it once (an expired share link, a file that changed), not
    /// a map with holes in it.
    pub fn problem(&self) -> Option<String> {
        let stopped = self
            .stopped
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        stopped.or_else(|| {
            self.failed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        })
    }

    /// Fetch bytes `first..=last` and keep them, noting a failure for [`HttpSource::problem`].
    fn fetch(&self, first: u64, last: u64) -> Result<(u64, Arc<[u8]>), String> {
        let r = self.fetch_once(first, last);
        if let Err(e) = &r {
            *self.failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.clone());
        }
        r
    }

    /// Fetch bytes `first..=last`. Checks the answer is the part asked for, of the same file.
    fn fetch_once(&self, first: u64, last: u64) -> Result<(u64, Arc<[u8]>), String> {
        if let Some(why) = self
            .stopped
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(why);
        }
        let want = last - first + 1;
        let r = get_with_retries(
            &*self.transport,
            &self.opts,
            &self.url,
            Some((first, last)),
            want + 1,
            Some(&self.stats),
        )?;
        match r.status {
            206 => {}
            200 => return Err(self.stop(say::whole_file(&self.url))),
            416 => {
                return Err(self.stop(say::changed(&self.url, "it is shorter than it was")));
            }
            s => return Err(say::refused(&self.url, s)),
        }
        let Some((a, b, total)) = r.header("content-range").and_then(content_range) else {
            return Err(say::no_content_range(&self.url));
        };
        if total != self.len {
            return Err(self.stop(say::changed(
                &self.url,
                &format!("it was {} bytes and is now {total}", self.len),
            )));
        }
        if let (Some(was), Some(now)) = (&self.etag, r.header("etag"))
            && was != now
        {
            return Err(self.stop(say::changed(&self.url, "its ETag differs")));
        }
        if a > first || b < last.min(self.len - 1) || r.body.len() as u64 != b - a + 1 {
            return Err(say::no_content_range(&self.url));
        }
        let data: Arc<[u8]> = r.body.into();
        self.spans.lock().unwrap_or_else(|e| e.into_inner()).put(
            a,
            data.clone(),
            self.opts.span_budget,
        );
        Ok((a, data))
    }

    /// The requests that fetch `ranges` (`(offset, length)`), merged and split.
    fn plan(&self, ranges: &[(u64, u64)]) -> Vec<(u64, u64)> {
        let mut want: Vec<(u64, u64)> = {
            let mut spans = self.spans.lock().unwrap_or_else(|e| e.into_inner());
            ranges
                .iter()
                .filter(|&&(o, n)| n > 0 && o < self.len && !spans.covers(o, n))
                .map(|&(o, n)| (o, (o + n).min(self.len) - 1))
                .collect()
        };
        want.sort_unstable();
        let mut runs: Vec<(u64, u64)> = Vec::new();
        for (a, b) in want {
            match runs.last_mut() {
                Some((ra, rb))
                    if a <= rb.saturating_add(self.opts.merge_gap + 1)
                        && b.max(*rb) - *ra < self.opts.max_request =>
                {
                    *rb = b.max(*rb);
                }
                _ => runs.push((a, b)),
            }
        }
        // A single range larger than a request is split.
        let mut out = Vec::new();
        for (a, b) in runs {
            let mut at = a;
            while at <= b {
                let end = (at + self.opts.max_request - 1).min(b);
                out.push((at, end));
                at = end + 1;
            }
        }
        out
    }
}

impl ByteSource for HttpSource {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let n = buf.len() as u64;
        if offset.checked_add(n).is_none_or(|e| e > self.len) {
            return Err(format!(
                "a read of {n} bytes at byte {offset} runs past the end of {} ({} bytes)",
                self.shown(),
                self.len
            ));
        }
        if n == 0 {
            return Ok(());
        }
        let found = self
            .spans
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .find(offset, n);
        let (start, data) = match found {
            Some(f) => f,
            None => {
                let last = (offset + n.max(self.opts.min_fetch)).min(self.len) - 1;
                self.fetch(offset, last)?
            }
        };
        let at = (offset - start) as usize;
        buf.copy_from_slice(&data[at..at + buf.len()]);
        Ok(())
    }

    fn prefetch(&self, ranges: &[(u64, u64)]) -> Result<(), String> {
        let plan = self.plan(ranges);
        let parallel = self.transport.parallel().max(1);
        if parallel == 1 || plan.len() < 2 {
            for (a, b) in plan {
                self.fetch(a, b)?;
            }
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let first_error: Mutex<Option<String>> = Mutex::new(None);
            std::thread::scope(|s| {
                for _ in 0..parallel.min(plan.len()) {
                    s.spawn(|| {
                        loop {
                            let i = next.fetch_add(1, Relaxed);
                            let Some(&(a, b)) = plan.get(i) else { break };
                            if let Err(e) = self.fetch(a, b) {
                                first_error
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .get_or_insert(e);
                                break;
                            }
                        }
                    });
                }
            });
            if let Some(e) = first_error.into_inner().unwrap_or_else(|e| e.into_inner()) {
                return Err(e);
            }
        }
        #[cfg(target_arch = "wasm32")]
        for (a, b) in plan {
            self.fetch(a, b)?;
        }
        Ok(())
    }

    fn prefetch_budget(&self) -> u64 {
        self.opts.span_budget / 2
    }
}

/// A request the server was asked: its address, and the byte range asked for, if any.
pub type Asked = (String, Option<(u64, u64)>);

/// A [`Transport`] over a file in memory that answers as a server would: for the tests of the
/// rules above, and for a surface's own tests. Each switch makes it misbehave one way.
#[derive(Debug, Default)]
pub struct MemoryServer {
    pub file: Mutex<Vec<u8>>,
    pub etag: Mutex<Option<String>>,
    /// Answer 200 with the whole file to a range request.
    pub ignore_range: bool,
    /// Leave out `Content-Range`.
    pub hide_content_range: bool,
    /// Say `Accept-Ranges: none`.
    pub accept_none: bool,
    /// Answer with this status instead (403, 404, 503 ...), for the next `fail_times` requests
    /// (0: every request).
    pub status: Mutex<Option<u16>>,
    pub fail_times: AtomicU64,
    /// Give no answer (the network) for the next this many requests.
    pub drop_next: AtomicU64,
    pub requests: Mutex<Vec<Asked>>,
    pub paused_ms: AtomicU64,
    pub in_browser: bool,
    pub threads: usize,
}

impl MemoryServer {
    pub fn new(file: Vec<u8>) -> MemoryServer {
        MemoryServer {
            file: Mutex::new(file),
            etag: Mutex::new(Some("\"v1\"".into())),
            ..MemoryServer::default()
        }
    }
}

impl Transport for MemoryServer {
    fn get(&self, req: &Request) -> Result<Response, String> {
        self.requests
            .lock()
            .unwrap()
            .push((req.url.to_string(), req.range));
        if self.drop_next.load(Relaxed) > 0 {
            self.drop_next.fetch_sub(1, Relaxed);
            return Err("connection reset".into());
        }
        let status = *self.status.lock().unwrap();
        if let Some(s) = status {
            let left = self.fail_times.load(Relaxed);
            if left > 0 {
                self.fail_times.fetch_sub(1, Relaxed);
                if left == 1 {
                    *self.status.lock().unwrap() = None;
                }
            }
            return Ok(Response {
                status: s,
                headers: vec![],
                body: b"no".to_vec(),
            });
        }
        let file = self.file.lock().unwrap().clone();
        let n = file.len() as u64;
        let mut headers = vec![(
            "accept-ranges".to_string(),
            if self.accept_none { "none" } else { "bytes" }.to_string(),
        )];
        if let Some(e) = &*self.etag.lock().unwrap() {
            headers.push(("etag".into(), e.clone()));
        }
        match req.range {
            Some((a, b)) if !self.ignore_range => {
                if a >= n {
                    headers.push(("content-range".into(), format!("bytes */{n}")));
                    return Ok(Response {
                        status: 416,
                        headers,
                        body: vec![],
                    });
                }
                let b = b.min(n - 1);
                if !self.hide_content_range {
                    headers.push(("content-range".into(), format!("bytes {a}-{b}/{n}")));
                }
                headers.push(("content-length".into(), (b - a + 1).to_string()));
                Ok(Response {
                    status: 206,
                    headers,
                    body: file[a as usize..=b as usize].to_vec(),
                })
            }
            _ => {
                headers.push(("content-length".into(), n.to_string()));
                let keep = (req.max_body.min(n)) as usize;
                Ok(Response {
                    status: 200,
                    headers,
                    body: file[..keep].to_vec(),
                })
            }
        }
    }
    fn pause(&self, ms: u64) {
        self.paused_ms.fetch_add(ms, Relaxed);
    }
    fn browser(&self) -> bool {
        self.in_browser
    }
    fn parallel(&self) -> usize {
        self.threads.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://h.example/p/terrain/a.tif?sig=SECRET";

    fn file(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 251) as u8).collect()
    }

    fn small() -> HttpOptions {
        HttpOptions {
            head_bytes: 1000,
            min_fetch: 100,
            merge_gap: 50,
            max_request: 4000,
            span_budget: 1 << 20,
            ..HttpOptions::default()
        }
    }

    fn open(server: Arc<MemoryServer>) -> Result<HttpSource, String> {
        HttpSource::open(server, URL, small())
    }

    #[test]
    fn range_reads_equal_the_file_byte_for_byte() {
        let bytes = file(50_000);
        let server = Arc::new(MemoryServer::new(bytes.clone()));
        let src = open(server.clone()).unwrap();
        assert_eq!(src.len(), 50_000);
        assert_eq!(src.etag(), Some("\"v1\""));
        for &(o, n) in &[
            (0u64, 10usize),
            (999, 2),
            (12_345, 3000),
            (49_990, 10),
            (20_000, 9000),
        ] {
            assert_eq!(
                src.read_vec(o, n).unwrap(),
                bytes[o as usize..o as usize + n]
            );
        }
        assert!(
            src.read_vec(49_995, 10)
                .unwrap_err()
                .contains("past the end")
        );
        // Reads inside the first part cost nothing more.
        let before = server.requests.lock().unwrap().len();
        src.read_vec(10, 500).unwrap();
        assert_eq!(server.requests.lock().unwrap().len(), before);
    }

    #[test]
    fn adjacent_reads_are_merged_into_one_request_and_none_is_too_large() {
        let bytes = file(100_000);
        let server = Arc::new(MemoryServer::new(bytes.clone()));
        let src = open(server.clone()).unwrap();
        let before = server.requests.lock().unwrap().len();
        // Ten blocks of 300 bytes end to end, and one far away.
        let mut ranges: Vec<(u64, u64)> = (0..10).map(|i| (10_000 + i * 300, 300)).collect();
        ranges.push((80_000, 300));
        src.prefetch(&ranges).unwrap();
        let reqs = server.requests.lock().unwrap()[before..].to_vec();
        assert_eq!(reqs.len(), 2, "{reqs:?}");
        assert_eq!(reqs[0].1, Some((10_000, 12_999)));
        // Every block is then read with no request.
        for &(o, n) in &ranges {
            assert_eq!(
                src.read_vec(o, n as usize).unwrap(),
                bytes[o as usize..(o + n) as usize]
            );
        }
        assert_eq!(server.requests.lock().unwrap().len(), before + 2);
        // A run longer than one request is split.
        src.prefetch(&[(20_000, 9_000)]).unwrap();
        let more = server.requests.lock().unwrap()[before + 2..].to_vec();
        assert_eq!(more.len(), 3);
        assert!(more.iter().all(|(_, r)| r.unwrap().1 - r.unwrap().0 < 4000));
        // In parallel, the same bytes.
        let server = Arc::new(MemoryServer {
            threads: 4,
            ..MemoryServer::new(bytes.clone())
        });
        let src = open(server.clone()).unwrap();
        let far: Vec<(u64, u64)> = (0..12).map(|i| (5_000 + i * 7_000, 500)).collect();
        src.prefetch(&far).unwrap();
        for &(o, n) in &far {
            assert_eq!(
                src.read_vec(o, n as usize).unwrap(),
                bytes[o as usize..(o + n) as usize]
            );
        }
        assert_eq!(server.requests.lock().unwrap().len(), 13);
    }

    #[test]
    fn each_refusal_says_what_to_do_and_never_shows_the_token() {
        let check = |server: MemoryServer, want: &str| {
            let e = open(Arc::new(server)).unwrap_err();
            assert!(e.contains(want), "{e}");
            assert!(!e.contains("SECRET"), "{e}");
        };
        check(
            MemoryServer {
                ignore_range: true,
                ..MemoryServer::new(file(50_000))
            },
            "ignores Range requests",
        );
        check(
            MemoryServer {
                hide_content_range: true,
                ..MemoryServer::new(file(50_000))
            },
            "no Content-Range",
        );
        check(
            MemoryServer {
                accept_none: true,
                ..MemoryServer::new(file(50_000))
            },
            "Accept-Ranges: none",
        );
        let s = MemoryServer::new(file(50_000));
        *s.status.lock().unwrap() = Some(403);
        check(s, "this share link has expired: ask for a new one");
        let s = MemoryServer::new(file(50_000));
        *s.status.lock().unwrap() = Some(404);
        check(s, "is not there (404)");
        let s = MemoryServer {
            in_browser: true,
            ..MemoryServer::new(file(50_000))
        };
        s.drop_next.store(99, Relaxed);
        check(s, say::CORS);
        let s = MemoryServer::new(file(50_000));
        s.drop_next.store(99, Relaxed);
        check(s, "could not reach h.example after 4 tries");
        // A server that ignores Range is not read to the end natively.
        let s = Arc::new(MemoryServer {
            ignore_range: true,
            ..MemoryServer::new(file(5_000_000))
        });
        let _ = open(s.clone());
        // A small file sent whole is fine.
        let s = Arc::new(MemoryServer {
            ignore_range: true,
            ..MemoryServer::new(file(500))
        });
        let src = open(s).unwrap();
        assert_eq!(src.read_vec(0, 500).unwrap(), file(500));
    }

    #[test]
    fn no_answer_and_a_busy_server_are_tried_again_with_a_growing_wait() {
        let s = Arc::new(MemoryServer::new(file(50_000)));
        s.drop_next.store(2, Relaxed);
        let src = open(s.clone()).unwrap();
        assert_eq!(src.stats().get().2, 2);
        assert_eq!(s.paused_ms.load(Relaxed), 250 + 1000);
        *s.status.lock().unwrap() = Some(503);
        s.fail_times.store(1, Relaxed);
        assert_eq!(
            src.read_vec(30_000, 10).unwrap(),
            file(50_000)[30_000..30_010]
        );
        *s.status.lock().unwrap() = Some(503);
        s.fail_times.store(0, Relaxed);
        let e = src.read_vec(40_000, 10).unwrap_err();
        assert!(e.contains("failed (HTTP 503) after 4 tries"), "{e}");
    }

    #[test]
    fn a_file_that_changes_while_open_stops_the_reading_and_says_so() {
        let s = Arc::new(MemoryServer::new(file(50_000)));
        let src = open(s.clone()).unwrap();
        *s.etag.lock().unwrap() = Some("\"v2\"".into());
        let e = src.read_vec(30_000, 10).unwrap_err();
        assert!(
            e.contains("changed on the server while it was open (its ETag differs)"),
            "{e}"
        );
        // Every later read fails the same way, even where the ETag would now agree.
        *s.etag.lock().unwrap() = Some("\"v1\"".into());
        assert_eq!(src.read_vec(45_000, 10).unwrap_err(), e);
        // A length that changes, with no ETag.
        let s = Arc::new(MemoryServer::new(file(50_000)));
        *s.etag.lock().unwrap() = None;
        let src = open(s.clone()).unwrap();
        *s.file.lock().unwrap() = file(60_000);
        let e = src.read_vec(30_000, 10).unwrap_err();
        assert!(e.contains("it was 50000 bytes and is now 60000"), "{e}");
    }

    #[test]
    fn a_redirect_is_followed_as_given_and_only_to_an_address_owd_reads() {
        struct Redirecting(MemoryServer, String);
        impl Transport for Redirecting {
            fn get(&self, req: &Request) -> Result<Response, String> {
                if req.url.starts_with("https://h.example/") {
                    self.0
                        .requests
                        .lock()
                        .unwrap()
                        .push((req.url.into(), req.range));
                    return Ok(Response {
                        status: 307,
                        headers: vec![("location".into(), self.1.clone())],
                        body: vec![],
                    });
                }
                self.0.get(req)
            }
            fn pause(&self, _: u64) {}
        }
        let t = Arc::new(Redirecting(
            MemoryServer::new(file(50_000)),
            "https://cdn.example.net/a.tif".into(),
        ));
        let src = HttpSource::open(t.clone(), URL, small()).unwrap();
        src.read_vec(20_000, 10).unwrap();
        let reqs = t.0.requests.lock().unwrap().clone();
        // The other host is asked exactly at the address it was given: no token added.
        assert!(
            reqs.iter()
                .filter(|(u, _)| u.contains("cdn.example.net"))
                .all(|(u, _)| u == "https://cdn.example.net/a.tif"),
            "{reqs:?}"
        );
        let t = Arc::new(Redirecting(
            MemoryServer::new(file(50_000)),
            "http://elsewhere.example/a.tif".into(),
        ));
        let e = HttpSource::open(t, URL, small()).unwrap_err();
        assert!(
            e.contains("does not follow") && !e.contains("SECRET"),
            "{e}"
        );
    }

    #[test]
    fn a_redirect_from_https_to_http_is_refused_whatever_the_host() {
        // The first address answers 307 to `to`; every other address is the file.
        struct Hop(MemoryServer, &'static str, &'static str);
        impl Transport for Hop {
            fn get(&self, req: &Request) -> Result<Response, String> {
                if req.url.starts_with(self.1) {
                    return Ok(Response {
                        status: 307,
                        headers: vec![("location".into(), self.2.into())],
                        body: vec![],
                    });
                }
                self.0.get(req)
            }
            fn pause(&self, _: u64) {}
        }
        let hop = |from, to| Arc::new(Hop(MemoryServer::new(file(50_000)), from, to));
        // From https: never on to plain http, not even to this machine.
        for to in [
            "http://127.0.0.1:8080/a.tif",
            "http://localhost/a.tif",
            "http://[::1]/a.tif",
            "http://elsewhere.example/a.tif",
        ] {
            let e = HttpSource::open(hop("https://h.example/", to), URL, small()).unwrap_err();
            assert!(e.contains("does not follow"), "{to}: {e}");
            assert!(!e.contains("SECRET"), "{to}: {e}");
        }
        // From plain http to this machine (a test): on to this machine, or to https.
        for to in [
            "http://127.0.0.1:8080/b.tif",
            "https://cdn.example.net/b.tif",
        ] {
            let first = "http://localhost:9/p/a.tif?tok=T";
            HttpSource::open(hop("http://localhost:9/", to), first, small())
                .unwrap_or_else(|e| panic!("{to}: {e}"));
        }
        // From plain http to this machine, never on to plain http elsewhere.
        let e = HttpSource::open(
            hop("http://localhost:9/", "http://elsewhere.example/a.tif"),
            "http://localhost:9/p/a.tif",
            small(),
        )
        .unwrap_err();
        assert!(e.contains("does not follow"), "{e}");
    }
}
