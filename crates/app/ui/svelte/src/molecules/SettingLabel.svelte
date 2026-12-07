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

  let { label, help = '', note = '' } = $props();
</script>

<div class="setting-label">
  <div class="heading">
    <b>{label}</b>
    {#if help}
      <Tooltip text={help}>
        <button type="button" class="help" aria-label={`${label}: ${help}`}>
          <span aria-hidden="true">{@html ICONS.info(14)}</span>
        </button>
      </Tooltip>
    {/if}
  </div>
  {#if note}<small>{note}</small>{/if}
</div>

<style>
  .setting-label {

    min-width: 0;

  }
  .heading {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
  }
  b {
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }
  small {
    display: block;
    margin-top: var(--space-3xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .help {
    display: flex;
    padding: var(--space-3xs);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: help;
  }
  .help span {
    display: flex;
  }
  .help:hover, .help:focus-visible {
    color: var(--primary);
  }
  .help:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
</style>
