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
  import Button from '../atoms/Button.svelte';
  import { ICONS } from '../../icons.js';
  import { t } from '../lib/i18n.js';
  let { spot, index, active, onselect, ondelete, onenabled } = $props();
</script>

<div class="spot-row" class:active class:disabled={!spot.enabled}>
  <input type="checkbox" checked={spot.enabled} aria-label={`${t('manualEdit.retouch.enabled')} ${index + 1}`}
    onchange={(event) => onenabled(event.currentTarget.checked)} />
  <button class="identity" type="button" aria-pressed={active} onclick={onselect}>
    <span class="number">{index + 1}</span>
    <span>{t(`manualEdit.retouch.${spot.mode}`)}</span>
    {#if spot.stroke}<span class="mode">{t('manualEdit.retouch.brush')}</span>{/if}
    {#if spot.source_mode && spot.source_mode !== 'independent'}
      <span class="mode">{t(`manualEdit.retouch.${spot.source_mode}`)}</span>
    {/if}
  </button>
  <Button size="sm" variant="ghost"
    aria-label={`${t('manualEdit.retouch.delete')} ${index + 1}`} onclick={ondelete}>
    {@html ICONS.trash(16)}
  </Button>
</div>

<style>
  .spot-row { display: flex; align-items: center; gap: var(--space-xs); min-height: var(--space-xl); padding: var(--space-2xs) var(--space-sm); border-bottom: 1px solid var(--border); color: var(--text-muted); }
  .spot-row:hover { background: var(--bg-subtle); }
  .spot-row.active { background: var(--primary-bg); color: var(--text-bright); }
  .identity { flex: 1; min-width: 0; display: flex; align-items: center; gap: var(--space-xs); padding: var(--space-2xs) 0; border: 0; background: transparent; color: inherit; cursor: pointer; text-align: left; font: 600 var(--fs-xs) / 1.3 var(--mono); text-transform: uppercase; }
  .identity:focus-visible { outline: none; background-image: var(--focus-line); background-position: left bottom; background-size: 100% 2px; background-repeat: no-repeat; }
  .disabled .identity { opacity: 0.55; }
  .number { font-size: var(--fs-2xs); color: var(--text-muted); min-width: var(--space-md); }
  .mode { margin-left: auto; font-size: var(--fs-2xs); font-weight: 400; text-transform: none; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; }
</style>
