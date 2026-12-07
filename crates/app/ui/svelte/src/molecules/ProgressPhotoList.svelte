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
  import { basename } from '../../shared/path.js';
  import { reorder, reveal } from '../lib/motion-transitions.js';
  import ExportPhotoPreview from './ExportPhotoPreview.svelte';

  // Rows: { path, position, state: 'done' | 'current' | 'next', key? }; the key defaults to the path.
  let { items = [] } = $props();
</script>

<div class="photo-list">
  {#each items as item (item.key ?? item.path)}
    <div class="photo-row" class:current={item.state === 'current'} class:completed={item.state === 'done'} animate:reorder in:reveal out:reveal>
      <span class="photo-position">{item.position}</span>
      <span class="photo-icon"><ExportPhotoPreview photo={item.path} priority="background" /></span>
      <span class="photo-name" title={item.path}>{basename(item.path)}</span>
    </div>
  {/each}
</div>

<style>
  .photo-list { display: grid; gap: var(--space-3xs); min-width: 0; }
  .photo-row {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
    height: var(--space-xl);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
  }
  .photo-row.current { color: var(--text-bright); }
  .photo-row.completed { opacity: 0.55; }
  .photo-position { min-width: 2ch; flex: none; text-align: right; }
  .photo-icon {
    display: block;
    flex: none;
    width: calc(var(--space-xl) - var(--space-2xs));
    height: calc(var(--space-xl) - var(--space-2xs));
  }
  .photo-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
