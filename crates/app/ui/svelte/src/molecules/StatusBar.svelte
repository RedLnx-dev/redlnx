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
  import A11yPanel from './A11yPanel.svelte';
  import Button from '../atoms/Button.svelte';
  import { t } from '../lib/i18n.js';
  import { navigateTo } from '../lib/shell-bridge.js';
  import { executeShortcutAction } from '../lib/shortcut-bridge.js';
  import { manualEditStore } from '../lib/store-bridge.js';
  import { jobsStore } from '../lib/jobs-store.svelte.js';
  import { folderMove } from '../lib/library/fileops-move.svelte.js';
  import { compileModelLabel } from '../lib/engine-compile.js';
  // Footer row: led, status, progress, spacer, dev chips, help. Renders the
  // ids the vanilla code drives (#system-status / #status-text via
  // setFooterStatus, #help-btn via shell.js). Styles live in global shell.css
  // because setFooterStatus replaces className.
  let { internal = false } = $props();

  // Internal-only dev-nav slot (gated by `internal`); empty since the dataset +
  // scene-inspector tools were detonated. Kept as the slot for future chips.
  const chips = [];
  let busy = $state({ active: false, progress: null });

  onMount(() => {
    const progress = (event) => { busy = event.detail; };
    const moved = () => { section = activeSection(); };
    moved();
    window.addEventListener('redlnx:footer-progress', progress);
    window.addEventListener('redlnx:section-changed', moved);
    return () => {
      window.removeEventListener('redlnx:footer-progress', progress);
      window.removeEventListener('redlnx:section-changed', moved);
    };
  });

  let a11yOpen = $state(false);
  let section = $state('');

  function activeSection() {
    return document.querySelector('.content-section.active')?.id?.replace('section-', '') || '';
  }

  const developing = $derived(
    section === 'manual-edit-svelte' && Boolean($manualEditStore.photoPath),
  );

  // One message at a time: setFooterStatus text and render status (observed
  // by id), a save in flight, the busiest job with its percentage, a brief
  // "saved", else STATUS. Opens System status.
  let statusTextNode = $state(null);
  let renderNode = $state(null);
  let vanillaText = $state('');
  let vanillaWorking = $state(false);
  let renderText = $state('');

  function observeText(node, read) {
    if (!node) return undefined;
    read();
    const observer = new MutationObserver(read);
    observer.observe(node, { childList: true, characterData: true, subtree: true, attributes: true });
    return () => observer.disconnect();
  }
  $effect(() => observeText(statusTextNode, () => {
    vanillaText = statusTextNode.textContent.trim();
    vanillaWorking = statusTextNode.classList.contains('status-working');
  }));
  $effect(() => observeText(renderNode, () => { renderText = renderNode.textContent.trim(); }));

  const JOB_PRIORITY = ['denoise-precompute', 'previews', 'fingerprint', 'import', 'catalog-import', 'photo-merge', 'missing-scan', 'embedding', 'semantic'];
  // A compilation holds the GPU for minutes: only a failed save speaks over it.
  const compiling = $derived.by(() => {
    const compile = jobsStore.engineCompile;
    if (!compile) return '';
    const label = t('jobs.engineCompile.status', { model: compileModelLabel(compile.consumer) });
    const total = Number(compile.total) || 0;
    if (total < 2) return label;
    const current = Math.min(total, (Number(compile.done) || 0) + 1);
    return `${label}, ${t('jobs.engineCompile.count', { current, total })}`;
  });
  // A download during a compilation rides beside it: the vanilla line that
  // carries downloads stays silent while the compilation speaks.
  const downloading = $derived.by(() => {
    const download = jobsStore.download;
    if (!download) return '';
    const label = t(download.labelKey);
    const total = Number(download.progress?.total) || 0;
    return total ? `${label} ${Math.round(((Number(download.progress?.bytes) || 0) / total) * 100)}%` : label;
  });
  const activity = $derived.by(() => {
    if (folderMove.moving) return t('statusbar.transferRunning');
    const batch = jobsStore.processing;
    if (batch) return `${t('jobs.jobProcessing')} ${Math.min(100, Math.round(Number(batch.percentage) || 0))}%`;
    if (jobsStore.training) return t('jobs.jobTraining');
    const running = jobsStore.rows.filter((row) => row.running);
    const row = JOB_PRIORITY.map((key) => running.find((item) => item.def.key === key)).find(Boolean) || running[0];
    if (!row) return busy.active ? t('common.working') : '';
    const total = Number(row.progress?.total) || 0;
    const done = Number(row.progress?.done) || 0;
    const label = t(row.def.labelKey);
    return total ? `${label} ${Math.min(100, Math.round(done / total * 100))}%` : label;
  });

  // "Saved" means something only right after a save: it shows briefly, then
  // yields to whatever else is going on.
  const SAVED_SHOWN_MS = 2500;
  const saveState = $derived(developing ? $manualEditStore.saveState : '');
  let savedRecently = $state(false);
  $effect(() => {
    if (saveState !== 'saved') {
      savedRecently = false;
      return undefined;
    }
    savedRecently = true;
    const timer = setTimeout(() => { savedRecently = false; }, SAVED_SHOWN_MS);
    return () => clearTimeout(timer);
  });

  // A quick cull or a paste echoes here briefly, in its own colour.
  const GRADE_SHOWN_MS = 1800;
  let grade = $state(null);
  $effect(() => {
    let timer = 0;
    const graded = (event) => {
      clearTimeout(timer);
      grade = event.detail;
      timer = setTimeout(() => { grade = null; }, GRADE_SHOWN_MS);
    };
    window.addEventListener('redlnx:status-echo', graded);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('redlnx:status-echo', graded);
    };
  });

  const voice = $derived.by(() => {
    if (saveState === 'error') return 'save';
    if (compiling) return 'compile';
    if (vanillaText) return 'vanilla';
    if (grade) return 'grade';
    if (renderText && developing) return 'render';
    if (saveState && saveState !== 'saved') return 'save';
    if (activity) return 'job';
    if (savedRecently) return 'save';
    return 'idle';
  });
  // The frame breathes only while something actually works.
  const active = $derived(
    voice === 'compile' || voice === 'job' || voice === 'render' || saveState === 'saving' || busy.active ||
    (voice === 'vanilla' && vanillaWorking),
  );

  const openJobs = () => window.dispatchEvent(new CustomEvent('redlnx:open-jobs'));
</script>

<footer class="statusbar app-statusbar">
  <span class="system-chip" class:active>
    <Button size="sm" onclick={openJobs} aria-label={t('jobs.systemStatus')}>
      <span class="vanilla" class:silent={voice !== 'vanilla'}>
        <span class="status-indicator status-ready" id="system-status"></span>
        <b class="status-text status-ready" id="status-text" bind:this={statusTextNode}></b>
        {#if busy.active && busy.progress !== null}<b class="pct">{Math.round(busy.progress)}%</b>{/if}
      </span>
      <span class="render" class:silent={voice !== 'render'}>
        <span class="led" aria-hidden="true"></span>
        <b id="me-svelte-preview-status" class="photo-render-status" aria-live="polite" bind:this={renderNode}></b>
      </span>
      {#if voice === 'grade'}
        <span class="led still" style:background={grade.token} style:box-shadow="0 0 6px {grade.token}" aria-hidden="true"></span>
        <b class="activity" style:color={grade.token}>{grade.text}</b>
      {:else if voice === 'save'}
        <span
          class="develop-save-state state-{saveState}"
          title={saveState === 'error' ? $manualEditStore.saveError : undefined}
          aria-live="polite"
        >
          <i aria-hidden="true"></i>
          {t(`manualEdit.autosave.${saveState}`)}
        </span>
      {:else if voice === 'compile'}
        <span class="led" aria-hidden="true"></span>
        <b class="activity">{downloading ? `${compiling}, ${downloading}` : compiling}</b>
      {:else if voice === 'job'}
        <span class="led" aria-hidden="true"></span>
        <b class="activity">{activity}</b>
      {:else if voice === 'idle'}
        <span class="idle">{t('statusbar.status')}</span>
      {/if}
    </Button>
  </span>
  <i class="spacer"></i>
  {#if internal}
    {#each chips as chip (chip.id)}
      <button class="status-chip footer-tool-link" id={chip.id} type="button" data-i18n={chip.i18n}>{chip.label}</button>
    {/each}
  {/if}
  <button
    class="liberation-btn"
    type="button"
    aria-label={t('liberation.kicker')}
    onclick={() => navigateTo('liberation')}
  >
    <svg viewBox="0 0 18 18" width="13" height="13" aria-hidden="true">
      <path d="M9 0.5l1.97 5.79 6.11 0.08-4.89 3.67 1.81 5.84L9 12.35l-5 3.53 1.81-5.84L0.92 6.37l6.11-0.08z" />
    </svg>
    <span>{t('liberation.kicker')}</span>
  </button>
  <button
    class="a11y-btn"
    type="button"
    aria-label={t('a11y.buttonAria')}
    aria-expanded={a11yOpen}
    onclick={() => (a11yOpen = !a11yOpen)}
  >
    <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
      <circle cx="8" cy="3" r="1.5" fill="currentColor" />
      <path
        d="M2.6 5.4c1.8.5 3.6.8 5.4.8s3.6-.3 5.4-.8M8 6.2v3.2m0 0-2.2 4.4M8 9.4l2.2 4.4"
        fill="none"
        stroke="currentColor"
        stroke-width="1.4"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  </button>
  <button class="help-btn" id="help-btn" aria-label="Open shortcuts help" data-i18n-aria-label="footer.helpAria" onclick={() => executeShortcutAction('global.overlay')}></button>
  <A11yPanel open={a11yOpen} onclose={() => (a11yOpen = false)} />
</footer>

<style>
  /* The vanilla led and text keep their global tone classes (setFooterStatus
     replaces them); the chip only decides whether that voice shows. */
  .system-chip {
    display: inline-flex;
    flex: none;
    min-width: 0;
  }
  .vanilla,
  .render {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
  }
  .vanilla.silent,
  .render.silent {
    display: none;
  }
  /* Every voice in the chip's own type, whatever class the writer sets. */
  .system-chip :global(.status-text),
  .photo-render-status,
  .pct {
    max-width: none;
    font: inherit;
    letter-spacing: inherit;
    text-transform: inherit;
  }
  .photo-render-status {
    color: var(--primary);
  }
  .led {
    position: relative;
    flex: none;
    width: var(--space-xs);
    height: var(--space-xs);
    border-radius: var(--radius-pill);
  }
  /* The working LED and its glow are an animated image (styles/loops.css). */
  .led:not(.still)::before {
    content: "";
    position: absolute;
    inset: -100%;
    background-position: center;
    background-repeat: no-repeat;
    background-size: 100% 100%;
  }
  .activity {
    color: var(--primary);
    font-weight: 700;
  }

  .develop-save-state {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--success);
    font: inherit;
  }

  .develop-save-state i {
    width: var(--space-xs);
    height: var(--space-xs);
    border-radius: var(--radius-pill);
    background: currentColor;
    box-shadow: 0 0 6px currentColor;
  }

  .develop-save-state.state-dirty,
  .develop-save-state.state-error {
    color: var(--warning);
  }

  .develop-save-state.state-saving {
    color: var(--primary);
  }

  .liberation-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--primary);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
  }

  .liberation-btn svg {
    fill: currentColor;
  }

  .liberation-btn:hover,
  .liberation-btn:focus-visible {
    background: var(--bg-subtle);
  }

  .a11y-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-3xs);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .a11y-btn:hover,
  .a11y-btn:focus-visible {
    color: var(--primary);
    background: var(--bg-subtle);
  }
</style>
