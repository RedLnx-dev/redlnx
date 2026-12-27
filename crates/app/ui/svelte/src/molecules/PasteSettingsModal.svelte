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
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import Input from '../atoms/Input.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import ModalShell from './ModalShell.svelte';
  import ClipboardPicker from './ClipboardPicker.svelte';
  import { showToast } from '../../shared/toast.js';
  import { userMessage } from '../../shared/user-error.js';
  import {
    getClipboard,
    loadPasteGroups,
    loadPresetControls,
    pasteGroupKeys,
    pastes,
    savePasteGroups,
    savePresetControls,
    expandPasteSelection,
    subscribeClipboardHistory,
  } from '../../features/settings-clipboard.js';
  import { t } from '../lib/i18n.js';
  import {
    aiDenoisePrepareChoice,
    pastesAiDenoise,
    setAiDenoisePrepareChoice,
  } from '../lib/ai-denoise-prepare.js';

  // 'copy' asks what a fresh copy carries (and remembers it); 'paste' is the
  // options dialog of a paste; 'preset' names a preset and asks what it carries.
  let { open = false, mode = 'paste', targetCount = 1, busy = false, report = null, onconfirm, oncancel } =
    $props();

  const keys = pasteGroupKeys();
  let history = $state({ entries: [], controls: [], activeId: null });
  let selected = $state(new Set());
  let advanced = $state(false);
  let expanded = $state({});
  const panelId = $props.id();
  let search = $state('');
  let saving = $state(false);
  let presetName = $state('');
  let presetGroup = $state('');
  let loaded = '';
  const locked = $derived(busy || saving);
  const copying = $derived(mode === 'copy');
  const presetting = $derived(mode === 'preset');
  const title = $derived(t(presetting ? 'manualEdit.stylePacks.savePreset' : copying ? 'manualEdit.pasteSettings.copyTitle' : 'manualEdit.pasteSettings.title'));
  const ready = $derived(selected.size && (presetting ? presetName.trim() : !history.loading && history.activeId));
  const activeEntry = $derived(history.entries.find((entry) => entry.id === history.activeId));
  const sourceName = $derived(activeEntry?.name || basename(activeEntry?.sourcePath));
  const controls = $derived(history.controls.filter((control) => (presetting ? !control.photo_own : pastes(control.group, activeEntry?.adjustments))));
  const groups = $derived(keys.map((key) => ({ key, controls: controls.filter((control) => control.group === key) })).filter((group) => !(presetting || group.key === 'negative') || group.controls.length));
  const query = $derived(search.trim().toLocaleLowerCase());
  const visible = $derived(groups.map((group) => ({ ...group, visible: group.controls.filter((control) => !query || controlLabel(control).toLocaleLowerCase().includes(query) || t(`manualEdit.pasteSettings.groups.${group.key}`).toLocaleLowerCase().includes(query)) })).filter((group) => !advanced || group.visible.length));
  const columnKeys = [['negative', 'basic', 'toneCurve', 'geometry'], ['hsl', 'colorGrading', 'calibration'], ['detail', 'effects', 'lens', 'retouch', 'masks']];
  const columns = $derived(columnKeys.map((column) => column.map((key) => visible.find((group) => group.key === key)).filter(Boolean)).filter((column) => column.length));
  const pastingDenoise = $derived(mode === 'paste' && history.activeId && pastesAiDenoise(getClipboard()?.adjustments, [...selected]));
  let denoisePrepare = $state(aiDenoisePrepareChoice() ?? 'background');
  $effect(() => subscribeClipboardHistory((value) => (history = value)));
  // The strip and the library each keep a modal mounted; the choice is shared.
  $effect(() => {
    if (open) denoisePrepare = aiDenoisePrepareChoice() ?? 'background';
  });

  $effect(() => {
    const token = !open || !controls.length ? '' : presetting ? 'preset' : history.activeId;
    if (token !== loaded) {
      loaded = token;
      if (token) selected = new Set(presetting ? loadPresetControls(controls) : expandPasteSelection(loadPasteGroups(), controls));
    }
  });
  $effect(() => {
    if (open) presetName = presetGroup = '';
  });

  function controlLabel(control) { return t(`manualEdit.pasteSettings.controls.${control.label}`); }
  function toggleGroup(group, on) {
    const next = new Set(selected);
    for (const control of group.controls) { if (on) next.add(control.key); else next.delete(control.key); }
    selected = next;
  }

  function toggle(key, on) {
    const next = new Set(selected);
    if (on) next.add(key);
    else next.delete(key);
    selected = next;
  }

  async function confirm() {
    if (!ready || locked || report) return;
    saving = true;
    try {
      const selection = [...selected];
      if (presetting) {
        savePresetControls(selection);
        await onconfirm?.(selection, { name: presetName.trim(), group: presetGroup.trim() });
        return;
      }
      await savePasteGroups(selection, history.activeId);
      if (pastingDenoise) setAiDenoisePrepareChoice(denoisePrepare);
      await onconfirm?.(selection);
    } catch (error) { showToast(userMessage(error, t('manualEdit.pasteSettings.pasteFailed'), 'paste'), 'error'); }
    finally { saving = false; }
  }

  const failures = $derived(
    (report?.photos ?? []).filter((photo) => photo.outcome && typeof photo.outcome === 'object'),
  );

  function failureText(photo) {
    const outcome = photo.outcome;
    const name = basename(photo.photo);
    if (outcome.Failed) {
      console.warn('[paste] photo failed', photo.photo, outcome.Failed.error);
      return `${name}: ${t('manualEdit.pasteSettings.photoFailed')}`;
    }
    if (outcome.SkippedAbstain) {
      console.warn('[paste] photo skipped', photo.photo, outcome.SkippedAbstain.reason);
      return `${name}: ${t('manualEdit.pasteSettings.photoSkipped')}`;
    }
    return `${photo.photo}: ${t('manualEdit.pasteSettings.skippedStale')}`;
  }
</script>

<!-- Portalled: the photo menu that mounts one sits in the preview island,
     whose backdrop blur would otherwise pin this fixed overlay to the island's
     own box (a 48px grey strip instead of a dialog). -->
<ModalShell
  {open}
  usePortal
  overlayClass="paste-overlay"
  dialogClass="paste-modal"
  label={title}
  onclose={oncancel}
  onconfirm={confirm}
  closeOnBackdrop={!locked}
  closeOnEscape={!locked}
>
      <header>
        <div class="heading">
          <h1>{title}</h1>
          {#if copying}
            <span class="target">{t('manualEdit.pasteSettings.copyIntro', { name: sourceName })}</span>
          {:else if !presetting}
            <span class="target">{t(targetCount === 1 ? 'manualEdit.pasteSettings.onePhoto' : 'manualEdit.pasteSettings.photos', { count: targetCount })}</span>
          {/if}
        </div>
        <CloseButton label={t('common.close')} disabled={locked} onclick={() => oncancel?.()} />
      </header>

      {#if report}
        <div class="paste-recap">
          <p>
            {t('manualEdit.pasteSettings.recap', {
              applied: report.applied,
              failed: report.failed,
              skipped: report.skipped_stale + report.skipped_abstain,
            })}
          </p>
          {#if failures.length}
            <ul>
              {#each failures as photo}
                <li>{failureText(photo)}</li>
              {/each}
            </ul>
          {/if}
        </div>

      {:else}
        <div class="paste-tools">
          {#if presetting}
            <div class="preset-fields">
              <Input label={t('manualEdit.stylePacks.presetName')} bind:value={presetName} autofocus />
              <Input label={t('manualEdit.stylePacks.presetGroup')} bind:value={presetGroup} />
            </div>
          {:else}
            <ClipboardPicker disabled={locked} placement="bottom-start" />
          {/if}
          <div class="modes">
            <button type="button" class:active={!advanced} aria-pressed={!advanced} onclick={() => (advanced = false)}>{t('manualEdit.pasteSettings.basic')}</button>
            <button type="button" class:active={advanced} aria-pressed={advanced} onclick={() => (advanced = true)}>{t('manualEdit.pasteSettings.advanced')}</button>
          </div>
        </div>
        <div class="selection-tools">
          {#if advanced}<input class="form-input" type="search" bind:value={search} placeholder={t('manualEdit.pasteSettings.search')} aria-label={t('manualEdit.pasteSettings.search')} />{/if}
          <button type="button" disabled={locked} onclick={() => (selected = new Set(controls.map((control) => control.key)))}>{t('manualEdit.pasteSettings.all')}</button>
          <button type="button" disabled={locked} onclick={() => (selected = new Set())}>{t('manualEdit.pasteSettings.none')}</button>
        </div>
        <div class="paste-groups" class:advanced>
          {#each columns as column, index (index)}
            <div class="paste-column">
          {#each column as group (group.key)}
            {@const count = group.controls.filter((control) => selected.has(control.key)).length}
            {@const expansionKey = query ? `search:${query}:${group.key}` : group.key}
            {@const isExpanded = expanded[expansionKey] ?? !!query}
            <section class="paste-group">
              <div class="group-heading">
                <Checkbox checked={count === group.controls.length && count > 0} indeterminate={count > 0 && count < group.controls.length} disabled={locked} ariaLabel={t(`manualEdit.pasteSettings.groups.${group.key}`)} label={advanced ? '' : t(`manualEdit.pasteSettings.groups.${group.key}`)} onchange={(event) => toggleGroup(group, event.currentTarget.checked)} />
                {#if advanced}
                  <button type="button" class="group-toggle" aria-expanded={isExpanded} aria-controls={`${panelId}-${group.key}`} onclick={() => (expanded = { ...expanded, [expansionKey]: !isExpanded })}>
                    <span class="group-name">{t(`manualEdit.pasteSettings.groups.${group.key}`)}</span>
                    <span class="group-count">{count}/{group.controls.length}</span>
                    <span class="group-chevron" class:expanded={isExpanded}><MenuIcon name="chevron-right" size={13} /></span>
                  </button>
                {:else}<span class="group-count">{count}/{group.controls.length}</span>{/if}
              </div>
              {#if advanced && isExpanded}
                <div class="controls" id={`${panelId}-${group.key}`}>
                  {#each group.visible as control (control.key)}
                    <Checkbox checked={selected.has(control.key)} disabled={locked} label={controlLabel(control)} onchange={(event) => toggle(control.key, event.currentTarget.checked)} />
                  {/each}
                </div>
              {/if}
            </section>
          {/each}
            </div>
          {/each}
        </div>
        <footer>
          {#if pastingDenoise}
            <div class="modes denoise-prepare" role="group" aria-label={t('manualEdit.pasteSettings.aiDenoisePrepare')}>
              <span>{t('manualEdit.pasteSettings.aiDenoisePrepare')}</span>
              <button type="button" class:active={denoisePrepare === 'background'} aria-pressed={denoisePrepare === 'background'} disabled={locked} onclick={() => (denoisePrepare = 'background')}>{t('manualEdit.pasteSettings.aiDenoiseNow')}</button>
              <button type="button" class:active={denoisePrepare === 'open'} aria-pressed={denoisePrepare === 'open'} disabled={locked} onclick={() => (denoisePrepare = 'open')}>{t('manualEdit.pasteSettings.aiDenoiseOnOpen')}</button>
            </div>
          {/if}
          <Button variant="ghost" disabled={locked} onclick={() => oncancel?.()}>
            {t('manualEdit.pasteSettings.cancel')}
          </Button>
          <Button variant="primary" disabled={locked || !ready} onclick={confirm}>
            {#if locked}<Spinner size="1rem" />{:else}{presetting ? title : t(copying ? 'manualEdit.pasteSettings.copyConfirm' : 'manualEdit.pasteSettings.confirm')}{/if}
          </Button>
        </footer>
      {/if}
</ModalShell>

<style>
  :global(.paste-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-float);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }
  :global(.paste-modal) {
    width: min(72rem, 100%);
    max-height: 90dvh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    box-shadow: var(--brut-shadow);
    font-family: var(--mono);
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-md);
    border-bottom: 1px solid var(--border);
  }
  .heading {
    display: grid;
    gap: var(--space-3xs);
  }
  h1 {
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-md);
  }
  .target {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .paste-groups {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2xs) var(--space-sm);
    padding: var(--space-sm) var(--space-md);
    overflow-y: auto;
    min-height: 0;
    align-items: start;
  }
  .paste-column { display: grid; gap: var(--space-2xs); align-content: start; min-width: 0; }
  .paste-group { padding: var(--space-xs); border: 1px solid var(--border); border-radius: var(--radius); background: var(--bg-input); }
  .group-heading { display: flex; align-items: center; justify-content: space-between; gap: var(--space-xs); }
  .group-count { color: var(--text-muted); font-size: var(--fs-2xs); white-space: nowrap; }
  .group-toggle { display: flex; align-items: center; gap: var(--space-xs); flex: 1; min-width: 0; padding: 0; background: transparent; border: 0; color: var(--text-muted); text-align: left; cursor: pointer; }
  .group-name { flex: 1; font-size: var(--fs-xs); }
  .group-chevron { display: flex; flex: none; }
  .group-chevron.expanded { rotate: 90deg; }
  .controls { display: grid; gap: var(--space-2xs); padding: var(--space-xs) 0 0 var(--space-md); }
  .paste-tools, .selection-tools { display: flex; align-items: center; gap: var(--space-xs); padding: var(--space-xs) var(--space-md); flex: none; }
  .paste-tools { justify-content: space-between; }
  .preset-fields { display: grid; flex: 1; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-md); }
  .modes { display: flex; gap: var(--space-2xs); }
  .modes button, .selection-tools button { background: transparent; color: var(--text-muted); border: 1px solid var(--border); border-radius: var(--radius); padding: var(--space-2xs) var(--space-xs); cursor: pointer; }
  .modes button.active { color: var(--primary); border-color: var(--primary); }
  .denoise-prepare { align-items: center; margin-right: auto; color: var(--text-muted); font-size: var(--fs-xs); }
  .selection-tools input { flex: 1; min-width: 0; }
  @media (max-width: 960px) { .paste-groups { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  @media (max-width: 640px) { .paste-groups { grid-template-columns: 1fr; } .paste-tools { flex-wrap: wrap; } }
  .paste-recap {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-sm) var(--space-md);
  }
  .paste-recap p {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-sm);
  }
  .paste-recap ul {
    max-height: calc(var(--space-xl) * 5);
    margin: 0;
    padding: 0 0 0 var(--space-sm);
    overflow-y: auto;
    color: var(--error);
    font-size: var(--fs-xs);
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-md) var(--space-sm);
    border-top: 1px solid var(--border);
  }
</style>
