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
  // Classic's styles, in the right rail in place of the edit panels. A click
  // puts the style or the film on the open photo, so it is judged on the real
  // develop (its white balance, its camera profile); a click on the style
  // that is on takes it off.
  import AlterEgoLook from '../AlterEgoLook.svelte';
  import Button from '../atoms/Button.svelte';
  import DropTile from '../atoms/DropTile.svelte';
  import Input from '../atoms/Input.svelte';
  import EditDialog from './EditDialog.svelte';
  import MoodGallery from './MoodGallery.svelte';
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { activationHasEffect, planEntryOutcome } from '../lib/develop-style.js';
  import {
    STYLE_IMPORT_EXTENSIONS,
    coreStore,
    importStylePaths,
    isStylePath,
    onStylesData,
    pickStyleImportFiles,
    saveDevelopPreset,
    t,
  } from '../lib/styles-bridge.js';
  import { listen } from '../lib/library-bridge.js';
  import {
    activateImportedStyle,
    planStyleForPhotos,
    recordStylePrediction,
    setActiveLookPack,
    importCubeLut,
  } from '../../features/manual-edit/api.js';
  import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';
  import { showToast } from '../../shared/toast.js';

  let { active = true } = $props();

  // The store's own key for a whole-develop change: the gesture owns the
  // writes made under it.
  const HISTORY_KEY = 'adjustments';

  // The style on the photo: { id, name, lookKey, intensity }.
  let activeStyle = $state(null);
  // The develop under the style, and the one the style left: a change made by
  // hand since then makes the photo as it stands the develop under the next.
  // Raw: proxies written back would fail the store's next structured clone.
  let baseAdjustments = $state.raw(null);
  let styledAdjustments = null;
  let busy = $state(false);
  let category = $state(null);
  let filmRevision = $state(0);
  let importing = $state(false);
  // The preset being named, `{ name, group }`.
  let naming = $state(null);
  let saving = $state(false);
  let version = $state(0);

  $effect(() => onStylesData(() => (version += 1)));
  $effect(() => {
    const bump = () => (filmRevision += 1);
    window.addEventListener('redlnx:looks-imported', bump);
    return () => window.removeEventListener('redlnx:looks-imported', bump);
  });

  const styles = $derived.by(() => {
    void version;
    return ($coreStore.packs || []).flatMap((pack) => pack.substyles || []);
  });
  const hasPhoto = $derived(Boolean($manualEditStore.photoPath && $manualEditStore.adjustments));

  function forget() {
    activeStyle = null;
    baseAdjustments = null;
    styledAdjustments = null;
  }

  // Another photo has no style of this one. The store notifies on every
  // change, so the path is compared, not merely read.
  let stylePhoto = null;
  $effect(() => {
    const path = $manualEditStore.photoPath;
    if (path === stylePhoto) return;
    stylePhoto = path;
    forget();
  });

  // An imported style lives in the active look: gone with it.
  $effect(() => {
    if (activeStyle?.lookKey && $manualEditStore.activeLookPack !== activeStyle.lookKey) forget();
  });

  const same = (left, right) => JSON.stringify(left) === JSON.stringify(right);

  // The shot's own facts travel in the develop; a planned style carries none,
  // and the photo's stay.
  const CAPTURE_FIELDS = ['iso', 'focal_length', 'aperture', 'exposure_time', 'flash_used'];
  function withCapture(adjustments) {
    const filled = { ...adjustments };
    for (const field of CAPTURE_FIELDS) filled[field] ??= baseAdjustments?.[field] ?? null;
    return filled;
  }

  // The develop the next style is planned on: the one under the style on the
  // photo, put back first, or the photo as it stands.
  async function settleBase() {
    const current = manualEdit.getState().adjustments;
    if (baseAdjustments && same(current, styledAdjustments)) {
      manualEdit.setAdjustments(baseAdjustments);
    } else {
      // snapshot, not structuredClone: it also strips proxies an earlier
      // session may already have left in the store.
      baseAdjustments = $state.snapshot(current);
    }
    // The plan reads the saved develop.
    if (manualEdit.getState().saveState !== 'saved') await flushDevelopAutosave().catch(() => {});
  }

  async function putStyle(style, intensity) {
    const photoPath = $manualEditStore.photoPath;
    if (style.is_imported) {
      const activation = await activateImportedStyle(style.id, intensity, baseAdjustments);
      if (!activationHasEffect(activation)) throw new Error(t('manualEdit.stylePacks.noEffect'));
      // The preset's develop says its own film; a colour table takes its place.
      if (activation.adjustments) manualEdit.setAdjustments(withCapture(activation.adjustments), { glide: true });
      else manualEdit.setAdjustmentsPaths([['look_pack', null]], HISTORY_KEY);
      manualEdit.setActiveLookPack(activation.key || null);
      return activation.key || null;
    }
    const payload = await planStyleForPhotos(style.id, [photoPath], intensity);
    const entry = payload?.plan?.entries?.[0];
    const outcome = planEntryOutcome(entry);
    // The one abstention a single photo can meet is a photo whose pixels could not be read.
    if (outcome === 'abstain') throw t('manualEdit.toast.openFailed');
    if (outcome === 'invalid') throw new Error(t('manualEdit.stylePacks.noEffect'));
    await setActiveLookPack(null);
    manualEdit.setActiveLookPack(null);
    manualEdit.setAdjustments(withCapture(entry.verdict.adjustments), { glide: true });
    const variant = $manualEditStore.photoVariants?.find((row) => row.variantId === $manualEditStore.activeVariantId);
    if (!variant || variant.kind === 'master') {
      recordStylePrediction(payload.plan).catch((error) => console.warn('style prediction not recorded', error));
    }
    return null;
  }

  // One history step for the style, the develop put back under it included.
  async function applyStyle(style, intensity) {
    if (busy || !hasPhoto) return;
    if (activeStyle?.id === style.id && activeStyle.intensity === intensity) return void removeStyle();
    const photoPath = $manualEditStore.photoPath;
    busy = true;
    manualEdit.beginAdjustmentHistoryGesture(HISTORY_KEY);
    try {
      await settleBase();
      if ($manualEditStore.photoPath !== photoPath) return;
      const lookKey = await putStyle(style, intensity);
      activeStyle = { id: style.id, name: style.name, lookKey, intensity };
      styledAdjustments = $state.snapshot(manualEdit.getState().adjustments);
    } catch (error) {
      forget();
      showToast(t('manualEdit.stylePacks.applyFailed', { message: String(error) }), 'error');
    } finally {
      manualEdit.endAdjustmentHistoryGesture(HISTORY_KEY);
      busy = false;
    }
  }

  async function removeStyle() {
    if (!activeStyle || busy) return;
    busy = true;
    try {
      if (activeStyle.lookKey) {
        await setActiveLookPack(null);
        manualEdit.setActiveLookPack(null);
      }
      if (baseAdjustments && same(manualEdit.getState().adjustments, styledAdjustments)) {
        manualEdit.setAdjustments(baseAdjustments, { glide: true });
      }
      forget();
    } catch (error) {
      showToast(t('manualEdit.stylePacks.applyFailed', { message: String(error) }), 'error');
    } finally {
      busy = false;
    }
  }

  function restyle(intensity) {
    const style = activeStyle && styles.find((row) => row.id === activeStyle.id);
    if (style && activeStyle.intensity !== intensity) void applyStyle(style, intensity);
  }

  // `amount` is the share of the film, 0 to 1; no key takes the film off.
  async function applyFilm(key, amount) {
    if (!hasPhoto) return;
    const photoPath = $manualEditStore.photoPath;
    try {
      await setActiveLookPack(null);
      if ($manualEditStore.photoPath !== photoPath) return;
      manualEdit.setActiveLookPack(null);
      manualEdit.setAdjustmentsPaths([
        ['look_pack', key || null],
        ['look_pack_amount', key && amount < 1 ? amount : null],
      ], 'look_pack');
    } catch (error) {
      showToast(t('manualEdit.stylePacks.applyFailed', { message: String(error) }), 'error');
    }
  }

  // What is dropped on the window while the pane shows: one LUT becomes the
  // photo's film, any other set of LUTs, presets and preset folders is
  // imported whole. An XMP dropped with its photo is a sidecar, not a preset.
  // The tile lights up while the drag is over it.
  const isLut = (path) => /\.cube$/i.test(path);
  let dragging = $state(false);
  $effect(() => {
    if (!active || typeof listen !== 'function') return;
    const handlers = {
      'tauri://drag-enter': () => (dragging = true),
      'tauri://drag-leave': () => (dragging = false),
      'tauri://drag-drop': (event) => {
        dragging = false;
        const dropped = event?.payload?.paths || [];
        const paths = dropped.every(isStylePath) ? dropped : dropped.filter(isLut);
        if (paths.length === 1 && isLut(paths[0])) {
          category = 'films';
          void importLut(paths[0]);
        } else if (paths.length) {
          void importStyles(paths);
        }
      },
    };
    let disposed = false;
    const unlisteners = [];
    for (const [name, handler] of Object.entries(handlers)) {
      listen(name, handler).then((dispose) => {
        if (disposed) dispose();
        else unlisteners.push(dispose);
      });
    }
    return () => {
      disposed = true;
      dragging = false;
      unlisteners.forEach((dispose) => dispose());
    };
  });

  async function importLut(path = null) {
    if (busy || importing) return;
    importing = true;
    try {
      const imported = await importCubeLut(path);
      if (!imported) return;
      filmRevision += 1;
      const message = imported.duplicate ? 'manualEdit.lookCarousel.alreadyImported' : 'manualEdit.lookCarousel.imported';
      showToast(t(message, { name: imported.label }), 'success');
      if (hasPhoto) void applyFilm(imported.key, 1);
    } catch (error) {
      showToast(t('manualEdit.lookCarousel.importFailed', { reason: String(error) }), 'error');
    } finally {
      importing = false;
    }
  }

  async function importStyles(paths) {
    if (importing || !paths.length) return;
    importing = true;
    try {
      const rows = await importStylePaths(paths);
      const failed = rows.filter((row) => row.status === 'error');
      const summary = [
        ['imported', 'styles.importOutcomeImported'],
        ['updated', 'styles.importOutcomeUpdated'],
        ['duplicate', 'styles.importOutcomeDuplicate'],
      ]
        .map(([status, key]) => [t(key), rows.filter((row) => row.status === status).length])
        .filter(([, count]) => count)
        .map(([label, count]) => `${label}: ${count}`);
      if (summary.length) {
        category = paths.every(isLut) ? 'films' : 'community';
        showToast(summary.join(', '), 'success');
      }
      if (failed.length) {
        const [first] = failed;
        showToast(`${t('styles.importOutcomeError')}: ${failed.length}. ${first.file}: ${first.error}`, 'error');
      }
    } finally {
      importing = false;
    }
  }

  async function chooseStyles() {
    await importStyles(await pickStyleImportFiles([...STYLE_IMPORT_EXTENSIONS, 'cube']));
  }

  async function savePreset(event) {
    event?.preventDefault();
    const name = naming?.name.trim();
    if (!name || saving) return;
    saving = true;
    try {
      const duplicate = await saveDevelopPreset(
        name, naming.group.trim() || null, $state.snapshot(manualEdit.getState().adjustments),
      );
      naming = null;
      category = 'community';
      showToast(t(duplicate ? 'manualEdit.stylePacks.presetExists' : 'manualEdit.stylePacks.presetSaved', { name }), duplicate ? 'info' : 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      saving = false;
    }
  }
</script>

<div class="style-browser">
  <MoodGallery
    narrow
    everyFilm
    {active}
    revision={filmRevision}
    {activeStyle}
    disabled={busy || !hasPhoto}
    bind:category
    onstyle={applyStyle}
    onfilm={applyFilm}
    onintensity={restyle}
    onclear={removeStyle}
  >
    {#snippet detail(shown)}
      {#if shown === 'films'}
        <div class="style-detail">
          <DropTile label={t('manualEdit.lookCarousel.importLut')} armed={dragging} disabled={busy || importing} onclick={() => importLut()} />
        </div>
      {:else}
        {#if shown === 'alterego' && active}
          <div class="style-detail">
            <AlterEgoLook showLabel={false} />
          </div>
        {:else if shown === 'community'}
          <div class="style-detail">
            <DropTile label={t('styles.importTitle')} armed={dragging} disabled={importing} onclick={chooseStyles} />
          </div>
        {/if}
        <div class="style-detail">
          <!-- A colour table on the photo is no part of its develop: a preset would lose it. -->
          <Button
            variant="secondary"
            size="sm"
            block
            disabled={busy || !hasPhoto || Boolean($manualEditStore.activeLookPack)}
            onclick={() => (naming = { name: '', group: '' })}
          >
            <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
              <path d="M8 2v12M2 8h12" fill="none" stroke="currentColor" stroke-width="1.6" />
            </svg>
            {t('manualEdit.stylePacks.savePreset')}
          </Button>
        </div>
      {/if}
    {/snippet}
  </MoodGallery>
</div>

{#if naming}
  <EditDialog open compact title={t('manualEdit.stylePacks.savePreset')} onclose={() => (naming = null)}>
    <form class="preset-form" onsubmit={savePreset}>
      <Input label={t('manualEdit.stylePacks.presetName')} bind:value={naming.name} autofocus />
      <Input label={t('manualEdit.stylePacks.presetGroup')} bind:value={naming.group} />
      <!-- Enter in either field submits. -->
      <button type="submit" hidden aria-hidden="true" tabindex="-1"></button>
    </form>
    {#snippet footer()}
      <Button variant="primary" size="sm" disabled={saving || !naming?.name.trim()} onclick={savePreset}>
        {t('manualEdit.stylePacks.savePreset')}
      </Button>
    {/snippet}
  </EditDialog>
{/if}

<style>
  /* Sizes to the gallery inside the Classic accordion while the slab list caps its own height. */
  .style-browser {
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    padding: var(--space-xs);
  }
  .style-browser > :global(.mood-gallery) {
    flex: none;
  }
  .style-detail {
    flex: none;
    min-width: 0;
  }
  .preset-form {
    display: grid;
    gap: var(--space-md);
  }
</style>
