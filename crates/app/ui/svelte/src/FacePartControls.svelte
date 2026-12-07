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
  // Subject mask selection: the whole subject, then a chosen person with each
  // part as its own layer above, or everyone's parts in one mask. A photo click
  // selects the area under it instead.
  import { manualEdit, selectReadable } from './lib/store-bridge.js';
  import { createMask, defaultMaskAdjustments, isGeneratedName, isPeopleMask, maskData, maskId, maskKind, maskType } from './lib/masks.js';
  import { findMask, rootOf, updateMaskList } from './lib/mask-tree.js';
  import { maskUiState, selectMask, setClickSelect, setHoverPreview, setMaskWork, wheelScrollX } from './lib/mask-ui-state.svelte.js';
  import { clickHoverPoints, getMaskPreview } from '../../features/manual-edit/api.js';
  import { onDestroy } from 'svelte';
  import {
    FACE_PARTS, createFacePartSelection, detectFacesFor, facePartContext, facePartContextIsCurrent,
    facePartSelectionFor, rememberFacePartSelection,
  } from './lib/face-parts.js';
  import { maskPreviewOf } from './MaskOverlay.svelte';
  import { importThumbnail } from './lib/library-bridge.js';
  import { t } from './lib/i18n.js';

  // `compact`: on-photo strip, small portraits, no area button. One row at a
  // time: people, then the chosen person's parts (portrait leads back).
  let { mask, compact = false } = $props();
  const id = $derived(maskId(mask));
  const people = $derived(isPeopleMask(mask));
  const options = $derived(maskData(mask).people_options);
  // One whole person: an object found from prompts on their face and body.
  const entire = $derived(maskKind(mask) === 'Object' && options?.person_index != null);
  // A click selection draws its own raster under a RedLnx id.
  const whole = $derived(!people && maskKind(mask) !== 'Object' && !/^ed17ed/i.test(id));
  const ticked = $derived(people ? FACE_PARTS.filter((part) => options?.[part]) : []);
  // By edit frequency. Face skin includes the nose; a lone nose appears only
  // when a sidecar brought one, so it can be cleared.
  const PART_ORDER = ['skin', 'eyes', 'mouth', 'hair', 'eyebrows', 'face'];
  const shownParts = $derived(options?.nose && !options?.skin ? [...PART_ORDER, 'nose'] : PART_ORDER);
  const PORTRAIT = $derived(compact ? 30 : 40);
  const photoPath = selectReadable((state) => state?.photoPath ?? '');
  // `loading` is part of the key: a detection answered while the photo was
  // still opening is dropped, and the effect asks again once it is open.
  const context = selectReadable((state) => JSON.stringify([
    state?.photoPath, state?.activeVariantId, state?.adjustments?.lens_corrections ?? null, !!state?.loading,
  ]));
  const before = selectReadable((state) => state?.beforeAdjustments);
  let candidates = $state([]);
  // Each candidate's face box on the displayed frame, crop included.
  let displayBoxes = $state([]);
  // The detection frame the boxes are measured in, and the photo's own
  // embedded preview in that same upright frame: the face portraits.
  let frame = $state(null);
  let thumbnail = $state('');
  let busy = $state(false);
  let failure = $state('');
  let generation = 0;
  // Who the parts are for; nobody while the mask is the whole subject.
  const person = $derived(people || entire ? (options.all_people ? 'all' : String(options.person_index ?? 'all')) : null);
  // The faces largest first: in a crowd the people the photo is about come
  // before the people behind them, and the rest wait behind one more chip.
  const faces = $derived(candidates.filter((face) => face.eligible)
    .toSorted((a, b) => b.bbox[2] * b.bbox[3] - a.bbox[2] * a.bbox[3]));
  const FACES_SHOWN = 4;
  let moreFaces = $state(false);
  const shownFaces = $derived(moreFaces || faces.length <= FACES_SHOWN + 1 ? faces
    : faces.filter((face, index) => index < FACES_SHOWN || String(face.person_index) === person));
  const hiddenFaces = $derived(faces.length - shownFaces.length);
  // Why a face's parts may come out rough, said on its portrait.
  const doubts = (list) => [...new Set(list.flatMap((face) => face.uncertainty ?? []))]
    .map((reason) => t(`manualEdit.masks.faceParts.uncertainty.${reason}`)).join(', ');
  const allDoubts = $derived(people && person === 'all' ? doubts(candidates) : '');
  const picking = $derived(maskUiState.clickSelect && maskUiState.clickTarget === id);
  let browsing = $state(false);
  $effect(() => {
    setMaskWork('faceParts', busy);
    return () => setMaskWork('faceParts', false);
  });
  const showParts = $derived((people || entire) && !browsing);
  const chosen = $derived(faces.find((face) => String(face.person_index) === person));
  const masksSlice = selectReadable((state) => state?.adjustments?.masks);
  // This person's layers: their whole, and each part as a mask of its own.
  const personLayers = $derived(person == null || person === 'all' ? [] : ($masksSlice ?? []).filter((layer) => {
    const layerOptions = maskData(layer).people_options;
    return maskType(layer) === 'Subject' && !layerOptions?.all_people && String(layerOptions?.person_index) === person;
  }));
  const personLayer = $derived(personLayers.find((layer) => maskKind(layer) === 'Object'));
  const partLayer = (part) => personLayers.find((layer) => isPeopleMask(layer) && maskData(layer).people_options?.[part]);
  const partOn = (part) => (person === 'all' ? ticked.includes(part) : !!partLayer(part));
  const personLabel = (choice) => t('manualEdit.masks.faceParts.personNumber', { number: Number(choice) + 1 });

  $effect(() => {
    const selectedId = id;
    $context; $before;
    const request = facePartContext(manualEdit.getState(), maskUiState.activeId);
    let cancelled = false;
    const saved = facePartSelectionFor(selectedId, request);
    if (saved && facePartContextIsCurrent(request, manualEdit.getState(), maskUiState.activeId, saved)) {
      candidates = saved.candidates;
      displayBoxes = saved.displayBoxes ?? [];
      frame = { width: saved.width, height: saved.height };
      return;
    }
    void detectFacesFor(manualEdit.getState()).then((result) => {
      if (!cancelled && facePartContextIsCurrent(request, manualEdit.getState(), maskUiState.activeId, result)) {
        candidates = result.candidates;
        displayBoxes = result.displayBoxes ?? [];
        frame = { width: result.width, height: result.height };
      }
    }).catch((error) => {
      if (!cancelled && facePartContextIsCurrent(request, manualEdit.getState(), maskUiState.activeId)) {
        failure = String(error?.message ?? error);
      }
    });
    return () => { cancelled = true; };
  });

  $effect(() => {
    const path = $photoPath;
    thumbnail = '';
    if (!path) return;
    let current = true;
    importThumbnail(path, 'interactive').then((url) => { if (current) thumbnail = url || ''; }).catch(() => {});
    return () => { current = false; };
  });

  /// The face in a square portrait: the box widened to take the hair and
  /// the chin, mapped onto the preview as the detection frame.
  function portrait(face) {
    if (!thumbnail || !frame) return '';
    const [x, y, w, h] = face.bbox;
    const side = Math.max(w * frame.width, h * frame.height) * 1.7;
    const left = (x + w / 2) * frame.width - side / 2;
    const top = (y + h / 2) * frame.height - side * 0.55;
    const scale = PORTRAIT / side;
    return `background-image: url(${JSON.stringify(thumbnail)}); background-size: ${frame.width * scale}px ${frame.height * scale}px; background-position: ${-left * scale}px ${-top * scale}px;`;
  }

  /// Hover preview of a person: the Subject joined to their face box (soft
  /// edge a few pixels out), the box alone where the Subject misses. Requests
  /// are cached, so a sweep asks once per photo and geometry.
  const subjectPreviews = new Map();
  const personPreviews = new Map();
  let hovering = null;
  async function hoverPerson(face) {
    const box = displayBoxes[candidates.indexOf(face)];
    if (!box) return;
    hovering = face;
    const state = manualEdit.getState();
    const key = JSON.stringify([state?.photoPath, state?.adjustments?.transform ?? null, state?.adjustments?.lens_corrections ?? null]);
    // Same click-model prompt as the person's mask, so close people stay
    // apart in the hover (the subject map alone merges them).
    const personKey = `${key}|${candidates.indexOf(face)}`;
    let drawing = personPreviews.get(personKey);
    if (!drawing) {
      drawing = clickHoverPoints(personPoints(box)).then((reply) =>
        reply?.weights ? { width: reply.width, height: reply.height, weights: Uint8Array.from(reply.weights) } : null)
        .catch(() => null);
      personPreviews.set(personKey, drawing);
    }
    const drawn = await drawing;
    if (hovering !== face) return;
    if (drawn) {
      setHoverPreview(drawn);
      return;
    }
    personPreviews.delete(personKey);
    let request = subjectPreviews.get(key);
    if (!request) {
      request = getMaskPreview('', 'Subject', 100, false, true, state?.adjustments?.transform).then(maskPreviewOf).catch(() => null);
      subjectPreviews.set(key, request);
    }
    const subject = await request;
    if (!subject?.weights && subjectPreviews.get(key) === request) subjectPreviews.delete(key);
    if (hovering !== face) return;
    setHoverPreview(subject?.weights ? personPreview(subject, box) : null);
  }
  function hoverOff() {
    hovering = null;
    setHoverPreview(null);
  }
  onDestroy(hoverOff);

  /// The face and down the body, as `entirePerson` prompts, in the displayed
  /// frame the hover is asked in.
  function personPoints([left, top, right, bottom]) {
    const height = bottom - top;
    return [...new Set([0.5, 2.2, 3.6].map((step) => Math.min(top + height * step, 0.97)))]
      .map((y) => ({ x: (left + right) / 2, y, positive: true }));
  }

  function personPreview({ width, height, weights }, [left, top, right, bottom]) {
    const clampTo = (value, size) => Math.min(size - 1, Math.max(0, Math.floor(value * size)));
    const [x0, x1, y0, y1] = [clampTo(left, width), clampTo(right, width), clampTo(top, height), clampTo(bottom, height)];
    const out = new Uint8Array(width * height);
    const queue = [];
    const reach = new Uint8Array(width * height);
    for (let y = y0; y <= y1; y += 1) {
      for (let x = x0; x <= x1; x += 1) {
        const index = y * width + x;
        if (weights[index] >= 128) { reach[index] = 1; queue.push(index); }
      }
    }
    if (!queue.length) {
      for (let y = y0; y <= y1; y += 1) out.fill(255, y * width + x0, y * width + x1 + 1);
      return { width, height, weights: out };
    }
    // The solid subject from the face, then up to EDGE pixels of its fringe.
    const EDGE = 6;
    for (let head = 0; head < queue.length; head += 1) {
      const index = queue[head];
      out[index] = weights[index];
      const x = index % width;
      const step = reach[index];
      for (const next of [x > 0 ? index - 1 : -1, x < width - 1 ? index + 1 : -1, index - width, index + width]) {
        if (next < 0 || next >= weights.length || reach[next]) continue;
        const solid = weights[next] >= 128;
        if ((solid && step === 1) || (weights[next] > 12 && step <= EDGE)) {
          reach[next] = solid && step === 1 ? 1 : step + 1;
          queue.push(next);
        }
      }
    }
    return { width, height, weights: out };
  }

  function commit(update) {
    const masks = manualEdit.getState()?.adjustments?.masks ?? [];
    if (findMask(masks, id)) manualEdit.setAdjustmentField('masks', updateMaskList(masks, id, update));
  }

  /// `split`: name of a new parts mask placed right above the shown one (the
  /// first mask is the top layer; below a whole person it would be painted
  /// over).
  async function recompute(next, split = '') {
    if (busy) return;
    const request = ++generation;
    const selectedId = id;
    const requestContext = facePartContext(manualEdit.getState(), maskUiState.activeId);
    busy = true;
    failure = '';
    try {
      const result = await createFacePartSelection(next);
      const state = manualEdit.getState();
      const masks = state.adjustments?.masks ?? [];
      if (request !== generation || !facePartContextIsCurrent(requestContext, state, maskUiState.activeId, result) ||
        !findMask(masks, selectedId)) return;
      rememberFacePartSelection(result, requestContext);
      const fields = { id: result.maskId, selection: 'People', people_options: result.options ?? next };
      const at = masks.indexOf(rootOf(masks, selectedId));
      manualEdit.setAdjustmentField('masks', split
        ? [...masks.slice(0, at), { Subject: { ...maskData(createMask('Subject')), ...fields, name: split } }, ...masks.slice(at)]
        : updateMaskList(masks, selectedId, (data) => ({ ...data, ...fields })));
      selectMask(result.maskId);
    } catch (error) {
      if (facePartContextIsCurrent(requestContext, manualEdit.getState(), maskUiState.activeId)) {
        failure = String(error?.message ?? error);
      }
    } finally {
      if (request === generation) busy = false;
    }
  }

  function personOptions(choice) {
    return { all_people: choice === 'all', person_index: choice === 'all' ? null : Number(choice), reference: null };
  }

  /// Back to the whole subject: the shared salient layer under a plain id.
  function wholeSubject() {
    const fresh = crypto.randomUUID();
    commit((data) => {
      const { selection: _selection, ...rest } = data;
      return { ...rest, id: fresh, people_options: createMask('Subject').Subject.people_options };
    });
    selectMask(fresh);
  }

  /// One whole person: click model prompted on the face and down the body, as
  /// an object mask. Body points outside the frame clamp to its bottom edge (a
  /// face-only prompt selects just the glasses in a close-up). An existing
  /// person layer is selected; a part keeps its layer and the person comes on
  /// top as a new mask.
  function entirePerson(choice) {
    const masks = manualEdit.getState()?.adjustments?.masks ?? [];
    const existing = masks.find((layer) => maskKind(layer) === 'Object' &&
      String(maskData(layer).people_options?.person_index) === choice);
    if (existing) {
      selectMask(maskId(existing));
      return;
    }
    const face = faces.find((candidate) => String(candidate.person_index) === choice);
    if (!face) return;
    const [x, y, w, h] = face.bbox;
    const points = [...new Set([0.5, 2.2, 3.6].map((step) => Math.min(y + h * step, 0.97)))].map((py) => [x + w / 2, py]);
    const fresh = crypto.randomUUID();
    const fields = {
      id: fresh,
      selection: { Object: { points, radius: Math.max(w, h) / 4 } },
      people_options: { ...createMask('Subject').Subject.people_options, ...personOptions(choice) },
    };
    // Only an unadjusted whole subject becomes the person; otherwise the
    // person is a new mask.
    const current = findMask(masks, id);
    const untouched = current &&
      JSON.stringify(maskData(current).adjustments ?? {}) === JSON.stringify(defaultMaskAdjustments());
    if ((people && person !== 'all') || !untouched) {
      manualEdit.setAdjustmentField('masks', [{ Subject: { ...maskData(createMask('Subject')), ...fields, name: personLabel(choice) } }, ...masks]);
    } else {
      commit((data) => ({ ...data, ...fields, name: isGeneratedName(data.name) ? personLabel(choice) : data.name }));
    }
    selectMask(fresh);
  }

  /// A part of the chosen person: its layer when it has one, else a new
  /// layer above. Everyone's parts are ticked in the one mask instead.
  function choosePart(part) {
    if (person === 'all') {
      togglePart(part, !ticked.includes(part));
      return;
    }
    const layer = partLayer(part);
    if (layer) {
      selectMask(maskId(layer));
      return;
    }
    void recompute({
      ...createMask('Subject').Subject.people_options, face: false, ...personOptions(person),
      [part]: true, ...(part === 'skin' ? { nose: true } : {}),
    }, t('manualEdit.masks.faceParts.partName', { person: personLabel(person), part: t(`manualEdit.masks.faceParts.parts.${part}`) }));
  }

  function togglePart(part, enabled) {
    const next = { ...options, [part]: enabled, ...(part === 'skin' ? { nose: enabled } : {}) };
    if (enabled && part !== 'face') next.face = false;
    if (enabled && part === 'face') {
      for (const other of FACE_PARTS) if (other !== 'face') next[other] = false;
    }
    if (!FACE_PARTS.some((name) => next[name])) {
      wholeSubject();
      return;
    }
    void recompute(next);
  }

  /// A person's portrait: the whole person; everyone: their faces.
  function choosePerson(choice) {
    browsing = false;
    if (choice === person) return;
    if (choice !== 'all') {
      entirePerson(choice);
      return;
    }
    const base = people ? options : createMask('Subject').Subject.people_options;
    void recompute({ ...base, ...personOptions(choice) });
  }
</script>

{#snippet partIcon(part)}
  <svg class="part-icon" viewBox="0 0 16 16" aria-hidden="true">
    {#if part === 'entire'}
      <circle cx="8" cy="4" r="2" /><path d="M4.5 14.5c0-4 1.4-6.5 3.5-6.5s3.5 2.5 3.5 6.5" />
    {:else if part === 'face'}
      <ellipse cx="8" cy="8" rx="4.5" ry="5.5" />
    {:else if part === 'skin'}
      <ellipse cx="8" cy="8" rx="4.5" ry="5.5" /><path d="M5.5 9.5h.01M10.5 9.5h.01M6.5 11.5h.01M9.5 11.5h.01" />
    {:else if part === 'eyes'}
      <path d="M2 8s2.5-3.5 6-3.5S14 8 14 8s-2.5 3.5-6 3.5S2 8 2 8Z" /><circle cx="8" cy="8" r="1.5" />
    {:else if part === 'eyebrows'}
      <path d="M2.5 8c1.2-1.6 2.9-1.9 4.5-1.2M9 6.8c1.6-.7 3.3-.4 4.5 1.2" />
    {:else if part === 'mouth'}
      <path d="M2.5 8c1.6-1.6 3.4-2.1 5.5-1.1 2.1-1 3.9-.5 5.5 1.1-1.6 2.2-3.4 3.2-5.5 3.2S4.1 10.2 2.5 8ZM2.5 8h11" />
    {:else if part === 'hair'}
      <path d="M3.5 14C3.5 7 5.3 2.5 8 2.5s4.5 4.5 4.5 11.5M6 14c0-5 .7-7.5 2-7.5s2 2.5 2 7.5" />
    {:else if part === 'nose'}
      <path d="M8 3v7.2c-1.3.2-2.3.8-2.3 1.6M8 10.2c1.3.2 2.3.8 2.3 1.6" />
    {/if}
  </svg>
{/snippet}

{#snippet everyone()}
  <svg viewBox="0 0 18 18" aria-hidden="true"><circle cx="6.5" cy="6" r="2.2" /><circle cx="12" cy="6.5" r="1.8" /><path d="M2.5 14.5c.4-2.6 1.8-4 4-4s3.6 1.4 4 4M10.5 10.8c1.9.1 3.1 1.3 3.5 3.7" /></svg>
{/snippet}

<div class="subject-selection" class:compact>
  {#if showParts}
    <div class="row" use:wheelScrollX role="group" aria-label={t('manualEdit.masks.faceParts.partsLabel')}>
      <button type="button" class="person back" title={t('manualEdit.masks.faceParts.people')}
        aria-label={t('manualEdit.masks.faceParts.people')} disabled={busy} onclick={() => (browsing = true)}>
        <svg class="chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="M10 3.5 5.5 8l4.5 4.5" /></svg>
        {#if chosen}
          <span class="portrait on" style={portrait(chosen)} title={doubts([chosen]) || null}>{#if doubts([chosen])}<span class="doubt"></span>{/if}</span>
        {:else}
          <span class="portrait icon on" title={allDoubts || null}>{@render everyone()}{#if allDoubts}<span class="doubt"></span>{/if}</span>
        {/if}
      </button>
      <span class="who-sep" aria-hidden="true"></span>
      {#if person !== 'all'}
        <button type="button" role="checkbox" class="chip" class:on={!!personLayer}
          aria-checked={!!personLayer} aria-current={entire || null}
          disabled={busy || entire} onclick={() => entirePerson(person)}>{@render partIcon('entire')}<span class="label keep">{t('manualEdit.masks.faceParts.entirePerson')}</span></button>
        <span class="who-sep" aria-hidden="true"></span>
      {/if}
      {#each shownParts as part (part)}
        {@const label = t(`manualEdit.masks.faceParts.parts.${part}`)}
        <button type="button" role="checkbox" class="chip" class:on={partOn(part)}
          aria-checked={partOn(part)} aria-current={(people && ticked.includes(part)) || null}
          disabled={busy} onclick={() => choosePart(part)}>{@render partIcon(part)}<span class="label">{label}</span></button>
      {/each}
    </div>
  {:else}
    <div class="row" use:wheelScrollX role="group" aria-label={t('manualEdit.masks.faceParts.person')}>
      <button type="button" role="radio" class="person" class:on={whole} aria-checked={whole} disabled={busy || whole} onclick={wholeSubject}
        title={t('manualEdit.masks.faceParts.wholeSubject')} aria-label={t('manualEdit.masks.faceParts.wholeSubject')}>
        <span class="portrait icon"><svg viewBox="0 0 18 18" aria-hidden="true"><circle cx="9" cy="6" r="2.5" /><path d="M4.5 15c.4-3 2-4.5 4.5-4.5s4.1 1.5 4.5 4.5" /></svg></span>
      </button>
      {#if faces.length}<span class="who-sep" aria-hidden="true"></span>{/if}
      {#each shownFaces as face (face.person_index)}
        {@const key = String(face.person_index)}
        {@const label = t('manualEdit.masks.faceParts.personNumber', { number: face.person_index + 1 })}
        {@const doubt = doubts([face])}
        <button type="button" role="radio" class="person" class:on={person === key} aria-checked={person === key}
          title={doubt ? `${label}, ${doubt}` : label} aria-label={label} disabled={busy} onclick={() => choosePerson(key)}
          onpointerenter={() => hoverPerson(face)} onpointerleave={hoverOff}>
          <span class="portrait" style={portrait(face)}>{#if doubt}<span class="doubt"></span>{/if}</span>
        </button>
      {/each}
      {#if hiddenFaces > 0}
        <button type="button" class="person" disabled={busy} onclick={() => (moreFaces = true)}
          aria-label={t('manualEdit.masks.faceParts.moreFaces', { count: hiddenFaces })}>
          <span class="portrait icon more">+{hiddenFaces}</span>
        </button>
      {/if}
      {#if faces.length > 1}
        <button type="button" role="radio" class="person" class:on={person === 'all'} aria-checked={person === 'all'}
          title={t('manualEdit.masks.faceParts.all')} aria-label={t('manualEdit.masks.faceParts.all')}
          disabled={busy} onclick={() => choosePerson('all')}>
          <span class="portrait icon">{@render everyone()}</span>
        </button>
      {/if}
      {#if !compact}
        <button type="button" class="person pick-person" class:on={picking} aria-pressed={picking} disabled={busy}
          title={t('manualEdit.masks.clickSelect.pick')} aria-label={t('manualEdit.masks.clickSelect.pick')}
          onclick={() => setClickSelect(!picking, id)}>
          <span class="portrait icon"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2 5.5V2h3.5M10.5 2H14v3.5M14 10.5V14h-3.5M5.5 14H2v-3.5" /><circle cx="8" cy="8" r="1.1" /></svg></span>
        </button>
      {/if}
    </div>
  {/if}
  {#if failure}<div class="status failure" role="status">{failure}</div>{/if}
</div>

<style>
  .subject-selection { display: grid; gap: var(--space-xs); min-width: 0; }
  /* One row that scrolls rather than wraps: the strip never grows past the bar. */
  .row { display: flex; align-items: center; gap: var(--space-2xs); min-width: 0; overflow-x: auto; scrollbar-width: none; }
  .person {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    padding: 0;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    cursor: pointer;
  }
  .portrait {
    position: relative;
    display: grid;
    place-items: center;
    box-sizing: border-box;
    width: 40px;
    height: 40px;
    background-color: var(--bg-subtle);
    background-clip: padding-box;
    background-repeat: no-repeat;
    border: 1px solid var(--border-light);
    border-radius: 50%;
  }
  .portrait svg { width: var(--space-md); height: var(--space-md); fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
  .pick-person .portrait circle { fill: currentColor; stroke: none; }
  /* A face whose parts may come out rough: the reason is in the title. */
  .doubt { position: absolute; top: -1px; right: -1px; width: var(--space-2xs); height: var(--space-2xs); border-radius: 50%; background: var(--warning); box-shadow: 0 0 0 1px var(--bg-elevated); }
  .portrait.more { font: 600 var(--fs-xs) / 1 var(--mono); }
  .chevron { width: var(--space-sm); height: var(--space-sm); fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }
  .person:hover .portrait, .person:focus-visible .portrait { border-color: var(--text-muted); }
  .person:hover, .person:focus-visible { color: var(--text-bright); outline: none; }
  .person.on { color: var(--primary); }
  .person.on .portrait, .portrait.on { color: var(--primary); border-color: var(--primary); box-shadow: 0 0 0 1px var(--primary); }
  .person:disabled { cursor: progress; opacity: 0.55; }
  .person.on:disabled { cursor: default; opacity: 1; }
  .pick-person { margin-left: auto; }
  .who-sep { flex: none; align-self: stretch; width: 1px; margin: var(--space-3xs) var(--space-3xs); background: var(--border-light); }
  .chip {
    display: inline-flex;
    flex: none;
    align-items: center;
    padding: var(--space-3xs) var(--space-xs);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius);
    font: var(--fs-2xs) / 1.3 var(--mono);
    white-space: nowrap;
    cursor: pointer;
  }
  /* The icon alone until the pointer or the focus is on the chip, or the
     chip is on: then its name opens beside it. */
  .label {
    max-width: 0;
    margin-left: 0;
    overflow: hidden;
    opacity: 0;
    white-space: nowrap;
    transition: max-width var(--dur-base) var(--ease-out), margin-left var(--dur-base) var(--ease-out), opacity var(--dur-fast) var(--ease-out);
  }
  .chip:hover .label, .chip:focus-visible .label, .chip.on .label, .label.keep {
    max-width: 20ch;
    margin-left: var(--space-3xs);
    opacity: 1;
  }
  .part-icon { flex: none; width: var(--space-sm); height: var(--space-sm); fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
  .chip:hover, .chip:focus-visible { color: var(--text-bright); background: var(--bg-subtle); outline: none; }
  .chip.on { color: var(--primary); background: var(--primary-bg); }
  .chip.on:disabled { cursor: default; opacity: 1; }
  .chip:disabled { cursor: progress; opacity: 0.55; }
  .compact .portrait { width: 30px; height: 30px; }
  .compact .portrait svg { width: var(--space-sm); height: var(--space-sm); }
  .compact .chip { padding: var(--space-3xs) var(--space-2xs); font-size: var(--fs-3xs); }
  .status { color: var(--text-muted); font: var(--fs-xs) / 1.4 var(--mono); }
  .failure { color: var(--error); }
</style>
