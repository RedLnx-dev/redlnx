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
  import { ICONS } from '../../icons.js';
  import BrandLogo from '../atoms/BrandLogo.svelte';
  import { APPEARANCE_EVENT, logoSrc, readAppearance } from '../../features/appearance.js';
  import {
    NATIVE_TITLE_BAR_EVENT,
    readNativeTitleBarEnabled,
    supportsNativeTitleBarSetting,
  } from '../../features/settings/native-title-bar.js';
  import Button from '../atoms/Button.svelte';
  import { EDIT_SECTIONS, t, navigateTo, onSectionChanged } from '../lib/shell-bridge.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { openImport } from '../lib/library/library-ingress.svelte.js';
  import { jobsStore, refreshJobs, startJobsPolling } from '../lib/jobs-store.svelte.js';
  import { maskUiState } from '../lib/mask-ui-state.svelte.js';
  import { selectReadable } from '../lib/store-bridge.js';
  import SystemStatusModal from '../molecules/SystemStatusModal.svelte';
  import DenoiseProgressModal from '../molecules/DenoiseProgressModal.svelte';
  import EngineCompileModal from '../molecules/EngineCompileModal.svelte';
  import { watchEngineCompile } from '../lib/engine-compile.js';
  import { openLibrarySearch } from '../lib/library/library-navigate.js';
  import { secondWindow, toggleSecondWindow, watchSecondWindow } from '../lib/second-window.svelte.js';
  import ImportModal from './ImportModal.svelte';
  import ContextMenu from '../molecules/ContextMenu.svelte';
  import TrainingLock from '../molecules/TrainingLock.svelte';
  import LibraryFailureModal from './LibraryFailureModal.svelte';
  import CatalogChooser from './CatalogChooser.svelte';
  import IptcDialog from '../molecules/IptcDialog.svelte';
  import PhotoRenameModal from '../molecules/PhotoRenameModal.svelte';
  import PhotoMergeModal from '../molecules/PhotoMergeModal.svelte';
  import PrintWorkspace from './PrintWorkspace.svelte';
  import EditModeSwitch from '../molecules/EditModeSwitch.svelte';

  let active = $state('home');
  const editing = $derived(Object.values(EDIT_SECTIONS).includes(active));
  let lang = $state(document.documentElement.lang || 'en');
  let jobsOpen = $state(false);
  let denoiseOpen = $state(false);
  const denoiseJob = $derived(jobsStore.rows.find((row) => row.def.key === 'denoise-precompute'));
  const denoiseProgress = $derived(denoiseJob?.progress ?? null);

  // Every animated frame of the page is composed on the GPU the models use (on
  // macOS by the window server): while heavy GPU work runs, html[data-gpu-busy]
  // rests the page's loops (styles/motion.css, styles/loops.css, MotionOverlay),
  // whatever the user's motion setting.
  const GPU_JOBS = new Set(['denoise-precompute', 'export', 'embedding', 'semantic']);
  const denoisePending = selectReadable((state) => Boolean(state?.denoisePending));
  const gpuBusy = $derived(
    jobsStore.rows.some((row) => row.running && GPU_JOBS.has(row.def.key)) ||
      Boolean(jobsStore.training || jobsStore.engineCompile) ||
      maskUiState.working.length > 0 ||
      $denoisePending,
  );
  $effect(() => {
    document.documentElement.toggleAttribute('data-gpu-busy', gpuBusy);
    window.dispatchEvent(new CustomEvent('redlnx:motion-changed'));
  });

  // Only borderless Linux/macOS windows drag from the topbar; Windows keeps its
  // native title bar, so a drag region on the nav would hijack clicks.
  const canUseBorderlessDrag = supportsNativeTitleBarSetting();
  let nativeTitleBar = $state(readNativeTitleBarEnabled());
  const topbarDragEnabled = $derived(canUseBorderlessDrag && !nativeTitleBar);
  $effect(() => {
    if (!canUseBorderlessDrag) return;
    const sync = () => { nativeTitleBar = readNativeTitleBarEnabled(); };
    window.addEventListener(NATIVE_TITLE_BAR_EVENT, sync);
    return () => window.removeEventListener(NATIVE_TITLE_BAR_EVENT, sync);
  });

  // The first refresh reads jobsStore.policies: tracked, a new list would tear
  // the listeners down and drop the events in between.
  $effect(() => untrack(() => startJobsPolling()));
  $effect(() => watchEngineCompile());
  $effect(() => watchSecondWindow());

  // The user's logo from Settings > Appearance replaces the mark until restored.
  let userLogo = $state(logoSrc(readAppearance().logo));
  $effect(() => {
    const refresh = () => { userLogo = logoSrc(readAppearance().logo); };
    window.addEventListener(APPEARANCE_EVENT, refresh);
    return () => window.removeEventListener(APPEARANCE_EVENT, refresh);
  });

  $effect(() => {
    const openJobs = () => { jobsOpen = true; };
    window.addEventListener('redlnx:open-jobs', openJobs);
    return () => window.removeEventListener('redlnx:open-jobs', openJobs);
  });
  $effect(() => {
    const openDenoise = () => {
      denoiseOpen = true;
      void refreshJobs();
    };
    window.addEventListener('redlnx:open-denoise-progress', openDenoise);
    return () => window.removeEventListener('redlnx:open-denoise-progress', openDenoise);
  });

  // Mirror the canonical active section (any source: nav, keyboard, chip, code).
  $effect(() => onSectionChanged((section) => { active = section; }));

  $effect(() => {
    const obs = new MutationObserver(() => { lang = document.documentElement.lang || 'en'; });
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ['lang'] });
    return () => obs.disconnect();
  });
  const tr = (key, params) => { void lang; return t(key, params); };

  const settingsTarget = 'settings';

  // Home (the Console) is not listed: the app opens on it and the logo returns to it.
  const SHELL_NAV = [
    {
      id: 'catalog',
      labelKey: 'catalog.title',
      icon: 'catalog',
      items: [
        { id: 'packs', labelKey: 'nav.styles' },
        { id: 'train', labelKey: 'nav.train' },
      ],
    },
    {
      labelKey: 'nav.lab',
      items: [
        { id: 'edit', kind: 'edit' },
        { id: 'post', labelKey: 'nav.export' },
      ],
    },
  ];

  const NAV_SHORTCUTS = {
    'global.home': 'home',
    'global.train': 'train',
    'global.styles': 'packs',
    'global.batch': 'post',
    'global.settings': 'settings',
  };

  $effect(() => {
    const cleanups = Object.entries(NAV_SHORTCUTS).map(([id, section]) =>
      registerShortcutHandler(id, { run: () => navigateTo(section) }),
    );
    cleanups.push(registerShortcutHandler('global.selectFolders', {
      enabled: () => active === 'post' || (active === 'packs' && Boolean(document.querySelector('.styles-apply')?.offsetParent)),
      run: () => window.dispatchEvent(new CustomEvent('redlnx:batch-pick-folders')),
    }));
    cleanups.push(registerShortcutHandler('global.import', { run: () => openImport() }));
    cleanups.push(registerShortcutHandler('global.search', { run: openLibrarySearch }));
    // It opens from the editor, and closes from anywhere.
    cleanups.push(registerShortcutHandler('global.secondWindow', {
      enabled: () => editing || secondWindow.open,
      run: () => void toggleSecondWindow(),
    }));
    return () => cleanups.forEach((cleanup) => cleanup());
  });
</script>

<LibraryFailureModal {lang} />
<CatalogChooser {lang} />
<PhotoMergeModal />
<IptcDialog />
<PhotoRenameModal />
<PrintWorkspace />

<header class="topbar-final">
  <button type="button" class="brand" aria-label="RedLnx" onclick={() => navigateTo('home')}>
    {#if userLogo}
      <img class="brand-user-logo" src={userLogo} alt="" onerror={() => (userLogo = null)} />
    {:else}
      <span class="brand-logo"><BrandLogo /></span>
    {/if}
  </button>

  <div class="topbar-drag-spacer" data-tauri-drag-region={topbarDragEnabled ? '' : undefined} aria-hidden="true"></div>

  <!-- The current page wears the pressed state every button has (selected),
       not an underline of its own. -->
  <nav>
    {#each SHELL_NAV as entry, index (entry.labelKey)}
      {#if index > 0}
        <span class="dot" aria-hidden="true"></span>
      {/if}
      <div class="group" role="group" aria-label={tr(entry.labelKey)}>
        {#if entry.id}
          <Button
            variant="ghost"
            size="sm"
            selected={active === entry.id}
            aria-current={active === entry.id ? 'page' : undefined}
            onclick={() => navigateTo(entry.id)}
          >
            {#if entry.icon}
              <span class="nav-icon" aria-hidden="true">{@html ICONS[entry.icon](16)}</span>
            {/if}
            {tr(entry.labelKey)}
          </Button>
        {/if}
        {#each entry.items as item (item.id)}
          {#if item.kind === 'edit'}
            <EditModeSwitch
              {active}
              labels={{ edit: tr('nav.edit'), classic: tr('nav.classic'), smart: tr('nav.smart') }}
              onnavigate={navigateTo}
            />
          {:else}
            <Button
              variant="ghost"
              size="sm"
              selected={active === item.id}
              aria-current={active === item.id ? 'page' : undefined}
              onclick={() => navigateTo(item.id)}
            >
              {tr(item.labelKey)}
            </Button>
          {/if}
        {/each}
      </div>
    {/each}
  </nav>

  <!-- The status chip lives in the footer bar (StatusBar). -->
  <div class="system-tools">
    {#if editing}
      <button
        class="btn-ghost btn-icon"
        type="button"
        aria-label={tr('secondWindow.toggle')}
        aria-pressed={secondWindow.open}
        onclick={toggleSecondWindow}
      >{@html ICONS.monitor(18)}</button>
    {/if}
    <button class="btn-ghost btn-icon" type="button" aria-label={tr('nav.settings')} onclick={() => navigateTo(settingsTarget)}>
      <svg viewBox="0 0 18 18" aria-hidden="true">
        <g fill="none" stroke="currentColor" stroke-linecap="round">
          <circle cx="9" cy="9" r="4.5" stroke-width="2.6" />
          <g stroke-width="2.2">
            <path d="M14.6 9h2M3.4 9h-2M9 14.6v2M9 3.4v-2" />
            <path d="M12.96 12.96l1.41 1.41M5.04 5.04L3.63 3.63M5.04 12.96l-1.41 1.41M12.96 5.04l1.41-1.41" />
          </g>
        </g>
      </svg>
    </button>
  </div>
</header>
<SystemStatusModal open={jobsOpen} onclose={() => (jobsOpen = false)} />
<DenoiseProgressModal open={denoiseOpen} progress={denoiseProgress} onbackground={() => (denoiseOpen = false)} />
<EngineCompileModal />
<ImportModal />
<ContextMenu />
<TrainingLock />

<style>
  .topbar-final {
    position: relative;
    display: flex;
    align-items: center;
    gap: 1.2rem;
    padding: var(--space-xs) var(--space-md);
    background: var(--bg-elevated);
    border-bottom: 1px solid var(--border);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    flex: none;
    margin-right: var(--space-3xs);
    padding: 0;
    color: var(--text-bright);
    background: transparent;
    border: 0;
    border-radius: 0;
    cursor: pointer;
  }
  .brand-logo {
    display: block;
    height: 2.4rem;
    aspect-ratio: 794.3 / 182.1;
    pointer-events: none;
  }
  .brand-user-logo {
    display: block;
    max-width: var(--brand-logo-max-w);
    max-height: var(--brand-logo-max-h);
    object-fit: contain;
    pointer-events: none;
  }

  .topbar-drag-spacer {
    flex: 1 1 auto;
    align-self: stretch;
    min-width: var(--space-xs);
  }

  nav {
    position: relative;
    isolation: isolate;
    display: flex;
    align-items: center;
    gap: var(--space-sm);
  }
  .group {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
  }
  .nav-icon {
    display: inline-flex;
  }
  /* Between the two sections: a neutral dot, ~20px of air on each side of the labels. */
  .dot {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .system-tools {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    margin-left: 0.45rem;
    padding-left: 0.8rem;
    border-left: 1px solid var(--border-light);
  }
  .btn-icon {
    width: 2.25rem;
    height: 2.25rem;
    display: grid;
    place-items: center;
    padding: 0;
    background: transparent;
    color: var(--text-muted);
    border: 1px solid transparent;
    border-radius: 0;
    cursor: pointer;
  }
  .btn-icon:hover {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }
  .btn-icon[aria-pressed='true'] {
    color: var(--primary);
  }
  .system-tools svg {
    width: 18px;
    height: 18px;
    display: block;
  }
</style>
