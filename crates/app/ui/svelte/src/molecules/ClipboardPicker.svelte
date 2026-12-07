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
  import { basename } from '../../shared/path.js';
  import { tick } from 'svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import ExportPhotoPreview from './ExportPhotoPreview.svelte';
  import { portal } from '../lib/portal.js';
  import { watchFloating } from '../lib/floating-layer.js';
  import { t } from '../lib/i18n.js';
  import { showToast } from '../../shared/toast.js';
  import { userMessage } from '../../shared/user-error.js';
  import { subscribeClipboardHistory, selectClipboard, updateClipboard, deleteClipboard } from '../../features/settings-clipboard.js';
  import { pasteSummaryText } from '../lib/status-echo.js';

  let { disabled = false, placement = 'top' } = $props();
  let history = $state({ entries: [], activeId: null, error: '', controls: [] });

  // "2 min ago" while the copy is fresh, the clock later today, the date after.
  function whenLabel(iso) {
    const at = new Date(iso);
    const age = (Date.now() - at.getTime()) / 60000;
    if (!Number.isFinite(age)) return '';
    if (age < 1) return t('manualEdit.clipboard.justNow');
    if (age < 60) return t('manualEdit.clipboard.minutesAgo', { count: Math.round(age) });
    if (age < 24 * 60) return at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    return at.toLocaleDateString([], { day: '2-digit', month: 'short' });
  }

  // The groups a copy carries: up to three by name, the rest counted.
  function carriesLabel(entry) {
    const summary = pasteSummaryText(entry.selection, history.controls);
    if (!summary.count) return t('manualEdit.clipboard.carriesNone');
    const shown = summary.labels.slice(0, 3).join(', ');
    return summary.count > 3 ? t('manualEdit.clipboard.carriesMore', { groups: shown, count: summary.count - 3 }) : shown;
  }
  let open = $state(false);
  let anchor = $state(null);
  let panel = $state(null);
  let pending = $state(false);
  let renameId = $state('');
  let name = $state('');
  const active = $derived(history.entries.find((entry) => entry.id === history.activeId));
  const pins = $derived(history.entries.filter((entry) => entry.slot).sort((a, b) => a.slot - b.slot));
  // One row per photo: copying the same frame again is a refresh, not a new
  // copy worth a line (the history keeps every entry; the list shows the latest).
  const recent = $derived.by(() => {
    const seen = new Set();
    return history.entries.filter((entry) => {
      if (entry.slot) return false;
      if (entry.id !== history.activeId && seen.has(entry.sourcePath)) return false;
      seen.add(entry.sourcePath);
      return true;
    });
  });
  $effect(() => subscribeClipboardHistory((value) => (history = value)));
  $effect(() => {
    if (!open || !anchor || !panel) return;
    return watchFloating(anchor, panel, placement);
  });
  $effect(() => {
    if (!open) return;
    void tick().then(() => { if (open) panel?.querySelector('button:not(:disabled)')?.focus(); });
    const outside = (event) => { if (!anchor?.contains(event.target) && !panel?.contains(event.target)) open = false; };
    const escape = (event) => {
      if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); open = false; anchor?.focus(); }
      if (event.key === 'Tab' && panel) {
        const buttons = [...panel.querySelectorAll('button:not(:disabled), input')];
        const first = buttons[0];
        const last = buttons.at(-1);
        if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
        else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
      }
    };
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('keydown', escape, true);
    return () => { document.removeEventListener('pointerdown', outside, true); document.removeEventListener('keydown', escape, true); };
  });
  $effect(() => { if (disabled) open = false; });
  async function act(operation) {
    if (pending || disabled) return;
    pending = true;
    try { await operation(); } catch (error) { showToast(userMessage(error, t('manualEdit.clipboard.failed'), 'clipboard'), 'error'); }
    finally { pending = false; }
  }
  function choose(id) { void act(() => selectClipboard(id)); open = false; anchor?.focus(); }
</script>

<div class="clipboard-picker">
  <button class="current" type="button" bind:this={anchor} disabled={disabled} aria-haspopup="dialog" aria-expanded={open} onclick={() => (open = !open)}>
    {#if active}<span class="thumb"><ExportPhotoPreview photo={active.sourcePath} /></span>{:else}<MenuIcon name="copy" size={14} />{/if}
    <span class="name">{active?.name || t('manualEdit.clipboard.none')}</span>
    <svg class="caret" viewBox="0 0 12 12" width="10" height="10" aria-hidden="true"><path d="m3 4.5 3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.4" /></svg>
    {#if active?.slot}<span class="slot">{active.slot}</span>{/if}
  </button>
</div>

{#if open}
  <div class="clipboard-library" bind:this={panel} use:portal role="dialog" tabindex="-1" aria-label={t('manualEdit.clipboard.copies')}>
    {#if history.error}<p role="alert">{t('manualEdit.clipboard.unreadable')}</p>{/if}
    {#if !history.entries.length}<p>{t('manualEdit.clipboard.empty')}</p>{/if}
    {#each [{ key: 'pinned', entries: pins }, { key: 'recent', entries: recent }] as section (section.key)}
      {#if section.entries.length}
        <div class="section-label">{t(`manualEdit.clipboard.${section.key}`)}</div>
        {#each section.entries as entry (entry.id)}
          <div class="entry" class:active={entry.id === history.activeId} aria-current={entry.id === history.activeId ? 'true' : undefined}>
            <button type="button" class="entry-select" disabled={pending} onclick={() => choose(entry.id)}>
              <span class="entry-thumb"><ExportPhotoPreview photo={entry.sourcePath} /></span>
              <span class="entry-copy">
                <b>{entry.name || basename(entry.sourcePath)}</b>
                <small class="entry-when">
                  {#if entry.id === history.activeId}<span class="entry-current">{t('manualEdit.clipboard.current')}</span>, {/if}{entry.slot ? `${t('manualEdit.clipboard.slot')} ${entry.slot}, ` : ''}{whenLabel(entry.createdAt)}
                </small>
                <small class="entry-carries">{carriesLabel(entry)}</small>
              </span>
            </button>
            <div class="entry-tools">
              <button type="button" class="icon" disabled={pending || (!entry.slot && pins.length >= 5)} aria-label={t(entry.slot ? 'manualEdit.clipboard.unpin' : 'manualEdit.clipboard.pin')} aria-pressed={!!entry.slot} onclick={() => act(() => updateClipboard(entry.id, { pinned: !entry.slot }))}><MenuIcon name="pin" size={14} /></button>
              <button type="button" class="icon" disabled={pending} aria-label={t('manualEdit.clipboard.rename')} onclick={() => { renameId = entry.id; name = entry.name; }}><MenuIcon name="rename" size={14} /></button>
              <button type="button" class="icon" disabled={pending} aria-label={t('manualEdit.clipboard.remove')} onclick={() => act(() => deleteClipboard(entry.id))}><MenuIcon name="remove" size={14} /></button>
            </div>
          </div>
          {#if renameId === entry.id}
            <form class="rename" onsubmit={(event) => { event.preventDefault(); void act(() => updateClipboard(entry.id, { name })); renameId = ''; }}>
              <input class="form-input" aria-label={t('manualEdit.clipboard.rename')} maxlength="80" bind:value={name} />
              <button type="submit" class="icon" aria-label={t('common.save')}><MenuIcon name="check" size={14} /></button>
            </form>
          {/if}
        {/each}
      {/if}
    {/each}
  </div>
{/if}

<style>
  .clipboard-picker { display: flex; align-items: center; gap: var(--space-3xs); min-width: 0; }
  button { color: var(--text-muted); cursor: pointer; }
  .current { display: flex; flex: 1 1 auto; align-items: center; gap: var(--space-2xs); max-width: var(--clipboard-width, 12rem); min-width: 0; padding: var(--space-3xs); border: 1px solid var(--border); border-radius: var(--radius); background: var(--bg-input); }
  .name { flex: 1 1 auto; min-width: 0; overflow: hidden; text-align: left; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-2xs); }
  .thumb { width: 2rem; height: 1.4rem; flex: none; }
  .slot { color: var(--primary); font-size: var(--fs-2xs); }
  .icon { display: grid; place-items: center; padding: var(--space-3xs); border: 0; background: transparent; }
  .caret { flex: none; }
  .clipboard-library { position: fixed; z-index: var(--z-float); width: min(28rem, calc(100vw - var(--space-lg))); max-height: 65dvh; overflow-y: auto; padding: var(--space-xs); border: 1px solid var(--border-light); border-radius: var(--radius); background: var(--bg-elevated); box-shadow: var(--brut-shadow); }
  .section-label { padding: var(--space-xs); color: var(--text-muted); font-size: var(--fs-2xs); text-transform: uppercase; }
  .entry { display: flex; align-items: center; gap: var(--space-2xs); padding-right: var(--space-2xs); border: 1px solid transparent; border-radius: var(--radius); }
  .entry + .entry { margin-top: var(--space-3xs); }
  .entry:hover { background: var(--bg-subtle); }
  .entry.active { border-color: var(--primary-border); background: var(--bg-subtle); }
  .entry-select { display: flex; gap: var(--space-xs); align-items: center; min-width: 0; flex: 1; padding: var(--space-2xs); border: 0; background: transparent; text-align: left; }
  .entry-thumb { width: 3.5rem; height: 2.5rem; flex: none; }
  .entry-copy { display: grid; gap: var(--space-3xs); flex: 1; min-width: 0; }
  .entry-copy b { color: var(--text-bright); font-size: var(--fs-xs); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .entry-copy small, p { font-size: var(--fs-2xs); color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .entry-carries { color: var(--text); }
  .entry-current { color: var(--primary); font: 700 var(--fs-3xs) / 1 var(--mono); letter-spacing: var(--track-wide); text-transform: uppercase; }
  .entry-tools { display: flex; flex: none; align-items: center; gap: var(--space-3xs); opacity: 0.65; transition: opacity var(--dur-fast) var(--ease-hover); }
  .entry:hover .entry-tools, .entry:focus-within .entry-tools, .entry.active .entry-tools { opacity: 1; }
  .icon:hover:enabled, .icon:focus-visible { color: var(--text-bright); outline: none; }
  .icon[aria-pressed='true'] { color: var(--primary); }
  .rename { display: flex; gap: var(--space-xs); padding: var(--space-xs); }
  .rename input { min-width: 0; flex: 1; }
</style>
