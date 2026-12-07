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
  import { contextTarget, openContextMenu } from '../lib/context-menu.svelte.js';
  import { consumeDndClick, dndTarget, libraryDrag } from '../lib/library/library-dnd.svelte.js';

  let {
    layout = 'cover',
    cover = null,
    label = '',
    fullLabel = '',
    meta = '',
    thumbs = [],
    extra = 0,
    openLabel = '',
    menuLabel = '',
    muted = false,
    flagged = false,
    flagLabel = '',
    busy = false,
    selected = false,
    dnd = null,
    ondrag = null,
    onactivate,
    onopen,
    contextRows,
    onthumb,
    onvisible,
    placeholder,
    naming,
  } = $props();
  let cardElement = $state(null);
  const dropHover = $derived(Boolean(dnd) && libraryDrag.overKey === dnd.key);

  function activate(event) {
    if (consumeDndClick()) return;
    onactivate?.(event);
  }

  $effect(() => {
    if (!cardElement || !onvisible) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) onvisible();
    });
    observer.observe(cardElement);
    return () => observer.disconnect();
  });
</script>

<div
  bind:this={cardElement}
  class="gallery-card"
  class:browser={layout === 'browser'}
  class:muted
  class:busy
  class:drop-hover={dropHover}
  class:selected
  aria-pressed={selected || undefined}
  role="button"
  tabindex="0"
  onclick={activate}
  onkeydown={(event) => event.target === event.currentTarget && event.key === 'Enter' && activate(event)}
  onpointerdown={(event) => ondrag?.(event)}
  ondragstart={(event) => event.preventDefault()}
  use:dndTarget={dnd}
  use:contextTarget={() => contextRows?.()}
>
  <div class="gallery-cover">
    {#if cover}
      <img src={cover} alt="" loading="lazy" />
    {:else}
      {@render placeholder?.()}
    {/if}
  </div>

  <div class="gallery-head">
    {#if flagged}
      <span class="gallery-flag" role="img" aria-label={flagLabel}>
        <svg viewBox="0 0 8 8" width="8" height="8" aria-hidden="true">
          <path d="M4 0l4 4-4 4-4-4z" fill="currentColor" />
        </svg>
      </span>
    {/if}
    <div class="gallery-copy">
      {#if naming}
        {@render naming()}
      {:else}
        <p class="gallery-name" title={fullLabel || label}>{label}</p>
      {/if}
      <p class="gallery-meta">{meta}</p>
    </div>
  </div>

  <div class="gallery-acts">
    {#if contextRows}
      <button
        class="gallery-act"
        type="button"
        aria-label={menuLabel}
        onclick={(event) => {
          event.stopPropagation();
          openContextMenu(event, contextRows());
        }}
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <circle cx="3.5" cy="8" r="1.4" fill="currentColor" />
          <circle cx="8" cy="8" r="1.4" fill="currentColor" />
          <circle cx="12.5" cy="8" r="1.4" fill="currentColor" />
        </svg>
      </button>
    {/if}
    {#if onopen}
      <button
        class="gallery-act"
        type="button"
        aria-label={openLabel}
        onclick={(event) => {
          event.stopPropagation();
          onopen();
        }}
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M5.5 10.5l5-5M6.5 5.5h4v4" fill="none" stroke="currentColor" stroke-width="1.6" />
        </svg>
      </button>
    {/if}
  </div>

  {#if thumbs.length}
    <div class="gallery-foot">
      <div class="gallery-strip">
        {#each thumbs as thumb (thumb.path)}
          <button
            class="gallery-chip"
            type="button"
            aria-label={thumb.path}
            onclick={(event) => {
              event.stopPropagation();
              if (onthumb) onthumb(thumb);
              else activate(event);
            }}
          >
            <img src={thumb.url} alt="" loading="lazy" />
          </button>
        {/each}
        {#if extra > 0}
          <span class="gallery-more">+{extra}</span>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .gallery-card {
    --card-acts-room: calc(var(--space-xl) * 1.6);
    position: relative;
    display: grid;
    isolation: isolate;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    corner-shape: superellipse(2.4);
    background: var(--media-bg);
    cursor: pointer;
    animation: gallery-card-in var(--dur-fade) var(--ease-out) both;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      transform var(--dur-press) var(--ease-out);
  }

  /* A folder or collection card is its photo: the cover fills the card,
     the name and what it holds sit on it at the foot over a fade, and the
     strip of further photos opens at the top only when the card is
     pointed at. Grows and shrinks with the grid zoom; the title is sized
     from the card's own width. */
  .browser {
    --card-meta: color-mix(in srgb, var(--media-text) 72%, transparent);
    container: gallery-card / inline-size;
  }

  .browser .gallery-cover {
    grid-area: 1 / 1;
    min-height: 0;
    overflow: hidden;
  }

  .browser .gallery-head {
    top: auto;
    bottom: 0;
    align-items: flex-end;
    padding: var(--space-xl) var(--space-sm) var(--space-sm);
    background: linear-gradient(
      to top,
      color-mix(in srgb, var(--media-bg) 92%, transparent) 0%,
      color-mix(in srgb, var(--media-bg) 55%, transparent) 55%,
      transparent 100%
    );
  }

  .browser .gallery-name {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    color: var(--media-text);
    font: 600 clamp(var(--fs-md), 6cqi, var(--fs-xl)) / 1.15 var(--sans);
    white-space: normal;
    overflow-wrap: anywhere;
    text-shadow: 0 1px 2px color-mix(in srgb, var(--media-bg) 70%, transparent);
  }

  .gallery-card.browser .gallery-head {
    padding-right: var(--space-sm);
  }

  .browser .gallery-foot {
    top: 0;
    bottom: auto;
    justify-content: flex-start;
    padding: var(--space-xs);
    background: none;
    opacity: 0;
    transform: translateY(calc(var(--space-2xs) * -1));
    transition:
      opacity var(--dur-fast) var(--ease-out),
      transform var(--dur-base) var(--ease-out);
  }

  .browser:hover .gallery-foot,
  .browser:focus-within .gallery-foot {
    opacity: 1;
    transform: none;
  }

  /* The count is already the line under the name. */
  .browser .gallery-more {
    display: none;
  }

  .browser .gallery-meta {
    margin-top: var(--space-3xs);
    overflow: hidden;
    color: var(--card-meta);
    font: 500 clamp(var(--fs-2xs), 2.4cqi, var(--fs-xs)) / 1.25 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .gallery-card:hover {
    border-color: var(--primary-border);
  }

  /* Motion that answers the pointer: the cover leans in, the strip fans
     open, the count lights, a press gives; cards arrive with a short rise.
     All of it stands still when motion is reduced. */
  .gallery-card:active {
    transform: scale(0.985);
  }

  .gallery-card:hover .gallery-cover img {
    transform: scale(1.045);
  }

  .gallery-card:hover .gallery-chip:nth-child(1) {
    transform: rotate(-6deg) translateY(calc(var(--space-3xs) * -1));
  }

  .gallery-card:hover .gallery-chip:nth-child(3) {
    transform: rotate(6deg) translateY(calc(var(--space-3xs) * -1));
  }

  .gallery-card:hover .gallery-more {
    color: var(--primary);
  }

  .gallery-card:hover .gallery-act,
  .gallery-card:focus-within .gallery-act {
    opacity: 1;
  }

  @keyframes gallery-card-in {
    from {
      opacity: 0;
      transform: translateY(var(--motion-shift));
    }
  }


  .gallery-card:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .gallery-cover {
    display: grid;
    place-items: center;
    height: 100%;
    color: var(--text-muted);
  }

  .gallery-cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: transform calc(var(--dur-base) * 3) var(--ease-out);
  }

  /* The card's own corner, whatever layout the title takes. */
  .gallery-acts {
    position: absolute;
    top: var(--space-2xs);
    right: var(--space-xs);
    z-index: 1;
    display: flex;
    flex: none;
    gap: var(--space-3xs);
  }

  .gallery-card:has(.gallery-acts > *) .gallery-head {
    padding-right: var(--card-acts-room);
  }

  .gallery-flag {
    display: grid;
    flex: none;
    place-items: center;
    padding: var(--space-3xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--primary);
  }

  .gallery-act {
    flex: none;
    display: grid;
    place-items: center;
    padding: var(--space-2xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-pill);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      opacity var(--dur-fast) var(--ease-out);
    /* There when the card is: on hover or keyboard focus. */
    opacity: 0;
  }

  .gallery-act:hover {
    color: var(--primary);
  }

  .gallery-card.muted {
    opacity: 0.65;
  }

  .gallery-card.busy {
    opacity: 0.6;
    cursor: wait;
  }

  .gallery-card.drop-hover,
  .gallery-card.selected {
    border-color: var(--primary);
    outline: 2px solid var(--primary);
    outline-offset: -1px;
  }

  .gallery-head {
    position: absolute;
    top: 0;
    right: 0;
    left: 0;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-xs) var(--space-lg);
    background: linear-gradient(
      to bottom,
      var(--media-bg) 12%,
      color-mix(in srgb, var(--media-bg) 60%, transparent) 58%,
      transparent 100%
    );
  }

  .gallery-foot {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    display: flex;
    align-items: flex-end;
    justify-content: flex-end;
    padding: var(--space-lg) var(--space-xs) var(--space-2xs);
    background: linear-gradient(
      to top,
      var(--media-bg) 12%,
      color-mix(in srgb, var(--media-bg) 55%, transparent) 58%,
      transparent 100%
    );
  }

  .gallery-copy {
    min-width: 0;
  }

  /* Name and meta sit on the photo's dark fade (--media-bg), in every scheme. */
  .gallery-name {
    margin: 0;
    overflow: hidden;
    color: var(--media-text);
    font-size: var(--fs-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .gallery-meta {
    margin: var(--space-3xs) 0 0;
    color: var(--media-text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
  }

  .gallery-strip {
    --chip-overlap: calc(var(--space-lg) * -1);
    display: flex;
    flex: none;
    align-items: center;
  }

  .gallery-chip {
    display: block;
    width: calc(var(--space-xl) * 1.1);
    height: calc(var(--space-xl) * 1.1);
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius);
    background: var(--media-bg);
    cursor: pointer;
    transition:
      margin var(--dur-base) var(--ease-out),
      transform var(--dur-press) var(--ease-out);
  }

  .gallery-chip + .gallery-chip {
    margin-left: var(--chip-overlap);
  }

  .gallery-card:hover .gallery-chip + .gallery-chip {
    margin-left: var(--space-3xs);
  }

  .gallery-chip:hover {
    transform: translateY(calc(var(--space-3xs) * -1));
  }

  .gallery-chip img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .gallery-more {
    flex: none;
    margin-left: var(--space-3xs);
    color: var(--text-bright);
    transition: color var(--dur-fast) var(--ease-hover);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
  }
</style>
