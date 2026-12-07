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
  import { untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import FaceImage from '../atoms/FaceImage.svelte';
  import { showToast, t } from '../lib/library-bridge.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import PersonPicker from './PersonPicker.svelte';
  import { openContextMenu } from '../lib/context-menu.svelte.js';
  import {
    assignFaces,
    chooseCover,
    notFaces,
    people,
    peopleChanged,
    personFaces,
    rejectFaces,
    workspaceScope,
  } from '../lib/library/people.svelte.js';

  // `candidates`: the people a face can move to; `oncover` hears the face a
  // person is now shown by.
  let { personId, candidates = [], oncover } = $props();

  let picking = $state(false);

  let faces = $state([]);
  let selected = $state([]);
  let anchor = $state(null);
  let busy = $state(false);

  const scope = $derived(workspaceScope());
  const key = $derived(JSON.stringify([personId, scope, people.revision]));

  $effect(() => {
    void key;
    const id = personId;
    const current = scope;
    untrack(() => load(id, current));
  });

  async function load(id, current) {
    if (!id) return;
    try {
      const list = await personFaces(id, current);
      faces = list;
      selected = selected.filter((detection) => list.some((face) => face.detection_id === detection));
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  // A click picks a face, Shift a run of them.
  function click(event, face) {
    const id = face.detection_id;
    if (event.shiftKey && anchor) {
      const from = faces.findIndex((entry) => entry.detection_id === anchor);
      const to = faces.findIndex((entry) => entry.detection_id === id);
      if (from >= 0 && to >= 0) {
        const run = faces.slice(Math.min(from, to), Math.max(from, to) + 1).map((entry) => entry.detection_id);
        selected = [...new Set([...selected, ...run])];
        return;
      }
    }
    anchor = id;
    selected = selected.includes(id) ? selected.filter((entry) => entry !== id) : [...selected, id];
  }

  async function moveTo(person) {
    picking = false;
    await act((ids) => assignFaces(ids, person.id));
  }

  async function useAsCover() {
    const [detectionId] = selected;
    try {
      await chooseCover(personId, detectionId);
      oncover?.(faces.find((face) => face.detection_id === detectionId));
      selected = [];
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  const coverLabel = $derived.by(() => {
    const name = candidates.find((person) => person.id === personId)?.name;
    return name ? t('people.setCoverFor', { name }) : t('people.useAsCover');
  });

  // A right click acts on the face under it, or on the faces picked when it
  // is one of them.
  function menu(event, face) {
    if (!selected.includes(face.detection_id)) selected = [face.detection_id];
    openContextMenu(event, [
      [selected.length === 1 && { id: 'cover', icon: 'cover', label: coverLabel, onselect: useAsCover }],
      [
        { id: 'not-this', icon: 'reject', label: t('people.notThis'), onselect: () => act(rejectFaces) },
        { id: 'not-face', icon: 'remove', label: t('people.notFace'), onselect: () => act(notFaces) },
        { id: 'move', icon: 'transfer', label: t('people.moveTo'), onselect: () => (picking = true) },
      ],
    ]);
  }

  async function act(action) {
    busy = true;
    try {
      await action(selected);
      selected = [];
      peopleChanged();
      bumpLibraryData({ folders: false });
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      busy = false;
    }
  }
</script>

<div class="faces">
  <div class="faces-grid">
    {#each faces as face (face.detection_id)}
      <button
        type="button"
        class="faces-tile"
        class:picked={selected.includes(face.detection_id)}
        aria-pressed={selected.includes(face.detection_id)}
        aria-label={t('people.person')}
        onclick={(event) => click(event, face)}
        oncontextmenu={(event) => menu(event, face)}
      >
        <FaceImage detectionId={face.detection_id} />
      </button>
    {/each}
  </div>
  {#if selected.length}
    <div class="faces-actions">
      <span class="faces-count">{t('people.selected', { count: selected.length })}</span>
      <Button variant="ghost" size="sm" disabled={busy} onclick={() => act(rejectFaces)}>{t('people.notThis')}</Button>
      <Button variant="ghost" size="sm" disabled={busy} onclick={() => act(notFaces)}>{t('people.notFace')}</Button>
      <Button variant="ghost" size="sm" disabled={busy} onclick={() => (picking = true)}>{t('people.moveTo')}</Button>
      {#if selected.length === 1}
        <Button variant="ghost" size="sm" disabled={busy} onclick={useAsCover}>{coverLabel}</Button>
      {/if}
      <CloseButton label={t('common.close')} onclick={() => (selected = [])} />
    </div>
  {/if}
</div>

{#if picking}
  <PersonPicker label={t('people.moveTo')} {candidates} exclude={personId} onpick={moveTo} onclose={() => (picking = false)} />
{/if}

<style>
  .faces {
    position: relative;
  }

  .faces-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(7.5rem, 1fr));
    gap: var(--space-2xs);
    padding: var(--space-sm);
  }

  .faces-tile {
    position: relative;
    aspect-ratio: 1;
    overflow: hidden;
    padding: 0;
    border: 1px solid transparent;
    background: var(--bg);
    cursor: pointer;
  }

  .faces-tile:hover,
  .faces-tile:focus-visible {
    border-color: var(--border-light);
    outline: none;
  }

  .faces-tile.picked {
    border-color: var(--primary);
  }

  .faces-tile.picked::after {
    position: absolute;
    inset: 0;
    background: var(--primary-bg);
    content: '';
  }

  .faces-actions {
    position: sticky;
    bottom: var(--space-md);
    width: fit-content;
    margin: 0 auto;
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-sm);
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    font-family: var(--mono);
  }

  .faces-count {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }
</style>
