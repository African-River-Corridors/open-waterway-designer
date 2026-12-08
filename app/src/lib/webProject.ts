// A project read over the web, as the page reaches it: the address in the page's own address
// (`?project=`), and a file read whole with progress. Which addresses are allowed, what each file's
// address is, and the words of every refusal are the engine's (`owd_format::remote` and
// `owd_format::sectioned::http`), never decided here.
//
// Written so that Node can run it without a build (type stripping): no parameter properties, no enums.

/** One file of a web project: its path from the folder, its address (it may carry a token: kept in
 * memory only, never shown), and its address as shown (no token). */
export interface WebFile {
  path: string;
  url: string;
  shown: string;
}

/** What the engine made of a project's address and its owd-project.json (`remote_project`). */
export interface WebPlan {
  /** The folder's address, without its token, ending in `/`. */
  shown: string;
  host: string;
  /** Every host the project reads from: the folder's, and those of its `files` map. */
  hosts: string[];
  /** Whether the address carries a query string (a token). */
  token: boolean;
  project_file: string;
  title: string | null;
  design: WebFile | null;
  dem: WebFile | null;
  items: { key: string; label: string; path: string | null; url?: string; shown?: string }[];
}

/** The project address given in the page's own query string as `project=…`, or null. The address
 * may be encoded (`https%3A%2F%2F…`) or not: unencoded, its own query string (a token, with `&`
 * in it) runs to the end of the page's query, so `project=` is read to the end. */
export function pageAddress(search: string): string | null {
  const q = search.startsWith("?") ? search.slice(1) : search;
  const at = q.split("&").findIndex((p) => p.startsWith("project="));
  if (at < 0) return null;
  const raw = q.split("&").slice(at).join("&").slice("project=".length);
  if (!raw) return null;
  // Encoded: one parameter, decoded; any later page parameters are not part of it.
  if (/^https?%3A/i.test(raw)) {
    try {
      return decodeURIComponent(raw.split("&")[0]);
    } catch {
      return null;
    }
  }
  return raw;
}

/** The body of an answer, read in pieces so a large one (a design of tens of megabytes) can say how
 * far it is. `total` is the size the server gave, or null when it was compressed on the way (gzip,
 * brotli: the browser unpacks it, and the sizes differ). */
export async function readBody(r: Response, onProgress?: (done: number, total: number | null) => void): Promise<Uint8Array> {
  const encoded = (r.headers.get("content-encoding") ?? "identity") !== "identity";
  const length = Number(r.headers.get("content-length") ?? "");
  const total = !encoded && Number.isFinite(length) && length > 0 ? length : null;
  if (!r.body) return new Uint8Array(await r.arrayBuffer());
  const parts: Uint8Array[] = [];
  let done = 0;
  const reader = r.body.getReader();
  for (;;) {
    const { done: end, value } = await reader.read();
    if (end) break;
    parts.push(value);
    done += value.length;
    onProgress?.(done, total);
  }
  const out = new Uint8Array(done);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}
