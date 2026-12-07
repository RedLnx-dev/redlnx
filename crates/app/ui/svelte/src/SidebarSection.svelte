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
  // `customize` is passed only while the rails are being customized: the header
  // then carries a drag handle and, for hideable sections, an eye toggle.
  import SectionIcon from './atoms/SectionIcon.svelte';

  let {
    id,
    key,
    side,
    title,
    subtitle = null,
    badge = null,
    open = false,
    hidden = false,
    customize = null,
    dragging = false,
    dropEdge = null,
    ontoggle,
    onsettle,
    children,
  } = $props();

  let wasOpen = null;
  $effect(() => {
    const now = open;
    if (wasOpen && !now) {
      requestAnimationFrame(() => onsettle?.());
    }
    wasOpen = now;
  });
</script>

<section
  {id}
  class="manual-edit-panel sidebar-section"
  class:is-open={open}
  class:is-hidden={hidden}
  class:is-dragging={dragging}
  class:drop-before={dropEdge === 'before'}
  class:drop-after={dropEdge === 'after'}
  data-section-key={key}
  data-section-side={side}
>
  <button
    class="manual-edit-panel-summary"
    type="button"
    aria-expanded={open}
    onclick={() => ontoggle?.(!open)}
  >
    <svg class="section-chevron" viewBox="0 0 16 16" aria-hidden="true">
      <path d="m6 4 4 4-4 4" />
    </svg>
    {#if key}<SectionIcon id={key} />{/if}
    <span>{title}</span>
    {#if subtitle}
      <span class="section-subtitle" aria-hidden="true">{subtitle}</span>
    {/if}
    {#if badge != null}
      <span class="section-badge" aria-hidden="true">{badge}</span>
    {/if}
  </button>
  {#if customize}
    <div class="section-tools">
      {#if customize.onvisibility}
        <button
          class="section-tool"
          type="button"
          aria-pressed={!hidden}
          aria-label={customize.visibilityLabel}
          onclick={() => customize.onvisibility(!hidden)}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z" />
            <circle cx="8" cy="8" r="2" />
            {#if hidden}<path d="M3 13 13 3" />{/if}
          </svg>
        </button>
      {/if}
      <button
        class="section-tool drag-handle"
        type="button"
        aria-label={customize.moveLabel}
        onpointerdown={customize.ondragstart}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="6" cy="4" r="0.8" /><circle cx="10" cy="4" r="0.8" />
          <circle cx="6" cy="8" r="0.8" /><circle cx="10" cy="8" r="0.8" />
          <circle cx="6" cy="12" r="0.8" /><circle cx="10" cy="12" r="0.8" />
        </svg>
      </button>
    </div>
  {/if}
  <div
    class="sidebar-section-reveal"
    class:is-open={open}
    inert={!open}
    aria-hidden={!open}
  >
    <div class="sidebar-section-content">
      {@render children?.()}
    </div>
  </div>
</section>

<style>
  .sidebar-section {
    --sidebar-summary-height: calc(var(--space-xl) + var(--space-2xs));
    position: relative;
  }
  .sidebar-section.is-hidden > .manual-edit-panel-summary {
    opacity: 0.45;
  }
  .sidebar-section.is-dragging {
    opacity: 0.4;
  }
  .sidebar-section.drop-before::before,
  .sidebar-section.drop-after::after {
    content: '';
    position: absolute;
    right: 0;
    left: 0;
    z-index: 2;
    height: 2px;
    background: var(--primary);
    pointer-events: none;
  }
  .sidebar-section.drop-before::before {
    top: -1px;
  }
  .sidebar-section.drop-after::after {
    bottom: -1px;
  }
  .section-tools {
    position: absolute;
    top: 0;
    right: var(--space-2xs);
    display: flex;
    height: var(--sidebar-summary-height);
    align-items: center;
  }
  .section-tool {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    cursor: pointer;
  }
  .drag-handle {
    cursor: grab;
    touch-action: none;
  }
  .section-tool:hover,
  .section-tool:focus-visible {
    color: var(--primary);
    outline: none;
  }
  .section-tool svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .sidebar-section.is-open:focus-within {
    position: relative;
    z-index: 1;
  }
  .sidebar-section > .manual-edit-panel-summary {
    container-type: inline-size;
    container-name: section-summary;
    display: flex;
    width: 100%;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--sidebar-summary-height);
    padding: var(--space-sm);
    color: var(--text-bright);
    text-align: left;
    background: transparent;
    border: 0;
    font: 900 var(--fs-sm) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    cursor: pointer;
  }
  .section-subtitle {
    display: none;
    min-width: 0;
    margin-left: var(--space-2xs);
    overflow: hidden;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-tight);
    text-overflow: ellipsis;
    text-transform: none;
    white-space: nowrap;
    opacity: 0.72;
  }
  @container section-summary (min-width: 310px) {
    .section-subtitle {
      display: inline;
    }
  }
  .section-badge {
    margin-left: auto;
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius-pill);
    background: var(--primary-bg);
    color: var(--primary);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .sidebar-section > .manual-edit-panel-summary::before {
    display: none;
  }
  .sidebar-section > .manual-edit-panel-summary:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .sidebar-section > .manual-edit-panel-summary .section-chevron {
    width: var(--space-sm);
    height: var(--space-sm);
    flex: 0 0 auto;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition: transform var(--dur-base) var(--ease-out);
  }
  .sidebar-section.is-open > .manual-edit-panel-summary .section-chevron {
    transform: rotate(90deg);
  }
  /* Standard block flow instead of a 0fr CSS grid: WebKitGTK caches stale grid
     track heights when async content or aspect-ratio children grow inside an
     open section, causing sections to paint over the ones below. */
  .sidebar-section-reveal {
    display: none;
  }
  .sidebar-section-reveal.is-open {
    display: block;
    animation: sidebar-section-in var(--dur-base) var(--ease-out) both;
  }
  .sidebar-section-content {
    display: block;
    min-width: 0;
  }
  @keyframes sidebar-section-in {
    from {
      opacity: 0;
      transform: translateX(var(--space-2xs));
    }
    to {
      opacity: 1;
      transform: none;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .sidebar-section-reveal.is-open {
      animation: none;
    }
  }
</style>
