<script lang="ts">
  // Open a project from a web address: the address of a project folder, or of its
  // owd-project.json, on a public or CDN address or a bucket with a shared-access token. Read only:
  // nothing is ever sent to it.
  let {
    busy,
    onOpen,
    onClose,
  }: {
    busy: boolean;
    /** Open the project at this address; `remember` keeps it, token and all, in this browser. */
    onOpen: (address: string, remember: boolean) => void;
    onClose: () => void;
  } = $props();

  let address = $state("");
  let remember = $state(false);
  let input = $state<HTMLInputElement | undefined>();
  $effect(() => input?.focus());
  const ready = $derived(/^https?:\/\//i.test(address.trim()));
</script>

<div class="veil">
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Open a project from a web address" tabindex="-1" data-testid="web-project-dialog" onkeydown={(e) => e.key === "Escape" && onClose()}>
    <h3>Open a project from a web address</h3>
    <p>Paste the address of the project folder, or of its <code>owd-project.json</code>. OWD reads the design, then reads the DEM a part at a time as you work: it is never downloaded whole.</p>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        if (ready) onOpen(address.trim(), remember);
      }}
    >
      <input bind:this={input} bind:value={address} type="url" autocomplete="off" spellcheck="false" placeholder="https://…/project-folder/" aria-label="Project address" data-testid="web-project-address" />
      <label class="remember">
        <input type="checkbox" bind:checked={remember} data-testid="web-project-remember" />
        Remember on this computer. An address with a token (the part after <code>?</code>) is kept in this browser only if you tick this; otherwise the token is forgotten when you close the page.
      </label>
      <p class="note">Read only: Save makes a copy on this computer, and exports go to this computer. Nothing is sent to the address.</p>
      <p class="buttons">
        <button class="primary" type="submit" disabled={busy || !ready} data-testid="web-project-open">Open</button>
        <button type="button" onclick={onClose} data-testid="web-project-cancel">Cancel</button>
      </p>
    </form>
  </div>
</div>

<style>
  .veil { position: fixed; inset: 0; z-index: 40; display: flex; align-items: center; justify-content: center; background: color-mix(in srgb, var(--ink) 35%, transparent); }
  .dialog { background: var(--paper); color: var(--ink); border: var(--lw-thin) solid var(--ink); padding: var(--sp-4); max-width: 560px; width: calc(100% - 2 * var(--sp-4)); font-size: var(--fs-13); }
  h3 { margin: 0 0 var(--sp-2); }
  p { margin: 0 0 var(--sp-2); }
  input[type="url"] { width: 100%; box-sizing: border-box; margin-bottom: var(--sp-2); font-size: var(--fs-13); }
  .remember { display: flex; gap: var(--sp-2); align-items: flex-start; margin-bottom: var(--sp-2); font-size: var(--fs-12); }
  .note { font-size: var(--fs-12); color: var(--ink-3); }
  .buttons { display: flex; gap: var(--sp-2); justify-content: flex-end; margin: 0; }
</style>
