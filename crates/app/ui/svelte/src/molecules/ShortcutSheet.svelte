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
  // The shortcuts to read: areas side by side, only what has a key. Pressing one
  // points at what it does.
  import { ICONS } from '../../icons.js';
  import { captureShortcut } from '../lib/shortcut-bridge.js';
  import { capsOf } from '../lib/shortcut-areas.js';

  let { areas, label } = $props();

  let pressed = $state(null);
  let clearing = 0;

  const sheet = $derived(areas
    .map((area) => ({ ...area, rows: area.rows.map((row) => ({ ...row, caps: capsOf(row.actions) })).filter((row) => row.caps.length) }))
    .filter((area) => area.rows.length));
  const isHit = (row) => pressed !== null && row.actions.some((action) => action.shortcut === pressed);
  const found = $derived(sheet.some((area) => area.rows.some(isHit)));

  // In an area of one gesture the gesture is in the title: "Hold and drag:
  // Exposure" reads "Exposure".
  const nameOf = (area, row) => {
    if (row.label) return label(`shortcuts.rows.${row.label}`);
    const name = label(row.actions[0].labelKey);
    return ['hold', 'masks'].includes(area.id) ? name.split(/[:：]\s*/).at(-1) : name;
  };

  function look(event) {
    if (event.target instanceof Element && event.target.closest('input, select, textarea')) return;
    clearTimeout(clearing);
    pressed = captureShortcut(event);
  }

  function release() {
    clearTimeout(clearing);
    clearing = setTimeout(() => { pressed = null; }, 900);
  }
</script>

<svelte:window onkeydown={look} onkeyup={release} onblur={release} />

<div class="sheet" class:found>
  {#each sheet as area (area.id)}
    <section>
      <h3><span aria-hidden="true">{@html ICONS[area.icon](16)}</span>{label(`shortcuts.areas.${area.id}`)}</h3>
      <ul>
        {#each area.rows as row (row.actions[0].id)}
          <li class:hit={isHit(row)}>
            <span class="caps">
              {#each row.caps as keys, index (index)}
                <kbd>
                  {#each keys as key, position (position)}
                    {#if key.icon}
                      <span role="img" aria-label={key.name}>{@html ICONS[key.icon](13)}</span>
                    {:else}
                      <span>{key.name}</span>
                    {/if}
                  {/each}
                </kbd>
              {/each}
            </span>
            <span class="name">{nameOf(area, row)}</span>
          </li>
        {/each}
      </ul>
    </section>
  {/each}
</div>

<style>
  .sheet {
    columns: calc(var(--space-xl) * 7);
    column-gap: var(--space-2xl);
    font-family: var(--sans);
  }
  section {
    break-inside: avoid;
    padding-bottom: var(--space-xl);
  }
  h3 {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    margin: 0 0 var(--space-sm);
    color: var(--text-bright);
    font: 600 var(--fs-md) var(--sans);
  }
  h3 span {
    display: flex;
    color: var(--primary);
  }
  ul {
    display: grid;
    gap: var(--space-xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    font-size: var(--fs-sm);
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  .caps {
    display: flex;
    flex-shrink: 0;
    gap: var(--space-3xs);
  }
  kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    min-width: var(--space-lg);
    padding: var(--space-3xs) var(--space-xs);
    color: var(--text-bright);
    background: color-mix(in srgb, var(--text-bright) 12%, var(--bg-elevated));
    border-radius: var(--radius-sm);
    font: 600 var(--fs-xs) / 1.5 var(--sans);
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }
  kbd [role="img"] {
    display: flex;
    align-items: center;
    height: 1.5em;
  }
  .name {
    color: var(--text);
    text-align: right;
  }
  .found li:not(.hit) {
    opacity: 0.3;
  }
  .hit kbd {
    color: var(--primary-contrast);
    background: var(--primary);
  }
  .hit .name {
    color: var(--text-bright);
  }
</style>
