<script lang="ts">
  import markLight from "../assets/owd-mark.svg";
  import markDark from "../assets/owd-mark-reversed-clear.svg";

  // The start card (spec 0018): when no design is open, the ways to start, over the dimmed map. Each
  // choice runs the same action as its File menu item; the app closes the card once a design is open.
  let {
    canProject,
    lastProject = null,
    busy = false,
    onProject,
    onRiver,
    onExample,
    onReopen,
    onForget,
    onOpenFile,
    onClose,
  }: {
    /** The browser can open a folder (Chrome, Edge). */
    canProject: boolean;
    /** The project folder this browser remembers, if any. */
    lastProject?: { title: string; folder: string; web?: boolean } | null;
    busy?: boolean;
    onProject: () => void;
    onRiver: () => void;
    onExample: () => void;
    onReopen: () => void;
    onForget: () => void;
    onOpenFile: () => void;
    onClose: () => void;
  } = $props();
</script>

<div class="dim" data-testid="start-dim"></div>
<div class="card" role="dialog" aria-labelledby="start-title" data-testid="start-card">
  <header>
    <span class="brand"><img class="mark-light" src={markLight} alt="" /><img class="mark-dark" src={markDark} alt="" /></span>
    <h2 id="start-title" data-testid="start-title">Start a study</h2>
    <button class="close" data-testid="start-close" aria-label="Close the start card" title="Close (Escape)" onclick={onClose}>✕</button>
  </header>
  <ul>
    <li data-choice="project" data-testid="start-row-project">
      <button data-testid="start-open-project" disabled={!canProject || busy} onclick={onProject}>Open a project folder</button>
      <p>{canProject ? "A folder with owd-project.json, your design and its DEM. Nothing is uploaded." : "Chrome or Edge only: this browser cannot open a folder."}</p>
    </li>
    <li data-choice="river">
      <button data-testid="start-river" onclick={onRiver}>Start from a river</button>
      <p>Make a study's inputs from open data for a river reach.</p>
    </li>
    <li data-choice="example">
      <button data-testid="start-open-example" disabled={busy} onclick={onExample}>Open the example</button>
      <p>A short synthetic river with its DEM.</p>
    </li>
    {#if lastProject}
      <li data-choice="reopen" data-testid="reopen-row">
        <span class="pair">
          <button data-testid="reopen-project" disabled={busy || (!canProject && !lastProject.web)} onclick={onReopen}>Reopen {lastProject.title}</button>
          <button class="link" data-testid="reopen-forget" title="OWD will not offer this folder again" onclick={onForget}>Forget it</button>
        </span>
        <p>{lastProject.web ? `Your last project: ${lastProject.folder}, read over the web.` : `Your last project folder: ${lastProject.folder}/. Your browser will ask you to allow it again.`}</p>
      </li>
    {/if}
  </ul>
  <button class="link single" data-testid="start-open-file" disabled={busy} onclick={onOpenFile}>Or open a single design file</button>
</div>

<style>
  .dim { position: absolute; inset: 0; z-index: 5; background: color-mix(in srgb, var(--paper) 35%, transparent); pointer-events: none; }
  .card { position: absolute; z-index: 6; top: 50%; left: 50%; transform: translate(-50%, -50%); width: 420px; max-width: calc(100% - 24px); max-height: calc(100% - 24px); overflow: auto; padding: var(--sp-3) var(--sp-4) var(--sp-4); background: var(--paper); color: var(--ink); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius-lg, 4px); box-shadow: 0 8px 28px rgb(0 0 0 / 0.22); }
  header { display: flex; align-items: center; gap: var(--sp-2); margin-bottom: var(--sp-2); }
  .brand img { height: 24px; display: block; }
  .mark-dark { display: none !important; }
  h2 { flex: 1; margin: 0; font: 600 var(--fs-16, 16px) var(--font-ui); text-transform: none; letter-spacing: normal; }
  .close { padding: 1px 8px; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: var(--sp-3); }
  li button:not(.link) { width: 100%; text-align: left; font-weight: 600; }
  .pair { display: flex; gap: var(--sp-2); align-items: center; }
  .pair button:not(.link) { flex: 1; }
  p { margin: 2px 0 0; font-size: var(--fs-12); color: var(--ink-3); }
  .link { border: 0; background: none; padding: 0; color: var(--ink-2); text-decoration: underline; cursor: pointer; font-size: var(--fs-12); }
  .single { margin-top: var(--sp-3); }
  :global(:root[data-theme="dark"]) .mark-light { display: none !important; }
  :global(:root[data-theme="dark"]) .mark-dark { display: block !important; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .mark-light { display: none !important; }
    :global(:root:not([data-theme="light"])) .mark-dark { display: block !important; }
  }
</style>
