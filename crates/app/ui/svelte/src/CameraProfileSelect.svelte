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
  import { onDestroy, onMount } from 'svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { listCameraProfileOptionsSmart } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';
  import { t } from './lib/i18n.js';
  import SearchableCombobox from './molecules/SearchableCombobox.svelte';

  let { compact = false } = $props();

  const SECTION_LABEL_KEYS = {
    asShot: 'manualEdit.calibration.asShotGroup',
    profiles: 'manualEdit.calibration.profileGroup',
    looks: 'manualEdit.calibration.lookGroup',
    imported: 'manualEdit.calibration.importedGroup',
  };

  let options = $state([]);
  let totalDcp = $state(0);
  let showingAll = $state(false);
  let defaultId = $state(null);
  let dcpDisclosure = $state('');
  let loadedProfile = $state(null);
  let loadedActiveId = $state('');
  let lastProfilePhoto = null;
  let shotProfile = null;
  let unsubscribe = null;

  const currentId = $derived.by(() => {
    const profile = $manualEditStore.adjustments?.camera_profile;
    if (profile === undefined) return '';
    if (sameProfile(profile, loadedProfile)) return loadedActiveId;
    return options.find((option) => sameProfile(option.profile, profile))?.id ?? '';
  });

  function sameProfile(a, b) {
    if (a === undefined || a === null || b === undefined || b === null) return a === b;
    if (typeof a === 'string' || typeof b === 'string') return a === b;
    return a.Custom === b.Custom;
  }

  async function loadOptions(all) {
    const state = manualEdit.getState();
    const profile = state.adjustments?.camera_profile ?? null;
    const payload = await listCameraProfileOptionsSmart({
      make: state.cameraMake || '',
      model: state.cameraModel || '',
      active: profile,
      shot: shotProfile,
      filmSimulation: state.adjustments?.film_simulation ?? state.shotFilmSimulation ?? null,
      all,
    });
    options = payload.options;
    totalDcp = payload.totalDcp;
    showingAll = !!all;
    defaultId = payload.defaultId ?? null;
    dcpDisclosure = payload.dcpDisclosure ?? '';
    loadedProfile = profile;
    loadedActiveId = payload.activeId ?? '';
  }

  const externalDcpSelected = $derived(
    options.find((option) => option.id === currentId)?.kind === 'dcp',
  );

  async function showAll() {
    try {
      await loadOptions(true);
    } catch (err) {
      showToast(String(err), 'error');
    }
  }
  const comboboxOptions = $derived(
    options.map((option) => ({
      value: option.id,
      label: optionLabel(option),
      group: cameraGroup(option),
      meta: optionMeta(option),
      sortable: option.kind === 'dcp',
    })),
  );

  function optionLabel(option) {
    if (option.kind === 'look') return lookName(option.label);
    // RedLnx-native baselines are product names, not data: give them the family
    // prefix so they do not read as the camera's own "Standard".
    if (option.section === 'profiles' && !option.sectionLabel) {
      const key = `manualEdit.calibration.profileName.${option.value}`;
      const name = t(key);
      if (name !== key) return name;
    }
    return option.label;
  }

  function optionMeta(option) {
    if (option.kind === 'dcp') return 'DCP';
    return option.kind === 'look' ? option.label : '';
  }

  function lookName(code) {
    const key = `manualEdit.calibration.lookName.${code}`;
    const name = t(key);
    return name === key ? code : name;
  }

  function filmSimLabel(sim) {
    return String(sim).replace(/([a-z])([A-Z])/g, '$1 $2');
  }

  // The photo's sidecar state is only definitive once the load has returned:
  // `loading` and `xmpLoaded` are published together by `adoptPhoto`. Acting
  // while `loading` is true lets the neutral default overwrite, or flicker
  // against, the profile the sidecar is about to bring.
  async function applyOpeningProfile(state) {
    if (!state?.adjustments || !state.photoPath || state.loading) return;
    if (state.photoPath === lastProfilePhoto) return;
    lastProfilePhoto = state.photoPath;
    shotProfile = state.baselineAdjustments?.camera_profile ?? state.adjustments?.camera_profile ?? null;
    try {
      await loadOptions(false);
    } catch (err) {
      console.error('[manual-edit:camera-profile] smart reload failed', err);
      return;
    }
    if (state.photoPath !== manualEdit.getState().photoPath) return;
    // The backend owns initialisation, including imported/native saved states.
    // A matching as-shot DCP stays selectable without replacing that choice.

  }

  // The backend names camera sections "Make <arrow> Model"; the arrow is
  // plumbing, the photographer reads "Sony ILCE-7S".
  function cameraGroup(option) {
    if (option.sectionLabel) return option.sectionLabel.replace(' \u2192 ', ' ');
    return t(SECTION_LABEL_KEYS[option.section] ?? 'manualEdit.calibration.importedGroup');
  }

  function onChange(value) {
    const opt = options.find((o) => o.id === value);
    if (!opt) return;
    manualEdit.setAdjustmentField('camera_profile', opt.profile);
  }

  onMount(async () => {
    try {
      await loadOptions(false);
    } catch (err) {
      console.error('[manual-edit:camera-profile] failed to list options', err);
      return;
    }
    await applyOpeningProfile(manualEdit.getState());
    unsubscribe = manualEdit.subscribe((state) => {
      applyOpeningProfile(state).catch((err) =>
        console.error('[manual-edit:camera-profile] profile sync failed', err),
      );
    });
  });

  onDestroy(() => {
    if (unsubscribe) unsubscribe();
  });
</script>

<SearchableCombobox
  id="camera-profile-options"
  options={comboboxOptions}
  value={currentId}
  defaultValue={defaultId ?? ''}
  placeholder={t('manualEdit.calibration.cameraProfile')}
  searchPlaceholder={t('manualEdit.calibration.searchProfiles')}
  emptyLabel={t('manualEdit.calibration.noProfiles')}
  selectedLabel={t('manualEdit.calibration.selectedGroup')}
  defaultLabel={t('manualEdit.calibration.defaultGroup')}
  footerLabel={showingAll ? '' : t('manualEdit.calibration.allProfiles')}
  footerCount={showingAll ? null : totalDcp}
  preserveOrder
  showGroupInValue={!compact}
  onfooter={showAll}
  onchange={onChange}
/>
{#if externalDcpSelected && dcpDisclosure}
  <p class="manual-edit-dcp-note" role="note">{dcpDisclosure}</p>
{/if}
{#if $manualEditStore.adjustments?.film_simulation}
  <div class="manual-edit-film-sim">
    {t('manualEdit.calibration.shotAs')}: {filmSimLabel($manualEditStore.adjustments.film_simulation)}
  </div>
{/if}
