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
  // Light or dark first, then every skin as the RedLnx mark in that skin: its
  // background, the lynx in its text colour, star and eye in its accent. The
  // miniature takes the skin's own tokens through [data-theme-preview] (see
  // tokens.css), so it shows the real colours without copying them here.
  import BrandMark from '../atoms/BrandMark.svelte';

  let { tr, themes, schemes, themeId, scheme, onselect } = $props();
</script>

<div class="scheme-switch" role="radiogroup" aria-label={tr('settings.themeScheme')}>
  {#each schemes as [value, key] (value)}
    <button
      type="button"
      role="radio"
      class="scheme-option"
      class:active={scheme === value}
      aria-checked={scheme === value}
      onclick={() => onselect(themeId, value)}
    >
      <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
        {#if value === 'light'}
          <circle cx="8" cy="8" r="3" />
          <path d="M8 1.5v1.5M8 13v1.5M1.5 8H3M13 8h1.5M3.4 3.4l1 1M11.6 11.6l1 1M3.4 12.6l1-1M11.6 4.4l1-1" />
        {:else}
          <path d="M13.5 9.5A5.5 5.5 0 016.5 2.5a5.5 5.5 0 107 7z" />
        {/if}
      </svg>
      {tr(key)}
    </button>
  {/each}
</div>

<div class="theme-grid" role="radiogroup" aria-label={tr('settings.skin')}>
  {#each themes as [id, key] (id)}
    <button
      type="button"
      role="radio"
      class="theme-tile"
      class:active={themeId === id}
      class:custom={id === 'custom'}
      aria-checked={themeId === id}
      onclick={() => onselect(id, scheme)}
    >
      <span class="mini" data-theme-preview={id === 'custom' ? undefined : `${id}-${scheme}`} aria-hidden="true">
        <span class="mini-mark"><BrandMark /></span>
      </span>
      <span class="theme-name">{tr(key)}</span>
    </button>
  {/each}
</div>

<style>
  .scheme-switch {
    display: inline-grid;
    grid-auto-flow: column;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
  }
  .scheme-option {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: 24px;
    padding: var(--space-2xs) var(--space-sm);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1 var(--mono);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }
  .scheme-option:hover {
    color: var(--text-bright);
  }
  .scheme-option.active {
    background: var(--primary-bg);
    color: var(--primary);
  }
  .scheme-option svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  /* Three a row, about two rows tall: the rest scrolls inside. */
  .theme-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-sm);
    max-height: calc(var(--space-xl) * 8.5);
    margin-top: var(--space-sm);
    padding: var(--space-3xs);
    overflow-y: auto;
  }
  .theme-tile {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-muted);
    text-align: left;
    cursor: pointer;
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  .theme-tile:hover {
    border-color: var(--border-light);
    color: var(--text-bright);
  }
  .theme-tile.active {
    border-color: var(--primary);
    color: var(--primary);
  }
  .theme-tile.custom .mini {
    outline: 1px dashed var(--border-light);
    outline-offset: -1px;
  }
  .theme-name {
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
  }

  /* Every colour below resolves inside [data-theme-preview], so it is the skin's. */
  .mini {
    display: grid;
    place-items: center;
    aspect-ratio: 3 / 2;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--bg);
    color: var(--text);
  }
  .mini-mark {
    width: 52%;
    aspect-ratio: 1;
  }
  .mini-mark :global(.accent) {
    fill: var(--primary);
  }
</style>
