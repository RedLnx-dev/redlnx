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
  // Skin, the last gesture: a click on a person makes their two fixes, masks
  // the Masks panel does not list. The face skin is the good skin (Skin Tone
  // corrects it); the whole person is matched to it, the face left out. Both
  // run after every layer, on the frame the layers made.
  import Button from './atoms/Button.svelte';
  import Slider from './Slider.svelte';
  import SkinToneStatus from './molecules/SkinToneStatus.svelte';
  import { manualEdit, manualEditStore, selectReadable } from './lib/store-bridge.js';
  import { createMask, maskData } from './lib/masks.js';
  import { updateMaskPath } from './lib/mask-tree.js';
  import { createFacePartSelection, detectFaces, facePartContext, facePartContextIsCurrent } from './lib/face-parts.js';
  import { importThumbnail } from './lib/library-bridge.js';
  import { skinMatchStatus } from '../../features/manual-edit/api.js';
  import { t } from './lib/i18n.js';

  // Faces are looked for only while the Skin section is open.
  let { active = false } = $props();

  const SHARES = ['hue', 'chroma', 'luminance'];
  const PORTRAIT = 40;
  const masks = $derived($manualEditStore?.adjustments?.masks ?? []);
  const fixes = $derived(masks.filter((mask) => maskData(mask).adjustments?.retouch));
  const photoPath = selectReadable((state) => state?.photoPath ?? '');
  const context = selectReadable((state) => JSON.stringify([
    state?.photoPath, state?.activeVariantId, state?.adjustments?.lens_corrections ?? null, !!state?.loading,
  ]));

  let faces = $state([]);
  let frame = $state(null);
  let thumbnail = $state('');
  let chosen = $state(null);
  let busy = $state(false);
  let failure = $state('');

  const personOf = (mask) => maskData(mask).people_options?.person_index;
  const faceFix = (person) => fixes.find((mask) => personOf(mask) === person && maskData(mask).selection === 'People');
  const bodyFix = (person) => fixes.find((mask) => personOf(mask) === person && maskData(mask).selection?.Object);
  const personEdited = (person) => {
    const f = faceFix(person);
    const b = bodyFix(person);
    const tone = Number(f && maskData(f).adjustments?.skin_tone) || 0;
    const match = b && maskData(b).adjustments?.skin_match;
    const matched = match && (Number(match.hue) > 0 || Number(match.chroma) > 0 || Number(match.luminance) > 0);
    return tone > 0 || Boolean(matched);
  };
  const face = $derived(chosen == null ? null : faceFix(chosen));
  const body = $derived(chosen == null ? null : bodyFix(chosen));
  const personLabel = (person) => t('manualEdit.masks.faceParts.personNumber', { number: person + 1 });

  $effect(() => {
    if (!active) return;
    $context;
    const request = facePartContext(manualEdit.getState(), '');
    let cancelled = false;
    void detectFaces().then((result) => {
      if (cancelled || !facePartContextIsCurrent(request, manualEdit.getState(), '', result)) return;
      // Largest first: in a crowd the people the photo is about come first.
      faces = result.candidates.filter((candidate) => candidate.eligible)
        .toSorted((a, b) => b.bbox[2] * b.bbox[3] - a.bbox[2] * a.bbox[3]);
      frame = { width: result.width, height: result.height };
      if (chosen == null || !faces.some((candidate) => candidate.person_index === chosen)) {
        chosen = faces.find((candidate) => faceFix(candidate.person_index))?.person_index ?? null;
      }
    }).catch((error) => {
      if (!cancelled) failure = String(error?.message ?? error);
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

  /// The face in a square portrait, as the mask bar shows it.
  function portrait(candidate) {
    if (!thumbnail || !frame) return '';
    const [x, y, w, h] = candidate.bbox;
    const side = Math.max(w * frame.width, h * frame.height) * 1.7;
    const left = (x + w / 2) * frame.width - side / 2;
    const top = (y + h / 2) * frame.height - side * 0.55;
    const scale = PORTRAIT / side;
    return `background-image: url(${JSON.stringify(thumbnail)}); background-size: ${frame.width * scale}px ${frame.height * scale}px; background-position: ${-left * scale}px ${-top * scale}px;`;
  }

  function fixMask(fields, name, adjustments = {}) {
    const blank = maskData(createMask('Subject'));
    return { Subject: { ...blank, ...fields, name, adjustments: { ...blank.adjustments, ...adjustments, retouch: true } } };
  }

  /// The person's fixes, made once: their face skin, and the whole person
  /// prompted on the face and down the body as the mask bar's Entire person.
  async function choose(candidate) {
    const person = candidate.person_index;
    chosen = person;
    if (busy || faceFix(person)) return;
    const request = facePartContext(manualEdit.getState(), '');
    busy = true;
    failure = '';
    try {
      const options = {
        ...createMask('Subject').Subject.people_options, all_people: false, person_index: person, reference: null,
        // Face skin takes the nose with it, as the mask bar does.
        skin: true, nose: true,
      };
      const result = await createFacePartSelection(options);
      if (!facePartContextIsCurrent(request, manualEdit.getState(), '', result)) return;
      const [x, y, w, h] = candidate.bbox;
      const points = [...new Set([0.5, 2.2, 3.6].map((step) => Math.min(y + h * step, 0.97)))].map((py) => [x + w / 2, py]);
      const label = personLabel(person);
      const faceMask = fixMask(
        { id: result.maskId, selection: 'People', people_options: result.options ?? options },
        `${label}, ${t('manualEdit.retouch.skin.face')}`,
      );
      const bodyMask = fixMask(
        {
          id: crypto.randomUUID(),
          selection: { Object: { points, radius: Math.max(w, h) / 4 } },
          people_options: { ...createMask('Subject').Subject.people_options, all_people: false, person_index: person, reference: null },
        },
        `${label}, ${t('manualEdit.retouch.skin.body')}`,
        { skin_match: { target_mask: result.maskId, hue: 0, chroma: 0, luminance: 0 } },
      );
      const current = manualEdit.getState()?.adjustments?.masks ?? [];
      manualEdit.setAdjustmentField('masks', [...current, faceMask, bodyMask]);
    } catch (error) {
      failure = String(error?.message ?? error);
    } finally {
      busy = false;
    }
  }

  function remove() {
    const ids = [face, body].filter(Boolean).map((mask) => maskData(mask).id);
    const current = manualEdit.getState()?.adjustments?.masks ?? [];
    manualEdit.setAdjustmentField('masks', current.filter((mask) => !ids.includes(maskData(mask).id)));
  }

  function write(mask, path, value) {
    const current = manualEdit.getState()?.adjustments?.masks ?? [];
    manualEdit.setAdjustmentField('masks', updateMaskPath(current, maskData(mask).id, path, value));
  }

  const toneSpec = $derived({
    labelKey: 'manualEdit.retouch.skin.amount',
    min: 0, max: 100, step: 1, defaultValue: 0,
    read: () => (face ? maskData(face).adjustments.skin_tone : 0),
    commit: (value) => face && write(face, 'adjustments.skin_tone', value),
  });

  function shareSpec(field) {
    return {
      labelKey: `manualEdit.retouch.skin.${field}`,
      min: 0, max: 100, step: 1, defaultValue: 0,
      read: () => (body ? maskData(body).adjustments.skin_match?.[field] : 0),
      commit: (value) => body && write(body, 'adjustments.skin_match', { ...maskData(body).adjustments.skin_match, [field]: value }),
    };
  }
</script>

<section class="retouch-panel" aria-label={t('manualEdit.retouch.skin.title')}>
  <header>
    <span class="heading">{t('manualEdit.retouch.skin.people')} <strong>{faces.length}</strong></span>
    {#if face}
      <Button size="sm" variant="ghost" disabled={busy} onclick={remove}>{t('manualEdit.retouch.skin.remove')}</Button>
    {/if}
  </header>
  {#if faces.length}
    <div class="people" role="group" aria-label={t('manualEdit.retouch.skin.people')}>
      {#each faces as candidate (candidate.person_index)}
        {@const label = personLabel(candidate.person_index)}
        {@const edited = personEdited(candidate.person_index)}
        {@const layered = Boolean(faceFix(candidate.person_index))}
        <button
          type="button"
          class="person"
          class:on={chosen === candidate.person_index}
          class:has-layer={layered}
          class:is-edited={edited}
          aria-pressed={chosen === candidate.person_index}
          aria-label={label}
          title={label}
          disabled={busy}
          onclick={() => choose(candidate)}
        >
          <span class="portrait" style={portrait(candidate)}></span>
          {#if layered}
            <span class="person-layer-dot" class:is-edited={edited} aria-hidden="true"></span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
  {#if failure}
    <p class="hint">{failure}</p>
  {/if}
  {#if face && body}
    {#key chosen}
      <div class="editor">
        <span class="caption">{personLabel(chosen)}</span>
        <fieldset>
          <legend>{t('manualEdit.retouch.skin.tone')}</legend>
          <Slider spec={toneSpec} variant="develop" density="spacious" />
          <SkinToneStatus maskId={maskData(face).id} />
        </fieldset>
        <fieldset>
          <legend>{t('manualEdit.retouch.skin.match')}</legend>
          <div class="parameters">
            {#each SHARES as field (field)}
              <Slider spec={shareSpec(field)} variant="develop" density="spacious" />
            {/each}
          </div>
          <SkinToneStatus maskId={maskData(body).id} request={skinMatchStatus} keys="manualEdit.retouch.skin.status" />
        </fieldset>
      </div>
    {/key}
  {/if}
</section>

<style>
  .retouch-panel { min-width: 0; }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--space-xs); padding: var(--space-sm); }
  .heading, .caption { font: 600 var(--fs-2xs) / 1.4 var(--mono); color: var(--text-muted); text-transform: uppercase; letter-spacing: var(--track-snug); }
  .heading strong { margin-left: var(--space-xs); color: var(--text); }
  .people { display: flex; flex-wrap: wrap; gap: var(--space-xs); padding: 0 var(--space-sm) var(--space-sm); }
  .editor { display: grid; gap: var(--space-sm); padding: var(--space-sm); border-top: 1px solid var(--border); }
  fieldset { display: grid; gap: var(--space-3xs); min-width: 0; margin: 0; padding: 0; border: 0; }
  legend { padding: 0 0 var(--space-xs); color: var(--text-muted); font: var(--fs-2xs) / 1.4 var(--mono); }
  .parameters { display: grid; gap: var(--space-3xs); }
  .hint { margin: 0; padding: 0 var(--space-sm) var(--space-sm); color: var(--text-muted); font: var(--fs-2xs) / 1.6 var(--mono); }
  .person { position: relative; display: inline-flex; flex: none; padding: 0; color: var(--text-muted); background: transparent; border: 0; cursor: pointer; }
  .portrait {
    display: block;
    box-sizing: border-box;
    width: 40px;
    height: 40px;
    background-color: var(--bg-subtle);
    background-clip: padding-box;
    background-repeat: no-repeat;
    border: 1px solid var(--border-light);
    border-radius: 50%;
  }
  .person.has-layer .portrait { border-color: var(--primary-border); }
  .person:hover .portrait, .person:focus-visible .portrait { border-color: var(--text-muted); }
  .person:focus-visible { outline: none; }
  .person.on .portrait { border-color: var(--text-bright); box-shadow: 0 0 0 1px var(--text-bright); }
  .person.on.is-edited .portrait { border-color: var(--primary); box-shadow: 0 0 0 1px var(--primary); }
  .person-layer-dot {
    position: absolute;
    right: 0;
    bottom: 0;
    width: var(--space-xs);
    height: var(--space-xs);
    border: 1px solid var(--bg-elevated);
    border-radius: 50%;
    background: var(--text-muted);
  }
  .person-layer-dot.is-edited { background: var(--primary); }
  .person:disabled { cursor: progress; opacity: 0.55; }
</style>
