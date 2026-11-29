import { defineConfig, type Plugin } from "vite";
import { readFileSync } from "node:fs";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// The web build: static files for any static server. The page is served at /owd/app (the website build
// copies index.html to app.html) and its files live under /owd/app-files/ (a folder named "app" next to
// app.html would make GitHub Pages redirect /owd/app). Vite's base makes every URL in the built HTML and
// scripts an absolute /owd/app-files/... path, including the .wasm, the worker and the fonts.

const EXAMPLES = ["river-example.owd", "river-dem.tif"];
const example = (name: string) => readFileSync(new URL(`../examples/web/${name}`, import.meta.url));

/** The example the "Open the example" button loads, from examples/web, served under examples/: emitted
 * into the build, and served by the dev server (the preview), which would otherwise answer with the page. */
function exampleFiles(): Plugin {
  return {
    name: "owd-example-files",
    generateBundle() {
      for (const name of EXAMPLES) this.emitFile({ type: "asset", fileName: `examples/${name}`, source: example(name) });
    },
    configureServer(server) {
      const at = `${server.config.base}examples/`;
      server.middlewares.use((req, res, next) => {
        const url = (req.url ?? "").split("?")[0];
        if (!url.startsWith(at)) return next();
        const name = url.slice(at.length);
        if (!EXAMPLES.includes(name)) {
          res.statusCode = 404;
          res.end("not found");
          return;
        }
        res.setHeader("content-type", name.endsWith(".owd") ? "application/json" : "image/tiff");
        res.end(example(name));
      });
    },
  };
}

export default defineConfig({
  plugins: [svelte(), exampleFiles()],
  base: "/owd/app-files/",
  define: { __OWD_WEB__: true },
  worker: { format: "es" },
  build: { outDir: "dist-web", emptyOutDir: true, assetsInlineLimit: 0 },
  server: { fs: { allow: [".."] } },
});
