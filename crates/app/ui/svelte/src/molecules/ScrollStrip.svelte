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
  import { ICONS } from '../../icons.js';

  // One line of items that never wraps: past its width it scrolls, by the
  // arrow at the end that has more.
  let { previousLabel = '', nextLabel = '', children } = $props();

  let strip = $state(null);
  let more = $state({ before: false, after: false });

  function measure() {
    if (!strip) return;
    more = {
      before: strip.scrollLeft > 1,
      after: strip.scrollLeft + strip.clientWidth < strip.scrollWidth - 1,
    };
  }

  $effect(() => {
    if (!strip) return;
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(strip);
    const items = new MutationObserver(measure);
    items.observe(strip, { childList: true, subtree: true, characterData: true });
    return () => {
      resize.disconnect();
      items.disconnect();
    };
  });

  function slide(direction) {
    const still = document.documentElement.dataset.motion === 'off';
    strip.scrollBy({ left: direction * strip.clientWidth * 0.8, behavior: still ? 'auto' : 'smooth' });
  }

  export function reveal(selector) {
    strip?.querySelector(selector)?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    measure();
  }
</script>

<div class="strip">
  {#if more.before}
    <button type="button" class="slide back" aria-label={previousLabel} onclick={() => slide(-1)}>{@html ICONS.chevronRight(12)}</button>
  {/if}
  <div class="strip-items" bind:this={strip} onscroll={measure}>
    {@render children?.()}
  </div>
  {#if more.after}
    <button type="button" class="slide" aria-label={nextLabel} onclick={() => slide(1)}>{@html ICONS.chevronRight(12)}</button>
  {/if}
</div>

<style>
  .strip {
    display: flex;
    flex: 1 1 0;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .strip-items {
    display: flex;
    flex: 1 1 0;
    gap: var(--space-2xs);
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .strip-items::-webkit-scrollbar {
    display: none;
  }

  .slide {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-xl);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
  }

  .slide:hover {
    color: var(--text-bright);
  }

  .slide.back {
    transform: rotate(180deg);
  }
</style>
