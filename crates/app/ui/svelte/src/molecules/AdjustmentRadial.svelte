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
  import { exitFade } from '../lib/motion-transitions.js';
  import { holdEdit, RADIAL_FIELDS, RADIAL_STEP, chooseRadial } from '../lib/hold-edit.svelte.js';
  import { ICONS } from '../../icons.js';
  import { t } from '../lib/i18n.js';

  const menu = $derived(holdEdit.menu);
  let panel = $state(null);
  $effect(() => {
    if (!menu || !panel) return;
    const previous = document.activeElement;
    panel.focus({ preventScroll: true });
    return () => { if (previous?.isConnected) previous.focus({ preventScroll: true }); };
  });
  const point = (radius, angle) => [120 + radius * Math.sin(angle), 120 - radius * Math.cos(angle)];
  const iconNames = { exposure: 'sun', highlights: 'sparkle', shadows: 'moon' };
  const gradientStops = {
    temperature: ['blue', 'neutral', 'orange'],
    tint: ['green', 'neutral', 'magenta'],
    saturation: ['orange', 'yellow', 'green', 'blue', 'magenta'],
    vibrance: ['orange', 'yellow', 'green', 'blue', 'magenta'],
  };
  const gradientId = $props.id();
  const sectors = RADIAL_FIELDS.map((field, index) => {
    const angle = index * RADIAL_STEP;
    const start = angle - RADIAL_STEP / 2 + 0.012;
    const end = angle + RADIAL_STEP / 2 - 0.012;
    const [x, y] = point(82, angle);
    const from = point(110, angle - RADIAL_STEP * 0.3);
    const to = point(110, angle + RADIAL_STEP * 0.3);
    return {
      field, x: x / 2.4, y: y / 2.4,
      icon: ICONS[iconNames[field] ?? field](13),
      stops: gradientStops[field], from, to,
      arc: `M ${from} A 110 110 0 0 1 ${to}`,
      path: `M ${point(116, start)} A 116 116 0 0 1 ${point(116, end)} L ${point(35, end)} A 35 35 0 0 0 ${point(35, start)} Z`,
    };
  });

  function keydown(event) {
    if (!menu) return;
    if ((event.key === 'Enter' || event.key === ' ') && event.target === panel) {
      event.preventDefault();
      chooseRadial(menu.selected);
      return;
    }
    if (['ArrowRight', 'ArrowDown', 'ArrowLeft', 'ArrowUp'].includes(event.key)) {
      event.preventDefault();
      const direction = ['ArrowRight', 'ArrowDown'].includes(event.key) ? 1 : -1;
      menu.selected = (Math.max(0, menu.selected) + direction + sectors.length) % sectors.length;
      event.currentTarget.querySelectorAll('button')[menu.selected]?.focus();
    }
  }
</script>

{#if menu}
  <div
    class="adjustment-radial"
    bind:this={panel}
    data-shortcut-context="radial"
    style:--radial-x={`${menu.x}px`}
    style:--radial-y={`${menu.y}px`}
    transition:exitFade
    role="menu"
    aria-label={t('manualEdit.radial.label')}
    onkeydown={keydown}
    onclick={() => { if (menu) chooseRadial(menu.selected); }}
    oncontextmenu={(event) => event.preventDefault()}
    tabindex="-1"
  >
    <svg class="radial-disc" viewBox="0 0 240 240" aria-hidden="true">
      <defs>
        {#each sectors.filter((sector) => sector.stops) as sector (sector.field)}
          <linearGradient id={`${gradientId}-${sector.field}`} gradientUnits="userSpaceOnUse"
            x1={sector.from[0]} y1={sector.from[1]} x2={sector.to[0]} y2={sector.to[1]}>
            {#each sector.stops as color, index (color)}
              <stop offset={`${index / (sector.stops.length - 1) * 100}%`} stop-color={`var(--slider-swatch-${color})`} />
            {/each}
          </linearGradient>
        {/each}
      </defs>
      {#each sectors as sector, index (sector.field)}
        <path d={sector.path} class:selected={menu.selected === index} />
      {/each}
      {#each sectors.filter((sector) => sector.stops) as sector (sector.field)}
        <path class="color-arc" class:muted={sector.field === 'vibrance'} d={sector.arc} stroke={`url(#${gradientId}-${sector.field})`} />
      {/each}
      <circle cx="120" cy="120" r="3" />
    </svg>
    {#each sectors as sector, index (sector.field)}
      <button
        type="button"
        role="menuitem"
        class:selected={menu.selected === index}
        style:--sector-x={`${sector.x}%`}
        style:--sector-y={`${sector.y}%`}
        aria-label={t(`manualEdit.basic.${sector.field}`)}
        onfocus={() => { if (menu) menu.selected = index; }}
        onclick={() => chooseRadial(index)}
      >
        <span class="sector-icon" aria-hidden="true">{@html sector.icon}</span>
        <span>{t(`manualEdit.radial.${sector.field}`)}</span>
      </button>
    {/each}
  </div>
{/if}

<style>
  .adjustment-radial {
    position: fixed;
    z-index: var(--z-float);
    left: var(--radial-x);
    top: var(--radial-y);
    width: 240px;
    height: 240px;
    transform: translate(-50%, -50%);
    color: var(--overlay-chip-text);
    isolation: isolate;
  }
  /* Focused on open only to receive keys; the selected sector shows focus. */
  .adjustment-radial:focus {
    outline: none;
  }
  .radial-disc { width: 100%; height: 100%; overflow: visible; }
  .radial-disc > path:not(.color-arc) {
    fill: var(--overlay-chip-bg-soft);
    stroke: var(--overlay-chip-border);
    stroke-width: 1;
    transition: fill var(--dur-fast) var(--ease-hover), stroke var(--dur-fast) var(--ease-hover);
  }
  .radial-disc > path.selected { fill: var(--overlay-chip-bg); stroke: var(--primary); }
  circle { fill: var(--primary); }
  .color-arc { fill: none; stroke-width: 2.5; stroke-linecap: round; opacity: 0.85; pointer-events: none; }
  .color-arc.muted { opacity: 0.6; }
  .sector-icon { display: flex; opacity: 0.75; }
  button {
    position: absolute;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3xs);
    left: var(--sector-x);
    top: var(--sector-y);
    transform: translate(-50%, -50%);
    padding: var(--space-xs);
    border: 0;
    background: transparent;
    color: var(--overlay-chip-text-muted);
    font: 600 var(--fs-xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    cursor: pointer;
  }
  button.selected { color: var(--overlay-chip-text); }
  button:focus-visible { outline: none; background-image: var(--focus-line); background-position: left bottom; background-size: 100% 2px; background-repeat: no-repeat; }
</style>
