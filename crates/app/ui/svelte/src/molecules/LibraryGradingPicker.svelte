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
    GRADING_FLAGS,
    GRADING_RATINGS,
  } from '../lib/library/library-grading.js';

  // No zero option on any axis: none is the absence of a value, reached by
  // choosing the set one again.
  const AXES = [
    {
      kind: 'color',
      labelKey: 'catalog.gradingColors',
      options: GRADING_COLORS.filter((item) => item.value !== 0).map((item) => ({
        value: item.value,
        name: item.name,
        tone: item.token,
      })),
    },
    {
      kind: 'rating',
      labelKey: 'catalog.gradingRatings',
      options: GRADING_RATINGS.filter((value) => value !== 0).map((value) => ({ value, name: '', tone: null })),
    },
    {
      kind: 'flag',
      labelKey: 'catalog.gradingFlags',
      options: GRADING_FLAGS.filter((item) => item.value !== 0).map((item) => ({
        value: item.value,
        name: item.name,
        tone: null,
      })),
    },
  ];

  let activeClose = null;

  function claimOpen(close) {
    if (activeClose && activeClose !== close) activeClose();
    activeClose = close;
  }

  function releaseOpen(close) {
    if (activeClose === close) activeClose = null;
  }
</script>

<script>
  import GradingGlyph from '../atoms/GradingGlyph.svelte';
  import { t } from '../lib/library-bridge.js';
  import { portal } from '../lib/portal.js';
  import { watchFloating } from '../lib/floating-layer.js';
  import { menuReveal } from '../lib/menu-reveal.js';
  import {
    RATING_OPS,
    colorToken,
    formatRatingFilter,
    gradingChange,
    ratingBadgeText,
    ratingFacetsFor,
  } from '../lib/library/library-grading.js';

  const HOVER_OPEN_MS = 1000;

  let {
    rating = 0,
    ratingOp = 'gte',
    ratingSet = null,
    color = 0,
    flag = 0,
    busy = false,
    filter = false,
    activeKind = null,
    kinds = ['color', 'rating', 'flag'],
    onchange,
    onopenchange,
  } = $props();

  let openKind = $state(null);
  let anchorEl = $state(null);
  let panelEl = $state(null);
  let rootEl = $state(null);
  let hoverRating = $state(null);
  let localRatingOp = $state('gte');
  let hoverTimer = null;

  const openAxis = $derived(AXES.find((axis) => axis.kind === openKind) ?? null);
  const hasRatingFilter = $derived(ratingSet ?? Number(rating || 0) > 0);
  const shownRating = $derived(hoverRating ?? (filter && !hasRatingFilter ? 0 : Number(rating || 0)));

  function axisValue(kind) {
    if (kind === 'color') return Number(color || 0);
    if (kind === 'rating') return filter && !hasRatingFilter ? 0 : Number(rating || 0);
    return Number(flag || 0);
  }

  function axisSet(kind) {
    if (kind === 'rating' && filter) return hasRatingFilter;
    return axisValue(kind) !== 0;
  }

  function axisTone(kind) {
    return kind === 'color' ? colorToken(color) : null;
  }

  function optionLabel(kind, option) {
    if (filter) {
      if (kind === 'rating') {
        return formatRatingFilter(ratingFacetsFor(localRatingOp, option.value), t);
      }
      if (kind === 'color') return t('catalog.quickColor', { name: option.name });
      return t(option.value === 1 ? 'catalog.quickPick' : 'catalog.quickReject');
    }
    if (kind === 'color') return t('catalog.gradingColor', { name: option.name });
    if (kind === 'rating') return t('catalog.gradingRating', { stars: option.value });
    return t(`catalog.grading${option.name[0].toUpperCase()}${option.name.slice(1)}`);
  }

  function stopHoverTimer() {
    if (hoverTimer) clearTimeout(hoverTimer);
    hoverTimer = null;
  }

  function open(kind, element) {
    stopHoverTimer();
    if (busy) return;
    claimOpen(close);
    if (kind === 'rating' && filter) localRatingOp = ratingOp;
    openKind = kind;
    anchorEl = element;
    onopenchange?.(kind);
  }

  function close() {
    stopHoverTimer();
    releaseOpen(close);
    if (!openKind) return;
    openKind = null;
    anchorEl = null;
    hoverRating = null;
    onopenchange?.(null);
  }

  function toggle(kind, element) {
    if (openKind === kind) close();
    else open(kind, element);
  }

  function armHover(kind, element) {
    stopHoverTimer();
    if (openKind === kind || busy) return;
    hoverTimer = setTimeout(() => open(kind, element), HOVER_OPEN_MS);
  }

  function chooseRatingOp(op) {
    if (busy) return;
    localRatingOp = op;
    if (hasRatingFilter) {
      onchange?.({ kind: 'rating', value: Number(rating || 0), op });
    }
  }

  function choose(value) {
    if (!openKind || busy) return;
    if (filter && openKind === 'rating') {
      const same = hasRatingFilter && Number(rating || 0) === value && ratingOp === localRatingOp;
      const op = localRatingOp;
      close();
      onchange?.({ kind: 'rating', value: same ? null : value, op });
      return;
    }
    const change = gradingChange(openKind, axisValue(openKind) === value ? 0 : value);
    close();
    onchange?.(change);
  }

  $effect(() => {
    if (!openKind) return;
    const onDown = (event) => {
      if (rootEl?.contains(event.target) || panelEl?.contains(event.target)) return;
      close();
    };
    const onKey = (event) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      close();
    };
    document.addEventListener('pointerdown', onDown, true);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
    };
  });

  $effect(() => {
    if (!openKind || !anchorEl || !panelEl) return;
    return watchFloating(anchorEl, panelEl, 'top');
  });

  $effect(() => () => {
    stopHoverTimer();
    close();
  });
</script>

<div class="cell-grading" bind:this={rootEl} role="group" aria-label={t(filter ? 'catalog.quickFilters' : 'catalog.gradingPhoto')}>
  {#each AXES.filter((axis) => kinds.includes(axis.kind)) as axis (axis.kind)}
    <button
      type="button"
      class="cell-grading-chip"
      class:set={axisSet(axis.kind)}
      class:ink={activeKind === axis.kind}
      disabled={busy}
      aria-haspopup="menu"
      aria-expanded={openKind === axis.kind}
      aria-label={t(filter && axis.kind === 'rating' ? 'catalog.quickRatingFilter' : axis.labelKey)}
      onclick={(event) => {
        event.stopPropagation();
        toggle(axis.kind, event.currentTarget);
      }}
      onpointerenter={(event) => armHover(axis.kind, event.currentTarget)}
      onpointerleave={stopHoverTimer}
    >
      <GradingGlyph
        kind={axis.kind}
        value={axis.kind === 'rating' && filter ? (hasRatingFilter ? 1 : 0) : axisValue(axis.kind)}
        tone={axisTone(axis.kind)}
        size={11}
      />
      {#if axis.kind === 'rating' && (filter ? hasRatingFilter : Number(rating || 0) > 0)}
        <span>{filter ? ratingBadgeText(ratingOp, Number(rating || 0)) : rating}</span>
      {/if}
    </button>
  {/each}
</div>

{#if openAxis}
  <div
    class="cell-grading-menu"
    bind:this={panelEl}
    role="menu"
    aria-label={t(filter && openAxis.kind === 'rating' ? 'catalog.quickRatingFilter' : openAxis.labelKey)}
    use:portal
    in:menuReveal={{ offset: 6 }}
  >
    {#if filter && openAxis.kind === 'rating'}
      <span class="cell-grading-ops" role="group" aria-label={t('catalog.ratingOp')}>
        {#each RATING_OPS as op (op.key)}
          <button
            type="button"
            class="cell-grading-op"
            class:active={localRatingOp === op.key}
            aria-pressed={localRatingOp === op.key}
            title={t(op.labelKey)}
            aria-label={t(op.labelKey)}
            disabled={busy}
            onclick={(event) => {
              event.stopPropagation();
              chooseRatingOp(op.key);
            }}
          >{op.symbol}</button>
        {/each}
      </span>
      <span class="cell-grading-sep" aria-hidden="true"></span>
    {/if}
    {#each openAxis.options as option (option.value)}
      <button
        type="button"
        role="menuitem"
        class="cell-grading-option"
        class:active={axisSet(openAxis.kind) && axisValue(openAxis.kind) === option.value}
        disabled={busy}
        aria-label={optionLabel(openAxis.kind, option)}
        onclick={(event) => {
          event.stopPropagation();
          choose(option.value);
        }}
        onpointerenter={() => {
          if (openAxis?.kind === 'rating') hoverRating = option.value;
        }}
        onpointerleave={() => {
          if (openAxis?.kind === 'rating') hoverRating = null;
        }}
      >
        <GradingGlyph
          kind={openAxis.kind}
          value={openAxis.kind === 'rating' ? (option.value <= shownRating ? 1 : 0) : option.value}
          tone={option.tone}
          size={13}
        />
      </button>
    {/each}
  </div>
{/if}

<style>
  .cell-grading {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
  }

  .cell-grading-chip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-width: var(--space-lg);
    height: var(--space-lg);
    padding: 0 var(--space-3xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-pill);
    background: var(--overlay-chip-bg-soft);
    color: var(--overlay-chip-text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
    cursor: pointer;
  }

  .cell-grading-chip.set {
    color: var(--overlay-chip-text);
  }

  .cell-grading-chip.ink {
    border-color: var(--primary-border);
    background: var(--bg-input);
    color: var(--primary);
  }

  .cell-grading-chip:hover:not(:disabled),
  .cell-grading-chip[aria-expanded='true'] {
    border-color: var(--primary);
    color: var(--text-bright);
  }

  .cell-grading-chip:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .cell-grading-menu {
    position: fixed;
    top: 0;
    left: 0;
    z-index: var(--z-float);
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  .cell-grading-ops {
    display: inline-flex;
    align-items: center;
    gap: 0;
  }

  .cell-grading-op {
    display: grid;
    place-items: center;
    min-width: var(--space-md);
    height: var(--space-lg);
    padding: 0 var(--space-3xs);
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    cursor: pointer;
  }

  .cell-grading-op:hover:not(:disabled) {
    border-color: var(--border-light);
    color: var(--text-bright);
  }

  .cell-grading-op.active {
    border-color: var(--primary-border);
    background: var(--primary-bg);
    color: var(--primary);
  }

  .cell-grading-sep {
    width: 1px;
    height: var(--space-md);
    background: var(--border);
  }

  .cell-grading-option {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .cell-grading-option:hover:not(:disabled) {
    border-color: var(--border-light);
    background: var(--bg-subtle);
    color: var(--text-bright);
  }

  .cell-grading-option.active {
    border-color: var(--primary-border);
    color: var(--primary);
  }

  .cell-grading-option:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
