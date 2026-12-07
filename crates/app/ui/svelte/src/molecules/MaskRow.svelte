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

<script>
  import { on } from 'svelte/events';
  import MaskTypeIcon from '../atoms/MaskTypeIcon.svelte';
  import { maskData, maskId, maskKind, maskType } from '../lib/masks.js';
  import { t } from '../lib/i18n.js';
  import { maskContextMenu } from '../lib/mask-context-menu.js';

  let {
    mask, active, status, index, depth = 0, title = '', meta = '', topLevel = false, siblingIndex = 0,
    siblingCount = 1, dragging, dropTarget, onselect, onenabled,
    ondelete, onduplicate, onrename, onmove, onnavigate, oncombine, onupdate, onpointerstart, onpointermove,
    onpointerfinish, onpointercancel,
  } = $props();
  const type = $derived(maskType(mask));
  const data = $derived(maskData(mask));
  const kind = $derived(maskKind(mask));
  // The smart selection's state says something only until it is drawn.
  const pending = $derived(status && status !== 'ready');
  let editing = $state(false);
  let name = $state('');
  let selectButton = $state(null);

  function menu(event) {
    maskContextMenu(event, mask, {
      select: () => onselect?.(), rename: topLevel ? rename : null, update: (path, value) => onupdate?.(path, value),
      duplicate: () => onduplicate?.(), combine: (mode, type) => oncombine?.(mode, type), remove: () => ondelete?.(),
    });
  }

  function rename() {
    if (!topLevel) return;
    onselect?.();
    name = title;
    editing = true;
  }

  function rowContext(node) {
    return { destroy: on(node, 'contextmenu', menu) };
  }

  function finishName(save = true) {
    if (!editing) return;
    editing = false;
    const next = name.trim();
    if (save && next && next !== data.name) onrename?.(next);
  }

  function focusName(node) {
    node.focus();
    node.select();
  }

  function onKey(event) {
    if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) {
      menu(event);
    } else if (event.key === 'F2') {
      event.preventDefault();
      rename();
    } else if (event.altKey && ['ArrowUp', 'ArrowDown'].includes(event.key)) {
      event.preventDefault();
      onmove?.(event.key === 'ArrowUp' ? -1 : 1);
    } else if (['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) {
      event.preventDefault();
      onnavigate?.(event.key);
    }
  }
</script>

<!-- The whole row drags to reorder; a press that does not move selects. -->
<div
  class="mask-row" role="treeitem" tabindex="-1" aria-level={depth + 1} aria-selected={active}
  aria-posinset={siblingIndex + 1} aria-setsize={siblingCount}
  aria-expanded={type === 'Combined' ? true : undefined}
  aria-label={title}
  class:active class:disabled={!data.enabled} class:is-dragging={dragging} class:is-drop-target={dropTarget}
  use:rowContext
  onpointerdown={(event) => onpointerstart?.(index, event)}
  onpointermove={onpointermove} onpointerup={onpointerfinish} onpointercancel={onpointercancel}
>
  <button class="mask-eye" class:off={!data.enabled} type="button"
    aria-label={t(data.enabled ? 'manualEdit.masks.hideMask' : 'manualEdit.masks.showMask')}
    aria-pressed={!!data.enabled} onclick={() => onenabled?.(!data.enabled)}>
    <svg viewBox="0 0 18 18" aria-hidden="true">
      <path d="M2 9s3-4 7-4 7 4 7 4-3 4-7 4-7-4-7-4Z" /><circle cx="9" cy="9" r="2" />
      {#if !data.enabled}<path d="M3.5 14.5l11-11" />{/if}
    </svg>
  </button>
  <span class="mask-divider" aria-hidden="true"></span>
  <div class="mask-identity" style:--mask-indent={`calc(${depth} * var(--space-lg))`}>
    {#if editing}
      <input class="mask-name-input" bind:value={name} use:focusName
        aria-label={t('manualEdit.masks.name')} onblur={() => finishName()}
        onkeydown={(event) => {
          if (!['Enter', 'Escape'].includes(event.key)) return;
          event.preventDefault();
          event.stopPropagation();
          finishName(event.key === 'Enter');
          requestAnimationFrame(() => selectButton?.focus());
        }}
      />
    {:else}
      <button class="mask-main" type="button" bind:this={selectButton}
        data-mask-select={maskId(mask)} tabindex={active ? 0 : -1}
        aria-keyshortcuts={topLevel ? 'F2 Alt+ArrowUp Alt+ArrowDown' : 'Alt+ArrowUp Alt+ArrowDown'}
        onclick={() => onselect?.()} ondblclick={rename} onkeydown={onKey}
      >
        {#if type === 'Combined'}
          <svg class="group-icon" viewBox="0 0 18 18" aria-hidden="true"><path d="M3 4.5h12M3 9h12M3 13.5h12" /></svg>
        {:else}
          <MaskTypeIcon type={kind} />
        {/if}
        <span class="mask-name">{title}</span>
        {#if meta}<span class="mask-meta">{meta}</span>{/if}
      </button>
    {/if}
  </div>
  {#if pending}
    <span class="mask-status {status}" role="img"
      title={t('manualEdit.masks.aiStatus', { state: t(`manualEdit.masks.status.${status}`) })}
      aria-label={t('manualEdit.masks.aiStatus', { state: t(`manualEdit.masks.status.${status}`) })}></span>
  {/if}
  <button class="mask-menu" type="button"
    aria-label={t('manualEdit.masks.actions')} aria-haspopup="menu" onclick={menu}>
    <svg viewBox="0 0 18 18" aria-hidden="true"><circle cx="4" cy="9" r="1" /><circle cx="9" cy="9" r="1" /><circle cx="14" cy="9" r="1" /></svg>
  </button>
</div>

<style>
  .mask-row {
    display: grid;
    /* Eye on the left edge, toggled without reading the name. The depth
       indents what follows the divider. */
    grid-template-columns: var(--space-lg) 1px minmax(0, 1fr) auto var(--space-lg);
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-xl);
    padding: 0 var(--space-xs) 0 var(--space-2xs);
    border-bottom: 1px solid var(--border);
    color: var(--text-muted);
    touch-action: none;
    user-select: none;
  }
  .mask-row:hover { background: var(--bg-subtle); }
  .mask-row.active { background: var(--primary-bg); color: var(--text-bright); }
  .mask-row.is-dragging { opacity: 0.45; cursor: grabbing; }
  .mask-row.is-drop-target { outline: 1px solid var(--primary); outline-offset: -1px; }
  .mask-row.disabled .mask-identity { opacity: 0.55; }
  button { padding: 0; color: inherit; background: transparent; border: 0; cursor: pointer; }
  button:focus-visible, .mask-name-input:focus-visible { outline: none; background-image: var(--focus-line); background-position: left bottom; background-size: 100% 2px; background-repeat: no-repeat; }
  .mask-eye, .mask-menu { display: grid; place-items: center; min-height: var(--space-lg); }
  svg { width: var(--space-md); height: var(--space-md); fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
  .mask-divider { grid-column: 2; align-self: stretch; background: var(--border); }
  .mask-identity, .mask-main { display: flex; align-items: center; gap: var(--space-2xs); min-width: 0; }
  .mask-identity { grid-column: 3; padding-left: var(--mask-indent); }
  .mask-main { flex: 1; min-height: var(--space-xl); text-align: left; }
  .mask-main :global(.mask-type-icon) { flex-shrink: 0; }
  .group-icon { flex-shrink: 0; }
  .mask-name { flex-shrink: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font: 600 var(--fs-xs) / 1.3 var(--mono); }
  .mask-meta { flex-shrink: 2; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-muted); font: var(--fs-2xs) / 1.3 var(--mono); }
  .mask-name-input { width: 100%; min-width: 0; padding: var(--space-3xs); color: var(--text-bright); background: var(--bg-input); border: 1px solid var(--border-light); font: var(--fs-xs) / 1.3 var(--mono); }
  /* The smart selection while it is not drawn: being drawn, waiting, to draw again. */
  .mask-status { grid-column: 4; width: var(--space-2xs); height: var(--space-2xs); border-radius: var(--radius-pill); }
  /* Being drawn, it pulses as an animated image (styles/loops.css). */
  .mask-status.in-flight { background-position: center; background-repeat: no-repeat; background-size: 100% 100%; }
  .mask-status.not-started { background: transparent; box-shadow: inset 0 0 0 1px var(--text-muted); }
  .mask-status.failed,
  .mask-status.unavailable { background: var(--error); }
  .mask-eye { grid-column: 1; }
  .mask-eye:hover { color: var(--text-bright); }
  .mask-menu { grid-column: 5; opacity: 0; }
  .mask-row:hover .mask-menu, .mask-row:focus-within .mask-menu, .mask-row.active .mask-menu { opacity: 1; }
</style>
