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
  import Button from '../atoms/Button.svelte';
  import EditDialog from './EditDialog.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { openExternal } from '../lib/external-links.js';
  import { t } from '../lib/i18n.js';

  // Where feedback goes. The scene is fetched and compiled when the dialog
  // first opens, never with the page.
  let { open = false, issuesUrl, onclose } = $props();

  const EMAIL = 'info@redlnx.dev';
  let scene = $state.raw(null);

  $effect(() => {
    if (!open || scene) return;
    import('../motion/wrong-channel.js').then(
      (module) => { scene = module; },
      (error) => console.warn('[feedback] scene unavailable', error),
    );
  });
</script>

<EditDialog {open} title={t('home.feedbackTitle')} {onclose}>
  <div class="stage" aria-hidden="true">
    {#if scene}
      <!-- An art pixel is the whole screen pixels that fit in two CSS pixels. -->
      <MotionOverlay
        effect={scene.wrongChannel}
        settings={{ speed: 70, opacity: 100 }}
        loop={[0, scene.WRONG_CHANNEL_LOOP]}
        maxFps={scene.WRONG_CHANNEL_FPS}
        maxDpr={devicePixelRatio / Math.floor(devicePixelRatio * 2)}
      />
    {/if}
  </div>
  <div class="text">
    <p>{t('home.feedbackWhy')}</p>
    <p>{t('home.feedbackHow', { email: EMAIL })}</p>
    <p>{t('home.feedbackThanks')}</p>
  </div>
  {#snippet footer()}
    <div class="actions">
      <Button variant="secondary" size="xl" block onclick={() => openExternal(`mailto:${EMAIL}`)}>{EMAIL}</Button>
      <Button variant="primary" size="xl" block onclick={() => openExternal(issuesUrl)}>{t('home.feedbackIssue')}</Button>
    </div>
  {/snippet}
</EditDialog>

<style>
  .stage {
    position: relative;
    aspect-ratio: 9 / 4;
    overflow: hidden;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .stage :global(canvas) {
    image-rendering: pixelated;
  }
  .text {
    display: grid;
    gap: var(--space-sm);
  }
  .actions {
    display: grid;
    flex: 1;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-sm);
  }
  p {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-md);
    line-height: 1.6;
  }
</style>
