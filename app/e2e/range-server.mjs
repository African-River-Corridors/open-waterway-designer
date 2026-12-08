// A server on this machine that answers as an object store does, for the tests of a project read over
// the web: a folder served with byte ranges, ETag and Accept-Ranges, from its own origin (another
// port than the app's, so every request is cross-origin and the CORS rule is exercised). It can add a
// wait to every request, ask for a token, compress with gzip or brotli, and misbehave one way per path:
//
//   /files/<path>     the folder's file, as a store serves it (CORS as the docs' rule says)
//   /nocors/<path>    no CORS headers: the browser hides the answer from the page
//   /noexpose/<path>  CORS that allows the page but exposes no header (no Content-Range for it)
//   /norange/<path>   ignores Range and sends the whole file (200)
//   /expired/<path>   403, as a store does for an expired signature
//   /fail500/<path>   500, every time, as a server that is down does
//
// With OWD_RANGE_SERVER_IGNORE_RANGE=1 in the environment, every path ignores Range, as /norange/
// does: the red check of web-remote.test.mjs.
//
// With `token` set, every request must carry `tok=<token>` in its query, else 403. Every request is
// noted: method, path, query, range, status, bytes sent. Synthetic data only.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

/** The CORS rule of docs/remote-projects.md, as this server applies it. */
const cors = (origin) => ({
  "access-control-allow-origin": origin ?? "*",
  "access-control-allow-methods": "GET, HEAD",
  "access-control-allow-headers": "Range",
  "access-control-expose-headers": "Content-Range, Content-Length, Accept-Ranges, ETag",
  "access-control-max-age": "3000",
});

export function rangeServer(root, options = {}) {
  const state = { latency: options.latency ?? 0, token: options.token ?? null, seen: [], etagSuffix: "", compress: options.compress ?? null };
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, "http://x");
    const [, mode, ...rest] = url.pathname.split("/");
    const rel = decodeURIComponent(rest.join("/"));
    const note = { method: req.method, path: url.pathname, query: url.search, range: req.headers.range ?? null, origin: req.headers.origin ?? null, status: 0, bytes: 0 };
    state.seen.push(note);
    const done = (status, headers, body) => {
      note.status = status;
      note.bytes = body && req.method !== "HEAD" ? body.length : 0;
      const corsHeaders = mode === "nocors" ? {} : mode === "noexpose" ? { "access-control-allow-origin": "*", "access-control-allow-headers": "Range" } : cors(req.headers.origin);
      res.writeHead(status, { ...corsHeaders, ...headers });
      res.end(req.method === "HEAD" ? undefined : body);
    };
    setTimeout(() => {
      if (req.method === "OPTIONS") return done(204, {}, Buffer.alloc(0));
      if (req.method !== "GET" && req.method !== "HEAD") return done(405, {}, Buffer.from("read only"));
      if (state.token && !url.searchParams.getAll("tok").includes(state.token)) return done(403, { "content-type": "application/xml" }, Buffer.from("<Error><Code>AccessDenied</Code></Error>"));
      if (mode === "fail500") return done(500, { "content-type": "application/xml" }, Buffer.from("<Error><Code>InternalError</Code></Error>"));
      if (mode === "expired") return done(403, { "content-type": "application/xml" }, Buffer.from("<Error><Code>AccessDenied</Code><Message>Request has expired</Message></Error>"));
      const file = path.join(root, path.normalize(rel));
      if (rel.includes("..") || !fs.existsSync(file) || !fs.statSync(file).isFile()) return done(404, { "content-type": "application/xml" }, Buffer.from("<Error><Code>NoSuchKey</Code></Error>"));
      const st = fs.statSync(file);
      const len = st.size;
      const headers = { etag: `"${len.toString(16)}-${Math.floor(st.mtimeMs).toString(16)}${state.etagSuffix}"`, "accept-ranges": "bytes", "content-type": "application/octet-stream" };
      const m = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? "");
      if (m && mode !== "norange" && process.env.OWD_RANGE_SERVER_IGNORE_RANGE !== "1") {
        const a = Number(m[1]);
        const b = Math.min(m[2] === "" ? len - 1 : Number(m[2]), len - 1);
        if (a >= len) return done(416, { ...headers, "content-range": `bytes */${len}` }, Buffer.alloc(0));
        const fd = fs.openSync(file, "r");
        const body = Buffer.alloc(b - a + 1);
        fs.readSync(fd, body, 0, body.length, a);
        fs.closeSync(fd);
        return done(206, { ...headers, "content-range": `bytes ${a}-${b}/${len}`, "content-length": String(body.length) }, body);
      }
      let body = fs.readFileSync(file);
      const accepts = req.headers["accept-encoding"] ?? "";
      if (state.compress === "br" && accepts.includes("br")) {
        body = zlib.brotliCompressSync(body);
        headers["content-encoding"] = "br";
      } else if (state.compress === "gzip" && accepts.includes("gzip")) {
        body = zlib.gzipSync(body);
        headers["content-encoding"] = "gzip";
      }
      return done(200, { ...headers, "content-length": String(body.length) }, body);
    }, state.latency);
  });
  return new Promise((resolve) =>
    server.listen(0, "127.0.0.1", () => resolve({ server, state, origin: `http://127.0.0.1:${server.address().port}` })),
  );
}

/** A proxy every request of the browser goes through (Chrome's --proxy-server), noting each host it
 * asks for, so a test sees every request the page and its worker make, to any host. Plain http is
 * passed on; https (CONNECT) is noted and refused, so no test reaches the network. */
export function noteProxy() {
  const hosts = [];
  const server = http.createServer((req, res) => {
    let target;
    try {
      target = new URL(req.url);
    } catch {
      res.writeHead(400).end();
      return;
    }
    hosts.push({ host: target.host, method: req.method, path: target.pathname, query: target.search });
    const up = http.request({ host: target.hostname, port: target.port || 80, path: target.pathname + target.search, method: req.method, headers: req.headers }, (r) => {
      res.writeHead(r.statusCode ?? 502, r.headers);
      r.pipe(res);
    });
    up.on("error", () => res.writeHead(502).end());
    req.pipe(up);
  });
  server.on("connect", (req, socket) => {
    hosts.push({ host: req.url, method: "CONNECT", path: "", query: "" });
    socket.end("HTTP/1.1 403 Forbidden\r\n\r\n");
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve({ server, hosts, port: server.address().port })));
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const { origin } = await rangeServer(path.resolve(process.argv[2] ?? "."), { latency: Number(process.argv[3] ?? 0) });
  console.log(`serving at ${origin}/files/`);
}
