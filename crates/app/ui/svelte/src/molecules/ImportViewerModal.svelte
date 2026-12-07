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
  import { untrack } from 'svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import ViewerStage from './ViewerStage.svelte';
  import LibraryGradingPicker from './LibraryGradingPicker.svelte';
  import { portal } from '../lib/portal.js';
  import { ViewerZoom } from '../lib/library/viewer-zoom.svelte.js';
  import {
    formatShortcut,
    listActions,
    registerShortcutHandler,
    subscribeShortcuts,
  } from '../lib/shortcut-bridge.js';
  import { PreviewPurpose, loadPhotoPreviews, t } from '../lib/library-bridge.js';

  let {
    open = false,
    items = [],
    index = 0,
    flag = 'none',
    grading = {},
    ongrading,
    placeholderFor = () => null,
    onclose,
    onnavigate,
    onflag,
  } = $props();

  const FLAGS = [
    ['pick', 'pick', 'catalog.gradingPick', 'cull.pick'],
    ['reject', 'reject', 'catalog.gradingReject', 'cull.reject'],
  ];

  let bindings = $state(new Map());

  $effect(() =>
    subscribeShortcuts(() => {
      bindings = new Map(listActions({ includeHidden: true }).map((action) => [action.id, action.shortcut]));
    }),
  );

  const zoom = new ViewerZoom();
  let src = $state(null);
  let loading = $state(false);
  let errored = $state(false);
  let loadToken = 0;
  let loadedPath = null;

  const current = $derived(items[index] ?? null);
  const thumbSrc = $derived(current ? placeholderFor(current.path) : null);
  const extension = $derived(String(current?.name || '').split('.').pop() || '');

  async function load(item) {
    const token = ++loadToken;
    loading = true;
    errored = false;
    try {
      const [preview] = await loadPhotoPreviews([item.path], PreviewPurpose.Viewer);
      if (token !== loadToken) return;
      if (preview?.url) src = preview.url;
      else errored = true;
    } catch {
      if (token === loadToken) errored = true;
    } finally {
      if (token === loadToken) loading = false;
    }
  }

  function closeFromScrim(event) {
    if (event.target === event.currentTarget) onclose?.();
  }

  function step(delta) {
    const next = index + delta;
    if (next >= 0 && next < items.length) onnavigate?.(next);
  }

  $effect(() => {
    const path = current?.path;
    if (!open || !path) return;
    untrack(() => {
      if (loadedPath === path) return;
      loadedPath = path;
      zoom.reset();
      src = null;
      load(current);
    });
  });

  $effect(() => () => {
    loadToken += 1;
  });

  $effect(() =>
    untrack(() => {
      const visible = () => open && Boolean(current);
      const cleanups = [
        registerShortcutHandler('global.dismiss', { when: visible, run: () => onclose?.() }),
        registerShortcutHandler('cull.previous', {
          when: visible,
          enabled: () => index > 0,
          run: () => step(-1),
        }),
        registerShortcutHandler('cull.next', {
          when: visible,
          enabled: () => index < items.length - 1,
          run: () => step(1),
        }),
      ];
      return () => cleanups.forEach((cleanup) => cleanup());
    }),
  );
</script>

{#if open && current}
  <div class="scrim" role="presentation" use:portal onclick={closeFromScrim}>
    <div class="viewer" role="dialog" aria-modal="true" aria-label={current.name} data-shortcut-context="cull" tabindex="-1">
      <header>
        <div>
          <h2>{current.name}</h2>
          <p>{index + 1} / {items.length}</p>
        </div>
        <CloseButton label={t('common.close')} onclick={() => onclose?.()} />
      </header>

      <ViewerStage
        {zoom}
        src={src ?? thumbSrc}
        alt={current.name}
        preview={!src}
        placeholder={extension.toUpperCase()}
        {loading}
        {errored}
        canPrev={index > 0}
        canNext={index < items.length - 1}
        onretry={() => load(current)}
        onprev={() => step(-1)}
        onnext={() => step(1)}
      />

      <footer class="cull-bar">
        <LibraryGradingPicker kinds={['rating', 'color']} rating={grading.rating ?? 0} color={grading.colorLabel ?? 0} onchange={ongrading} />
        {#each FLAGS as [value, icon, labelKey, action] (value)}
          <button
            type="button"
            class="cull-flag {value}"
            class:active={flag === value}
            aria-pressed={flag === value}
            onclick={() => onflag?.(flag === value ? 'none' : value)}
          >
            <MenuIcon name={icon} size={14} />
            <span>{t(labelKey)}</span>
            <kbd>{formatShortcut(bindings.get(action))}</kbd>
          </button>
        {/each}
      </footer>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 3);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  .viewer {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    width: 100%;
    height: 100%;
    overflow: hidden;
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    font-family: var(--mono);
  }

  .viewer:focus {
    outline: none;
  }

  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-md);
    border-bottom: 1px solid var(--border);
  }

  header h2 {
    margin: 0;
    overflow: hidden;
    color: var(--text-bright);
    font-size: var(--fs-md);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  header p {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    margin: var(--space-3xs) 0 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .cull-bar {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-md);
    border-top: 1px solid var(--border);
    background: var(--bg-subtle);
  }

  .cull-flag {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
  }

  .cull-flag:hover,
  .cull-flag:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
    outline: none;
  }

  .cull-flag.active {
    color: var(--text-bright);
    border-color: var(--primary-border);
    background: var(--bg-input);
  }

  .cull-flag.pick.active {
    color: var(--primary);
  }

  .cull-flag.reject.active {
    color: var(--error);
    border-color: var(--error);
  }

  .cull-flag kbd {
    padding: 0 var(--space-3xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1.6 var(--mono);
  }
</style>
