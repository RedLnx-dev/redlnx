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
  import Input from '../atoms/Input.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import GalleryCard from './GalleryCard.svelte';
  import LibraryBreadcrumb from './LibraryBreadcrumb.svelte';
  import LibraryBrowserCardGrid from './LibraryBrowserCardGrid.svelte';
  import LibraryPersonFaces from './LibraryPersonFaces.svelte';
  import LibraryPhotoBrowser from './LibraryPhotoBrowser.svelte';
  import LibrarySearchBar from './LibrarySearchBar.svelte';
  import LibraryStatusNote from './LibraryStatusNote.svelte';
  import FaceMosaic from './FaceMosaic.svelte';
  import StepFlow from './StepFlow.svelte';
  import StyleHeroCard from './StyleHeroCard.svelte';
  import ModalShell from './ModalShell.svelte';
  import PersonPicker from './PersonPicker.svelte';
  import { coreStore } from '../lib/store-bridge.js';
  import { invoke, libraryFaceCrop, libraryFaceCropUrl, showToast, t } from '../lib/library-bridge.js';
  import { bumpLibraryData, libraryFilter } from '../lib/library/library-filter.svelte.js';
  import { libraryBrowser, setBrowserLocation, setBrowserRoot } from '../lib/library/library-browser.svelte.js';
  import { libraryView } from '../lib/library/library-view.svelte.js';
  import { browseCardQuery } from '../lib/library/browse-filter.js';
  import { startSourceDrag } from '../lib/library/library-dnd.svelte.js';
  import { faceCrops } from '../lib/library/face-crops.svelte.js';
  import {
    findPeople,
    findPeopleProgress,
    groupingProgress,
    pauseFindPeople,
    recentFaces,
    PEOPLE_SORT_OPTIONS,
    setPeopleSort,
    forgetPerson,
    hidePerson,
    keepApart,
    mergePeople,
    people,
    peopleChanged,
    peopleList,
    regroupPeople,
    renamePerson,
    similarPeople,
    undoMerge,
    workspaceScope,
  } from '../lib/library/people.svelte.js';

  const POLL_MS = 3000;
  // Photos of a running pass between two readings of the list.
  const LIST_EVERY_PHOTOS = 5000;
  const GROUPING_POLL_MS = 1000;
  const PERSON_PREFIX = 'person:';
  // Cards come in pages as the list scrolls: thousands at once, each with its
  // entrance animation, hold the page's main thread.
  const PAGE = 120;

  let list = $state([]);
  let loaded = $state(false);
  let running = $state(false);
  let recognizer = $state(null);
  let downloading = $state(false);
  let progress = $state(null);
  let expanded = $state({});
  let busy = $state(false);
  let editor = $state(null);
  let forgetting = $state([]);
  let naming = $state(null);
  let selected = $state([]);
  let anchor = $state(null);
  let regrouping = $state(false);
  // The grouping that runs now: at the end of a pass, or a regroup.
  let grouping = $state(null);
  // A pass finds the faces, then groups them, matches the groups to people
  // and saves; a regroup starts at the second step.
  const RUN_STEPS = ['find', 'group', 'match', 'save'];
  const GROUPING_STEP = { faces: 1, people: 2, saving: 3, index: 3 };
  const runSteps = $derived(RUN_STEPS.map((step) => t(`people.run.${step}`)));
  const finding = $derived(running && progress?.phase !== 'people');
  const runStep = $derived(finding ? 0 : (GROUPING_STEP[grouping?.step] ?? 1));
  const runCount = $derived(finding ? progress : grouping);
  const runPercent = $derived(
    runCount?.total ? Math.min(100, Math.floor((runCount.done / runCount.total) * 100)) : null,
  );
  const clock = (seconds) => {
    const whole = Math.max(0, Math.round(seconds));
    const pad = (value) => String(value).padStart(2, '0');
    const hours = Math.floor(whole / 3600);
    return `${hours ? `${hours}:` : ''}${pad(Math.floor((whole % 3600) / 60))}:${pad(whole % 60)}`;
  };
  // The wall's progress runs over all the steps left to do, so a new step
  // does not empty it: a pass has four, a regroup the last three.
  const runProgress = $derived.by(() => {
    const first = regrouping ? 1 : 0;
    const within = runPercent === null ? 0 : runPercent / 100;
    return Math.min(1, (runStep - first + within) / (RUN_STEPS.length - first));
  });
  const runName = $derived(t(regrouping ? 'people.regrouping' : 'people.finding'));
  const runMeta = $derived(finding ? '' : grouping ? t(`people.grouping.${grouping.step}`) : '');
  const figure = (count) => `${count.done.toLocaleString()} / ${count.total.toLocaleString()}`;
  const runStats = $derived.by(() => {
    if (!finding) {
      return [{ label: runSteps[runStep], value: runPercent === null ? '—' : `${runPercent}%` }];
    }
    return [
      { label: t('people.run.photos'), value: progress?.total ? figure(progress) : '—' },
      { label: t('people.run.faces'), value: (progress?.faces ?? 0).toLocaleString() },
      { label: '', value: progress?.eta_s > 0 ? clock(progress.eta_s) : '—' },
    ];
  });
  // The pass's latest faces; a regroup draws the covers on the page.
  let recent = $state(null);
  const mosaicUrls = $derived(Object.values(faceUrls).slice(0, 48));
  const pause = () => pauseFindPeople().catch((error) => showToast(String(error), 'error'));
  let faceUrls = $state({});
  let limits = $state({});

  const active = $derived($coreStore.currentSection === 'catalog' && libraryView.mode === 'people');
  const scope = $derived(workspaceScope());
  const scopeKey = $derived(JSON.stringify(scope));
  const personId = $derived(libraryBrowser.personId);
  const current = $derived(list.find((person) => person.id === personId) ?? null);
  const cardQuery = $derived(browseCardQuery(libraryFilter.text));
  const matching = $derived(
    cardQuery ? list.filter((person) => person.name?.toLocaleLowerCase().includes(cardQuery)) : list,
  );
  const ORDERS = {
    'events:desc': (a, b) => b.events - a.events || b.photos - a.photos,
    'photos:desc': (a, b) => b.photos - a.photos || b.events - a.events,
    // The named by name, then the others as they came.
    'name:asc': (a, b) => Number(!a.name) - Number(!b.name) || (a.name ?? '').localeCompare(b.name ?? ''),
  };
  const ordered = $derived([...matching].sort(ORDERS[people.sort] ?? ORDERS['events:desc']));
  const shown = $derived(ordered.filter((person) => !person.hidden));
  // A large catalog meets thousands of people twice: the recurring are the
  // named and the MAIN_PEOPLE met in the most events, the bar rising with the
  // catalog; the rest of them wait, closed, as occasional.
  const MAIN_PEOPLE = 200;
  const mainBar = $derived.by(() => {
    const events = shown
      .filter((person) => person.events >= 2 && !person.name)
      .map((person) => person.events)
      .sort((a, b) => b - a);
    return events.length > MAIN_PEOPLE ? events[MAIN_PEOPLE] + 1 : 2;
  });
  const groups = $derived.by(() => {
    const again = shown.filter((person) => person.events >= 2);
    const recurring = again.filter((person) => person.name || person.events >= mainBar);
    return [
      { key: 'recurring', open: true, people: recurring },
      { key: 'occasional', open: false, people: again.filter((person) => !person.name && person.events < mainBar) },
      // One event's people open the page only where few people recur: a workspace, a small catalog.
      { key: 'oneEvent', open: recurring.length < PAGE, people: shown.filter((person) => person.events < 2 && person.photos >= 3) },
      { key: 'passersby', open: false, people: shown.filter((person) => person.events < 2 && person.photos < 3) },
      { key: 'hidden', open: false, people: ordered.filter((person) => person.hidden) },
    ].filter((group) => group.people.length);
  });
  const crumbs = $derived([
    { key: 'root', label: t('people.title'), onselect: () => setBrowserRoot('person') },
    ...(personId ? [{ key: personId, label: current?.name || t('people.person') }] : []),
  ]);
  const showFaces = $derived(Boolean(personId) && people.faces);
  const order = $derived(
    groups
      .filter((group) => expanded[group.key] ?? group.open)
      .flatMap((group) => group.people.slice(0, limit(group.key))),
  );
  const chosen = $derived(list.filter((person) => selected.includes(person.id)));
  const allHidden = $derived(chosen.length > 0 && chosen.every((person) => person.hidden));

  $effect(() => {
    if (!active) return;
    void scopeKey;
    void people.revision;
    const where = scope;
    untrack(() => refresh(where));
  });

  $effect(() => {
    if (!active || !running) return;
    const where = scope;
    let listedAt = untrack(() => progress?.done ?? 0);
    const timer = setInterval(async () => {
      const status = await findPeopleProgress(where).catch(() => null);
      progress = status?.last ?? null;
      if (progress?.phase === 'people') grouping = (await groupingProgress().catch(() => null)) ?? grouping;
      else grouping = null;
      recent = await recentFaces().catch(() => recent);
      if (status && !status.running) {
        running = false;
        void refresh(where);
      } else if ((progress?.done ?? 0) - listedAt >= LIST_EVERY_PHOTOS) {
        listedAt = progress.done;
        void refresh(where);
      }
    }, POLL_MS);
    return () => clearInterval(timer);
  });

  let listing = null;
  let listAgain = null;

  // Counting the people is slow on a large catalog: a refresh asked while one
  // runs waits for it and for one more, with the last scope asked.
  async function refresh(where) {
    listAgain = { where };
    if (listing) return listing;
    listing = (async () => {
      while (listAgain) {
        const next = listAgain.where;
        listAgain = null;
        await load(next);
      }
    })();
    try {
      await listing;
    } finally {
      listing = null;
    }
  }

  async function load(where) {
    try {
      const [people, status] = await Promise.all([peopleList(where), findPeopleProgress(where)]);
      if (JSON.stringify(where) !== scopeKey) return;
      list = people;
      recognizer = status ?? null;
      running = Boolean(status?.running);
      progress = status?.last ?? null;
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      loaded = true;
    }
  }

  async function run(action) {
    busy = true;
    try {
      await action();
      peopleChanged();
      bumpLibraryData({ folders: false });
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      busy = false;
    }
  }

  // Settings ask for R50 and the pass runs on SFace: R50 is not downloaded.
  const fallback = $derived(recognizer?.prefers_r50 && recognizer?.recognizer === 'sface');

  async function downloadR50() {
    downloading = true;
    try {
      await invoke('download_feature_models', { modelIds: ['arcface-r50'] });
      await refresh(scope);
      showToast(t('people.r50Ready'), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      downloading = false;
    }
  }

  async function find() {
    try {
      await findPeople(scope);
      running = true;
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  // Anonymous people come out of a regroup as new people.
  async function regroup() {
    regrouping = true;
    busy = true;
    // Between two of its steps the grouping reports none: the last one stays.
    const timer = setInterval(async () => {
      grouping = (await groupingProgress().catch(() => null)) ?? grouping;
    }, GROUPING_POLL_MS);
    try {
      await regroupPeople();
      if (personId && !current?.name && !current?.hidden) setBrowserRoot('person');
      selected = [];
      bumpLibraryData({ folders: false });
      await refresh(scope);
      showToast(t('people.regrouped', { count: list.length.toLocaleString() }), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      clearInterval(timer);
      grouping = null;
      regrouping = false;
      busy = false;
    }
  }

  // A click opens the person; Ctrl or Cmd picks people, Shift a run of them.
  function activate(event, person) {
    if (event?.shiftKey && anchor) {
      const from = order.findIndex((entry) => entry.id === anchor);
      const to = order.findIndex((entry) => entry.id === person.id);
      if (from >= 0 && to >= 0) {
        const run = order.slice(Math.min(from, to), Math.max(from, to) + 1).map((entry) => entry.id);
        selected = [...new Set([...selected, ...run])];
        return;
      }
    }
    anchor = person.id;
    if (event?.ctrlKey || event?.metaKey) {
      selected = selected.includes(person.id) ? selected.filter((id) => id !== person.id) : [...selected, person.id];
      return;
    }
    selected = [];
    setBrowserLocation('person', person.id);
  }

  // Into the named one, else the one with the most photos; the toast undoes
  // the whole gesture.
  async function mergeChosen() {
    const people = chosen;
    const into = people.find((person) => person.name) ?? people.reduce((best, person) => (person.photos > best.photos ? person : best));
    await run(async () => {
      const merges = [];
      for (const person of people) {
        if (person.id !== into.id) merges.push(await mergePeople(into.id, person.id));
      }
      selected = [];
      showToast(t('people.merged'), 'success', {
        action: t('people.undo'),
        onaction: () =>
          run(async () => {
            for (const id of merges.reverse()) await undoMerge(id);
          }),
      });
    });
  }

  async function apartChosen() {
    const [a, b] = chosen;
    await run(async () => {
      await keepApart(a.id, b.id);
      selected = [];
    });
  }

  async function hideChosen() {
    const hide = !allHidden;
    const people = chosen;
    selected = [];
    for (const person of people) await setHidden(person, hide);
  }

  // A name or a hidden flag changes one card: patched here, no reload.
  function patch(id, fields) {
    list = list.map((person) => (person.id === id ? { ...person, ...fields } : person));
  }

  async function rename(person, value) {
    const name = String(value ?? '').trim();
    const latest = list.find((entry) => entry.id === person.id) ?? person;
    if ((latest.name || '') === name) return;
    patch(person.id, { name: name || null });
    try {
      await renamePerson(person.id, name);
    } catch (error) {
      patch(person.id, { name: person.name });
      showToast(String(error), 'error');
    }
  }

  async function setHidden(person, hidden) {
    patch(person.id, { hidden });
    try {
      await hidePerson(person.id, hidden);
    } catch (error) {
      patch(person.id, { hidden: person.hidden });
      showToast(String(error), 'error');
    }
  }

  // Another person picked to become the open one.
  let merging = $state(false);

  async function mergeInto(other) {
    merging = false;
    if (current) await merge(current, other);
  }

  // The people most like the open one, to merge or keep apart.
  let similar = $state(null);
  let similarLoading = $state(false);
  const similarShown = $derived(
    (similar ?? [])
      .map((entry) => ({ ...entry, person: list.find((person) => person.id === entry.person_id) }))
      .filter((entry) => entry.person),
  );

  $effect(() => {
    void personId;
    similar = null;
    similarLoading = false;
  });

  async function toggleSimilar() {
    if (similar) {
      similar = null;
      return;
    }
    const id = personId;
    similar = [];
    similarLoading = true;
    try {
      const found = await similarPeople(id);
      if (personId === id) similar = found;
    } catch (error) {
      if (personId === id) similar = null;
      showToast(String(error), 'error');
    } finally {
      if (personId === id) similarLoading = false;
    }
  }

  async function mergeSimilar(other) {
    const into = current;
    await merge(into, other);
    similar = similar?.filter((entry) => entry.person_id !== other.id) ?? null;
  }

  async function apartSimilar(other) {
    const id = current.id;
    await run(() => keepApart(id, other.id));
    similar = similar?.filter((entry) => entry.person_id !== other.id) ?? null;
  }

  // Naming many: an input on every card, Enter goes to the next one.
  let bulk = $state(false);

  function bulkKey(event, person) {
    event.stopPropagation();
    if (event.key === 'Escape') {
      bulk = false;
      return;
    }
    if (event.key !== 'Enter' && event.key !== 'Tab') return;
    event.preventDefault();
    void rename(person, event.currentTarget.value);
    const step = event.key === 'Tab' && event.shiftKey ? -1 : 1;
    const next = order[order.findIndex((entry) => entry.id === person.id) + step];
    if (next) document.querySelector(`[data-naming="${next.id}"]`)?.focus();
  }

  function startNaming() {
    if (current) naming = { id: current.id, value: current.name || '' };
  }

  async function saveNaming(event) {
    event.preventDefault();
    const { value } = naming;
    naming = null;
    if (current) await rename(current, value);
  }

  const limit = (key) => limits[key] ?? PAGE;

  // Calls `more` while the node is near the viewport; observing again after
  // each page lets a still-visible end ask for the next one.
  function nearEnd(node, more) {
    let callback = more;
    const observer = new IntersectionObserver(
      (entries) => entries.some((entry) => entry.isIntersecting) && callback(),
      { rootMargin: '800px 0px' },
    );
    observer.observe(node);
    return {
      update(next) {
        callback = next;
        observer.unobserve(node);
        observer.observe(node);
      },
      destroy: () => observer.disconnect(),
    };
  }

  function loadFace(detectionId) {
    const id = String(detectionId);
    const known = libraryFaceCropUrl(id);
    if (known) {
      faceUrls[id] = known;
      return;
    }
    libraryFaceCrop(id)
      .then(() => (faceUrls[id] = libraryFaceCropUrl(id) ?? faceUrls[id]))
      .catch(() => {});
  }

  // The shared cache keeps the latest pictures only, and a crop can be cut
  // again: on the list, a cover whose picture it dropped or replaced is asked
  // again.
  $effect(() => {
    void faceCrops.revision;
    if (!active || personId) return;
    untrack(() => {
      for (const id of Object.keys(faceUrls)) {
        if (libraryFaceCropUrl(id) === faceUrls[id]) continue;
        delete faceUrls[id];
        loadFace(id);
      }
    });
  });

  const counted = (count, oneKey, manyKey) =>
    t(Number(count) === 1 ? oneKey : manyKey, { count: Number(count).toLocaleString() });

  function counts(person) {
    return `${counted(person.events, 'people.eventCountOne', 'people.eventCount')}, ${counted(person.photos, 'catalog.photoCountOne', 'catalog.photoCount')}`;
  }

  function personRows(person) {
    return [
      [
        { id: 'rename', icon: 'rename', label: t('people.rename'), onselect: () => (editor = { id: person.id, value: person.name || '' }) },
        {
          id: 'hide',
          icon: person.hidden ? 'view' : 'hide',
          label: t(person.hidden ? 'people.show' : 'people.hide'),
          onselect: () => setHidden(person, !person.hidden),
        },
      ],
      [{ id: 'forget', icon: 'remove', label: t('people.forget'), danger: true, onselect: () => (forgetting = [person]) }],
    ];
  }

  // Dropped on another card, the person joins it; a name it carried alone
  // goes with it. The toast undoes the merge.
  function dragPerson(event, person) {
    startSourceDrag(event, {
      kind: 'person',
      label: person.name || t('people.person'),
      count: person.photos,
      prefix: PERSON_PREFIX,
      drop: (key) => {
        const into = list.find((entry) => entry.id === key.slice(PERSON_PREFIX.length));
        if (into && into.id !== person.id) void merge(into, person);
      },
    });
  }

  async function merge(into, from) {
    await run(async () => {
      const mergeId = await mergePeople(into.id, from.id);
      const copiedName = !into.name && from.name;
      if (copiedName) await renamePerson(into.id, from.name);
      if (personId === from.id) setBrowserLocation('person', into.id);
      showToast(t('people.merged'), 'success', {
        action: t('people.undo'),
        onaction: () =>
          run(async () => {
            await undoMerge(mergeId);
            if (copiedName) await renamePerson(into.id, null);
          }),
      });
    });
  }

  async function saveName(event) {
    event.preventDefault();
    const { id, value } = editor;
    editor = null;
    const person = list.find((entry) => entry.id === id);
    if (person) await rename(person, value);
  }

  async function forget() {
    const people = forgetting;
    forgetting = [];
    await run(async () => {
      for (const person of people) await forgetPerson(person.id);
      if (people.some((person) => person.id === personId)) setBrowserRoot('person');
      selected = [];
    });
  }
</script>


<section class="lib-people">
  <LibrarySearchBar
    view="people"
    browseSortable={false}
    sort={personId ? null : { id: 'people', options: PEOPLE_SORT_OPTIONS, value: people.sort, onchange: setPeopleSort }}
  />

  {#if personId}
    <div class="lib-people-bar">
      <Button variant="ghost" size="md" onclick={() => setBrowserRoot('person')}>
        <MenuIcon name="chevron-left" size={16} />
        <span>{t('people.title')}</span>
      </Button>
      <span class="lib-people-divider" aria-hidden="true"></span>
      {#if current}
        <span class="lib-people-face"><FaceImage detectionId={current.cover.detection_id} /></span>
      {/if}
      {#if naming}
        <form class="lib-people-naming" onsubmit={saveNaming}>
          <Input
            bind:value={naming.value}
            placeholder={t('people.namePlaceholder')}
            autofocus
            onkeydown={(event) => event.key === 'Escape' && (naming = null)}
            onblur={() => (naming = null)}
          />
        </form>
      {:else}
        <button type="button" class="lib-people-name" disabled={!current} ondblclick={startNaming}>
          {current?.name || t('people.person')}
        </button>
      {/if}
      <span class="lib-people-gap"></span>
      <div class="lib-people-mode" role="group">
        <Button variant="ghost" size="sm" selected={!people.faces} aria-pressed={!people.faces} onclick={() => (people.faces = false)}>
          {t('people.photos')}
        </Button>
        <Button variant="ghost" size="sm" selected={people.faces} aria-pressed={people.faces} onclick={() => (people.faces = true)}>
          {t('people.faces')}
        </Button>
      </div>
      {#if current}
        <span class="lib-people-divider" aria-hidden="true"></span>
        <Button variant="ghost" size="sm" disabled={busy} onclick={startNaming}>
          <MenuIcon name="rename" size={14} />
          <span>{t('people.rename')}</span>
        </Button>
        <Button variant="ghost" size="sm" disabled={busy} onclick={() => setHidden(current, !current.hidden)}>
          <MenuIcon name={current.hidden ? 'view' : 'hide'} size={14} />
          <span>{t(current.hidden ? 'people.show' : 'people.hide')}</span>
        </Button>
        <Button variant="ghost" size="sm" disabled={busy} onclick={() => (merging = true)}>
          <MenuIcon name="transfer" size={14} />
          <span>{t('people.mergeWith')}</span>
        </Button>
        <Button variant="ghost" size="sm" selected={Boolean(similar)} aria-pressed={Boolean(similar)} onclick={toggleSimilar}>
          <MenuIcon name="compare" size={14} />
          <span>{t('people.similar')}</span>
        </Button>
      {/if}
    </div>
    {#if similar}
      <div class="lib-people-similar">
        {#if similarLoading}
          <LibraryStatusNote kind="loading" message={t('people.similar')} />
        {:else if !similarShown.length}
          <LibraryStatusNote message={t('people.similarNone')} />
        {:else}
          {#each similarShown as entry (entry.person_id)}
            <div class="lib-people-similar-item">
              <button type="button" class="lib-people-similar-face" onclick={() => setBrowserLocation('person', entry.person.id)}>
                <FaceImage detectionId={entry.person.cover.detection_id} />
                <span class="lib-people-similar-meta">
                  {entry.person.name || entry.person.photos}
                  <span>{Math.round(entry.similarity * 100)}%</span>
                </span>
              </button>
              <div class="lib-people-similar-acts">
                <Button variant="ghost" size="sm" disabled={busy} onclick={() => mergeSimilar(entry.person)}>{t('people.merge')}</Button>
                <Button variant="ghost" size="sm" disabled={busy} onclick={() => apartSimilar(entry.person)}>{t('people.apart')}</Button>
              </div>
            </div>
          {/each}
        {/if}
      </div>
    {/if}
  {/if}

  <LibraryPhotoBrowser
    kind="person"
    personName={current?.name ?? ''}
    scopeKey={showFaces ? null : personId}
    hasBrowseItems={!personId || showFaces}
  >
    {#snippet header()}
      {#if personId}
        {#if showFaces}
          <LibraryPersonFaces
            {personId}
            candidates={list}
            oncover={(face) => face && patch(personId, { cover: { ...face } })}
          />
        {/if}
      {:else}
        {#if loaded && list.length}
          <LibraryBreadcrumb items={crumbs} label={t('people.title')} />
        {/if}
        {#if fallback}
          <div class="lib-people-tools">
            <LibraryStatusNote kind="error" message={t('people.sfaceFallback')} />
            <Button variant="primary" size="sm" disabled={downloading} onclick={downloadR50}>
              {downloading ? t('settings.featureModelsDownloading') : t('people.downloadR50')}
            </Button>
            <small class="lib-people-license">{t('people.r50License')}</small>
          </div>
        {/if}
        {#if running || regrouping}
          <div class="lib-people-run">
            <StyleHeroCard name={runName} meta={runMeta} stats={runStats}>
              {#snippet backdrop()}
                <FaceMosaic
                  faces={finding ? recent : null}
                  urls={mosaicUrls}
                  progress={runProgress}
                />
              {/snippet}
              {#snippet actions()}
                {#if running}
                  <Button size="sm" onclick={pause}>{t('jobs.pause')}</Button>
                {/if}
              {/snippet}
            </StyleHeroCard>
            <StepFlow steps={runSteps} current={runStep} />
          </div>
        {/if}
        <div class="lib-people-tools">
          {#if !running && !regrouping && loaded}
            <Button variant={list.length ? 'ghost' : 'primary'} size="sm" disabled={busy} onclick={find}>
              <MenuIcon name="person" size={14} />
              <span>{t(scope ? 'people.find.workspace' : 'people.find.catalog')}</span>
            </Button>
            {#if list.length}
              <Button variant="ghost" size="sm" disabled={busy} onclick={regroup}>
                <MenuIcon name="regroup" size={14} />
                <span>{t('people.regroup')}</span>
              </Button>
              <Button variant="ghost" size="sm" selected={bulk} aria-pressed={bulk} onclick={() => (bulk = !bulk)}>
                <MenuIcon name="rename" size={14} />
                <span>{t('people.bulkRename')}</span>
              </Button>
            {/if}
          {/if}
        </div>

        {#if !loaded}
          <LibraryStatusNote kind="loading" message={t('people.title')} large />
        {:else if groups.length}
          <div class="lib-people-groups">
            {#each groups as group (group.key)}
              {@const open = expanded[group.key] ?? group.open}
              <section class="lib-people-group">
                <header>
                  <button type="button" class="lib-people-group-head" aria-expanded={open} onclick={() => (expanded[group.key] = !open)}>
                    <h2>{t(`people.${group.key}`)}</h2>
                    <span>{group.people.length.toLocaleString()}</span>
                  </button>
                </header>
                {#if open}
                  <LibraryBrowserCardGrid>
                    {#each group.people.slice(0, limit(group.key)) as person (person.id)}
                      <GalleryCard
                        layout="browser"
                        cover={faceUrls[String(person.cover.detection_id)] ?? null}
                        label={person.name || counts(person)}
                        fullLabel={person.name || ''}
                        meta={person.name ? counts(person) : ''}
                        menuLabel={t('people.options')}
                        muted={person.hidden}
                        selected={selected.includes(person.id)}
                        onactivate={(event) => activate(event, person)}
                        contextRows={() => personRows(person)}
                        onvisible={() => loadFace(person.cover.detection_id)}
                        dnd={{ key: `${PERSON_PREFIX}${person.id}`, label: person.name || t('people.person') }}
                        ondrag={(event) => dragPerson(event, person)}
                        naming={bulk ? bulkInput : null}
                      >
                        {#snippet bulkInput()}
                          <input
                            class="lib-people-cardname"
                            data-naming={person.id}
                            value={person.name ?? ''}
                            placeholder={t('people.namePlaceholder')}
                            aria-label={t('people.rename')}
                            onclick={(event) => event.stopPropagation()}
                            onpointerdown={(event) => event.stopPropagation()}
                            onkeydown={(event) => bulkKey(event, person)}
                            onblur={(event) => rename(person, event.currentTarget.value)}
                          />
                        {/snippet}
                        {#snippet placeholder()}
                          <svg viewBox="0 0 24 24" width="32" height="32" aria-hidden="true">
                            <circle cx="12" cy="8" r="3.5" fill="none" stroke="currentColor" stroke-width="1.4" />
                            <path d="M5 20a7 7 0 0 1 14 0" fill="none" stroke="currentColor" stroke-width="1.4" />
                          </svg>
                        {/snippet}
                      </GalleryCard>
                    {/each}
                  </LibraryBrowserCardGrid>
                  {#if group.people.length > limit(group.key)}
                    <div
                      class="lib-people-more"
                      aria-hidden="true"
                      use:nearEnd={() => (limits[group.key] = limit(group.key) + PAGE)}
                    ></div>
                  {/if}
                {/if}
              </section>
            {/each}
          </div>
        {/if}
      {/if}
    {/snippet}
  </LibraryPhotoBrowser>

  {#if merging && current}
    <PersonPicker label={t('people.mergeWith')} candidates={list} exclude={current.id} onpick={mergeInto} onclose={() => (merging = false)} />
  {/if}

  {#if chosen.length && !personId}
    <div class="lib-people-selection">
      <span class="lib-people-count">{t('people.selected', { count: chosen.length })}</span>
      <Button variant="ghost" size="sm" disabled={busy || chosen.length < 2} onclick={mergeChosen}>{t('people.merge')}</Button>
      <Button variant="ghost" size="sm" disabled={busy || chosen.length !== 2} onclick={apartChosen}>{t('people.apart')}</Button>
      <Button variant="ghost" size="sm" disabled={busy} onclick={hideChosen}>
        <MenuIcon name={allHidden ? 'view' : 'hide'} size={14} />
        <span>{t(allHidden ? 'people.show' : 'people.hide')}</span>
      </Button>
      <Button variant="ghost" size="sm" disabled={busy} onclick={() => (forgetting = chosen)}>{t('people.forget')}</Button>
      <CloseButton label={t('common.close')} onclick={() => (selected = [])} />
    </div>
  {/if}
</section>

{#if editor}
  <ModalShell
    overlayClass="lib-collections-overlay"
    dialogClass="lib-collections-editor"
    label={t('people.rename')}
    onclose={() => (editor = null)}
  >
    <form class="lib-people-form" onsubmit={saveName}>
      <Input bind:value={editor.value} placeholder={t('people.namePlaceholder')} autofocus />
      <Button variant="secondary" size="sm" type="submit">{t('catalog.collectionsSave')}</Button>
      <Button variant="ghost" size="sm" onclick={() => (editor = null)}>{t('catalog.collectionsDeleteCancel')}</Button>
    </form>
  </ModalShell>
{/if}

{#if forgetting.length}
  <ModalShell
    overlayClass="lib-collections-overlay"
    dialogClass="lib-collections-editor"
    label={t('people.forget')}
    onclose={() => (forgetting = [])}
  >
    <div class="lib-people-form">
      <span class="lib-people-question">
        {forgetting.length === 1
          ? t('people.forgetConfirm', { name: forgetting[0].name || t('people.person') })
          : t('people.forgetConfirmMany', { count: forgetting.length })}
      </span>
      <Button variant="danger" size="sm" onclick={forget}>{t('people.forget')}</Button>
      <Button variant="ghost" size="sm" onclick={() => (forgetting = [])}>{t('catalog.collectionsDeleteCancel')}</Button>
    </div>
  </ModalShell>
{/if}

<style>
  .lib-people {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .lib-people-bar {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-xs) var(--space-md);
    border-bottom: 1px solid var(--border);
    background: var(--bg);
  }

  .lib-people-divider {
    width: 1px;
    height: var(--space-md);
    background: var(--border);
  }

  .lib-people-face {
    flex: none;
    width: var(--space-xl);
    height: var(--space-xl);
    overflow: hidden;
    border-radius: var(--radius-sm);
  }

  .lib-people-name {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.2 var(--sans, inherit);
    cursor: text;
  }

  .lib-people-name:disabled {
    cursor: default;
  }

  .lib-people-naming {
    min-width: 14rem;
  }

  .lib-people-similar {
    display: flex;
    flex: none;
    gap: var(--space-sm);
    overflow-x: auto;
    padding: var(--space-sm) var(--space-md);
    border-bottom: 1px solid var(--border);
    background: var(--bg);
  }

  .lib-people-similar-item {
    display: grid;
    flex: none;
    gap: var(--space-3xs);
    width: 7.5rem;
  }

  .lib-people-similar-face {
    position: relative;
    aspect-ratio: 1;
    overflow: hidden;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    cursor: pointer;
  }

  .lib-people-similar-face:hover,
  .lib-people-similar-face:focus-visible {
    border-color: var(--primary);
    outline: none;
  }

  .lib-people-similar-meta {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    display: flex;
    justify-content: space-between;
    gap: var(--space-3xs);
    overflow: hidden;
    padding: var(--space-xs) var(--space-3xs) var(--space-3xs);
    background: var(--overlay-fade);
    color: var(--text-bright);
    font: 700 var(--fs-3xs) / 1.2 var(--mono);
    white-space: nowrap;
  }

  .lib-people-similar-acts {
    display: flex;
    justify-content: space-between;
  }

  .lib-people-selection {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-md);
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .lib-people-count {
    margin-right: auto;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .lib-people-run {
    display: grid;
    gap: var(--space-md);
    margin-bottom: var(--space-lg);
  }

  .lib-people-tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2xs);
    padding-bottom: var(--space-sm);
  }

  .lib-people-license {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .lib-people-mode {
    display: flex;
    gap: var(--space-3xs);
  }

  .lib-people-gap {
    flex: 1;
  }

  .lib-people-groups,
  .lib-people-group {
    display: flex;
    flex-direction: column;
  }

  .lib-people-groups {
    gap: var(--space-xl);
  }

  .lib-people-group {
    gap: var(--space-xs);
  }

  .lib-people-group > header {
    padding-bottom: var(--space-2xs);
    border-bottom: 1px solid var(--border);
  }

  .lib-people-group-head {
    display: flex;
    align-items: baseline;
    gap: var(--space-2xs);
    padding: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
  }

  .lib-people-group-head h2,
  .lib-people-group-head span {
    margin: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .lib-people-group-head span {
    font-variant-numeric: tabular-nums;
    opacity: 0.7;
  }

  .lib-people-group-head:hover h2,
  .lib-people-group-head:focus-visible h2 {
    color: var(--text-bright);
  }

  .lib-people-group-head:focus-visible {
    outline: none;
  }

  .lib-people-cardname {
    width: 100%;
    padding: var(--space-3xs) 0;
    border: 0;
    border-bottom: 1px solid var(--border-light);
    background: transparent;
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.2 var(--sans, inherit);
    outline: none;
  }

  .lib-people-cardname:focus {
    border-bottom-color: var(--primary);
  }

  .lib-people-more {
    height: 1px;
  }

  .lib-people-form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2xs);
  }

  .lib-people-question {
    flex-basis: 100%;
    color: var(--text);
    font: 500 var(--fs-xs) / 1.4 var(--mono);
  }
</style>
