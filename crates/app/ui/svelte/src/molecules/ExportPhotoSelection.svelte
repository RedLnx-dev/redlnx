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
  import Button from '../atoms/Button.svelte';
  import ExportPhotoPreview from './ExportPhotoPreview.svelte';
  import { ICONS } from '../../icons.js';
  let { photos = [], label, tr } = $props();
  let expanded = $state(false);
  let page = $state(0);
  const PAGE_SIZE = 24;
  const pages = $derived(Math.max(1, Math.ceil(photos.length / PAGE_SIZE)));
  const shownPage = $derived(Math.min(page, pages - 1));
  const shown = $derived(photos.slice(shownPage * PAGE_SIZE, (shownPage + 1) * PAGE_SIZE));
  const name = (photo) => basename(typeof photo === 'string' ? photo : photo?.path);
</script>

<details bind:open={expanded} class="photo-selection">
  <summary>
    <span class="strip" aria-hidden="true">
      {#each photos.slice(0, 4) as photo, index (index)}<span class="chip"><ExportPhotoPreview {photo} /></span>{/each}
      {#if photos.length > 4}<span class="more">+{photos.length - 4}</span>{/if}
    </span>
    <b>{label}</b>
    <span class="expand" aria-hidden="true">{@html ICONS.chevronDown(14)}</span>
  </summary>
  {#if expanded}
    <div class="photo-grid">
      {#each shown as photo, index (`${shownPage}:${index}`)}
        <div class="photo-item" title={typeof photo === 'string' ? photo : photo.path}>
          <span class="thumb"><ExportPhotoPreview {photo} /></span>
          <span>{name(photo)}</span>
        </div>
      {/each}
    </div>
    {#if pages > 1}
      <div class="pages">
        <Button variant="ghost" size="sm" disabled={shownPage === 0} onclick={() => (page = shownPage - 1)}>{tr('workbench.exportPrevious')}</Button>
        <span>{shownPage + 1} / {pages}</span>
        <Button variant="ghost" size="sm" disabled={shownPage === pages - 1} onclick={() => (page = shownPage + 1)}>{tr('workbench.exportNext')}</Button>
      </div>
    {/if}
  {/if}
</details>

<style>
  .photo-selection { padding: var(--space-xs); border: 1px solid var(--border); border-radius: var(--radius); background: var(--bg-subtle); }
  summary { display: flex; align-items: center; gap: var(--space-sm); cursor: pointer; }
  .expand { display: flex; margin-left: auto; color: var(--text-muted); }
  details[open] .expand { transform: rotate(180deg); }
  b { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-xs); }
  .strip { --photo-stack-overlap: calc(-1 * var(--space-sm)); display: flex; align-items: center; flex-shrink: 0; }
  .chip { width: calc(var(--space-xl) * 1.4); height: var(--space-xl); }
  .chip + .chip { margin-left: var(--photo-stack-overlap); }
  .more { margin-inline: var(--space-xs); font-size: var(--fs-xs); }
  .photo-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(9rem, 1fr)); gap: var(--space-xs); max-height: 16rem; overflow-y: auto; margin-top: var(--space-sm); }
  .photo-item { display: grid; gap: var(--space-2xs); min-width: 0; }
  .photo-item > span:last-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: var(--fs-2xs); }
  .thumb { height: 5rem; }
  .pages { display: flex; justify-content: flex-end; align-items: center; gap: var(--space-xs); margin-top: var(--space-xs); font-size: var(--fs-xs); }
</style>
