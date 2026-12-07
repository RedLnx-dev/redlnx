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
  import GradingGlyph from '../atoms/GradingGlyph.svelte';
  import { colorToken } from '../lib/library/library-grading.js';

  let { asset, change } = $props();

  const kind = $derived(change?.kind ?? 'rating');

  const value = $derived(
    kind === 'rating'
      ? Number(asset.rating || 0)
      : kind === 'color'
        ? Number(asset.color_label || 0)
        : asset.pick
          ? 1
          : asset.reject
            ? -1
            : 0,
  );

  const tone = $derived(
    kind === 'color'
      ? colorToken(asset.color_label)
      : kind === 'flag'
        ? asset.reject
          ? 'var(--error)'
          : asset.pick
            ? 'var(--success)'
            : 'var(--text-muted)'
        : 'var(--primary)',
  );
</script>

<div class="spray-mark" style:color={tone}>
  <GradingGlyph {kind} {value} {tone} size={16} />
  {#if kind === 'rating'}
    <span>{value}</span>
  {/if}
</div>

<style>
  .spray-mark {
    position: absolute;
    top: 50%;
    left: 50%;
    z-index: var(--z-float);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-width: var(--space-xl);
    min-height: var(--space-xl);
    padding: var(--space-2xs);
    border: 1px solid currentColor;
    border-radius: var(--radius-pill);
    background: var(--overlay-chip-bg-soft);
    font: 800 var(--fs-sm) / 1 var(--mono);
    transform: translate(-50%, -50%);
    animation: spray-pop var(--dur-fast) var(--ease-out);
    pointer-events: none;
  }

  @keyframes spray-pop {
    from {
      opacity: 0;
      transform: translate(-50%, -50%) scale(var(--motion-scale-in));
    }

    to {
      opacity: 1;
      transform: translate(-50%, -50%) scale(1);
    }
  }
</style>
