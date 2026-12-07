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
  import Button from './atoms/Button.svelte';
  import MaskTypeIcon from './atoms/MaskTypeIcon.svelte';
  import Dropdown from './Dropdown.svelte';
  import Slider from './Slider.svelte';
  import RetouchRow from './molecules/RetouchRow.svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { retouchSpecs, retouchTool, selectRetouch, setRetouchSetting, updateRetouchSetting } from './lib/retouch-tool-state.svelte.js';
  import { redEyeSpots, toCanvas, toDisplay } from './lib/retouch-source.js';
  import { detectRedEyes } from '../../features/manual-edit/api.js';
  import { ICONS } from '../../icons.js';
  import { t } from './lib/i18n.js';

  const spots = $derived($manualEditStore?.adjustments?.spots ?? []);
  const photoPath = $derived($manualEditStore?.photoPath);
  const variantId = $derived($manualEditStore?.activeVariantId);
  // As the display shows it, so its size reads as the brush's does.
  const selected = $derived.by(() => {
    const spot = spots.find((entry) => entry.id === retouchTool.activeId);
    return spot && retouchTool.frame ? toDisplay(spot, retouchTool.frame) : spot;
  });
  const current = $derived(selected ?? retouchTool);
  const isBrush = $derived(selected ? !!selected.stroke : retouchTool.shape === 'brush');

  let detection = 0;

  $effect(() => {
    photoPath;
    variantId;
    untrack(() => {
      selectRetouch(null);
      retouchTool.sourceAnchor = null;
      detection += 1;
      retouchTool.detecting = false;
      retouchTool.redEyeStatus = '';
    });
  });

  // Detected pupils become ordinary red-eye spots in one undo step. A reply for
  // another photo, variant, reload or geometry is dropped; spots edited in the
  // meantime are kept and only uncovered pupils are added.
  async function detect() {
    const state = manualEdit.getState();
    if (!state.adjustments || retouchTool.detecting) return;
    const token = ++detection;
    const transform = JSON.stringify(state.adjustments.transform);
    const session = { photoPath: state.photoPath, variantId: state.activeVariantId, baseline: state.baselineAdjustments };
    retouchTool.detecting = true;
    retouchTool.redEyeStatus = '';
    try {
      const found = await detectRedEyes(state.adjustments.transform);
      const now = manualEdit.getState();
      if (token !== detection || now.photoPath !== session.photoPath || now.activeVariantId !== session.variantId
        || now.baselineAdjustments !== session.baseline || JSON.stringify(now.adjustments?.transform) !== transform) return;
      const frame = retouchTool.frame;
      if (!frame) return;
      const current = now.adjustments.spots ?? [];
      // Detections come on the display; the spots are stored on the canvas.
      const added = redEyeSpots(current.map((spot) => toDisplay(spot, frame)), found, retouchTool.width, retouchTool.height,
        () => crypto.randomUUID()).map((spot) => toCanvas(spot, frame));
      if (!added.length) {
        retouchTool.redEyeStatus = 'none';
        return;
      }
      manualEdit.beginAdjustmentHistoryGesture('spots');
      manualEdit.setAdjustmentField('spots', [...current, ...added]);
      manualEdit.endAdjustmentHistoryGesture('spots');
      selectRetouch(added[0].id);
    } catch (error) {
      if (token !== detection) return;
      retouchTool.redEyeStatus = 'failed';
      console.warn('[retouch] red-eye detection failed', error);
    } finally {
      if (token === detection) retouchTool.detecting = false;
    }
  }

  function remove(id) {
    const index = spots.findIndex((spot) => spot.id === id);
    const next = spots.filter((spot) => spot.id !== id);
    manualEdit.setAdjustmentField('spots', next);
    if (retouchTool.activeId === id) selectRetouch(next[Math.min(index, next.length - 1)]?.id);
  }
</script>

<section class="retouch-panel" aria-label={t('manualEdit.retouch.title')}>
  <header>
    <span class="heading">{t('manualEdit.retouch.spots')} <strong>{spots.length}</strong></span>
    <Button size="sm" disabled={retouchTool.pending} onclick={() => selectRetouch(null)}>
      {@html ICONS.plus(14)}{t('manualEdit.retouch.new')}
    </Button>
  </header>
  {#if spots.length}
    <div class="spot-list" role="group" aria-label={t('manualEdit.retouch.spots')}>
      {#each spots as spot, index (spot.id)}
        <RetouchRow {spot} {index} active={selected?.id === spot.id}
          onselect={() => selectRetouch(spot.id)} ondelete={() => remove(spot.id)}
          onenabled={(enabled) => manualEdit.setAdjustmentField('spots', spots.map((entry) => entry.id === spot.id ? { ...entry, enabled } : entry))} />
      {/each}
    </div>
  {/if}
  <div class="editor">
    <span class="caption">{selected ? `${t('manualEdit.retouch.correction')} ${spots.findIndex((spot) => spot.id === selected.id) + 1}` : t('manualEdit.retouch.newSettings')}</span>
    <fieldset>
      <legend>{t('manualEdit.retouch.shape')}</legend>
      <div class="tools">
        {#each ['brush', 'spot'] as shape}
          <Button block size="sm" variant="ghost" selected={(isBrush ? 'brush' : 'spot') === shape}
            aria-pressed={(isBrush ? 'brush' : 'spot') === shape} onclick={() => { setRetouchSetting('shape', shape); selectRetouch(null); }}>
            <MaskTypeIcon type={shape === 'brush' ? 'Brush' : 'Radial'} />
            {t(`manualEdit.retouch.${shape}`)}
          </Button>
        {/each}
      </div>
    </fieldset>
    <fieldset>
      <legend>{t('manualEdit.retouch.mode')}</legend>
    <div class="tools modes">
      {#each ['remove', 'heal', 'clone', 'red_eye'] as mode}
        <Button block size="sm" variant="ghost" selected={current.mode === mode}
          aria-pressed={current.mode === mode} onclick={() => updateRetouchSetting('mode', mode)}>
          <span class="tool-icon" aria-hidden="true">{@html ICONS[mode === 'red_eye' ? 'redEye' : mode](16)}</span>
          {t(`manualEdit.retouch.${mode}`)}
        </Button>
      {/each}
    </div>
    </fieldset>
    {#if current.mode === 'red_eye'}
      <Button block size="sm" disabled={retouchTool.detecting || retouchTool.pending} onclick={detect}>
        <span class="tool-icon" aria-hidden="true">{@html ICONS.redEye(16)}</span>
        {t('manualEdit.retouch.detectRedEyes')}
      </Button>
    {/if}
    {#if current.mode === 'clone'}
      <Dropdown value={current.source_mode ?? 'independent'} onchange={(value) => updateRetouchSetting('source_mode', value)}
        spec={{ labelKey: 'manualEdit.retouch.sourceMode', options: ['independent', 'aligned', 'perspective'].map((value) => ({ value, labelKey: `manualEdit.retouch.${value}` })) }} />
    {/if}
    <div class="parameters">
      {#each retouchSpecs(current, isBrush) as spec (spec.labelKey)}
        <Slider variant="develop" density="spacious" {spec} />
      {/each}
    </div>
    <p class="hint" role="status">
      {#if retouchTool.pending}{t('manualEdit.retouch.findingSource')}
      {:else if retouchTool.detecting}{t('manualEdit.retouch.detectingRedEyes')}
      {:else if retouchTool.redEyeStatus === 'none'}{t('manualEdit.retouch.noRedEyes')}
      {:else if retouchTool.redEyeStatus === 'failed'}{t('manualEdit.retouch.redEyeFailed')}
      {:else if retouchTool.sourceError}{t('manualEdit.retouch.sourceFailed')}
      {:else if current.mode === 'red_eye'}{t('manualEdit.retouch.redEyeHint')}
      {:else if current.mode === 'remove'}{t('manualEdit.retouch.removeHint')}
      {:else if !selected}{t(isBrush ? 'manualEdit.retouch.brushHint' : 'manualEdit.retouch.empty')}
      {:else if selected.source_mode === 'perspective'}{t('manualEdit.retouch.perspectiveHint')}
      {:else if isBrush}{t('manualEdit.retouch.strokeHint')}
      {:else}{t('manualEdit.retouch.hint')}{/if}
    </p>
  </div>
</section>

<style>
  .retouch-panel { min-width: 0; }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--space-xs); padding: var(--space-sm); }
  .heading, .caption { font: 600 var(--fs-2xs) / 1.4 var(--mono); color: var(--text-muted); text-transform: uppercase; letter-spacing: var(--track-snug); }
  .heading strong { margin-left: var(--space-xs); color: var(--text); }
  .spot-list { border-top: 1px solid var(--border); max-height: 14rem; overflow-y: auto; }
  .editor { display: grid; gap: var(--space-sm); padding: var(--space-sm); border-top: 1px solid var(--border); }
  .tools { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2xs); }
  .tools.modes { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  fieldset { min-width: 0; margin: 0; padding: 0; border: 0; }
  legend { padding: 0 0 var(--space-xs); color: var(--text-muted); font: var(--fs-2xs) / 1.4 var(--mono); }
  .tool-icon { display: flex; flex-shrink: 0; }
  .parameters { display: grid; gap: var(--space-3xs); }
  .hint { margin: 0; padding-top: var(--space-xs); border-top: 1px solid var(--border); color: var(--text-muted); font: var(--fs-2xs) / 1.6 var(--mono); }
</style>
