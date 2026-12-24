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
  import CoverPlaceholder from './CoverPlaceholder.svelte';
  import StyleGlyph from './StyleGlyph.svelte';

  let {
    name,
    cover = null,
    coverPosition = null,
    credit = '',
    genre = null,
    shape = 'square',
    pending = false,
    selected = false,
    active = false,
    disabled = false,
    // A name the photographer wrote keeps its own capitals.
    plain = false,
    onselect,
  } = $props();
</script>

<button
  type="button"
  class="slab"
  class:wide={shape === 'wide'}
  class:selected
  class:active
  role="option"
  aria-selected={selected || active}
  {disabled}
  onclick={onselect}
>
  <span class="slab-frame">
    {#if cover}
      <img src={cover} alt="" title={credit || null} loading="lazy" decoding="async" style:object-position={coverPosition} />
    {:else if pending}
      <span class="slab-pending"></span>
    {:else if genre}
      <span class="slab-glyph"><StyleGlyph {genre} /></span>
    {:else}
      <CoverPlaceholder {name} dense />
    {/if}
    {#if active}
      <span class="slab-mark" aria-hidden="true">
        <svg viewBox="0 0 16 16"><path d="m3 8 3 3 7-7" /></svg>
      </span>
    {/if}
  </span>
  <span class="slab-chin" class:plain><span class="slab-name">{name}</span></span>
</button>

<style>
  /* In a row of slabs the tallest name sets the height: the chin takes the
     room, the cover keeps its shape. */
  .slab {
    display: grid;
    grid-template-rows: auto 1fr;
    flex: none;
    gap: 0;
    width: calc(var(--space-xl) * 2.6);
    padding: var(--space-3xs) var(--space-3xs) 0;
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    border-radius: 0;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover);
  }
  .slab:hover:not(:disabled),
  .slab:focus-visible {
    border-color: var(--border-light);
    background: var(--bg-elevated);
  }
  .slab.selected {
    border-color: var(--primary);
    background: var(--primary-bg);
  }
  .slab.active {
    border-color: var(--success);
    background: var(--success-bg);
  }
  .slab:disabled {
    cursor: not-allowed;
    opacity: 0.45;
  }
  .slab.wide {
    width: auto;
  }
  .slab-frame {
    position: relative;
    display: block;
    aspect-ratio: 1 / 1;
    overflow: hidden;
    background: var(--media-bg);
  }
  .slab.wide .slab-frame {
    aspect-ratio: 3 / 2;
  }
  .slab-glyph {
    display: block;
    width: 100%;
    height: 100%;
    padding: 9%;
    color: var(--text-muted);
    box-sizing: border-box;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .slab:hover:not(:disabled) .slab-glyph {
    color: var(--text);
  }
  .slab.selected .slab-glyph {
    color: var(--text-bright);
  }
  .slab-pending {
    display: block;
    width: 100%;
    height: 100%;
    background: var(--bg-input);
  }
  .slab-frame img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .slab-mark {
    position: absolute;
    right: var(--space-3xs);
    bottom: var(--space-3xs);
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    color: var(--success-contrast);
    background: var(--success);
  }
  .slab-mark svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .slab-chin {
    display: grid;
    align-content: center;
    min-height: calc(var(--space-lg) + var(--space-2xs));
    overflow: hidden;
    padding: var(--space-3xs) var(--space-3xs) var(--space-2xs);
    color: var(--text);
    font: 700 var(--fs-2xs) / 1.15 var(--mono);
    letter-spacing: var(--track-tight);
    text-align: left;
    text-transform: uppercase;
    overflow-wrap: anywhere;
  }
  .slab-chin.plain {
    text-transform: none;
  }
  /* Two lines at most; the whole name is the slab's tooltip. */
  .slab-name {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }
  .slab.selected .slab-chin {
    color: var(--text-bright);
  }
</style>
