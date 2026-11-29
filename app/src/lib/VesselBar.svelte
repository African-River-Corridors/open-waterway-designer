<script lang="ts">
  // The Vessel control (spec 0024): a small bar at the bottom of the map. Play and Pause, a slider along the
  // design line's chainage, the chainage, and the speed. The vessel's place is the chainage of its middle,
  // from where its stern is at the start of the line to where its bow is at the end.
  import { onDestroy } from "svelte";
  import { chainageLabel } from "./channel";
  import { DEFAULT_SPEED, SPEEDS, VESSEL_KMH, metresPerSecond, speedLabel } from "./vessel";

  let {
    min,
    max,
    at,
    onMove,
    onClose,
  }: {
    /** The range of the vessel's place, in chainage. */
    min: number;
    max: number;
    /** The vessel's place now. */
    at: number;
    /** The vessel moved: by Play or by the slider. */
    onMove: (chainage: number) => void;
    onClose: () => void;
  } = $props();

  let playing = $state(false);
  let speed = $state<number>(DEFAULT_SPEED);
  let frame = 0;
  let last = 0;

  function step(now: number) {
    const dt = last ? (now - last) / 1000 : 0;
    last = now;
    const next = Math.min(at + metresPerSecond(speed) * dt, max);
    onMove(next);
    if (next >= max) {
      playing = false;
      return;
    }
    frame = requestAnimationFrame(step);
  }
  function play() {
    if (playing) {
      pause();
      return;
    }
    // At the end, Play starts again from the start.
    if (at >= max) onMove(min);
    playing = true;
    last = 0;
    frame = requestAnimationFrame(step);
  }
  function pause() {
    playing = false;
    cancelAnimationFrame(frame);
  }
  onDestroy(pause);
</script>

<div class="vessel-bar" data-testid="vessel-bar" role="group" aria-label="Vessel">
  <button class="play" data-testid="vessel-play" aria-pressed={playing} aria-label={playing ? "Pause" : "Play"} title={playing ? "Pause the vessel" : "Play: move the design vessel along the design line"} onclick={play}>{playing ? "⏸" : "▶"}</button>
  <input type="range" data-testid="vessel-slider" aria-label="Vessel chainage" {min} {max} step="any" value={at} oninput={(e) => onMove(Number(e.currentTarget.value))} />
  <span class="chainage" data-testid="vessel-chainage">{chainageLabel(at)}</span>
  <select data-testid="vessel-speed" aria-label="Speed" title="Speed: a multiple of {VESSEL_KMH} km/h" bind:value={speed}>
    {#each SPEEDS as k}<option value={k}>{speedLabel(k)}</option>{/each}
  </select>
  <button class="close" data-testid="vessel-close" aria-label="Close the vessel control" title="Close" onclick={() => (pause(), onClose())}>×</button>
</div>

<style>
  .vessel-bar { position: absolute; z-index: 3; left: calc(var(--steps-inset, 0px) + (100% - var(--steps-inset, 0px)) / 2); bottom: calc(var(--results-inset, 0px) + 36px); transform: translateX(-50%); width: min(560px, calc(100% - var(--steps-inset, 0px) - 120px)); display: flex; gap: var(--sp-2); align-items: center; padding: var(--sp-1) var(--sp-2); color: var(--ink); background: color-mix(in srgb, var(--surface) 90%, transparent); border: var(--lw-thin) solid var(--ink); border-radius: var(--radius-lg); font-size: var(--fs-12); }
  .play { width: 30px; padding: 1px 0; }
  input[type="range"] { flex: 1; min-width: 80px; accent-color: var(--ink); }
  .chainage { font-family: var(--font-mono); min-width: 7ch; text-align: right; }
  select { padding: 1px 4px; font-size: var(--fs-12); }
  .close { padding: 0 6px; }
</style>
