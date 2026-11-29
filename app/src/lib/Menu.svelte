<script lang="ts">
  import type { Snippet } from "svelte";

  // One menu of the menu bar (spec 0019): a button and the list it opens. The list stays in the page
  // while closed (hidden), so its items keep their state. Escape, a click outside or an item closes it.
  let {
    label,
    testid,
    title = "",
    align = "left",
    button = $bindable(),
    children,
  }: {
    label: string;
    testid: string;
    title?: string;
    /** Which edge of the button the list lines up with. */
    align?: "left" | "right";
    /** The menu's button: what takes the focus back when a panel it opened closes. */
    button?: HTMLButtonElement;
    children: Snippet;
  } = $props();

  let open = $state(false);
  let root: HTMLElement;

  function outside(e: PointerEvent) {
    if (open && !root.contains(e.target as Node)) open = false;
  }
  // Escape closes the open menu first, before anything else on the page takes it.
  function escape(e: KeyboardEvent) {
    if (!open || e.key !== "Escape") return;
    e.stopPropagation();
    e.preventDefault();
    open = false;
    button?.focus();
  }
  // An item closes the menu; a control in it (the theme's list) does not.
  function picked(e: MouseEvent) {
    if ((e.target as HTMLElement).closest("[role=menuitem], [role=menuitemcheckbox]")) open = false;
  }
</script>

<svelte:document onpointerdown={outside} />
<svelte:window onkeydowncapture={escape} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="menu" data-menu bind:this={root} onclick={picked}>
  <button bind:this={button} class:open data-menu-button data-testid={testid} aria-haspopup="menu" aria-expanded={open} {title} onclick={() => (open = !open)}>{label}</button>
  <div class="list {align}" role="menu" aria-label={label} hidden={!open}>
    {@render children()}
  </div>
</div>

<style>
  .menu { position: relative; flex: none; }
  .menu > button { border-color: transparent; background: transparent; }
  .menu > button:hover, .menu > button.open { background: var(--surface-2); border-color: var(--rule-strong); }
  .list { position: absolute; top: calc(100% + 4px); z-index: 20; min-width: 210px; display: flex; flex-direction: column; padding: var(--sp-1) 0; background: var(--paper); color: var(--ink); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius-lg, 4px); box-shadow: 0 4px 16px rgb(0 0 0 / 0.18); }
  .list[hidden] { display: none; }
  .list.left { left: 0; }
  .list.right { right: 0; }
  .list :global([role="menuitem"]), .list :global([role="menuitemcheckbox"]) { display: flex; gap: var(--sp-2); align-items: center; width: 100%; padding: 5px var(--sp-3); text-align: left; border: 0; border-radius: 0; background: transparent; white-space: nowrap; font-size: var(--fs-13); }
  .list :global([role="menuitem"]:hover:not(:disabled)), .list :global([role="menuitemcheckbox"]:hover:not(:disabled)) { background: var(--surface-2); }
  .list :global([role="menuitemcheckbox"])::before { content: ""; width: 1em; flex: none; }
  .list :global([role="menuitemcheckbox"][aria-checked="true"])::before { content: "✓"; font-weight: 700; }
  .list :global(.key) { margin-left: auto; padding-left: var(--sp-4, 16px); color: var(--ink-3); font-size: var(--fs-11); }
  .list :global(hr) { width: 100%; margin: var(--sp-1) 0; border: 0; border-top: var(--lw-thin) solid var(--rule); }
  .list :global(.line) { padding: 5px var(--sp-3); font-size: var(--fs-12); color: var(--ink-2); white-space: normal; max-width: 320px; }
</style>
