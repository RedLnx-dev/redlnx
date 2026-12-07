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
  import FaceImage from '../atoms/FaceImage.svelte';
  import Input from '../atoms/Input.svelte';
  import ModalShell from './ModalShell.svelte';
  import { t } from '../lib/library-bridge.js';

  // Pick one of the people: the named first, narrowed by name as it is typed.
  let { label, candidates = [], exclude = null, onpick, onclose } = $props();

  const SHOWN = 60;
  let query = $state('');
  const shown = $derived.by(() => {
    const needle = query.trim().toLocaleLowerCase();
    const others = candidates.filter((person) => person.id !== exclude && !person.hidden);
    const found = needle ? others.filter((person) => person.name?.toLocaleLowerCase().includes(needle)) : others;
    return [...found.filter((person) => person.name), ...found.filter((person) => !person.name)].slice(0, SHOWN);
  });
</script>

<ModalShell overlayClass="lib-collections-overlay" dialogClass="lib-collections-coverpick" {label} {onclose}>
  <Input bind:value={query} placeholder={t('people.namePlaceholder')} autofocus />
  <div class="person-pick">
    {#each shown as person (person.id)}
      <button type="button" class="person-pick-tile" onclick={() => onpick?.(person)}>
        <FaceImage detectionId={person.cover.detection_id} />
        <span class="person-pick-name">{person.name || person.photos}</span>
      </button>
    {/each}
  </div>
</ModalShell>

<style>
  .person-pick {
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    gap: var(--space-2xs);
    max-height: 60vh;
    overflow-y: auto;
  }

  .person-pick-tile {
    position: relative;
    aspect-ratio: 1;
    overflow: hidden;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg);
    cursor: pointer;
  }

  .person-pick-tile:hover,
  .person-pick-tile:focus-visible {
    border-color: var(--primary);
    outline: none;
  }

  .person-pick-name {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    overflow: hidden;
    padding: var(--space-xs) var(--space-3xs) var(--space-3xs);
    background: var(--overlay-fade);
    color: var(--text-bright);
    font: 700 var(--fs-3xs) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
