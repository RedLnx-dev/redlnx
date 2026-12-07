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
  import SearchableCombobox from './molecules/SearchableCombobox.svelte';
  import { listLenses, setLensOverride } from '../../features/manual-edit/renderSession.js';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { t } from './lib/i18n.js';
  import { onMount } from 'svelte';
  import { matchesLensSearch } from './lib/lens-search.js';

  let lenses = $state([]);
  let error = $state(null);

  // The active override key, straight from the one store (null = auto-match).
  const overrideKey = $derived(
    $manualEditStore?.adjustments?.lens_corrections?.profile_override ?? null
  );
  const resolvedName = $derived($manualEditStore?.lensProfileName || '');
  // The automatic choice says where its corrections come from: the data the
  // lens wrote in the photo, the lens database, or both.
  const AUTO_SOURCE = {
    photo: 'manualEdit.lens.overrideAutoPhoto',
    database: 'manualEdit.lens.overrideAutoDatabase',
    photo_and_database: 'manualEdit.lens.overrideAutoPhotoAndDatabase',
  };
  // Under a manual choice the resolved name is that lens, not what the
  // automatic match would find.
  const autoOption = $derived(
    overrideKey
      ? { value: '', label: t('manualEdit.lens.overrideAuto') }
      : {
          value: '',
          label: resolvedName || t('manualEdit.lens.profileNone'),
          meta: t(AUTO_SOURCE[$manualEditStore?.lensProfileSource] || 'manualEdit.lens.overrideAuto'),
        },
  );

  const lensOptions = $derived([
    autoOption,
    ...lenses.map((l) => ({
      value: l.key,
      label: l.name,
      group: l.maker,
      meta: [l.key === overrideKey ? t('manualEdit.lens.overrideActiveLabel') : '', l.mounts?.join(', '), l.key.split('|').length === 4 ? t('manualEdit.lens.calibrationCrop', { crop: l.calibration_crop }) : ''].filter(Boolean).join(', '),
      searchText: l.search_text,
    })),
  ]);

  onMount(async () => {
    try {
      lenses = await listLenses();
    } catch (e) {
      error = String(e);
    }
  });

  // Apply a free override (`key`) or restore auto-match (`null`). Re-resolves the
  // coeffs server-side FIRST (it invalidates the cached bases), then dispatches
  // the key so the store persists it and preview.js re-renders with the new
  // profile, and updates the resolved-name readout.
  async function applyOverride(key) {
    error = null;
    try {
      const resolved = await setLensOverride(key);
      manualEdit.setLensProfileName(resolved?.name, resolved?.source);
      manualEdit.setAdjustmentsPath('lens_corrections.profile_override', key);
    } catch (e) {
      error = String(e);
    }
  }
</script>

<div class="me-lens-selector">
  <SearchableCombobox
    id="lens-override-options"
    options={lensOptions}
    stacked
    matchesSearch={matchesLensSearch}
    value={overrideKey ?? ''}
    placeholder={resolvedName || t('manualEdit.lens.profileNone')}
    searchPlaceholder={t('manualEdit.lens.overrideSearchPlaceholder')}
    emptyLabel={t('manualEdit.lens.overrideEmpty')}
    selectedLabel={t('manualEdit.calibration.selectedGroup')}
    onchange={(key) => applyOverride(key || null)}
  />

  {#if error}
    <div class="me-lens-selector-error">{error}</div>
  {/if}
</div>

<style>
  .me-lens-selector {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    padding: var(--space-3xs) 0;
  }

  .me-lens-selector-error {
    font-size: var(--fs-2xs);
    color: var(--danger);
  }
</style>
