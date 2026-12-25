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
  import Button from './atoms/Button.svelte';
  import Input from './atoms/Input.svelte';
  import Tooltip from './atoms/Tooltip.svelte';
  import { t } from './lib/i18n.js';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { registerShortcutHandler } from './lib/shortcut-bridge.js';
  import { historyStepLabel, historyStepParts } from './lib/history-step-label.js';
  import { developHistory, nameDevelopVersion, labelDevelopVersion } from '../../features/manual-edit/api.js';
  import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';
  import { showToast } from '../../shared/toast.js';
  import { dragHeight, loadHeight } from './lib/height-drag.js';

  const HEIGHT_KEY = 'redlnx.manualEdit.history.height';
  const MIN_HEIGHT = 60;

  let { registerShortcuts = true, showActions = true } = $props();
  let list = $state(null);

  // The list keeps its default cap until dragged; the chosen cap persists.
  function applyStoredHeight(node) {
    const stored = loadHeight(HEIGHT_KEY, MIN_HEIGHT);
    if (stored) node.style.maxHeight = `${stored}px`;
  }

  function startResize(event) {
    if (!list) return;
    dragHeight(event, {
      key: HEIGHT_KEY,
      start: list.getBoundingClientRect().height,
      min: MIN_HEIGHT,
      apply: (height) => (list.style.maxHeight = `${height}px`),
    });
  }

  const canUndo = $derived($manualEditStore.undoDepth > 0);
  const canRedo = $derived($manualEditStore.redoDepth > 0);

  function format(value) {
    if (typeof value === 'boolean') return value ? 'on' : 'off';
    if (typeof value === 'string') return value.length > 12 ? '' : value;
    if (typeof value !== 'number' || !Number.isFinite(value)) return '';
    return String(Math.round(value * 100) / 100);
  }

  function readPath(source, key) {
    if (!source || !key) return undefined;
    return key.split('.').reduce((node, part) => (node == null ? undefined : node[part]), source);
  }

  function same(a, b) {
    return JSON.stringify(a) === JSON.stringify(b);
  }

  function writePath(source, key, value) {
    const [head, ...rest] = key.split('.');
    if (!rest.length) return { ...source, [head]: value };
    return { ...source, [head]: writePath(source?.[head] ?? {}, rest.join('.'), value) };
  }

  // Leaf paths that differ, not top-level keys: a save that moved one HSL band
  // differs at `hsl`, and a row saying HSL with no value is unreadable. Depth is
  // bounded because adjustments nest three levels at most.
  function changedPaths(next, previous, prefix = '', depth = 0) {
    if (!previous || depth > 3) return [];
    const keys = new Set([...Object.keys(next || {}), ...Object.keys(previous || {})]);
    const paths = [];
    for (const key of keys) {
      const a = next?.[key];
      const b = previous?.[key];
      if (same(a, b)) continue;
      const path = prefix ? `${prefix}.${key}` : key;
      const nested = a && b && typeof a === 'object' && typeof b === 'object' && !Array.isArray(a);
      if (nested) paths.push(...changedPaths(a, b, path, depth + 1));
      else paths.push(path);
    }
    return paths;
  }

  // Each save is a snapshot, so a save that moved five fields becomes five
  // transitions with the states between them rebuilt one field at a time: every
  // row is then the same kind of thing, whichever session wrote it.
  // A version changed outside RedLnx is one row; the photo stayed on its
  // RedLnx version, so the timeline goes back to it right after.
  function timelineFrom(steps, head) {
    const states = [];
    const keys = [];
    let running = null;
    for (const step of steps) {
      if (!running) {
        running = step.adjustments;
        states.push(running);
        continue;
      }
      if (step.source === 'external') {
        states.push(step.adjustments, running);
        keys.push('external', 'restored');
        continue;
      }
      for (const field of changedPaths(step.adjustments, running)) {
        running = writePath(running, field, readPath(step.adjustments, field));
        states.push(running);
        keys.push(field);
      }
    }
    if (!keys.length) return null;
    states[states.length - 1] = head;
    return { states, keys };
  }

  const rows = $derived.by(() => {
    const keys = $manualEditStore.historySteps || [];
    const values = $manualEditStore.historyValues || [];
    const cursor = $manualEditStore.historyIndex || 0;
    const list = [];
    for (let i = keys.length - 1; i >= 0; i -= 1) {
      const key = keys[i];
      list.push({
        id: `step-${i}`,
        index: i + 1,
        ...historyStepParts(key),
        field: ['adjustments', 'restored', 'external', 'auto'].includes(key) ? '' : key,
        from: format(values[i]?.previous),
        to: format(values[i]?.value),
        title: historyStepLabel(key),
        current: i + 1 === cursor,
        undone: i + 1 > cursor,
        before: i + 1 === $manualEditStore.historyBeforeIndex,
      });
    }
    return list;
  });

  function revert(entry) {
    manualEdit.dropHistoryStep(entry.index);
  }

  // The step the before/after view compares with; picking it again goes back
  // to the photo base.
  function useAsBefore(entry) {
    manualEdit.setBeforeFromHistory(entry.before ? null : entry.index);
  }

  // The named versions of the photo: the steps that carry a name of the
  // photographer's, not one an imported catalog gave them.
  let versions = $state.raw([]);
  let naming = $state(false);
  let renameId = $state(null);
  let versionName = $state('');
  let versionBusy = $state(false);
  // Copies keep their own develops. Earlier master versions stay available.
  const canName = $derived(Boolean($manualEditStore.adjustments) && !$manualEditStore.photoVariants?.length);

  const namedSteps = (steps) =>
    (steps || []).filter((step) => step.label && ['user', 'auto', 'external'].includes(step.source)).reverse();

  async function changeVersions(change) {
    if (versionBusy) return false;
    versionBusy = true;
    const { photoPath, baseAdjustments } = manualEdit.getState();
    try {
      await change(photoPath);
      if (opened !== baseAdjustments) return false;
      const steps = await developHistory();
      if (opened !== baseAdjustments) return false;
      versions = namedSteps(steps);
      return true;
    } catch (error) {
      showToast(String(error?.message ?? error), 'error');
      return false;
    } finally {
      versionBusy = false;
    }
  }

  function editName(version) {
    renameId = version?.step_id ?? null;
    versionName = version?.label ?? '';
    naming = true;
  }

  async function saveVersion(event) {
    event.preventDefault();
    const name = versionName.trim();
    if (!name) return;
    const saved = await changeVersions(async (photoPath) => {
      if (renameId) return labelDevelopVersion(renameId, name, photoPath);
      const { adjustments, baseAdjustments } = manualEdit.getState();
      await flushDevelopAutosave();
      if (opened === baseAdjustments) await nameDevelopVersion(name, adjustments, photoPath);
    });
    if (!saved) return;
    naming = false;
    versionName = '';
  }

  async function removeVersion({ step_id }) {
    const removed = await changeVersions((path) => labelDevelopVersion(step_id, null, path));
    if (!removed) return;
    if (renameId === step_id) naming = false;
    if ($manualEditStore.beforeVersionId === step_id) manualEdit.setBefore(null);
  }

  // One object per photo open (re-opening the same photo included). The effect
  // must not read the store itself: every store change would re-run it and
  // cancel the pending read.
  const opened = $derived($manualEditStore.baseAdjustments);

  $effect(() => {
    versions = [];
    naming = false;
    renameId = null;
    versionName = '';
    if (!opened) return;
    let live = true;
    developHistory()
      .then((steps) => {
        if (!live || !steps?.length) return;
        versions = namedSteps(steps);
        if ($manualEditStore.activeVariantId) return;
        const seed = timelineFrom(steps, $manualEditStore.adjustments);
        if (seed) manualEdit.seedHistory(seed.states, seed.keys);
      })
      .catch((error) => {
        if (live) showToast(String(error), 'error');
      });
    return () => {
      live = false;
    };
  });

  // Keyboard actions are never animated; the buttons keep the glide.
  $effect(() => {
    if (!registerShortcuts) return;
    const undo = registerShortcutHandler('develop.undo', {
      enabled: () => manualEdit.canUndo(),
      run: () => manualEdit.undo({ glide: false }),
    });
    const redo = registerShortcutHandler('develop.redo', {
      enabled: () => manualEdit.canRedo(),
      run: () => manualEdit.redo({ glide: false }),
    });
    return () => {
      undo();
      redo();
    };
  });
</script>

{#snippet cells(entry)}
  <span class="history-label">
    {#if entry.scope}<span class="history-scope">{entry.scope}</span>{/if}
    <span class="history-leaf">{entry.leaf}</span>
  </span>
  {#if entry.to}
    <span class="history-move">
      {#if entry.from}<span class="history-from">{entry.from}</span>{/if}
      <span class="history-to">{entry.to}</span>
    </span>
  {/if}
{/snippet}

{#snippet row(entry, action)}
  <li>
    <span class="history-gutter">
      {#if entry.field}
        <button
          type="button"
          class="history-revert"
          aria-label={t('manualEdit.history.revert')}
          title={t('manualEdit.history.revert')}
          onclick={() => revert(entry)}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M4 4l8 8M12 4l-8 8" />
          </svg>
        </button>
      {/if}
    </span>
    <button
      class="history-row"
      type="button"
      class:current={entry.current}
      class:undone={entry.undone}
      aria-current={entry.current ? 'step' : undefined}
      title={entry.title}
      onclick={action}
    >
      {@render cells(entry)}
    </button>
    <button
      type="button"
      class="history-before"
      class:active={entry.before}
      aria-pressed={entry.before}
      aria-label={t(entry.before ? 'manualEdit.history.beforeIsBase' : 'manualEdit.history.useAsBefore')}
      title={t(entry.before ? 'manualEdit.history.beforeIsBase' : 'manualEdit.history.useAsBefore')}
      onclick={() => useAsBefore(entry)}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M1.8 8s2.3-3.8 6.2-3.8S14.2 8 14.2 8 11.9 11.8 8 11.8 1.8 8 1.8 8Z" />
        <circle cx="8" cy="8" r="1.9" />
      </svg>
    </button>
  </li>
{/snippet}

<div class="history-controls">
  {#if !$manualEditStore.adjustments}
    <p class="history-empty">{t('manualEdit.history.empty')}</p>
  {:else}
    {#if naming && (canName || renameId)}
      <form class="version-form" onsubmit={saveVersion}>
        <Input
          bind:value={versionName}
          placeholder={t('manualEdit.history.versionName')}
          aria-label={t('manualEdit.history.versionName')}
          maxlength={80}
          disabled={versionBusy}
          autofocus
          onkeydown={(event) => event.key === 'Escape' && (naming = false)}
        />
        <Button type="submit" size="sm" disabled={versionBusy || !versionName.trim()}>
          {t('manualEdit.variants.save')}
        </Button>
      </form>
    {:else if canName}
      <button type="button" class="history-action save-version" disabled={versionBusy} onclick={() => editName()}>
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4 2.5h8v11L8 10.4 4 13.5Z" />
        </svg>
        {t('manualEdit.history.saveVersion')}
      </button>
    {/if}
    {#if versions.length}
      <ul class="history-list history-versions" aria-label={t('manualEdit.history.versions')}>
        {#each versions as version (version.step_id)}
          {@const before = $manualEditStore.beforeVersionId === version.step_id}
          <li>
            <span class="history-gutter">
              <button
                type="button"
                class="history-revert"
                disabled={versionBusy}
                aria-label={t('manualEdit.history.removeVersion')}
                title={t('manualEdit.history.removeVersion')}
                onclick={() => removeVersion(version)}
              >
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  <path d="M4 4l8 8M12 4l-8 8" />
                </svg>
              </button>
            </span>
            <button
              class="history-row"
              type="button"
              title={`${version.label}, ${new Date(version.occurred_at).toLocaleString()}`}
              onclick={() => manualEdit.setAdjustments(version.adjustments, { glide: true })}
            >
              <span class="version-name">{version.label}</span>
            </button>
            <button
              type="button"
              class="history-before"
              disabled={versionBusy}
              title={t('manualEdit.variants.rename')}
              aria-label={t('manualEdit.variants.rename')}
              onclick={() => editName(version)}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M10.5 2.5 13.5 5.5 5.5 13.5H2.5V10.5zM9 4 12 7" />
              </svg>
            </button>
            <button
              type="button"
              class="history-before"
              class:active={before}
              aria-pressed={before}
              aria-label={t(before ? 'manualEdit.history.beforeIsBase' : 'manualEdit.history.useAsBefore')}
              title={t(before ? 'manualEdit.history.beforeIsBase' : 'manualEdit.history.useAsBefore')}
              onclick={() => before ? manualEdit.setBefore(null) : manualEdit.setBefore(version.adjustments, version.step_id)}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M1.8 8s2.3-3.8 6.2-3.8S14.2 8 14.2 8 11.9 11.8 8 11.8 1.8 8 1.8 8Z" />
                <circle cx="8" cy="8" r="1.9" />
              </svg>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    <ol class="history-list" aria-label={t('manualEdit.history.steps')} bind:this={list} use:applyStoredHeight>
      {#each rows as entry (entry.id)}
        {@render row(entry, () => manualEdit.jumpToHistory(entry.index))}
      {/each}
    </ol>
    <div
      class="history-resize"
      role="separator"
      aria-orientation="horizontal"
      aria-label={t('manualEdit.history.resize')}
      onpointerdown={startResize}
    ></div>

  {/if}

  {#if showActions}
  <div class="history-actions">
    <Tooltip text={t('manualEdit.history.undo')} placement="top">
      <button
        type="button"
        class="history-action"
        disabled={!canUndo}
        aria-label={t('manualEdit.history.undo')}
        onclick={() => manualEdit.undo()}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M6 4 2.5 7.5 6 11M3 7.5h6a4 4 0 0 1 4 4" />
        </svg>
      </button>
    </Tooltip>
    <Tooltip text={t('manualEdit.history.redo')} placement="top">
      <button
        type="button"
        class="history-action"
        disabled={!canRedo}
        aria-label={t('manualEdit.history.redo')}
        onclick={() => manualEdit.redo()}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="m10 4 3.5 3.5L10 11m3-3.5H7a4 4 0 0 0-4 4" />
        </svg>
      </button>
    </Tooltip>
  </div>
  {/if}
</div>

<style>
  .history-controls {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    padding-block-end: var(--space-xs);
    padding-inline-end: var(--space-sm);
  }

  .history-empty {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .history-list li {
    display: grid;
    grid-template-columns: var(--space-md) minmax(0, 1fr) var(--space-md);
    align-items: center;
  }

  .history-before {
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    opacity: 0;
    transition:
      opacity var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-hover);
    cursor: pointer;
  }

  .history-list li:hover .history-before,
  .history-before:focus-visible,
  .history-before.active {
    opacity: 1;
  }

  .history-before:hover,
  .history-before:focus-visible,
  .history-before.active {
    color: var(--primary);
    outline: none;
  }

  .history-gutter {
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
  }

  .history-revert {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    opacity: 0;
    transform: scale(0.7);
    transition:
      opacity var(--dur-fast) var(--ease-out),
      transform var(--dur-press) var(--ease-out),
      color var(--dur-fast) var(--ease-hover);
    cursor: pointer;
  }

  .history-list li:hover .history-revert,
  .history-revert:focus-visible {
    opacity: 1;
    transform: scale(1);
  }

  .history-revert:hover,
  .history-revert:focus-visible {
    color: var(--error);
    outline: none;
  }

  .history-list {
    display: flex;
    max-height: calc(var(--space-xl) * 11);
    flex-direction: column;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  /* The versions sit above the steps, parted by a hairline. */
  .history-versions {
    max-height: calc(var(--space-xl) * 4);
    padding-bottom: var(--space-2xs);
    border-bottom: 1px solid var(--border);
  }

  .history-versions li {
    grid-template-columns: var(--space-md) minmax(0, 1fr) repeat(2, var(--space-md));
    background: var(--primary-bg);
    border-radius: var(--radius-sm);
  }
  .history-versions .history-before {
    opacity: 1;
  }
  .version-name {
    overflow: hidden;
    text-transform: none;
    color: var(--text-bright);
    font-weight: 700;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .version-form {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--space-2xs);
  }
  .version-form :global(.kit-field-input) {
    min-width: 0;
  }
  .history-action.save-version {
    gap: var(--space-2xs);
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1 var(--sans);
  }

  .history-resize {
    height: var(--space-2xs);
    border-bottom: 1px solid var(--border);
    cursor: row-resize;
    touch-action: none;
  }

  .history-resize:hover {
    border-color: var(--primary);
  }

  .history-row {
    display: grid;
    width: 100%;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: baseline;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.5 var(--mono);
    text-align: start;
    cursor: pointer;
  }

  .history-row:hover,
  .history-row:focus-visible {
    color: var(--text-bright);
    background: var(--bg-subtle);
    outline: none;
  }

  .history-label {
    display: flex;
    min-width: 0;
    align-items: baseline;
    gap: var(--space-3xs);
    text-transform: uppercase;
  }

  .history-scope {
    overflow: hidden;
    direction: rtl;
    opacity: 0.45;
    text-overflow: ellipsis;
    unicode-bidi: plaintext;
    white-space: nowrap;
  }

  .history-leaf {
    flex: none;
    white-space: nowrap;
  }

  .history-move {
    display: inline-flex;
    align-items: baseline;
    gap: var(--space-3xs);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .history-from {
    color: var(--text-muted);
    opacity: 0.55;
    text-decoration: line-through;
  }

  .history-to {
    color: var(--text);
  }

  .history-row.current {
    color: var(--text-bright);
    background: var(--bg-subtle);
    font-weight: 700;
  }

  .history-row.current .history-to {
    color: var(--text-bright);
  }

  .history-row.undone {
    opacity: 0.45;
  }

  .history-actions {
    display: flex;
    gap: var(--space-3xs);
  }

  .history-action {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: var(--space-lg);
    padding: var(--space-3xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--overlay-chip-text);
    cursor: pointer;
  }

  .history-action:hover:enabled,
  .history-action:focus-visible {
    color: var(--primary);
    border-color: var(--primary-border);
    background: var(--bg-subtle);
    outline: none;
  }

  .history-action:disabled {
    color: var(--text-muted);
    cursor: not-allowed;
    opacity: 0.55;
  }

  svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
