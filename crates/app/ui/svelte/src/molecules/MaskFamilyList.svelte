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
  import MaskTypeIcon from '../atoms/MaskTypeIcon.svelte';
  import { MASK_FAMILIES } from '../lib/masks.js';
  import { t } from '../lib/i18n.js';

  // `menu` inside a popover (menuitems), `grid` on the empty stack.
  let { onpick, variant = 'menu' } = $props();
</script>

<div class="mask-families" class:grid={variant === 'grid'}>
  {#each MASK_FAMILIES as family (family.key)}
    <div class="mask-family" class:tiles={variant === 'grid' && family.key === 'smart'} role="group" aria-label={t(`manualEdit.masks.families.${family.key}`)}>
      <span class="mask-family-title" aria-hidden="true">{t(`manualEdit.masks.families.${family.key}`)}</span>
      <div class="mask-family-types">
        {#each family.types as type (type)}
          <button type="button" role={variant === 'menu' ? 'menuitem' : undefined} onclick={() => onpick?.(type)}>
            <MaskTypeIcon {type} />
            <span>{t(`manualEdit.masks.types.${type}`)}</span>
          </button>
        {/each}
      </div>
    </div>
  {/each}
</div>

<style>
  .mask-families { display: grid; gap: var(--space-xs); }
  .mask-family { display: grid; gap: var(--space-3xs); }
  .mask-family-title {
    padding: var(--space-2xs) var(--space-xs) 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.3 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .mask-family-types { display: grid; }
  .grid .mask-family-types { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-2xs); }
  /* The assisted masks first, as square tiles: the icon tells, the label names. */
  .grid .tiles .mask-family-types { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .grid .tiles button {
    grid-template-columns: none;
    grid-template-rows: auto auto;
    align-content: center;
    justify-items: center;
    gap: var(--space-xs);
    min-height: calc(var(--space-xl) * 2.5);
    padding: var(--space-sm) var(--space-2xs);
    text-align: center;
  }
  .grid .tiles button :global(.mask-type-icon) { width: var(--space-xl); height: var(--space-xl); }
  .grid .tiles button span { font-size: var(--fs-2xs); letter-spacing: var(--track-snug); text-transform: uppercase; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%; }
  button {
    display: grid;
    grid-template-columns: var(--space-md) minmax(0, 1fr);
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
    padding: var(--space-xs);
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    font: var(--fs-xs) / 1.3 var(--mono);
    text-align: left;
    cursor: pointer;
  }
  button:hover, button:focus-visible { color: var(--text-bright); background: var(--bg-subtle); }
  .grid button { padding: var(--space-sm) var(--space-xs); background: var(--bg-subtle); border: 1px solid var(--border); border-radius: var(--radius); }
  .grid button:hover, .grid button:focus-visible { border-color: var(--primary); background: var(--primary-bg); }
  button:focus-visible { outline: none; background-image: var(--focus-line); background-position: left bottom; background-size: 100% 2px; background-repeat: no-repeat; }
</style>
