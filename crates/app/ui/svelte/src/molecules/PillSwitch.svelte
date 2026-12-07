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
  // One choice among a few views, as a pill track: the chosen label sits on a
  // thumb that slides to it, with a status square in the accent.
  let { options = [], value, onchange, label = '' } = $props();

  let track = $state();
  let thumb = $state({ x: 0, width: 0, placed: false });

  // The thumb stands under the chosen label, whose place and width are the
  // text's: measured on a choice, and when the track resizes (a font
  // arriving, the window).
  function placeThumb() {
    const chosen = track?.querySelector('.is-on');
    if (!chosen) return;
    thumb.x = chosen.offsetLeft;
    thumb.width = chosen.offsetWidth;
    if (!thumb.placed) requestAnimationFrame(() => (thumb.placed = true));
  }

  $effect(() => {
    void value;
    if (!track) return;
    placeThumb();
    const observer = new ResizeObserver(placeThumb);
    observer.observe(track);
    return () => observer.disconnect();
  });
</script>

<div class="pill-switch" class:is-placed={thumb.placed} role="radiogroup" aria-label={label || undefined} bind:this={track}>
  <span class="pill-switch-thumb" style:--thumb-x={`${thumb.x}px`} style:--thumb-w={`${thumb.width}px`} aria-hidden="true"></span>
  {#each options as option (option.id)}
    <button
      type="button"
      role="radio"
      class:is-on={value === option.id}
      aria-checked={value === option.id}
      disabled={option.disabled}
      onclick={() => onchange(option.id)}
    >
      {option.label}
    </button>
  {/each}
</div>

<style>
  .pill-switch {
    --views-inset: var(--space-3xs);
    position: relative;
    display: flex;
    max-width: 100%;
    padding: var(--views-inset);
    overflow-x: auto;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-pill);
    background: var(--bg-input);
    scrollbar-width: none;
  }
  .pill-switch-thumb {
    position: absolute;
    top: var(--views-inset);
    bottom: var(--views-inset);
    left: 0;
    width: var(--thumb-w);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    transform: translateX(var(--thumb-x));
  }
  /* Only once it stands on the chosen view: it does not slide in from the
     edge when the page opens. */
  .pill-switch.is-placed .pill-switch-thumb {
    transition:
      transform var(--dur-base) var(--ease-out),
      width var(--dur-base) var(--ease-out);
  }
  .pill-switch button {
    position: relative;
    flex: none;
    padding: var(--space-xs) var(--space-md);
    border: 0;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  /* Status square: reserved on every view so choosing never shifts the row. */
  .pill-switch button::before {
    content: "";
    display: inline-block;
    width: 4px;
    height: 4px;
    margin-right: var(--space-2xs);
    vertical-align: 0.15em;
    transition: background var(--dur-fast) var(--ease-hover);
  }
  .pill-switch button:hover:not(:disabled) {
    color: var(--text);
  }
  .pill-switch button.is-on {
    color: var(--text-bright);
  }
  .pill-switch button.is-on::before {
    background: var(--primary);
  }
  .pill-switch button:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .pill-switch button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
</style>
