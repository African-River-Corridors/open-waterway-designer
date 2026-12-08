#!/usr/bin/env bash
# Run the web smoke test: build the web app in test mode (it exposes a read-only hook the test uses),
# then drive headless Chrome against it. Needs the WebAssembly package (bash tools/build_web.sh), Chrome,
# and the CLI built in release mode (cargo build --release -p owd-cli).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -f wasm-pkg/owd_web_bg.wasm ] || { echo "e2e-web: no app/wasm-pkg (run bash tools/build_web.sh)" >&2; exit 1; }
target="${CARGO_TARGET_DIR:-$(cd .. && pwd)/target}"
export OWD_CLI="${OWD_CLI:-$target/release/owd}"
[ -x "$OWD_CLI" ] || { echo "e2e-web: no CLI at $OWD_CLI (cargo build --release -p owd-cli)" >&2; exit 1; }
npx vite build --config vite.web.config.ts --mode test --outDir dist-web-test
node --test --test-concurrency=1 e2e/host.test.mjs e2e/host-cancel.test.mjs e2e/words.test.mjs e2e/words-cancel.test.mjs e2e/steps.test.mjs e2e/steps-refine-wait.test.mjs e2e/sheet-list.test.mjs e2e/step7-actions.test.mjs e2e/results.test.mjs e2e/messages.test.mjs e2e/imagery.test.mjs e2e/layers.test.mjs e2e/legend.test.mjs e2e/terrain3d.test.mjs e2e/contours.test.mjs e2e/channel.test.mjs e2e/project.test.mjs e2e/structures.test.mjs e2e/features.test.mjs e2e/roads.test.mjs e2e/vessel.test.mjs e2e/structures-layer.test.mjs e2e/sea-charts.test.mjs
# Every browser test file starts Chrome through e2e/browser.mjs, which gives each Chrome a profile folder
# of its own and removes it. A Chrome started any other way gets chromedriver's scoped_dir folder, which on
# a Mac goes to the shared temp folder, where the count below cannot see it.
if direct="$(grep -l 'from "webdriverio"' e2e/web-*.test.mjs)"; then
  echo "e2e-web: start Chrome through e2e/browser.mjs, not webdriverio, in: $direct" >&2
  exit 1
fi
# Each browser test file runs with a temp folder of its own, so a Chrome profile folder it leaves behind
# is counted (another run's are not), and the run fails on one. The chromedriver download stays where it was.
export WEBDRIVER_CACHE_DIR="${WEBDRIVER_CACHE_DIR:-${TMPDIR:-/tmp}}"
web() {
  local tmp rc=0 left
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/owd-e2e-web.XXXXXX")"
  TMPDIR="$tmp" node --test "$@" || rc=$?
  left="$(find "$tmp" -maxdepth 1 \( -name 'org.chromium.Chromium.scoped_dir.*' -o -name 'owd-e2e-chrome-*' \))"
  # Name each folder left and the files in it, so a log says which Chrome left it and what wrote there.
  [ -z "$left" ] || {
    echo "e2e-web: ${*: -1} left $(echo "$left" | wc -l | tr -d ' ') Chrome profile folder(s) behind:" >&2
    while IFS= read -r dir; do
      echo "  $(basename "$dir"):" >&2
      (cd "$dir" && find . -mindepth 1 | sort | head -n 50 | sed 's/^/    /') >&2
    done <<<"$left"
  }
  rm -rf "$tmp"
  [ "$rc" = 0 ] || return "$rc"
  [ -z "$left" ] || return 1
}
web --test-timeout=120000 e2e/web-launch.test.mjs
web --test-timeout=300000 e2e/web-smoke.test.mjs
web --test-timeout=300000 e2e/web-project.test.mjs
web --test-timeout=300000 e2e/web-cancel.test.mjs
web --test-timeout=300000 e2e/web-imagery-panel.test.mjs
web --test-timeout=600000 e2e/web-menu.test.mjs
web --test-timeout=900000 e2e/web-steps.test.mjs
web --test-timeout=600000 e2e/web-step7.test.mjs
web --test-timeout=900000 e2e/web-results.test.mjs
web --test-timeout=300000 e2e/web-preview.test.mjs
web --test-timeout=600000 e2e/web-features.test.mjs
web --test-timeout=300000 e2e/web-river-following.test.mjs
web --test-timeout=600000 e2e/web-vessel.test.mjs
web --test-timeout=400000 e2e/web-structures.test.mjs
web --test-timeout=600000 e2e/web-3d-navigation.test.mjs
web --test-timeout=300000 e2e/web-sea-charts.test.mjs
web --test-timeout=600000 e2e/web-legend.test.mjs
web --test-timeout=600000 e2e/web-remote.test.mjs
