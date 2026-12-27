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
  // The white balance row: eyedropper, preset select, the auto mode switch and
  // its wand. `presets` off leaves the select out where a row is too short.
  import Dropdown from '../Dropdown.svelte';
  import PickerRow from './PickerRow.svelte';
  import WbEyedropper from './WbEyedropper.svelte';
  import Button from '../atoms/Button.svelte';
  import AutoWbWand from '../atoms/AutoWbWand.svelte';
  import TabStrip from '../TabStrip.svelte';
  import { autoWhiteBalance } from '../../features/manual-edit/api.js';
  import { sceneLight } from '../lib/film-negative.svelte.js';
  import { requestWhiteBalance } from '../lib/wb-request.js';
  import { showToast } from '../../shared/toast.js';
  import { t } from '../lib/i18n.js';
  import { manualEdit, selectReadable } from '../lib/store-bridge.js';
  import { matchWbPreset, applyWbPreset, wbPresetOptions } from '../lib/wb-presets.js';

  let { presets = true } = $props();

  const WB_SPEC = {
    labelKey: 'manualEdit.basic.wb.label',
    options: wbPresetOptions().map((key) => ({ value: key, labelKey: `manualEdit.basic.wb.${key}` })),
  };
  const renderedSlice = selectReadable((state) => !sceneLight(state));
  const incrementalWbSlice = selectReadable((state) =>
    (state?.adjustments?.incremental_temperature ?? 0) !== 0 ||
    (state?.adjustments?.incremental_tint ?? 0) !== 0,
  );
  const lockedSlice = selectReadable((state) => !state?.adjustments || !!state.loading);
  const wbPresetSlice = selectReadable((state) =>
    matchWbPreset(state?.adjustments?.temperature, state?.adjustments?.tint),
  );
  const adjustmentsSlice = selectReadable((state) => state?.adjustments);
  const rendered = $derived($renderedSlice);
  const unsupportedIncrementalWb = $derived(rendered && $incrementalWbSlice);
  const wbPreset = $derived($wbPresetSlice);

  const AUTO_WB_MODE_KEY = 'redlnx.manualEdit.autoWbMode';
  let autoWbMode = $state(readAutoWbMode());
  let proSwitches = $state(0);
  const autoWbDisabled = $derived(rendered || !!autoWbBusy || $lockedSlice);
  const autoWbTabs = $derived([
    { key: 'auto', label: t('manualEdit.basic.wb.modeNormal'), disabled: rendered },
    { key: 'pro', label: t('manualEdit.basic.wb.modePro'), disabled: rendered },
  ]);

  function readAutoWbMode() {
    try {
      return localStorage.getItem(AUTO_WB_MODE_KEY) === 'pro' ? 'pro' : 'auto';
    } catch (_) {
      return 'auto';
    }
  }

  // Choosing the mode never runs a white balance: the wand button does.
  function selectAutoWbMode(mode) {
    if (mode === autoWbMode) return;
    autoWbMode = mode;
    if (mode === 'pro') proSwitches += 1;
    try {
      localStorage.setItem(AUTO_WB_MODE_KEY, mode);
    } catch (_) {
      // The mode still applies for this session.
    }
  }

  let autoWbBusy = $state(false);
  let wbFeedback = $state(null);
  let feedbackAdjustments = $state(null);
  const visibleFeedback = $derived(feedbackAdjustments === $adjustmentsSlice ? wbFeedback : null);
  const feedbackKey = $derived({
    fallback: 'fallbackHint',
    alreadyBalanced: 'balancedHint',
    unusable: 'unusableHint',
  }[visibleFeedback]);
  async function applyAutoWb(mode) {
    autoWbBusy = true;
    wbFeedback = null;
    try {
      const result = await requestWhiteBalance(manualEdit, (state) => autoWhiteBalance(state, mode));
      if (result) {
        feedbackAdjustments = manualEdit.getState().adjustments;
        wbFeedback = result.status;
      }
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      autoWbBusy = false;
    }
  }
</script>

<PickerRow busy={!!autoWbBusy} picker={rendered ? null : picker} field={presets ? field : null}>
  {#snippet actions()}
    <TabStrip tabs={autoWbTabs} active={autoWbMode} onselect={selectAutoWbMode} />
    <Button
      size="sm"
      disabled={autoWbDisabled}
      onclick={() => applyAutoWb(autoWbMode)}
      title={t('manualEdit.basic.wb.run')}
      aria-label={t('manualEdit.basic.wb.run')}
    >
      <AutoWbWand pro={autoWbMode === 'pro'} busy={!!autoWbBusy} celebrate={proSwitches} />
    </Button>
  {/snippet}
  {#if unsupportedIncrementalWb}
    <span class="me-wb-feedback" role="status">{t('manualEdit.unsupportedIncrementalWb')}</span>
  {/if}
  {#if feedbackKey}
    <span class="me-wb-feedback" role="status">
      {t(`manualEdit.basic.wb.${feedbackKey}`)}
    </span>
  {/if}
</PickerRow>

{#snippet picker()}<WbEyedropper />{/snippet}
{#snippet field()}
  <Dropdown spec={WB_SPEC} value={wbPreset} showLabel={false} onchange={(v) => applyWbPreset(manualEdit, v)} />
{/snippet}

<style>
  .me-wb-feedback {
    grid-column: 2 / -1;
    justify-self: end;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.25 var(--mono);
    text-align: right;
  }
</style>
