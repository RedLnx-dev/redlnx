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
  import CloseButton from '../atoms/CloseButton.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import BeforeAfterSlider from './BeforeAfterSlider.svelte';
  import ModalShell from './ModalShell.svelte';
  import ToneFingerprintRadar from '../organisms/ToneFingerprintRadar.svelte';
  import { t } from '../lib/i18n.js';

  let {
    open = false,
    title = '',
    src = null,
    afterSrc = null,
    pending = false,
    error = '',
    info = [],
    bars = [],
    styleName = '',
    index = 0,
    total = 0,
    onprev,
    onnext,
    onclose,
  } = $props();

  const axes = $derived(bars.map((b) => ({ label: b.code, value: (b.level ?? 50) / 100, display: b.value })));
  const paired = $derived(Boolean(src && afterSrc));
</script>

<ModalShell
  {open}
  overlayClass="scrim batch-compare-scrim"
  dialogClass="batch-compare-modal"
  label={t('post.batchCompareAria')}
  {onclose}
  usePortal
>
      <header>
        <div>
          <h1>{title}</h1>
        </div>
        <CloseButton label={t('common.close')} onclick={onclose} />
      </header>

      <div class="body">
        <div class="media">
          {#if paired}
            <BeforeAfterSlider {src} {afterSrc} label={title || t('post.batchCompareAria')} />
          {:else}
            <div class="stage" class:failed={Boolean(error)}>
              {#if error}
                <p class="stage-copy">{error}</p>
              {:else if pending}
                <Spinner />
                <p class="stage-copy">{t('post.batchCompareLoading')}</p>
              {/if}
            </div>
          {/if}
          {#if total > 1}
            <button
              type="button"
              class="nav prev"
              aria-label={t('post.previousPhoto')}
              disabled={index <= 0}
              onpointerdown={(event) => event.stopPropagation()}
              onclick={onprev}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M10 3L5 8l5 5" fill="none" stroke="currentColor" stroke-width="1.6" />
              </svg>
            </button>
            <button
              type="button"
              class="nav next"
              aria-label={t('post.nextPhoto')}
              disabled={index >= total - 1}
              onpointerdown={(event) => event.stopPropagation()}
              onclick={onnext}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M6 3l5 5-5 5" fill="none" stroke="currentColor" stroke-width="1.6" />
              </svg>
            </button>
          {/if}
        </div>
        <aside class="sidebar">
          {#if info.length}
            <dl class="shot">
              {#each info as row (row.id)}
                <div><dt>{row.label}</dt><dd>{row.value}</dd></div>
              {/each}
            </dl>
          {/if}
          {#if axes.length}
            <section class="fingerprint">
              <ToneFingerprintRadar
                {axes}
                variant="web"
                caption={t('post.batchCompareStyleFingerprint', { style: styleName })}
              />
              <p class="fingerprint-note">{t('post.batchCompareStyleFingerprintNote')}</p>
            </section>
          {/if}
        </aside>
      </div>

      <footer>
        <span class="pos">{total ? `${index + 1} / ${total}` : ''}</span>
      </footer>
</ModalShell>

<style>
  :global(.batch-compare-scrim) {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 1);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }
  :global(.batch-compare-modal) {
    display: grid;
    grid-template-columns: 1fr;
    grid-template-rows: auto minmax(0, 1fr) auto;
    gap: 0;
    width: min(96vw, 88rem);
    max-height: 94vh;
    overflow: hidden;
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    box-shadow: var(--brut-shadow);
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-md);
    border-bottom: 1px solid var(--border);
  }
  h1 {
    margin: 0;
    color: var(--text-bright);
    font: 500 var(--fs-lg) / 1.2 var(--sans);
  }
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(12rem, 16rem);
    align-items: start;
    gap: var(--space-md);
    padding: var(--space-md);
    min-height: 0;
    overflow: auto;
  }
  .media {
    position: relative;
    min-width: 0;
  }
  .nav {
    --nav-size: calc(var(--space-xl) * 1.5);
    --nav-offset: calc(var(--space-xl) * -0.75);

    position: absolute;
    top: 50%;
    display: grid;
    place-items: center;
    width: var(--nav-size);
    height: var(--nav-size);
    margin-top: var(--nav-offset);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    color: var(--text);
    cursor: pointer;
  }
  .nav svg {
    width: var(--space-lg);
    height: var(--space-lg);
  }
  .nav.prev {
    left: var(--space-sm);
  }
  .nav.next {
    right: var(--space-sm);
  }
  .nav:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }
  .nav:not(:disabled):hover {
    border-color: var(--primary);
    color: var(--text-bright);
  }
  .stage {
    display: grid;
    align-content: center;
    justify-items: center;
    gap: var(--space-sm);
    width: 100%;
    max-height: 100%;
    aspect-ratio: 3 / 2;
    background: var(--media-bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .stage.failed {
    border-color: var(--error);
  }
  .stage-copy {
    max-width: 32rem;
    margin: 0;
    padding: 0 var(--space-md);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-align: center;
    overflow-wrap: anywhere;
  }
  .stage.failed .stage-copy {
    color: var(--error);
  }
  .sidebar {
    display: grid;
    align-content: start;
    gap: var(--space-sm);
  }
  .shot {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: var(--space-sm);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .shot div {
    display: grid;
    grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
    align-items: baseline;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .shot dt {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.35 var(--mono);
  }
  .shot dd {
    min-width: 0;
    margin: 0;
    overflow: hidden;
    color: var(--text-bright);
    font: 600 var(--fs-2xs) / 1.35 var(--mono);
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .fingerprint {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-sm);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .fingerprint-note {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    padding: var(--space-sm);
    border-top: 1px solid var(--border);
  }
  .pos {
    color: var(--text-muted);
    font-family: var(--mono);
    font-size: var(--fs-2xs);
  }
  @media (max-width: 720px) {
    :global(.batch-compare-modal) {
      width: 100%;
    }
    .body {
      grid-template-columns: 1fr;
    }
  }
</style>
