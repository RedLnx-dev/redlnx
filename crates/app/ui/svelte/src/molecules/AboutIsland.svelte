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
  import BrandLogo from '../atoms/BrandLogo.svelte';
  import Button from '../atoms/Button.svelte';
  import EditDialog from './EditDialog.svelte';
  import { KOFI_URL, MANIFESTO_URL, openExternal } from '../lib/external-links.js';
  import { revealInFileManager } from '../lib/reveal-action.js';
  import { t } from '../lib/shell-bridge.js';

  // The project's island — the mascot, the manifesto, Ko-fi and the story
  // behind RedLnx — shared by the console and Settings, so both tell the same
  // one. The host sizes the mascot with --about-mark-size. With `ontutorial`
  // the tutorial takes Ko-fi's place, for a host that funds elsewhere.
  //
  // Easter egg: a click on the mascot strikes the launcher's neon — a halo in
  // the mark's own colours and a wide accent bloom, flickering on, breathing
  // twice, then fading out. With `aboutOnMark` the same click also opens the
  // story, which then has no button of its own.
  let { label = t, version = '', aboutOnMark = false, ontutorial } = $props();

  const ABOUT_STORY = ['home.aboutStory1', 'home.aboutStory2', 'home.aboutStory3', 'home.aboutStory4', 'home.aboutStory5'];
  // Names stay as written in every language; only the sentence around them is translated.
  const THANKS = ['Federica D.F.', 'Pasquale G.', 'Alessio F.', 'Manuel N.', 'Francesco M.', 'Alessio A.', 'Lorenzo T.'];
  const GLOW_MS = 6000;
  const LICENSE_URL = 'https://www.gnu.org/licenses/agpl-3.0.html';

  let aboutOpen = $state(false);
  let lit = $state(false);
  let glowTimer = 0;

  function strikeGlow() {
    if (aboutOnMark) aboutOpen = true;
    clearTimeout(glowTimer);
    lit = false;
    requestAnimationFrame(() => {
      lit = true;
      glowTimer = setTimeout(() => (lit = false), GLOW_MS);
    });
  }

  // NOTICE ships among the bundle's resources. A file is shown selected in its
  // folder (open_path), and an unresolved path surfaces as the reveal-failed toast.
  async function showNotices() {
    const notice = await window.__TAURI__?.path
      ?.resolveResource('NOTICE')
      .catch((error) => console.error('resolveResource failed:', error));
    await revealInFileManager(notice || '');
  }
</script>

<div class="about-island">
  <div class="mascot-slot">
    <button type="button" class="mascot" class:lit aria-label={aboutOnMark ? label('home.about') : 'RedLnx'} onclick={strikeGlow}>
      <span class="glow bloom" aria-hidden="true"><BrandLogo vertical /></span>
      <span class="glow halo" aria-hidden="true"><BrandLogo vertical /></span>
      <span class="mark"><BrandLogo vertical /></span>
    </button>
  </div>
  <div class="links" class:has-tutorial={Boolean(ontutorial)}>
    <Button variant="ghost" size="sm" onclick={() => openExternal(MANIFESTO_URL)}>{label('home.manifesto')}</Button>
    {#if ontutorial}
      <Button variant="ghost" size="sm" onclick={ontutorial}>
        <svg viewBox="0 0 32 24" width="16" height="12" aria-hidden="true">
          <path d="M9 2.5H3.5v19H9" fill="none" stroke="currentColor" stroke-width="2" />
          <path d="M23 2.5h5.5v19H23" fill="none" stroke="currentColor" stroke-width="2" />
          <path d="M13 7l8 5-8 5z" fill="currentColor" />
        </svg>
        {label('home.tutorialKicker')}
      </Button>
    {:else}
      <Button variant="primary" size="sm" onclick={() => openExternal(KOFI_URL)}>{label('home.kofi')}</Button>
    {/if}
  </div>
  {#if !aboutOnMark}
    <Button variant="ghost" size="sm" onclick={() => (aboutOpen = true)}>{label('home.about')}</Button>
  {/if}
</div>

<EditDialog
  open={aboutOpen}
  kicker={label('home.aboutKicker')}
  title={label('home.aboutTitle')}
  subtitle={version}
  onclose={() => (aboutOpen = false)}
>
  <div class="story">
    {#each ABOUT_STORY as key (key)}
      <p>{label(key)}</p>
    {/each}
    <p class="closing">{label('home.aboutClosing')}</p>
    <p class="signature">{label('home.aboutSignature')}</p>
    <p>{label('home.aboutThanks', { names: THANKS.join(', ') })}</p>
    <p class="legal">{label('home.aboutCopyright')}<br />{label('home.aboutWarranty')}</p>
  </div>
  {#snippet footer()}
    <Button variant="ghost" size="sm" onclick={() => openExternal(LICENSE_URL)}>{label('home.aboutLicense')}</Button>
    <Button variant="ghost" size="sm" onclick={showNotices}>{label('home.aboutNotices')}</Button>
  {/snippet}
</EditDialog>

<style>
  .about-island {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    min-height: 0;
  }

  .mascot-slot {
    display: grid;
    flex: 1;
    place-items: center;
    width: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .links {
    display: flex;
    gap: var(--space-2xs);
    width: 100%;
    min-width: 0;
  }

  .links:last-child {
    margin-bottom: var(--btn-sm-inset);
  }

  .links :global(.kit-btn) {
    flex: 1;
    min-width: 0;
  }

  /* Two equal halves leave no room for the tutorial's icon: the buttons share
     the row by their content instead, on a tighter padding. */
  .links.has-tutorial :global(.kit-btn) {
    flex: 1 1 auto;
    padding-inline: var(--space-2xs);
  }

  .links :global(.kit-btn svg) {
    flex: none;
  }

  .mascot {
    --mark-size: var(--about-mark-size, calc(var(--space-xl) * 4));
    position: relative;
    display: block;
    width: min(100%, calc(var(--mark-size) * 188.2 / 340.2));
    aspect-ratio: 188.2 / 340.2;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-bright);
    cursor: pointer;
  }

  .mascot > span {
    position: absolute;
    inset: 0;
  }

  /* The launcher's light stack, in vector: blurred copies under the crisp
     mark, added as light. The blur scales with the mark (2.5% and 10%, the
     launcher's 2px and 8px on its 80px mark). */
  .glow {
    --glow-lo: 0.45;
    --glow-hi: 0.85;
    opacity: 0;
    mix-blend-mode: plus-lighter;
    filter: blur(calc(var(--mark-size) * 0.025));
    pointer-events: none;
  }

  .glow.bloom {
    --glow-lo: 0.4;
    --glow-hi: 0.75;
    color: var(--primary);
    filter: blur(calc(var(--mark-size) * 0.1));
  }

  .lit .glow {
    animation:
      glow-ignite 900ms linear both,
      glow-breathe 2200ms var(--ease-loop) 900ms 2 alternate,
      glow-fade 700ms var(--ease-out) 5300ms forwards;
  }

  /* The bloom trails the halo slightly, like light spreading outward. */
  .lit .glow.bloom {
    animation-delay: 0ms, 1080ms, 5300ms;
  }

  /* Neon strike: two stutters, a full-power hold, then a settle that hands
     off to the breathing at the same opacity. */
  @keyframes glow-ignite {
    0% {
      opacity: 0;
    }
    8% {
      opacity: 0.85;
    }
    14% {
      opacity: 0.1;
    }
    22% {
      opacity: 1;
    }
    28% {
      opacity: 0.35;
    }
    46% {
      opacity: 1;
      animation-timing-function: var(--ease-out);
    }
    100% {
      opacity: var(--glow-lo);
    }
  }

  @keyframes glow-breathe {
    from {
      opacity: var(--glow-lo);
    }
    to {
      opacity: var(--glow-hi);
    }
  }

  @keyframes glow-fade {
    from {
      opacity: var(--glow-lo);
    }
    to {
      opacity: 0;
    }
  }

  /* Reduced motion: no strike or breathing, one fade. */
  :global(:root[data-motion='off']) .lit .glow {
    animation: glow-fade 700ms var(--ease-out) 1500ms both;
  }

  .story {
    display: grid;
    gap: var(--space-sm);
  }

  .story p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    line-height: 1.55;
  }

  .story .closing {
    color: var(--text-bright);
  }

  .story .signature {
    margin-top: var(--space-xs);
    color: var(--text);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
  }

  .story .legal {
    font-size: var(--fs-xs);
  }
</style>
