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
  // What a folder risks as a catalog's home, inline where it is chosen. Only a
  // network share is refused (by the backend); the rest is the user's call.
  import AlertMark from '../atoms/AlertMark.svelte';
  import { catalogFolder, placementNotes, placementOf } from '../lib/catalog-folder.svelte.js';

  let { path = '', tr } = $props();

  let placement = $state(null);

  $effect(() => {
    const asked = path;
    placement = null;
    if (!asked) return;
    placementOf(asked).then((found) => {
      if (asked === path) placement = found;
    });
  });

  const suggested = $derived(catalogFolder.status?.defaultParent ?? '');
  const sameAsDefault = $derived(
    Boolean(path && suggested) &&
      path.replaceAll('\\', '/').replace(/\/+$/, '').toLowerCase() ===
        suggested.replaceAll('\\', '/').replace(/\/+$/, '').toLowerCase(),
  );
  // Never warn with a speculative "may guard" banner against the default folder
  // the app itself proposed.
  const notes = $derived(
    placementNotes(placement).filter(
      (note) => !(sameAsDefault && note.key === 'settings.catalogPlaceProtected'),
    ),
  );
</script>

{#if notes.length}
  <ul class="notes" role="status">
    {#each notes as note (note.key)}
      <li>
        <span class="mark"><AlertMark size={14} /></span>
        <span>{tr(note.key, { ...note.params, suggested })}</span>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .notes {
    display: grid;
    gap: var(--space-xs);
    margin: var(--space-xs) 0 0;
    padding: var(--space-sm) var(--space-md);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    list-style: none;
  }

  li {
    display: flex;
    align-items: flex-start;
    gap: var(--space-xs);
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--sans);
    overflow-wrap: anywhere;
  }

  .mark {
    padding-top: var(--space-3xs);
    color: var(--warning);
  }
</style>
