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
  import AspectRatioChip from '../atoms/AspectRatioChip.svelte';
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { cropForRatio } from '../lib/auto-crop-state.svelte.js';
  import { applyCropRect, centredRectForRatio } from '../lib/crop-apply.js';
  import { currentCropRatio, orientedPhotoSize, ratioFor } from '../lib/aspect-ratios.js';
  import { cropMode } from '../lib/crop-mode.svelte.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { t } from '../lib/i18n.js';

  const FREE = { key: 'manual', labelKey: 'manualEdit.geometry.aspect.manual', value: 'Freeform' };
  const ORIGINAL = { key: 'original', labelKey: 'manualEdit.geometry.aspect.original', value: 'Original' };
  const PAIRS = [
    {
      key: 'square',
      horizontal: { value: 'Square', labelKey: 'manualEdit.geometry.aspect.square', suggestion: 'square' },
      vertical: { value: 'Square', labelKey: 'manualEdit.geometry.aspect.square', suggestion: 'square' },
    },
    {
      key: 'fiveFour',
      horizontal: { value: 'Ratio5x4', labelKey: 'manualEdit.geometry.aspect.fiveFour', suggestion: 'landscape5x4' },
      vertical: { value: 'Ratio4x5', labelKey: 'manualEdit.geometry.aspect.fourFive', suggestion: 'portrait4x5' },
    },
    {
      key: 'sevenFive',
      horizontal: { value: 'Ratio7x5', labelKey: 'manualEdit.geometry.aspect.sevenFive', suggestion: 'landscape7x5' },
      vertical: { value: 'Ratio5x7', labelKey: 'manualEdit.geometry.aspect.fiveSeven', suggestion: 'portrait5x7' },
    },
    {
      key: 'threeTwo',
      horizontal: { value: 'Ratio3x2', labelKey: 'manualEdit.geometry.aspect.threeTwo', suggestion: 'landscape3x2' },
      vertical: { value: 'Ratio2x3', labelKey: 'manualEdit.geometry.aspect.twoThree', suggestion: 'portrait2x3' },
    },
    {
      key: 'fourThree',
      horizontal: { value: 'Ratio4x3', labelKey: 'manualEdit.geometry.aspect.fourThree', suggestion: 'landscape4x3' },
      vertical: { value: 'Ratio3x4', labelKey: 'manualEdit.geometry.aspect.threeFour', suggestion: 'portrait3x4' },
    },
    {
      key: 'sixteenNine',
      horizontal: { value: 'Ratio16x9', labelKey: 'manualEdit.geometry.aspect.sixteenNine', suggestion: 'landscape16x9' },
      vertical: { value: 'Ratio9x16', labelKey: 'manualEdit.geometry.aspect.nineSixteen', suggestion: 'portrait9x16' },
    },
  ];
  // 21:9 is left out of the grid so the eight ratios sit in two even rows; a
  // crop already at 21:9 keeps rendering, it just lights no tile.

  const selected = $derived($manualEditStore?.adjustments?.transform?.crop?.aspect_ratio ?? 'Original');
  const photoSize = $derived(orientedPhotoSize($manualEditStore));
  const photoRatio = $derived(photoSize.width / photoSize.height);

  let orientation = $state(null);
  let lastCropKey = null;
  $effect(() => {
    const key = JSON.stringify([$manualEditStore?.photoPath, $manualEditStore?.adjustments?.transform?.crop]);
    if (key === lastCropKey) return;
    lastCropKey = key;
    orientation = null;
  });

  const vertical = $derived(orientation ? orientation === 'vertical' : currentCropRatio($manualEditStore) < 1);
  const presets = $derived([
    FREE,
    ORIGINAL,
    ...PAIRS.map((pair) => {
      const side = vertical ? pair.vertical : pair.horizontal;
      return side ? { key: pair.key, ...side } : null;
    }).filter(Boolean),
  ]);

  function drawnRatio(preset) {
    if (preset.value === 'Freeform') return null;
    if (preset.value === 'Original') return photoRatio;
    return ratioFor(preset.value, 0, 0);
  }

  // While cropping, the reject key turns the frame between landscape and portrait.
  $effect(() =>
    registerShortcutHandler('develop.reject', {
      when: () => cropMode.active,
      run: () => setOrientation(vertical ? 'horizontal' : 'vertical'),
    }),
  );

  function setOrientation(next) {
    if (orientation === next) return;
    orientation = next;
    const pair = PAIRS.find((entry) => entry.horizontal?.value === selected || entry.vertical?.value === selected);
    const side = next === 'vertical' ? pair?.vertical : pair?.horizontal;
    if (side && side.value !== selected) apply({ key: pair.key, ...side });
    else if (selected === 'Original' || selected === 'Freeform') {
      const ratio = currentCropRatio(manualEdit.getState());
      const target = next === 'vertical' ? Math.min(ratio, 1 / ratio) : Math.max(ratio, 1 / ratio);
      if (Math.abs(target - ratio) > 1e-6) {
        applyCropRect(centredRectForRatio(target, photoSize.width, photoSize.height), 'Freeform');
      }
    }
  }

  function apply(preset) {
    const state = manualEdit.getState();
    const crop = state.adjustments?.transform?.crop;
    if (!crop) return;
    if (preset.value === 'Freeform') {
      manualEdit.setAdjustmentsPath('transform.crop.aspect_ratio', 'Freeform');
      return;
    }
    if (preset.value === 'Original') {
      manualEdit.setAdjustmentsPath('transform.crop', {
        ...crop,
        aspect_ratio: 'Original',
        top: 0,
        left: 0,
        bottom: 1,
        right: 1,
        enabled: false,
      });
      return;
    }
    const suggested = preset.suggestion ? cropForRatio(preset.suggestion) : null;
    if (suggested) {
      applyCropRect(suggested, preset.value, { glide: true });
      return;
    }
    const { width, height } = orientedPhotoSize(state);
    const ratio = ratioFor(preset.value, width, height);
    applyCropRect(centredRectForRatio(ratio, width, height), preset.value);
  }
</script>

<!-- The ratios are the tool; orientation is one flick beside them, a
     vertical switch whose thumb sits where the frame is (up = landscape). -->
<div class="aspect-layout">
  <button
    type="button"
    class="orientation-switch"
    class:is-vertical={vertical}
    role="switch"
    aria-checked={vertical}
    aria-label={t('manualEdit.geometry.orientationVertical')}
    onclick={() => setOrientation(vertical ? 'horizontal' : 'vertical')}
  >
    <svg class="orientation-glyph is-h" viewBox="0 0 16 16" aria-hidden="true"><rect x="2" y="5" width="12" height="6" /></svg>
    <span class="orientation-track"><span class="orientation-thumb"></span></span>
    <svg class="orientation-glyph is-v" viewBox="0 0 16 16" aria-hidden="true"><rect x="5" y="2" width="6" height="12" /></svg>
  </button>
  <div class="aspect-ratio-chips" aria-label={t('manualEdit.geometry.aspectLabel')}>
    {#each presets as preset (preset.key)}
      <AspectRatioChip
        label={t(preset.labelKey)}
        ratio={drawnRatio(preset)}
        active={selected === preset.value}
        onclick={() => apply(preset)}
      />
    {/each}
  </div>
</div>

<style>
  .aspect-layout {
    display: flex;
    align-items: stretch;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-3xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
  }
  .orientation-switch {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    width: var(--space-lg);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .orientation-glyph {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
  }
  .orientation-switch:not(.is-vertical) .is-h,
  .orientation-switch.is-vertical .is-v {
    color: var(--primary);
  }
  .orientation-track {
    position: relative;
    display: block;
    width: var(--space-sm);
    height: calc(var(--space-lg) + var(--space-2xs));
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
  }
  .orientation-thumb {
    position: absolute;
    top: var(--space-3xs);
    left: 50%;
    width: var(--space-xs);
    height: var(--space-xs);
    border-radius: var(--radius-pill);
    background: var(--primary);
    translate: -50% 0;
    transition: top var(--dur-base) var(--ease-in-out);
  }
  .orientation-switch.is-vertical .orientation-thumb {
    top: calc(100% - var(--space-xs) - var(--space-3xs));
  }
  .orientation-switch:hover .orientation-track,
  .orientation-switch:focus-visible .orientation-track {
    border-color: var(--primary);
  }
  .orientation-switch:focus-visible {
    outline: none;
  }
  .aspect-ratio-chips {
    display: grid;
    flex: 1 1 auto;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    row-gap: var(--space-2xs);
    min-width: 0;
  }
</style>
