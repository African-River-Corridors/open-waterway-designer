<script lang="ts">
  import { worstKind, type Message, type MessageKind } from "./messages";

  // The one message bar (spec 0020): one line under the menu bar. It shows the newest message, the
  // count and arrows to step through the rest, Dismiss and Dismiss all. A progress line shows while it
  // lasts and is not counted. With no message and no progress the bar is gone.
  let {
    messages,
    progress = null,
    onDismiss,
    onDismissAll,
  }: {
    /** Newest first. */
    messages: Message[];
    progress?: string | null;
    onDismiss: (m: Message) => void;
    onDismissAll: () => void;
  } = $props();

  const WORD: Record<MessageKind, string> = { error: "Error", warning: "Warning", note: "Note" };

  /** The place of the message showing in the list; a new message on top shows it. */
  let index = $state(0);
  let top: string | undefined;
  let open = $state(false);
  let shownKey: string | undefined;
  let at = $derived(Math.max(0, Math.min(index, messages.length - 1)));
  let showing = $derived(messages[at] ?? null);
  let colour = $derived(worstKind(messages));
  $effect(() => {
    const now = messages[0]?.key;
    if (now !== top) {
      top = now;
      index = 0;
    }
  });
  // A different message folds the one opened in full.
  $effect(() => {
    if (showing?.key !== shownKey) {
      shownKey = showing?.key;
      open = false;
    }
  });
</script>

{#if progress}
  <div class="bar" role="status" data-kind="progress" data-testid="message-bar">
    <span class="text plain" data-testid="project-progress">{progress}</span>
  </div>
{:else if showing}
  <div class="bar" role={colour === "error" ? "alert" : "status"} data-kind={colour} data-testid="message-bar">
    <span class="kind {showing.kind}" data-testid="message-kind">{WORD[showing.kind]}</span>
    <span class="holder" data-testid={showing.testid}>
      <button class="text" data-testid="message-text" aria-expanded={open} title={open ? "Fold the message" : "Show the whole message"} onclick={() => (open = !open)}>{showing.text}</button>
    </span>
    <span class="count" data-testid="message-count">{at + 1} of {messages.length}</span>
    <button class="step" data-testid="message-prev" aria-label="Newer message" title="Newer message" disabled={at === 0} onclick={() => (index = at - 1)}>‹</button>
    <button class="step" data-testid="message-next" aria-label="Older message" title="Older message" disabled={at >= messages.length - 1} onclick={() => (index = at + 1)}>›</button>
    <button data-testid="message-dismiss" onclick={() => onDismiss(showing)}>Dismiss</button>
    <button data-testid="message-dismiss-all" onclick={onDismissAll}>Dismiss all</button>
  </div>
  {#if open}
    <div class="full {showing.kind}" data-testid="message-full">
      <p>{showing.text}</p>
      {#if showing.details?.length}
        <ul>
          {#each showing.details as d}<li data-testid="{showing.testid}-note">{d}</li>{/each}
        </ul>
      {/if}
    </div>
  {/if}
{/if}

<style>
  .bar { display: flex; gap: var(--sp-2); align-items: center; height: 28px; box-sizing: border-box; padding: 0 var(--sp-3); font-size: var(--fs-13); border-bottom: var(--lw-thin) solid var(--rule); background: var(--surface); color: var(--ink-2); white-space: nowrap; }
  .bar[data-kind="error"] { background: var(--fail-soft); color: var(--fail); }
  .bar[data-kind="warning"] { background: var(--warn-soft); color: var(--warn); }
  .kind { flex: none; font-weight: 700; font-size: var(--fs-12); }
  .kind::before { display: inline-block; width: 1.2em; text-align: center; }
  .kind.error::before { content: "✕"; }
  .kind.warning::before { content: "!"; }
  .kind.note::before { content: "i"; font-style: italic; }
  .holder { flex: 1; min-width: 0; display: flex; }
  .text { display: block; min-width: 0; max-width: 100%; padding: 0; border: 0; background: none; color: inherit; font: inherit; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; cursor: pointer; }
  .text.plain { cursor: default; }
  .count { flex: none; font-size: var(--fs-12); font-variant-numeric: tabular-nums; }
  .bar button:not(.text) { flex: none; padding: 1px 8px; font-size: var(--fs-12); }
  .step { min-width: 24px; }
  .full { padding: var(--sp-2) var(--sp-3); font-size: var(--fs-13); border-bottom: var(--lw-thin) solid var(--rule); background: var(--surface); color: var(--ink-2); }
  .full.error { background: var(--fail-soft); color: var(--fail); }
  .full.warning { background: var(--warn-soft); color: var(--warn); }
  .full p { margin: 0; white-space: pre-wrap; }
  .full ul { margin: var(--sp-1) 0 0; padding-left: var(--sp-4, 16px); }
</style>
