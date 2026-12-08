//! A project read over the web: the addresses of its files, and the rules that keep a
//! shared-access token private.
//!
//! A project is given by the address of its folder (`https://host/path/`) or of its
//! `owd-project.json`. Every file of the project is then the folder's address and the file's path
//! from the folder, with the address's query string added (a shared-access token: every request
//! carries it). An `owd-project.json` may also carry a `files` map from a path to a full address
//! (pre-signed addresses, each signed for one object): those are used exactly as given.
//!
//! Only `https:` addresses are accepted, and `http:` to this machine (`localhost`, `127.0.0.1`,
//! `[::1]`) for tests. An address with a user name or password in it is refused.
//!
//! **The token.** A query string is secret: it is never shown. [`shown`] gives an address without
//! its query string and fragment, and every message, log line and title uses it. A token is added
//! only to the files of the project's own folder, never to an address of the `files` map, and never
//! to the target of a redirect (the reader follows a redirect to the address as the server gave it).

use crate::project::{PROJECT_FILE, Project, check_path};
use serde_json::Value;
use std::collections::BTreeMap;

/// Whether `text` looks like a web address rather than a path on this machine.
pub fn is_address(text: &str) -> bool {
    let t = text.trim_start().to_ascii_lowercase();
    t.starts_with("https://") || t.starts_with("http://")
}

/// The parts of an address: `(scheme, authority, path, query)`. The path starts with `/` (an empty
/// path is `/`); the query has no `?`; a fragment is dropped.
fn split(url: &str) -> Result<(String, String, String, Option<String>), String> {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(format!(
            "`{}` is not a web address: give one that starts with https://",
            shown(url)
        ));
    };
    let scheme = scheme.to_ascii_lowercase();
    let rest = rest.split('#').next().unwrap_or("");
    let (before_query, query) = match rest.split_once('?') {
        Some((b, q)) => (b, (!q.is_empty()).then(|| q.to_string())),
        None => (rest, None),
    };
    let (authority, path) = match before_query.find('/') {
        Some(i) => (&before_query[..i], &before_query[i..]),
        None => (before_query, "/"),
    };
    Ok((scheme, authority.to_string(), path.to_string(), query))
}

/// The host of an address, without a port: `bucket.example.org`.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(v6) = authority.strip_prefix('[') {
        return format!("[{}]", v6.split(']').next().unwrap_or(""));
    }
    authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The origin of an address (`https://host:port`), what a browser compares.
pub fn origin_of(url: &str) -> String {
    match split(url) {
        Ok((s, a, _, _)) => format!("{s}://{}", a.to_ascii_lowercase()),
        Err(_) => String::new(),
    }
}

/// An address as it may be shown: no query string (a token or a signature), no fragment, no user
/// name or password. Every message names a file of a web project this way.
pub fn shown(url: &str) -> String {
    hide(url)
}

/// The arguments this run was given that hold an address (`://`), noted by [`note_args`].
static GIVEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Note the arguments of this run, before anything parses them. From then on [`redact`] hides each
/// argument that holds an address whole, to its end, wherever it is echoed: an argument parser's
/// refusal prints one as given, and a token in it may hold a space.
pub fn note_args(args: impl IntoIterator<Item = String>) {
    let mut given = GIVEN.lock().unwrap_or_else(|e| e.into_inner());
    given.extend(args.into_iter().filter(|a| a.contains("://")));
}

/// `text` with every web address in it as [`shown`] gives it: a message, a log line. Each
/// argument noted by [`note_args`] is hidden whole first (see [`redact_among`]).
pub fn redact(text: &str) -> String {
    let given = GIVEN.lock().unwrap_or_else(|e| e.into_inner());
    redact_among(text, &given)
}

/// `text` with each of `args` that holds an address hidden whole: from the address's scheme to
/// the end of the argument, it is shown as [`shown`] gives it (scheme, host and path up to the first
/// `?` or `#`), whatever it holds (a space, a tab, a quote mark). What [`shown`] leaves out of it (a
/// user name and password, a query string) is then taken out of the text wherever else it stands.
/// Any other address in the text is then shown word by word (a word is a run of text between
/// spaces): from the first `?` or `#` after an address starts, the rest of the word is hidden.
pub fn redact_among(text: &str, args: &[String]) -> String {
    let mut spans: Vec<(&str, String)> = Vec::new();
    let mut secrets: Vec<&str> = Vec::new();
    for arg in args {
        let Some(at) = arg.find("://") else { continue };
        let start = arg[..at]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
            .map_or(0, |n| n + 1);
        let span = &arg[start..];
        spans.push((span, hide(span)));
        // The parts left out: everything from the first `?` or `#`, and each user name and password.
        let mut rest = span;
        while let Some(at) = rest.find("://") {
            let tail = &rest[at + 3..];
            let authority = &tail[..tail.find('/').unwrap_or(tail.len())];
            if let Some(n) = authority.rfind('@') {
                secrets.push(&authority[..n]);
            }
            rest = &tail[authority.len()..];
        }
        if let Some(n) = span.find(['?', '#']) {
            secrets.push(&span[n..]);
        }
    }
    // The longest first, so an argument that holds another is hidden whole.
    spans.sort_by_key(|(span, _)| std::cmp::Reverse(span.len()));
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut out = text.to_string();
    for (span, shown) in &spans {
        out = out.replace(span, shown);
    }
    for secret in secrets.into_iter().filter(|s| s.chars().count() > 1) {
        out = out.replace(secret, "");
    }
    redact_words(&out)
}

/// `text` with every web address in it shown word by word: see [`redact_among`].
fn redact_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let word = rest.find(char::is_whitespace).unwrap_or(rest.len());
        out.push_str(&redact_arg(&rest[..word]));
        let space = rest[word..]
            .find(|c: char| !c.is_whitespace())
            .map_or(rest.len(), |n| word + n);
        out.push_str(&rest[word..space]);
        rest = &rest[space..];
    }
    out
}

/// A command line, every address in it as [`shown`] gives it. Each argument is taken whole, so a
/// token that holds a space is hidden to its end.
pub fn redact_args(args: impl IntoIterator<Item = String>) -> String {
    args.into_iter()
        .map(|a| redact_arg(&a))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One word, argument or value taken whole: the text before its first address as it is, then the
/// rest as [`shown`] gives it. A value that holds a space is hidden to its end.
pub fn redact_arg(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    match [lower.find("https://"), lower.find("http://")]
        .into_iter()
        .flatten()
        .min()
    {
        Some(at) => format!("{}{}", &word[..at], hide(&word[at..])),
        None => word.to_string(),
    }
}

/// `text` with every user name and password (the part of an authority up to its last `@`) left
/// out, then everything from the first `?` or `#` on. The user name goes first, as it may hold a
/// `?` itself.
fn hide(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let authority = tail.find('/').unwrap_or(tail.len());
        let host = tail[..authority].rfind('@').map_or(0, |n| n + 1);
        rest = &tail[host..];
    }
    out.push_str(rest);
    match out.find(['?', '#']) {
        Some(n) => out[..n].to_string(),
        None => out,
    }
}

/// Whether `host` is this machine: plain `http:` is allowed to it, for tests.
fn is_local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]") || host.ends_with(".localhost")
}

/// Check an address OWD may read: `https:`, or `http:` to this machine; a host; no user name or
/// password in it.
pub fn check_address(url: &str) -> Result<(), String> {
    // A space (often a link copied across two lines) is no part of an address: say so, rather than
    // try it and call the host out of reach.
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "`{}` is not a whole web address: it holds a space or a line break. Copy the link again \
             in one piece, or write each space as %20",
            shown(url)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("%20")
        ));
    }
    let (scheme, authority, _, _) = split(url)?;
    let host = host_of(url);
    if authority.contains('@') {
        return Err(format!(
            "`{}` has a user name or password in it: OWD does not send those. Use a shared-access \
             token in the query string, or pre-signed addresses",
            shown(url)
        ));
    }
    if host.is_empty() {
        return Err(format!("`{}` names no host", shown(url)));
    }
    match scheme.as_str() {
        "https" => Ok(()),
        "http" if is_local(&host) => Ok(()),
        "http" => Err(format!(
            "`{}` is a plain http address: OWD reads a project only over https (http is allowed \
             only to this machine, for tests)",
            shown(url)
        )),
        other => Err(format!(
            "`{}` is a {other}: address: OWD reads a project over https only",
            shown(url)
        )),
    }
}

/// Whether a redirect from `at` on to `to` may be followed, in a reading that began at `first`: to
/// an address OWD reads ([`check_address`]), and never from https down to plain http, whatever the
/// host (a server on the web must not send OWD to this machine). Plain http to this machine is
/// followed only when the reading itself began there (a test).
pub fn check_redirect(first: &str, at: &str, to: &str) -> Result<(), String> {
    check_address(to)?;
    let scheme = |u: &str| split(u).map(|(s, ..)| s).unwrap_or_default();
    if scheme(to) == "http"
        && (scheme(at) != "http" || scheme(first) != "http" || !is_local(&host_of(first)))
    {
        return Err(format!(
            "`{}` is a plain http address, and OWD goes on to plain http only from a plain http \
             address on this machine (a test)",
            shown(to)
        ));
    }
    Ok(())
}

/// Percent-encode one part of a path: everything but the unreserved characters.
fn encode(part: &str) -> String {
    let mut out = String::new();
    for b in part.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The `files` map of a project's text file: each path from the folder to a full address. Paths are
/// checked as every path of the file is; addresses as [`check_address`] does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Files(BTreeMap<String, String>);

impl Files {
    /// The map in `project`, or none. A map OWD cannot use is refused in plain words.
    pub fn of(project: &Project) -> Result<Files, String> {
        match &project.to_value()["files"] {
            Value::Null => Ok(Files::default()),
            Value::Object(m) => {
                let mut out = BTreeMap::new();
                for (path, url) in m {
                    check_path(&format!("files.{path}"), path).map_err(|e| e.to_string())?;
                    let key = format!("files.{}", redact_arg(path));
                    let Some(url) = url.as_str() else {
                        return Err(format!(
                            "`{key}` must be the file's address in quotes, not {}",
                            kind_of(url)
                        ));
                    };
                    check_address(url).map_err(|e| format!("`{key}`: {e}"))?;
                    out.insert(path.clone(), url.to_string());
                }
                Ok(Files(out))
            }
            other => Err(format!(
                "`files` must be an object from each path to its address, \
                 `{{ \"terrain/x.tif\": \"https://...\" }}`, not {}",
                kind_of(other)
            )),
        }
    }

    pub fn get(&self, path: &str) -> Option<&str> {
        self.0.get(path).map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

/// The type of a JSON value, in words: a message names it, never the value, which may be a
/// pre-signed address.
pub(crate) fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "true or false",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// The address of a project folder, read only.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    /// `https://host[:port]`.
    origin: String,
    /// The folder's path, starting and ending with `/`.
    folder: String,
    /// The query string every file of the folder carries (secret), without the `?`.
    query: Option<String>,
    files: Files,
}

/// Never print the token: a debug print shows the address as [`shown`] does.
impl core::fmt::Debug for Address {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Address")
            .field("folder", &self.shown())
            .field("token", &self.query.is_some())
            .field("files", &self.files.len())
            .finish()
    }
}

impl Address {
    /// The project at `text`: the address of its folder, or of its `owd-project.json`.
    pub fn project(text: &str) -> Result<Address, String> {
        check_address(text)?;
        let (scheme, authority, path, query) = split(text)?;
        let mut folder = path;
        let is_text_file = folder
            .strip_suffix(PROJECT_FILE)
            .is_some_and(|dir| dir.ends_with('/'));
        if is_text_file {
            folder.truncate(folder.len() - PROJECT_FILE.len());
        } else if crate::project::is_design(&folder) || crate::project::is_dem(&folder) {
            return Err(format!(
                "`{}` is the address of a file, not of a project: give the address of the \
                 project folder or of its {PROJECT_FILE}",
                shown(text)
            ));
        }
        if !folder.ends_with('/') {
            folder.push('/');
        }
        Ok(Address {
            origin: format!("{scheme}://{}", authority.to_ascii_lowercase()),
            folder,
            query,
            files: Files::default(),
        })
    }

    /// The same address with the `files` map of the project's text file.
    pub fn with_files(mut self, files: Files) -> Address {
        self.files = files;
        self
    }

    /// The `files` map in use.
    pub fn files(&self) -> &Files {
        &self.files
    }

    /// Whether the address carries a query string (a token).
    pub fn has_token(&self) -> bool {
        self.query.is_some()
    }

    /// The folder's address as it may be shown: no token.
    pub fn shown(&self) -> String {
        format!("{}{}", self.origin, self.folder)
    }

    /// The host of the folder.
    pub fn host(&self) -> String {
        host_of(&self.origin)
    }

    /// The hosts this project reads from: the folder's, and those of the `files` map.
    pub fn hosts(&self) -> Vec<String> {
        let mut h = vec![self.host()];
        for url in self.files.0.values() {
            let x = host_of(url);
            if !h.contains(&x) {
                h.push(x);
            }
        }
        h
    }

    /// The full address of the folder's own file `name` (with the token), never from the map.
    fn in_folder(&self, path: &str) -> String {
        let enc: Vec<String> = path.split('/').map(encode).collect();
        let mut url = format!("{}{}{}", self.origin, self.folder, enc.join("/"));
        if let Some(q) = &self.query {
            url.push('?');
            url.push_str(q);
        }
        url
    }

    /// The address of `owd-project.json`, with the token.
    pub fn project_file(&self) -> String {
        self.in_folder(PROJECT_FILE)
    }

    /// The address of a file of the project, by its path from the folder: the `files` map's address
    /// as given, else the folder's address and the path, with the token.
    pub fn file(&self, path: &str) -> Result<String, String> {
        // Named by what it is, never by its text: it may come from the project's file.
        check_path("path", path).map_err(|e| e.to_string())?;
        Ok(match self.files.get(path) {
            Some(url) => url.to_string(),
            None => self.in_folder(path),
        })
    }

    /// Whether `path` is given an address of its own (the `files` map).
    pub fn is_mapped(&self, path: &str) -> bool {
        self.files.get(path).is_some()
    }
}

/// A file of a project read over the web, by its path from the folder: the address of a design, a
/// DEM or an input, as shown (no token).
pub fn shown_file(address: &Address, path: &str) -> String {
    address.file(path).map(|u| shown(&u)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_or_its_text_file_gives_the_same_project_and_the_token_rides_on_each_file() {
        let a =
            Address::project("https://Data.Example.org/rivers/reach-a/?sv=1&sig=SECRET").unwrap();
        let b = Address::project(
            "https://data.example.org/rivers/reach-a/owd-project.json?sv=1&sig=SECRET",
        )
        .unwrap();
        let c =
            Address::project("https://data.example.org/rivers/reach-a?sv=1&sig=SECRET").unwrap();
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert_eq!(a.shown(), "https://data.example.org/rivers/reach-a/");
        assert_eq!(a.host(), "data.example.org");
        assert_eq!(
            a.file("terrain/reach a.tif").unwrap(),
            "https://data.example.org/rivers/reach-a/terrain/reach%20a.tif?sv=1&sig=SECRET"
        );
        assert!(!format!("{a:?}").contains("SECRET"));
        assert!(a.file("../x.tif").is_err());
    }

    #[test]
    fn only_https_and_this_machine_are_read() {
        assert!(check_address("https://h.example/x").is_ok());
        assert!(check_address("http://localhost:8080/x").is_ok());
        assert!(check_address("http://127.0.0.1:9/x").is_ok());
        assert!(check_address("http://[::1]:9/x").is_ok());
        assert!(
            check_address("http://h.example/x")
                .unwrap_err()
                .contains("only over https")
        );
        assert!(check_address("ftp://h.example/x").is_err());
        let e = check_address("https://me:pw@h.example/x").unwrap_err();
        assert!(
            e.contains("user name or password") && !e.contains("pw"),
            "{e}"
        );
        assert!(Address::project("https://h.example/p/design/a.owd").is_err());
    }

    #[test]
    fn an_address_with_a_space_is_a_bad_address_said_without_its_token() {
        for url in [
            "https://h.example/p/?sv=1&tok=AB CD",
            "https://h.example/p/?tok=AB\tCD",
            "https://h.example/my project/?tok=ABCD",
        ] {
            let e = check_address(url).unwrap_err();
            assert!(e.contains("space"), "{url}: {e}");
            assert!(e.contains("%20"), "{url}: {e}");
            assert!(!e.contains("AB") && !e.contains("tok"), "{url}: {e}");
            assert!(Address::project(url).is_err(), "{url}");
        }
    }

    #[test]
    fn shown_drops_the_query_the_fragment_and_any_password() {
        assert_eq!(
            shown("https://u:p@h.example:8443/a/b.tif?X-Amz-Signature=abc#z"),
            "https://h.example:8443/a/b.tif"
        );
        assert_eq!(host_of("https://H.example:8443/a?x"), "h.example");
        assert_eq!(
            origin_of("https://H.example:8443/a?x"),
            "https://h.example:8443"
        );
    }

    #[test]
    fn redact_shows_every_address_in_a_text_without_its_token() {
        assert_eq!(
            redact(
                "owd report https://h.example/p/?sv=1&sig=S1 --dem=HTTP://127.0.0.1:9/a.tif?tok=T2 \
                 'https://u:pw@cdn.example.net/x?y' done"
            ),
            "owd report https://h.example/p/ --dem=HTTP://127.0.0.1:9/a.tif \
             'https://cdn.example.net/x done"
        );
        assert_eq!(redact("no address here"), "no address here");
    }

    #[test]
    fn redact_hides_a_token_that_holds_a_quote_mark_to_its_end() {
        for q in ['\'', '"', '`', '<', '>'] {
            let text = format!(
                "error: unrecognized subcommand 'https://h.example/p/?tok=AB{q}QTAILSECRET' x"
            );
            let r = redact(&text);
            assert!(!r.contains("QTAILSECRET") && !r.contains("AB"), "{q}: {r}");
            assert!(
                r.contains("https://h.example/p/") && r.ends_with(" x"),
                "{q}: {r}"
            );
            // A user name or password holding one: hidden whole, the host still shown.
            let r = redact(&format!("see https://me:p{q}w?d@h.example/p/ now"));
            assert_eq!(r, "see https://h.example/p/ now", "{q}");
        }
        // A quote mark in a path ends nothing: two addresses side by side are each shown.
        assert_eq!(
            redact(r#"["https://a.example/x","https://u:pw@b.example/y?tok=S"]"#),
            r#"["https://a.example/x","https://b.example/y"#
        );
    }

    #[test]
    fn redact_args_hides_a_token_that_holds_a_space() {
        let args = [
            "owd",
            "report",
            "https://h.example/p/?tok=AB CDTAIL",
            "--kind",
            "run",
        ];
        let r = redact_args(args.iter().map(|a| a.to_string()));
        assert_eq!(r, "owd report https://h.example/p/ --kind run");
    }

    #[test]
    fn an_argument_that_holds_an_address_is_hidden_whole_wherever_it_is_echoed() {
        for ws in [' ', '\t', '\u{a0}'] {
            let token = format!("https://h.example/p/x.tif?tok=AB{ws}WSTAILSECRET");
            let password = format!("https://me:pa{ws}PWTAILSECRET@h.example/p/");
            let args = [
                token.clone(),
                format!("--dem={token}"),
                password.clone(),
                "plain".to_string(),
            ];
            for (echo, at) in [
                (format!("error: unrecognized subcommand '{token}'"), "'"),
                (
                    format!("error: unexpected argument '{token}' found x"),
                    " found x",
                ),
                (format!("invalid value '--dem={token}' for"), " for"),
                (format!("tip: '-- {password}' y"), "/' y"),
                (format!("no option named `{token}`"), "`"),
            ] {
                let r = redact_among(&echo, &args);
                assert!(!r.contains("TAILSECRET"), "{ws:?}: {r}");
                assert!(r.contains("h.example/p/") && r.ends_with(at), "{ws:?}: {r}");
            }
        }
        // An argument with no address in it is left alone, and text with no argument in it is
        // redacted word by word as before.
        assert_eq!(
            redact_among("plain words", &["plain".into()]),
            "plain words"
        );
        assert_eq!(
            redact_among("see https://h.example/?t=S now", &[]),
            "see https://h.example/ now"
        );
    }

    #[test]
    fn the_files_map_is_used_as_given_and_never_carries_the_token() {
        let p = Project::parse(
            r#"{"owd_project": 1, "dem": "terrain/a.tif",
                "files": {"terrain/a.tif": "https://cdn.example.net/a.tif?X-Amz-Signature=S1"}}"#,
        )
        .unwrap();
        let a = Address::project("https://h.example/p/?tok=T")
            .unwrap()
            .with_files(Files::of(&p).unwrap());
        assert_eq!(
            a.file("terrain/a.tif").unwrap(),
            "https://cdn.example.net/a.tif?X-Amz-Signature=S1"
        );
        assert_eq!(
            a.file("design/d.owd").unwrap(),
            "https://h.example/p/design/d.owd?tok=T"
        );
        assert_eq!(a.hosts(), vec!["h.example", "cdn.example.net"]);
        let bad = Project::parse(r#"{"owd_project": 1, "files": {"a.tif": "http://h.example/a"}}"#)
            .unwrap();
        assert!(Files::of(&bad).unwrap_err().contains("files.a.tif"));
    }

    #[test]
    fn a_files_entry_of_the_wrong_type_is_named_by_its_type_never_its_value() {
        for (files, kind) in [
            (
                r#"{"a.tif": {"url": "https://cdn.example.net/a.tif?X-Amz-Signature=S1"}}"#,
                "an object",
            ),
            (
                r#"{"a.tif": ["https://cdn.example.net/a.tif?X-Amz-Signature=S1"]}"#,
                "a list",
            ),
            (
                r#"["https://cdn.example.net/a.tif?X-Amz-Signature=S1"]"#,
                "a list",
            ),
            (
                r#""https://cdn.example.net/a.tif?X-Amz-Signature=S1""#,
                "text",
            ),
        ] {
            let p = Project::parse(&format!(r#"{{"owd_project": 1, "files": {files}}}"#)).unwrap();
            let e = Files::of(&p).unwrap_err();
            assert!(e.contains(kind), "{files}: {e}");
            assert!(!e.contains("S1") && !e.contains("cdn.example.net"), "{e}");
        }
    }
}
