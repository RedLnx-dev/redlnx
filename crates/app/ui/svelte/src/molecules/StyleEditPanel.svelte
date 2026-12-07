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
  import { onDestroy, onMount, untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Slider from '../Slider.svelte';
  import Subsection from '../Subsection.svelte';
  import SearchableCombobox from './SearchableCombobox.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';
  import { listCameraProfileOptionsSmart } from '../../features/manual-edit/api.js';
  import { BASIC_SPECS, COLOR_SPECS } from '../lib/basic-specs.js';
  import { computeToneBars, setStyleEdit, showToast, t } from '../lib/styles-bridge.js';

  // Styles, Edit: one compact, full-width slider card that fits comfortably on
  // 1080p without scrolling, paired with a framed live fingerprint radar and
  // navbar-styled Auto / Learning pill toggles.
  let {
    style,
    detail = null,
    isPersonal = false,
    inAuto = true,
    locked = false,
    ontoggleauto = null,
    ontogglelearning = null,
    onsaved = null,
    children,
  } = $props();

  const SAVE_DELAY_MS = 500;

  const SECTION_LABEL_KEYS = {
    asShot: 'manualEdit.calibration.asShotGroup',
    profiles: 'manualEdit.calibration.profileGroup',
    looks: 'manualEdit.calibration.lookGroup',
    imported: 'manualEdit.calibration.importedGroup',
  };

  const LOOKS = Object.fromEntries([...BASIC_SPECS, ...COLOR_SPECS].map((spec) => [spec.field, spec]));

  const WB_SLIDERS = [
    {
      field: 'temperature',
      labelKey: 'mood.knobs.warmth',
      min: -100,
      max: 100,
      step: 1,
      defaultValue: 0,
      trackClass: 'me-temperature-gradient',
    },
    {
      field: 'tint',
      labelKey: 'mood.knobs.tint',
      min: -100,
      max: 100,
      step: 1,
      defaultValue: 0,
      trackClass: 'me-tint-gradient',
    },
  ].map((spec) => ({ ...spec, key: spec.field }));

  const TONE_SLIDERS = [
    { ...LOOKS.exposure, min: -2, max: 2 },
    LOOKS.contrast,
    LOOKS.highlights,
    LOOKS.shadows,
  ].map((spec) => ({ ...spec, key: spec.field }));

  const PRESENCE_SLIDERS = [
    { field: 'texture', labelKey: 'manualEdit.basic.texture', min: -100, max: 100, step: 1, defaultValue: 0 },
    { field: 'clarity', labelKey: 'manualEdit.basic.clarity', min: 0, max: 100, step: 1, defaultValue: 0 },
    LOOKS.vibrance,
    LOOKS.saturation,
  ].map((spec) => ({ ...spec, key: spec.field }));

  const SLIDERS = [...WB_SLIDERS, ...TONE_SLIDERS, ...PRESENCE_SLIDERS];
  const ZERO = Object.fromEntries(SLIDERS.map((slider) => [slider.key, 0]));

  let deltas = $state({ ...ZERO });
  let cameraProfile = $state(null);
  let profiles = $state([]);

  // The saved edit is read when another style opens. A refresh of the same
  // style, which can land while a save is on its way, does not overwrite
  // what the photographer is setting.
  $effect(() => {
    void style?.id;
    const edit = untrack(() => style?.photographer_edit);
    untrack(() => {
      deltas = {
        ...ZERO,
        ...Object.fromEntries(
          SLIDERS.map(({ key, min, max }) => {
            const raw = Number(edit?.[key] || 0);
            const clamped = Number.isFinite(raw) ? Math.min(max, Math.max(min, raw)) : 0;
            return [key, clamped];
          }),
        ),
      };
      cameraProfile = edit?.camera_profile ?? null;
    });
  });

  // The presets and the style's own profile come at once; every imported DCP,
  // read file by file, after.
  onMount(async () => {
    try {
      const active = style?.photographer_edit?.camera_profile ?? null;
      profiles = (await listCameraProfileOptionsSmart({ active })).options || [];
      profiles = (await listCameraProfileOptionsSmart({ all: true })).options || [];
    } catch (error) {
      showToast(String(error), 'error');
    }
  });

  const sameProfile = (a, b) =>
    a === null || b === null || typeof a === 'string' || typeof b === 'string' ? a === b : a.Custom === b.Custom;

  const profileOptions = $derived([
    { value: '', label: t('styles.editProfileStyle'), group: '' },
    ...profiles.map((option) => ({
      value: option.id,
      label: option.label,
      group: option.sectionLabel || t(SECTION_LABEL_KEYS[option.section] ?? 'manualEdit.calibration.importedGroup'),
      meta: option.kind === 'dcp' ? 'DCP' : '',
    })),
  ]);

  const profileValue = $derived(
    cameraProfile === null ? '' : (profiles.find((option) => sameProfile(option.profile, cameraProfile))?.id ?? ''),
  );

  const edited = $derived(
    cameraProfile !== null || SLIDERS.some(({ key }) => Math.abs(Number(deltas[key])) > 1e-4),
  );

  function buildSpec(slider) {
    return {
      ...slider,
      value: deltas[slider.key],
      commit: (value) => {
        const clamped = Math.min(slider.max, Math.max(slider.min, Number(value)));
        deltas = { ...deltas, [slider.key]: clamped };
        clearTimeout(pending);
        pending = setTimeout(commit, SAVE_DELAY_MS);
      },
    };
  }

  const wbSpecs = $derived(WB_SLIDERS.map(buildSpec));
  const toneSpecs = $derived(TONE_SLIDERS.map(buildSpec));
  const presenceSpecs = $derived(PRESENCE_SLIDERS.map(buildSpec));

  const livePreview = $derived.by(() => {
    const base = { ...(detail?.adjustment_preview || style?.adjustment_preview || {}) };
    for (const { key } of SLIDERS) {
      if (key === 'temperature' || key === 'tint') continue;
      const val = Number(deltas[key] || 0);
      if (Number.isFinite(val) && val !== 0) {
        base[key] = Number(base[key] || 0) + val;
      }
    }
    return base;
  });

  const baseBars = $derived(computeToneBars(detail?.adjustment_preview || style?.adjustment_preview || {}));
  const liveBars = $derived(computeToneBars(livePreview));
  const hasToneDelta = $derived(
    SLIDERS.some(({ key }) => key !== 'temperature' && key !== 'tint' && Math.abs(Number(deltas[key])) > 1e-4),
  );
  const liveRadar = $derived({
    ...presets.fingerprint.settings,
    scale: 98,
    values: liveBars.map((bar) => bar.level / 100),
    ghostValues: hasToneDelta ? baseBars.map((bar) => bar.level / 100) : undefined,
    labels: liveBars.map((bar) => bar.code),
  });

  const activeDeltas = $derived(
    SLIDERS.filter(({ key }) => Math.abs(Number(deltas[key])) > 1e-4).map((slider) => {
      const value = Number(deltas[slider.key]);
      const text =
        slider.key === 'exposure'
          ? `${value > 0 ? '+' : ''}${value.toFixed(2)} EV`
          : `${value > 0 ? '+' : ''}${Math.round(value)}`;
      return { key: slider.key, label: t(slider.labelKey), text };
    }),
  );

  let pending;
  onDestroy(() => {
    if (!pending) return;
    clearTimeout(pending);
    commit();
  });

  // Saves run one after another, so a later edit never lands before an earlier one.
  let saves = Promise.resolve();
  function save(edit) {
    if (!style) return;
    const id = style.id;
    saves = saves
      .then(async () => {
        await setStyleEdit(id, edit);
        onsaved?.(edit);
      })
      .catch((error) => showToast(String(error), 'error', { persistent: true }));
  }

  function commit() {
    pending = null;
    const levers = Object.fromEntries(
      SLIDERS.map(({ key }) => [key, key === 'exposure' ? Number(deltas[key]) : Math.round(Number(deltas[key]))]),
    );
    save({ ...levers, camera_profile: cameraProfile });
  }

  function chooseProfile(value) {
    cameraProfile = value ? (profiles.find((option) => option.id === value)?.profile ?? null) : null;
    commit();
  }

  function restore() {
    clearTimeout(pending);
    pending = null;
    deltas = { ...ZERO };
    cameraProfile = null;
    save(null);
  }
</script>

<div class="se-layout">
  <section class="se-card se-controls">
    <div class="se-top">
      <div class="se-profile">
        <span class="se-kicker">{t('manualEdit.calibration.cameraProfile')}</span>
        <SearchableCombobox
          id="style-edit-profile"
          options={profileOptions}
          value={profileValue}
          placeholder={t('manualEdit.calibration.cameraProfile')}
          searchPlaceholder={t('manualEdit.calibration.searchProfiles')}
          emptyLabel={t('manualEdit.calibration.noProfiles')}
          preserveOrder
          onchange={chooseProfile}
        />
      </div>
      <Button variant="secondary" size="sm" disabled={!edited} onclick={restore}>
        {t('styles.editRestore')}
      </Button>
    </div>

    <div class="se-section">
      <Subsection labelKey="styles.editWhiteBalanceSection">
        {#snippet trailing()}
          <span class="se-hint">{t('styles.editAppliedAfter')}</span>
        {/snippet}
      </Subsection>
      <div class="se-sliders">
        {#each wbSpecs as spec (spec.key)}
          <Slider {spec} variant="develop" density="compact" />
        {/each}
      </div>
    </div>

    <div class="se-section">
      <Subsection labelKey="styles.editToneSection" />
      <div class="se-sliders">
        {#each toneSpecs as spec (spec.key)}
          <Slider {spec} variant="develop" density="compact" />
        {/each}
      </div>
    </div>

    <div class="se-section">
      <Subsection labelKey="styles.editPresenceSection" />
      <div class="se-sliders">
        {#each presenceSpecs as spec (spec.key)}
          <Slider {spec} variant="develop" density="compact" />
        {/each}
      </div>
    </div>
  </section>

  <aside class="se-side">
    <figure class="se-card se-radar-card" aria-label={t('styles.editLiveFingerprint')}>
      <Subsection labelKey="styles.editLiveFingerprint" />
      <div class="se-radar-stage">
        <MotionOverlay effect={presets.fingerprint.effectId} settings={liveRadar} />
      </div>
      {#if activeDeltas.length > 0}
        <ul class="se-deltas">
          {#each activeDeltas as item (item.key)}
            <li class="se-delta-chip">
              <span>{item.label}</span>
              <output>{item.text}</output>
            </li>
          {/each}
        </ul>
      {/if}
    </figure>

    {#if !isPersonal && (ontoggleauto || ontogglelearning)}
      <section class="se-card se-flags">
        {#if ontoggleauto}
          <div class="se-flag-row">
            <span>{t('styles.editUseInAuto')}</span>
            <div class="nav-switch" class:is-on={inAuto} role="radiogroup" aria-label={t('styles.editUseInAuto')}>
              <span class="nav-switch-thumb" aria-hidden="true"></span>
              <button
                type="button"
                role="radio"
                aria-checked={!inAuto}
                class:active={!inAuto}
                onclick={() => inAuto && ontoggleauto?.(false)}
              >
                {t('styles.autoOff')}
              </button>
              <button
                type="button"
                role="radio"
                aria-checked={inAuto}
                class:active={inAuto}
                onclick={() => !inAuto && ontoggleauto?.(true)}
              >
                {t('styles.autoOn')}
              </button>
            </div>
          </div>
        {/if}
        {#if ontogglelearning}
          <div class="se-flag-row">
            <span>{t('styles.editLearning')}</span>
            <div class="nav-switch" class:is-on={!locked} role="radiogroup" aria-label={t('styles.editLearning')}>
              <span class="nav-switch-thumb" aria-hidden="true"></span>
              <button
                type="button"
                role="radio"
                aria-checked={locked}
                class:active={locked}
                onclick={() => !locked && ontogglelearning?.('locked')}
              >
                {t('styles.locked')}
              </button>
              <button
                type="button"
                role="radio"
                aria-checked={!locked}
                class:active={!locked}
                onclick={() => locked && ontogglelearning?.('on')}
              >
                {t('styles.learning')}
              </button>
            </div>
          </div>
        {/if}
      </section>
    {/if}

    {@render children?.()}
  </aside>
</div>

<style>
  .se-layout {
    display: grid;
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 0.85fr);
    gap: var(--space-sm);
    flex: 1;
    min-height: 0;
    align-items: stretch;
    min-width: 0;
  }

  .se-side {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    min-width: 0;
    min-height: 0;
  }

  .se-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    margin: 0;
    padding: var(--space-sm) var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    min-width: 0;
  }

  .se-controls {
    justify-content: space-between;
    gap: var(--space-xs);
  }

  .se-top {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-sm);
  }

  .se-profile {
    display: grid;
    gap: var(--space-3xs);
    flex: 1;
    min-width: 0;
  }

  .se-kicker {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }

  .se-section {
    display: grid;
    gap: var(--space-2xs);
    padding-top: var(--space-xs);
    border-top: 1px solid var(--border);
  }

  .se-section :global(.me-subsection) {
    margin: 0;
  }

  .se-hint {
    color: var(--text-muted);
    font: 400 var(--fs-3xs) / 1 var(--mono);
  }

  .se-sliders {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    row-gap: var(--space-2xs);
  }

  .se-radar-card {
    flex: 1 1 auto;
    min-height: 0;
    overflow: hidden;
  }

  .se-radar-card :global(.me-subsection) {
    flex: none;
    margin: 0;
  }

  .se-radar-stage {
    position: relative;
    flex: 1 1 0;
    min-height: calc(var(--space-xl) * 5.5);
  }

  .se-deltas {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: var(--space-2xs);
    margin: 0;
    padding: var(--space-xs) 0 0;
    border-top: 1px solid var(--border);
    list-style: none;
  }

  .se-delta-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius);
    background: linear-gradient(
      115deg,
      var(--bg-input) 50%,
      color-mix(in srgb, var(--primary) 18%, var(--bg-input))
    );
    font: 600 var(--fs-3xs) / 1.2 var(--mono);
  }

  .se-delta-chip span {
    color: var(--text-muted);
    text-transform: uppercase;
  }

  .se-delta-chip output {
    color: var(--text-bright);
    font-variant-numeric: tabular-nums;
  }

  .se-flags {
    gap: var(--space-xs);
    flex: none;
  }

  .se-flag-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }

  .se-flag-row > span {
    color: var(--text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  /* Pill switch matching EditModeSwitch (CLASSIC / SMART) in the top navbar. */
  .nav-switch {
    --sw-inset: var(--space-3xs);
    position: relative;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    min-width: calc(var(--space-xl) * 5.6);
    padding: var(--sw-inset);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-pill);
    background: var(--bg-input);
  }

  .nav-switch-thumb {
    position: absolute;
    top: var(--sw-inset);
    bottom: var(--sw-inset);
    left: var(--sw-inset);
    width: calc(50% - var(--sw-inset));
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    transition:
      transform var(--dur-base) var(--ease-out),
      background var(--dur-base) var(--ease-out),
      border-color var(--dur-base) var(--ease-out),
      box-shadow var(--dur-base) var(--ease-out);
  }

  .nav-switch.is-on .nav-switch-thumb {
    transform: translateX(100%);
    border-color: var(--primary-border);
    background: linear-gradient(110deg, var(--shadow-ink), var(--primary));
    box-shadow: 0 0 var(--space-sm) color-mix(in srgb, var(--primary) 45%, transparent);
  }

  .nav-switch button {
    position: relative;
    padding: var(--space-2xs) var(--space-sm);
    border: 0;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover);
  }

  .nav-switch button:hover {
    color: var(--text);
  }

  .nav-switch button.active {
    color: var(--text-bright);
  }

  @media (max-width: 64rem) {
    .se-layout {
      grid-template-columns: 1fr;
    }

    .se-radar-stage {
      min-height: calc(var(--space-xl) * 7);
    }
  }
</style>
