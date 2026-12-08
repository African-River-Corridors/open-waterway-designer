//! The browser's request for a file over the web: a [`Transport`] whose request is a
//! synchronous `XMLHttpRequest` made by the Web Worker, never by the page's own thread. The worker
//! gives a JS function `(url, first, last) -> {status, headers, body}` (`first` is -1 for the whole
//! file; `headers` is `getAllResponseHeaders()`; `body` a `Uint8Array`) that throws when no answer
//! came. Every rule of the reading (merging, trying again, the refusals) is the one in
//! `owd_format::sectioned::http`, the same as the command line's.

use owd_format::sectioned::http::{Request, Response, Transport};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// The worker's request function.
pub struct JsTransport {
    send: js_sys::Function,
}

impl JsTransport {
    pub fn new(send: js_sys::Function) -> JsTransport {
        JsTransport { send }
    }
}

// SAFETY: as for `JsBlobSource`: the engine runs on one thread, inside one Web Worker; the bound asks
// for `Send + Sync` because native surfaces share a terrain between threads.
unsafe impl Send for JsTransport {}
unsafe impl Sync for JsTransport {}

/// `getAllResponseHeaders()` as `(name in lower case, value)` pairs.
pub fn parse_headers(all: &str) -> Vec<(String, String)> {
    all.lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect()
}

impl Transport for JsTransport {
    fn get(&self, req: &Request) -> Result<Response, String> {
        let (a, b) = req
            .range
            .map_or((-1.0, -1.0), |(a, b)| (a as f64, b as f64));
        // The browser's reason may hold the address with its token: it is never kept.
        let got = self
            .send
            .call3(
                &JsValue::NULL,
                &JsValue::from_str(req.url),
                &JsValue::from_f64(a),
                &JsValue::from_f64(b),
            )
            .map_err(|_| "no answer".to_string())?;
        let field = |k: &str| js_sys::Reflect::get(&got, &JsValue::from_str(k)).ok();
        let status = field("status").and_then(|v| v.as_f64()).unwrap_or(0.0) as u16;
        if status == 0 {
            return Err("no answer".into());
        }
        let headers = field("headers")
            .and_then(|v| v.as_string())
            .map(|h| parse_headers(&h))
            .unwrap_or_default();
        let body = field("body")
            .filter(|v| v.is_object())
            .map(|v| js_sys::Uint8Array::new(&v).to_vec())
            .unwrap_or_default();
        Ok(Response {
            status,
            headers,
            body,
        })
    }

    fn pause(&self, ms: u64) {
        let hook = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("owdPause"));
        if let Ok(f) = hook.and_then(|h| h.dyn_into::<js_sys::Function>()) {
            let _ = f.call1(&JsValue::NULL, &JsValue::from_f64(ms as f64));
        }
    }

    fn browser(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_headers_the_browser_gives_are_read_by_name() {
        let h = super::parse_headers("Content-Range: bytes 0-9/100\r\nETag: \"a:b\"\r\n");
        assert_eq!(h[0], ("content-range".into(), "bytes 0-9/100".into()));
        assert_eq!(h[1], ("etag".into(), "\"a:b\"".into()));
    }
}
