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
  // The develop entry of the top bar: EDIT, and how it opens - Classic (Manual) or Smart (Mood,
  // the smart shortcut). EDIT reopens the last one chosen, Classic the first time; reaching
  // either by a shortcut makes it the one EDIT reopens, and the one a photo opens in.
  import { EDIT_MODE_KEY, EDIT_SECTIONS as SECTIONS, storedEditMode } from '../lib/shell-bridge.js';

  let { active, labels, onnavigate } = $props();

  function remember(next) {
    try {
      localStorage.setItem(EDIT_MODE_KEY, next);
    } catch (_) {}
  }

  let mode = $state(storedEditMode());
  const here = $derived(active === SECTIONS.classic ? 'classic' : active === SECTIONS.smart ? 'smart' : null);

  $effect(() => {
    if (!here || here === mode) return;
    mode = here;
    remember(here);
  });

  function open(next) {
    mode = next;
    remember(next);
    onnavigate?.(SECTIONS[next]);
  }
</script>

<div class="edit-switch" class:is-here={Boolean(here)} class:is-smart={mode === 'smart'} role="group" aria-label={labels.edit}>
  <span class="edit-corners" aria-hidden="true"></span>
  <button type="button" class="edit-open" aria-current={here ? 'page' : undefined} onclick={() => open(mode)}>
    {labels.edit}
  </button>
  <div class="edit-modes" role="radiogroup" aria-label={labels.edit}>
    <span class="edit-thumb" aria-hidden="true"></span>
    <button type="button" role="radio" aria-checked={mode === 'classic'} class:is-on={mode === 'classic'} onclick={() => open('classic')}>
      {labels.classic}
    </button>
    <button type="button" role="radio" aria-checked={mode === 'smart'} class:is-on={mode === 'smart'} onclick={() => open('smart')}>
      <svg class="edit-dial" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M4.1 11.9a5.5 5.5 0 1 1 7.8 0" />
        <path class="edit-dial-hand" d="M8 8 11.1 4.9" />
        <circle cx="8" cy="8" r="1.2" fill="currentColor" stroke="none" />
      </svg>
      {labels.smart}
    </button>
  </div>
</div>

<style>
  /* A framed block, RedLnx's two corner brackets drawn long and red where you are: EDIT, then a
     dark track whose thumb slides to the mode; Smart's thumb burns from black to the accent. */
  .edit-switch {
    --bracket: var(--space-sm);
    --edit-ink: var(--text-muted);
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-3xs) var(--space-3xs) var(--space-3xs) var(--space-sm);
    isolation: isolate;
  }
  .edit-switch.is-here {
    --edit-ink: var(--primary);
  }
  .edit-switch:hover {
    --bracket: var(--space-md);
  }
  .edit-corners {
    position: absolute;
    inset: 0;
    z-index: -1;
    background: color-mix(in srgb, var(--edit-ink) 6%, transparent);
    pointer-events: none;
  }
  .edit-corners::before,
  .edit-corners::after {
    content: '';
    position: absolute;
    width: var(--bracket);
    height: var(--bracket);
    border: 0 solid var(--edit-ink);
    transition:
      width var(--dur-base) var(--ease-out),
      height var(--dur-base) var(--ease-out),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .edit-corners::before {
    top: 0;
    left: 0;
    border-top-width: 1.5px;
    border-left-width: 1.5px;
  }
  .edit-corners::after {
    right: 0;
    bottom: 0;
    border-right-width: 1.5px;
    border-bottom-width: 1.5px;
  }
  .edit-open {
    padding: var(--space-2xs) 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font: 800 var(--fs-sm) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .is-here .edit-open,
  .edit-open:hover {
    color: var(--text-bright);
  }
  .edit-modes {
    --edit-inset: 2px;
    position: relative;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    padding: var(--edit-inset);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-pill);
    background: var(--bg-input);
  }
  .edit-thumb {
    position: absolute;
    top: var(--edit-inset);
    bottom: var(--edit-inset);
    left: var(--edit-inset);
    width: calc(50% - var(--edit-inset));
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    transition:
      transform var(--dur-base) var(--ease-out),
      background var(--dur-base) var(--ease-out),
      box-shadow var(--dur-base) var(--ease-out);
  }
  .is-smart .edit-thumb {
    transform: translateX(100%);
    border-color: var(--primary-border);
    background: linear-gradient(110deg, var(--shadow-ink), var(--primary));
    box-shadow: 0 0 var(--space-sm) color-mix(in srgb, var(--primary) 45%, transparent);
  }
  .edit-modes button {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-sm);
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
  .edit-modes button:hover {
    color: var(--text);
  }
  .edit-modes button.is-on {
    color: var(--text-bright);
  }
  .edit-open:focus-visible,
  .edit-modes button:focus-visible {
    outline: none;
    box-shadow: 0 0 0 2px var(--text-bright);
  }
  .edit-dial {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.45;
    stroke-linecap: round;
    transition: color var(--dur-base) var(--ease-out);
  }
  .edit-dial-hand {
    transform-origin: 8px 8px;
    transform: rotate(-75deg);
    transition: transform var(--dur-base) var(--ease-out);
  }
  .is-smart .edit-dial {
    color: var(--media-text);
  }
  .is-smart .edit-dial-hand {
    transform: rotate(0deg);
  }
  @media (prefers-reduced-motion: reduce) {
    .edit-thumb,
    .edit-dial,
    .edit-dial-hand,
    .edit-corners::before,
    .edit-corners::after {
      transition: none;
    }
  }
  :global(:root[data-motion='off']) .edit-thumb,
  :global(:root[data-motion='off']) .edit-dial,
  :global(:root[data-motion='off']) .edit-dial-hand {
    transition: none;
  }
</style>
