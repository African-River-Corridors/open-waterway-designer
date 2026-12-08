//! A small HTTP server on this machine for the tests of a project read over the web: it
//! serves a folder with byte ranges, `ETag` and `Accept-Ranges`, as an object store does, and can
//! add a wait to every request, ask for a token, and misbehave one way per path:
//!
//! - `/files/<path>`: the folder's file, as a store serves it.
//! - `/norange/<path>`: ignores `Range` and sends the whole file (status 200).
//! - `/nocr/<path>`: answers a range with 206 but no `Content-Range`.
//! - `/expired/<path>`: 403, as a store does for an expired signature.
//! - `/fail500/<path>`: 500, every time, as a server that is down does.
//! - `/redirect/<path>`: 302 to a plain-http address on another machine, which OWD does not follow.
//!
//! With a token set, every request must carry `?tok=<token>` (anywhere in its query) or gets 403.
//! Every request is noted (method, path, query, range, bytes sent) for the tests to check.

#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub query: String,
    pub range: Option<String>,
    pub status: u16,
    pub bytes: u64,
}

#[derive(Default)]
pub struct State {
    pub root: PathBuf,
    pub latency_ms: AtomicU64,
    pub token: Mutex<Option<String>>,
    pub seen: Mutex<Vec<Seen>>,
    /// An ETag that differs from the file's own: set it to make the file look changed.
    pub etag_suffix: Mutex<String>,
}

pub struct Server {
    pub origin: String,
    pub state: Arc<State>,
}

impl Server {
    pub fn start(root: PathBuf) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let state = Arc::new(State {
            root,
            ..State::default()
        });
        let s = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let s = s.clone();
                std::thread::spawn(move || {
                    let _ = serve(stream, &s);
                });
            }
        });
        Server { origin, state }
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.state.seen.lock().unwrap().clone()
    }

    pub fn clear(&self) {
        self.state.seen.lock().unwrap().clear();
    }

    /// Requests and bytes sent since the last clear.
    pub fn totals(&self) -> (usize, u64) {
        let s = self.seen();
        (s.len(), s.iter().map(|x| x.bytes).sum())
    }
}

fn etag_of(meta: &std::fs::Metadata, extra: &str) -> String {
    let t = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("\"{:x}-{:x}{extra}\"", meta.len(), t)
}

fn serve(stream: TcpStream, st: &State) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut out = stream;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let target = parts.next().unwrap_or("").to_string();
        let mut range = None;
        loop {
            let mut h = String::new();
            reader.read_line(&mut h)?;
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':')
                && k.eq_ignore_ascii_case("range")
            {
                range = Some(v.trim().to_string());
            }
        }
        let latency = st.latency_ms.load(Relaxed);
        if latency > 0 {
            std::thread::sleep(std::time::Duration::from_millis(latency));
        }
        let (path, query) = match target.split_once('?') {
            Some((p, q)) => (p.to_string(), q.to_string()),
            None => (target.clone(), String::new()),
        };
        let mut note = Seen {
            method: method.clone(),
            path: path.clone(),
            query: query.clone(),
            range: range.clone(),
            status: 0,
            bytes: 0,
        };
        let respond = |out: &mut TcpStream,
                       status: u16,
                       headers: &[(String, String)],
                       body: &[u8],
                       head: bool|
         -> std::io::Result<()> {
            let reason = match status {
                200 => "OK",
                206 => "Partial Content",
                302 => "Found",
                403 => "Forbidden",
                404 => "Not Found",
                416 => "Range Not Satisfiable",
                _ => "Other",
            };
            let mut text = format!("HTTP/1.1 {status} {reason}\r\n");
            for (k, v) in headers {
                text.push_str(&format!("{k}: {v}\r\n"));
            }
            text.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
            out.write_all(text.as_bytes())?;
            if !head {
                out.write_all(body)?;
            }
            out.flush()
        };
        let token_ok = match &*st.token.lock().unwrap() {
            None => true,
            Some(t) => query.split('&').any(|kv| kv == format!("tok={t}")),
        };
        let (mode, rel) = match path.trim_start_matches('/').split_once('/') {
            Some((m, r)) => (m.to_string(), r.to_string()),
            None => (String::new(), String::new()),
        };
        let file = st.root.join(percent_decode(&rel));
        let meta = std::fs::metadata(&file).ok().filter(|m| m.is_file());
        if !token_ok || mode == "expired" {
            note.status = 403;
            respond(&mut out, 403, &[], b"<Error>AccessDenied</Error>", false)?;
        } else if mode == "fail500" {
            note.status = 500;
            respond(&mut out, 500, &[], b"<Error>InternalError</Error>", false)?;
        } else if mode == "redirect" {
            note.status = 302;
            let to = ("Location".to_string(), format!("http://example.org/{rel}"));
            respond(&mut out, 302, &[to], b"", false)?;
        } else if meta.is_none() || rel.contains("..") {
            note.status = 404;
            respond(&mut out, 404, &[], b"<Error>NoSuchKey</Error>", false)?;
        } else {
            let meta = meta.unwrap();
            let len = meta.len();
            let etag = etag_of(&meta, &st.etag_suffix.lock().unwrap());
            let mut headers = vec![
                ("ETag".to_string(), etag),
                ("Accept-Ranges".to_string(), "bytes".to_string()),
            ];
            let want = range
                .as_deref()
                .filter(|_| mode != "norange")
                .and_then(|r| r.strip_prefix("bytes="))
                .and_then(|r| r.split_once('-'))
                .and_then(|(a, b)| {
                    let a: u64 = a.parse().ok()?;
                    let b: u64 = if b.is_empty() {
                        len - 1
                    } else {
                        b.parse().ok()?
                    };
                    Some((a, b.min(len.saturating_sub(1))))
                });
            let mut f = std::fs::File::open(&file)?;
            match want {
                Some((a, _)) if a >= len => {
                    headers.push(("Content-Range".into(), format!("bytes */{len}")));
                    note.status = 416;
                    respond(&mut out, 416, &headers, b"", false)?;
                }
                Some((a, b)) => {
                    let mut body = vec![0u8; (b - a + 1) as usize];
                    f.seek(SeekFrom::Start(a))?;
                    f.read_exact(&mut body)?;
                    if mode != "nocr" {
                        headers.push(("Content-Range".into(), format!("bytes {a}-{b}/{len}")));
                    }
                    note.status = 206;
                    note.bytes = body.len() as u64;
                    respond(&mut out, 206, &headers, &body, method == "HEAD")?;
                }
                None => {
                    let mut body = Vec::new();
                    f.read_to_end(&mut body)?;
                    note.status = 200;
                    note.bytes = if method == "HEAD" {
                        0
                    } else {
                        body.len() as u64
                    };
                    // A client may stop reading a body it does not want: that is fine here.
                    let _ = respond(&mut out, 200, &headers, &body, method == "HEAD");
                }
            }
        }
        st.seen.lock().unwrap().push(note);
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
