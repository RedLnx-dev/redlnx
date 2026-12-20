<!--
  RedLnx - 2026 - Read the manifesto : https://redlnx.dev
  Agpl3 - © Daniele Di Egidio


                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
       ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
         ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
            ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
           ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
           ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

     "The old world is dying, and the new world struggles to be born: now is the time of monsters."
     A. Gramsci

-->

<script module>
  import {
    GRADING_COLORS,
    GRADING_RATINGS,
    RATING_OPS,
    formatRatingFilter,
    nextRatingOp,
    ratingFacetsFor,
    ratingOpOf,
    ratingOpSymbol,
    ratingValueOf,
  } from '../lib/library/library-grading.js';

  const RATINGS = GRADING_RATINGS.filter((value) => value > 0);
  const COLORS = GRADING_COLORS.filter((color) => color.value > 0);
</script>

<script>
  import AlertMark from '../atoms/AlertMark.svelte';
  import GradingGlyph from '../atoms/GradingGlyph.svelte';
  import { t } from '../lib/library-bridge.js';
  import LibraryGradingPicker from './LibraryGradingPicker.svelte';

  let {
    value = {},
    ontoggle,
    onrating = null,
    onclear = null,
    canClear = false,
    showMissing = false,
    label = '',
    enabled = true,
    onenabledchange = null,
    wrap = false,
    compact = false,
  } = $props();

  let hoverStars = $state(0);
  let preferredOp = $state('gte');

  const activeRating = $derived(ratingValueOf(value));
  const activeOp = $derived(activeRating !== null ? ratingOpOf(value) : preferredOp);
  const activeOpMeta = $derived(RATING_OPS.find((item) => item.key === activeOp) ?? RATING_OPS[0]);
  const stars = $derived(hoverStars || (activeRating ?? 0));

  function applyRating(op, nextStars) {
    preferredOp = op;
    if (onrating) {
      onrating(op, nextStars);
      return;
    }
    if (nextStars == null) {
      if (value.rating_min !== undefined) ontoggle?.('rating_min', value.rating_min);
      if (value.rating_max !== undefined) ontoggle?.('rating_max', value.rating_max);
    } else {
      ontoggle?.('rating_min', nextStars);
    }
  }

  function cycleRatingOp() {
    const next = nextRatingOp(activeOp);
    preferredOp = next;
    if (activeRating !== null) applyRating(next, activeRating);
  }

  function pickStar(star) {
    applyRating(activeOp, activeRating === star ? null : star);
  }

  function changeCompactFilter(change) {
    if (change.kind === 'rating') {
      applyRating(change.op ?? activeOp, change.value);
      return;
    }
    const field = change.kind === 'color' ? 'color_label' : change.value === -1 ? 'reject' : 'pick';
    if (change.value === 0) {
      const fields = change.kind === 'flag' ? ['pick', 'reject'] : [field];
      for (const key of fields) {
        if (value[key] !== undefined) ontoggle?.(key, value[key]);
      }
    } else {
      ontoggle?.(field, change.kind === 'flag' ? true : change.value);
    }
  }
</script>

<div
  class="qf"
  class:is-off={!enabled}
  class:can-wrap={wrap}
  role="group"
  aria-label={label || t('catalog.quickFilters')}
>
  {#if onenabledchange}
    <button
      type="button"
      class="qf-switch"
      class:on={enabled}
      aria-pressed={enabled}
      onclick={() => onenabledchange(!enabled)}
    >
      <span class="qf-dot"></span>
      {label || t('catalog.quickFilters')}
    </button>
  {:else if label}
    <span class="qf-label">{label}</span>
  {/if}
  {#if showMissing}
    <button
      type="button"
      class="qf-chip"
      class:active={value.missing === true}
      aria-label={t('catalog.quickMissing')}
      aria-pressed={value.missing === true}
      onclick={() => ontoggle?.('missing', true)}
    >
      <AlertMark size={11} />
    </button>
  {/if}
  {#if compact}
    <span class="qf-compact">
      <LibraryGradingPicker
        filter
        rating={activeRating ?? 0}
        ratingOp={activeOp}
        ratingSet={activeRating !== null}
        color={value.color_label || 0}
        flag={value.pick ? 1 : value.reject ? -1 : 0}
        busy={!enabled}
        onchange={changeCompactFilter}
      />
    </span>
  {:else}
  <button
    type="button"
    class="qf-chip"
    class:active={value.pick === true}
    aria-label={t('catalog.quickPick')}
    aria-pressed={value.pick === true}
    onclick={() => ontoggle?.('pick', true)}
  >
    <GradingGlyph kind="flag" value={1} size={11} />
  </button>
  <button
    type="button"
    class="qf-chip"
    class:active={value.reject === true}
    aria-label={t('catalog.quickReject')}
    aria-pressed={value.reject === true}
    onclick={() => ontoggle?.('reject', true)}
  >
    <GradingGlyph kind="flag" value={-1} size={11} />
  </button>
  <span
    class="qf-stars"
    role="group"
    aria-label={t('catalog.quickRatingFilter')}
    onpointerleave={() => (hoverStars = 0)}
  >
    <button
      type="button"
      class="qf-op"
      class:active={activeRating !== null || activeOp !== 'gte'}
      title={t(activeOpMeta.labelKey)}
      aria-label={`${t('catalog.ratingOp')}: ${t(activeOpMeta.labelKey)}`}
      onclick={cycleRatingOp}
    >{ratingOpSymbol(activeOp)}</button>
    {#each RATINGS as star (star)}
      <button
        type="button"
        class="qf-star"
        class:active={stars >= star}
        aria-label={formatRatingFilter(ratingFacetsFor(activeOp, star), t)}
        aria-pressed={activeRating === star}
        onpointerenter={() => (hoverStars = star)}
        onclick={() => pickStar(star)}
      >
        <GradingGlyph kind="rating" value={stars >= star ? 1 : 0} size={11} />
      </button>
    {/each}
  </span>
  {#each COLORS as color (color.value)}
    <button
      type="button"
      class="qf-chip qf-color"
      class:active={value.color_label === color.value}
      aria-label={t('catalog.quickColor', { name: color.name })}
      aria-pressed={value.color_label === color.value}
      onclick={() => ontoggle?.('color_label', color.value)}
    >
      <span class="qf-swatch" style:background={color.token}></span>
    </button>
  {/each}
  {/if}
  {#if onclear && canClear}
    <button type="button" class="qf-chip qf-clear" onclick={onclear}>
      {t('catalog.quickClear')}
    </button>
  {/if}
</div>

<style>
  /* One row by default - the library dock has the width for it and a bar that
     breaks in two there just looks broken. The tray opts in, because docked to a
     side it is a column a few centimetres wide and a row that will not wrap
     loses its last chips off the edge. */
  .qf {
    display: flex;
    flex-wrap: nowrap;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .qf.can-wrap {
    flex-wrap: wrap;
  }

  .qf-compact {
    display: inline-flex;
    align-items: center;
  }

  /* Off dims the chips instead of hiding them: the set you built is the reason
     you will switch it back on, and a bar that empties itself looks broken. */
  .qf.is-off .qf-chip,
  .qf.is-off .qf-stars {
    opacity: 0.35;
    pointer-events: none;
  }

  .qf-switch {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    white-space: nowrap;
    cursor: pointer;
  }

  .qf-switch:hover,
  .qf-switch:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
    outline: none;
  }

  .qf-switch.on {
    color: var(--primary);
    border-color: var(--primary-border);
  }

  .qf-dot {
    display: block;
    width: 0.4rem;
    height: 0.4rem;
    border-radius: var(--radius-pill);
    background: var(--text-muted);
  }

  .qf-switch.on .qf-dot {
    background: var(--primary);
  }

  .qf-label {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    white-space: nowrap;
  }

  .qf-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid transparent;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    white-space: nowrap;
    cursor: pointer;
  }

  .qf-chip:hover:not(:disabled) {
    border-color: var(--border-light);
    color: var(--text-bright);
  }

  .qf-chip.active {
    border-color: var(--primary-border);
    background: var(--bg-input);
    color: var(--primary);
  }

  .qf-color {
    padding: var(--space-3xs);
  }

  .qf-stars {
    display: inline-flex;
    align-items: center;
  }

  .qf-op {
    display: grid;
    place-items: center;
    min-width: var(--space-md);
    height: var(--space-md);
    padding: 0 var(--space-3xs);
    margin-right: var(--space-3xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    cursor: pointer;
  }

  .qf-op:hover:not(:disabled) {
    border-color: var(--border-light);
    color: var(--text-bright);
  }

  .qf-op.active {
    border-color: var(--primary-border);
    background: var(--bg-input);
    color: var(--primary);
  }

  .qf-star {
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-lg);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .qf-star.active {
    color: var(--primary);
  }

  .qf-swatch {
    display: block;
    width: 0.7rem;
    height: 0.7rem;
    border-radius: var(--radius-pill);
  }

  .qf-clear {
    border-style: dashed;
    border-color: var(--border);
  }
</style>
