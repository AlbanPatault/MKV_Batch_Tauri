<script lang="ts">
  // Guided tour: a bubble next to each highlighted element ([data-tour="..."]), skippable at any time.
  // The page stays usable underneath (only the bubble takes clicks).
  import { onMount } from "svelte";
  import { t } from "./i18n.svelte";
  import type { TourStep as Step } from "./api";

  let {
    steps,
    waiting = "",
    onfinish,
    onskip,
  }: {
    steps: Step[];
    /** Shown instead of "Next" on the last step when the tour goes on after something the user does */
    waiting?: string;
    onfinish: () => void;
    onskip: () => void;
  } = $props();

  let index = $state(0);
  let rect = $state<DOMRect | null>(null);
  let w = $state(window.innerWidth);
  let h = $state(window.innerHeight);

  $effect(() => {
    void steps;
    index = 0;
  });

  let step = $derived(steps[Math.min(index, steps.length - 1)]);
  let last = $derived(index >= steps.length - 1);

  function measure() {
    w = window.innerWidth;
    h = window.innerHeight;
    const el = step && document.querySelector(`[data-tour="${step.target}"]`);
    const r = el?.getBoundingClientRect();
    rect = r && r.width > 0 ? r : null;
  }

  onMount(() => {
    measure();
    // Layout moves (messages, panels): follow the element
    const timer = setInterval(measure, 250);
    window.addEventListener("resize", measure);
    return () => {
      clearInterval(timer);
      window.removeEventListener("resize", measure);
    };
  });
  $effect(() => {
    void index;
    void steps;
    measure();
  });

  const PAD = 6;
  const BW = 360;
  let below = $derived(!rect || rect.bottom + 200 < h);
  let left = $derived(rect ? Math.min(Math.max(rect.left, 16), w - BW - 16) : (w - BW) / 2);
  let top = $derived(!rect ? h / 2 - 90 : below ? rect.bottom + PAD + 10 : undefined);
  let bottom = $derived(rect && !below ? h - rect.top + PAD + 10 : undefined);
</script>

{#if step}
  {#if rect}
    <div class="hole" style="left: {rect.left - PAD}px; top: {rect.top - PAD}px; width: {rect.width + 2 * PAD}px; height: {rect.height + 2 * PAD}px"></div>
  {:else}
    <div class="dim"></div>
  {/if}
  <div class="bubble card" role="dialog" aria-label={step.title}
    style="left: {left}px; {top !== undefined ? `top: ${top}px` : ''}; {bottom !== undefined ? `bottom: ${bottom}px` : ''}">
    <div class="count">{t("{n} of {total}", { n: index + 1, total: steps.length })}</div>
    <div class="title">{step.title}</div>
    <div class="text">{step.text}</div>
    <div class="tbar">
      <button class="lnk" onclick={onskip}>{t("Skip the tour")}</button>
      <span style="flex: 1"></span>
      {#if index > 0}<button class="btn" onclick={() => index--}>{t("Back")}</button>{/if}
      {#if !last}
        <button class="btn pri" onclick={() => index++}>{t("Next")}</button>
      {:else if waiting}
        <span class="wait">{waiting}</span>
      {:else}
        <button class="btn pri" onclick={onfinish}>{t("Done")}</button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .hole { position: fixed; border-radius: 10px; box-shadow: 0 0 0 9999px rgba(0, 0, 0, 0.55); outline: 2px solid var(--acc); pointer-events: none; z-index: 30; transition: all 0.2s; }
  .dim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); pointer-events: none; z-index: 30; }
  .bubble { position: fixed; box-sizing: border-box; width: 360px; padding: 14px 16px; z-index: 31; display: flex; flex-direction: column; gap: 8px; box-shadow: 0 10px 30px rgba(0, 0, 0, 0.4); border: 1px solid var(--acc); }
  .count { font-size: 11px; color: var(--tx3); text-transform: uppercase; letter-spacing: 0.06em; }
  .title { font-weight: 600; font-size: 15px; }
  .text { font-size: 13px; color: var(--tx2); line-height: 1.5; }
  .tbar { display: flex; align-items: center; gap: 8px; margin-top: 4px; flex-wrap: wrap; }
  .wait { font-size: 12px; color: var(--acc); }
</style>
