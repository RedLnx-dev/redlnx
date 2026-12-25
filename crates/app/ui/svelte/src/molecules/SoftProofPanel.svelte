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
  import { onMount } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import PillSwitch from './PillSwitch.svelte';
  import SearchableCombobox from './SearchableCombobox.svelte';
  import { onSettledFrame } from '../../features/manual-edit/renderSession.js';
  import { listen } from '../../core/tauri.js';
  import { watchFloating } from '../lib/floating-layer.js';
  import { t } from '../lib/i18n.js';
  import { variantState } from '../lib/photo-variants.svelte.js';
  import { portal } from '../lib/portal.js';
  import {
    PROOF_SPACES,
    changeSoftProof,
    chooseProofProfile,
    createProofCopy,
    importProofProfiles,
    importedProfile,
    isProfileFile,
    listProofProfiles,
    measureGamut,
    pickProofProfiles,
    proofsPrint,
    removeProofProfile,
    setSoftProof,
    softProof,
  } from '../lib/soft-proof.svelte.js';
  import { ICONS } from '../../icons.js';

  // What the soft proof simulates, under the `anchor` that opened it.
  let { anchor, onclose } = $props();
  let panel = $state(null);
  let dragging = $state(false);
  const print = $derived(proofsPrint());
  const LIST_ID = 'soft-proof-profiles';

  const options = $derived.by(() => {
    const rows = [
      ...softProof.profiles.map((profile) => ({
        value: profile.id,
        label: profile.name,
        group: t(profile.installed ? 'softProof.installed' : 'softProof.imported'),
      })),
      ...PROOF_SPACES.map((space) => ({ value: space.id, label: space.name, group: t('softProof.spaces') })),
    ];
    const { profile, name } = softProof.options;
    // The kept profile has its name before the list of them arrives.
    return rows.some(({ value }) => value === profile) ? rows : [{ value: profile, label: name, group: '' }, ...rows];
  });
  // One pixel is not none, and the last one left is not the whole photo.
  const share = $derived.by(() => {
    const percent = softProof.share === null ? 0 : softProof.share * 100;
    if (softProof.share === null) return '';
    return percent > 0 && percent < 1 ? '<1%' : `${Math.min(Math.round(percent), percent < 100 ? 99 : 100)}%`;
  });

  onMount(() => void listProofProfiles());
  $effect(() => {
    if (softProof.pending || !softProof.options.gamutWarning) return;
    let latest = 0;
    const unsubscribe = onSettledFrame(async (frame) => {
      const request = ++latest;
      const share = frame ? await measureGamut() : null;
      if (request === latest) softProof.share = share;
    });
    return () => {
      latest++;
      unsubscribe();
    };
  });
  $effect(() => {
    if (!anchor || !panel) return;
    return watchFloating(anchor.parentElement, panel, 'bottom');
  });
  $effect(() => {
    // The open list floats outside the panel and takes its own Escape.
    const list = () => document.getElementById(LIST_ID)?.parentElement;
    const onDown = (event) => {
      if (![anchor, panel, list()].some((layer) => layer?.contains(event.target))) onclose();
    };
    const onKey = (event) => {
      if (event.key !== 'Escape' || list()) return;
      event.preventDefault();
      onclose();
    };
    document.addEventListener('pointerdown', onDown, true);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
    };
  });
  // The files of a drag are known when it enters, and again when it drops.
  $effect(() => {
    // The Windows host reports client pixels, the other hosts report points.
    const overPanel = (position) => {
      if (!panel || !position) return false;
      const scale = /Windows/.test(navigator.userAgent) ? window.devicePixelRatio : 1;
      return panel.contains(document.elementFromPoint(position.x / scale, position.y / scale));
    };
    let profiles = false;
    const handlers = {
      'tauri://drag-enter': ({ paths, position }) => {
        profiles = paths.some(isProfileFile);
        dragging = profiles && overPanel(position);
      },
      'tauri://drag-over': ({ position }) => (dragging = profiles && overPanel(position)),
      'tauri://drag-leave': () => (dragging = false),
      'tauri://drag-drop': ({ paths, position }) => {
        dragging = false;
        if (overPanel(position)) void importProofProfiles(paths.filter(isProfileFile));
      },
    };
    const listening = Object.entries(handlers).map(([name, run]) =>
      listen(name, (event) => run(event.payload)));
    return () => {
      for (const ready of listening) void ready.then((dispose) => dispose());
    };
  });
</script>

<div class="soft-proof" class:dragging bind:this={panel} use:portal role="dialog" aria-label={t('softProof.title')}>
  <header>
    <strong>{t('softProof.title')}</strong>
    <Button size="sm" variant="ghost" onclick={() => { setSoftProof(false); onclose(); }}>{t('softProof.off')}</Button>
  </header>
  <div class="profile">
    <div class="list">
      <SearchableCombobox
        id={LIST_ID}
        {options}
        value={softProof.options.profile}
        searchPlaceholder={t('softProof.search')}
        emptyLabel={t('softProof.noMatch')}
        selectedLabel={t('softProof.selected')}
        preserveOrder
        stacked
        showGroupInValue
        onchange={chooseProofProfile}
      />
    </div>
    {#if importedProfile()}
      <button
        type="button"
        class="icon"
        aria-label={t('softProof.remove')}
        title={t('softProof.remove')}
        onclick={removeProofProfile}
      >
        {@html ICONS.trash(16)}
      </button>
    {/if}
    <Button size="sm" variant="ghost" aria-label={t('softProof.add')} title={t('softProof.add')} onclick={() => void pickProofProfiles()}>
      <MenuIcon name="add" size={14} />
    </Button>
  </div>
  {#if print}
    <div class="row">
      <span class="name">{t('softProof.intent')}</span>
      <PillSwitch
        label={t('softProof.intent')}
        options={[
          { id: 'relative', label: t('softProof.relative') },
          { id: 'perceptual', label: t('softProof.perceptual') },
        ]}
        value={softProof.options.intent}
        onchange={(intent) => changeSoftProof({ intent })}
      />
    </div>
    <Checkbox
      label={t('softProof.paperWhite')}
      checked={softProof.options.paperWhite}
      onchange={(event) => changeSoftProof({ paperWhite: event.currentTarget.checked })}
    />
  {/if}
  <div class="row">
    <Checkbox
      label={t('softProof.gamutWarning')}
      checked={softProof.options.gamutWarning}
      onchange={(event) => changeSoftProof({ gamutWarning: event.currentTarget.checked })}
    />
    {#if share}<output class="share">{t('softProof.outside', { share })}</output>{/if}
  </div>
  <footer>
    <Button size="sm" variant="ghost" disabled={variantState.busy || variantState.loading || softProof.pending} onclick={createProofCopy}>
      <MenuIcon name="copy" size={13} />{t('softProof.copy')}
    </Button>
  </footer>
</div>

<style>
  .soft-proof {
    position: fixed;
    z-index: var(--z-float);
    display: grid;
    gap: var(--space-sm);
    width: min(24rem, calc(100vw - var(--space-lg)));
    padding: var(--space-sm);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }
  .soft-proof.dragging {
    border-color: var(--primary);
    background: color-mix(in srgb, var(--primary) 8%, var(--bg-elevated));
  }
  header,
  .profile,
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
  }
  header,
  .row {
    justify-content: space-between;
  }
  header strong {
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
  }
  .list {
    flex: 1;
    min-width: 0;
  }
  .row :global(.pill-switch button) {
    padding-inline: var(--space-sm);
  }
  .name {
    white-space: nowrap;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .share {
    color: var(--text-bright);
    font: 500 var(--fs-xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  footer {
    padding-top: var(--space-2xs);
    border-top: 1px solid var(--border);
  }
  .icon {
    display: grid;
    flex: none;
    place-items: center;
    padding: var(--space-3xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .icon:hover,
  .icon:focus-visible {
    color: var(--error);
    background: var(--bg-subtle);
    outline: none;
  }
</style>
