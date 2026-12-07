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
  import Tooltip from '../atoms/Tooltip.svelte';
  import { ICONS } from '../../icons.js';

  const SAMPLE = './assets/onboarding/display-cm-sample.webp';
  const CONVERTERS = {
    app: { text: 'settings.displayCmConverterApp', why: 'settings.displayCmWhyApp', icon: 'sliders' },
    system: { text: 'settings.displayCmConverterSystem', why: 'settings.displayCmWhySystem', icon: 'settings' },
    none: { text: 'settings.displayCmConverterNone', why: 'settings.displayCmWhyNone', icon: 'check' },
    unavailable: { text: 'settings.displayCmConverterUnavailable', why: 'settings.displayCmWhyUnavailable', icon: 'warning' },
  };
  const PREVIEW_PROFILES = {
    srgb: 'sRGB',
    'adobe-rgb': 'Adobe RGB',
    'display-p3': 'Display P3',
    rec2020: 'Rec.2020',
  };

  let { status, label } = $props();
  const converter = $derived(CONVERTERS[status.converter] ?? CONVERTERS.unavailable);
  // The fallbacks differ in why (no profile, LUT-based, unreadable): the
  // backend label says which.
  const why = $derived(
    status.effective ? label(converter.why) : `${label(converter.why)} (${status.label})`,
  );
  const comparing = $derived(status.converter === 'app');
  const profile = $derived(
    status.profile
      ?? (status.converter === 'system' ? label('settings.displayCmSystemProfile') : label('settings.displayCmUnknownProfile')),
  );

  // feColorMatrix is 4x5 row-major; with linearRGB interpolation it applies
  // the 3x3 in linear light, as the preview transform does.
  function filterValues(matrix) {
    return matrix.map((row) => `${row.join(' ')} 0 0`).join(' ') + ' 0 0 0 1 0';
  }
</script>

<div class="display-cm">
  {#if comparing}
    <div class="samples">
      <figure class:filtered={Boolean(status.unmanagedSample)}>
        <img class="unmanaged" src={SAMPLE} alt="" draggable="false" />
        <figcaption>{label('settings.displayCmWithout')}</figcaption>
      </figure>
      <figure class="managed" class:filtered={Boolean(status.managedSample)}>
        <img class="managed" src={SAMPLE} alt="" draggable="false" />
        <figcaption>{label('settings.displayCmWith')}</figcaption>
      </figure>
    </div>
  {/if}
  <ol class="path">
    <li>
      <span class="icon" aria-hidden="true">{@html ICONS.photo(14)}</span>
      {label('settings.displayCmPhoto', { profile: PREVIEW_PROFILES[status.previewProfile] ?? 'sRGB' })}
    </li>
    <li class="arrow" aria-hidden="true">{@html ICONS.arrowRight(12)}</li>
    <li class="step" class:active={status.effective} class:warning={!status.effective}>
      <span class="icon" aria-hidden="true">{@html ICONS[converter.icon](14)}</span>
      {label(converter.text)}
      <Tooltip text={why}>
        <button type="button" class="help" aria-label={why}>
          <span aria-hidden="true">{@html ICONS.info(12)}</span>
        </button>
      </Tooltip>
    </li>
    <li class="arrow" aria-hidden="true">{@html ICONS.arrowRight(12)}</li>
    <li>
      <span class="icon" aria-hidden="true">{@html ICONS.monitor(14)}</span>
      {label('settings.displayCmScreen')}, {profile}
    </li>
  </ol>
  <svg class="filters" aria-hidden="true" focusable="false">
    {#if status.unmanagedSample}
      <filter id="display-cm-unmanaged" color-interpolation-filters="linearRGB">
        <feColorMatrix type="matrix" values={filterValues(status.unmanagedSample)} />
      </filter>
    {/if}
    {#if status.managedSample}
      <filter id="display-cm-managed" color-interpolation-filters="linearRGB">
        <feColorMatrix type="matrix" values={filterValues(status.managedSample)} />
      </filter>
    {/if}
  </svg>
</div>

<style>
  .display-cm {
    display: grid;
    gap: var(--space-xs);
    margin-top: var(--space-xs);
  }
  .samples {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-xs);
  }
  figure {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  figure.managed {
    border-color: var(--primary-border);
  }
  img {
    display: block;
    width: 100%;
    aspect-ratio: 3 / 2;
    object-fit: cover;
  }
  .filtered img.unmanaged {
    filter: url(#display-cm-unmanaged);
  }
  .filtered img.managed {
    filter: url(#display-cm-managed);
  }
  figcaption {
    padding: var(--space-3xs) var(--space-xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .path {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2xs);
    margin: 0;
    padding: 0;
    list-style: none;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .path li {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .step {
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .step.active {
    color: var(--text-bright);
    background: var(--primary-bg);
    border-color: var(--primary-border);
  }
  .step.warning {
    color: var(--warning);
  }
  .icon, .arrow {
    display: flex;
  }
  .help {
    display: flex;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    cursor: help;
  }
  .help:focus-visible {
    outline: none;
    color: var(--primary);
  }
  .filters {
    position: absolute;
    width: 0;
    height: 0;
  }
</style>
