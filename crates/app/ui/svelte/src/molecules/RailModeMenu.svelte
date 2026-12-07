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
  import RailModeIcon from '../atoms/RailModeIcon.svelte';

  // `marked` names the modes whose work is on the photo: they carry a dot, so
  // a mask or a retouch is known from any mode.
  let { active = 'edit', labels, marked = {}, onselect } = $props();
</script>

<nav class="rail-mode-menu" aria-label={labels.menu}>
  {#each ['edit', 'retouch', 'masks', 'geometry'] as mode (mode)}
    <Button
      block
      size="sm"
      variant={active === mode ? 'primary' : 'ghost'}
      aria-pressed={active === mode}
      onclick={() => onselect?.(mode)}
    >
      <span class="mode-content">
        <span class="mode-icon">
          <RailModeIcon {mode} />
          {#if marked[mode]}<span class="mode-mark" aria-hidden="true"></span>{/if}
        </span>
        <span>{labels[mode]}</span>
      </span>
    </Button>
  {/each}
</nav>

<style>
  .rail-mode-menu {
    display: grid;
    flex: 1;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    align-content: center;
    gap: 0;
    padding: var(--space-2xs);
  }
  .rail-mode-menu :global(.kit-btn) {
    --kit-corners: none;
    position: relative;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text-muted);
  }
  .rail-mode-menu :global(.kit-btn.primary) {
    color: var(--primary);
  }
  .rail-mode-menu :global(.kit-btn.primary::before) {
    content: '';
    position: absolute;
    inset: 0 0 auto;
    height: 2px;
    background: linear-gradient(
      90deg,
      var(--primary) 0%,
      color-mix(in srgb, var(--primary) 30%, transparent) 55%,
      transparent 100%
    );
    pointer-events: none;
  }
  .rail-mode-menu :global(.kit-btn:not(:disabled):hover),
  .rail-mode-menu :global(.kit-btn.primary:not(:disabled):hover) {
    background: var(--bg-subtle);
    color: var(--text-bright);
  }
  .rail-mode-menu :global(.kit-btn.primary:not(:disabled):hover) {
    color: var(--primary);
  }
  .mode-content {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .mode-icon {
    position: relative;
    display: grid;
  }
  .mode-mark {
    position: absolute;
    top: calc(-1 * var(--space-3xs));
    left: 100%;
    width: var(--space-2xs);
    height: var(--space-2xs);
    border-radius: 50%;
    background: var(--primary);
  }
  .mode-content :global(.rail-mode-icon),
  .mode-content :global(.mask-type-icon) {
    width: calc(var(--space-md) + 2px);
    height: calc(var(--space-md) + 2px);
  }
</style>
