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
  let { src, base = '', overlay = '' } = $props();
</script>

<span class="photo" class:split={Boolean(base)}>
  {#if base}
    <img class="base" src={base} alt="" draggable="false" />
  {/if}
  <img class="main" {src} alt="" draggable="false" />
  {#if base}<span class="divider" aria-hidden="true"></span>{/if}
  {#if overlay}<span class="overlay">{overlay}</span>{/if}
</span>

<style>
  .photo {
    --split: 50%;
    position: relative;
    display: block;
    min-height: calc(var(--space-xl) * 4);
    overflow: hidden;
    border-bottom: 1px solid var(--border);
    background: var(--media-bg);
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
    user-select: none;
    transition: filter var(--dur-fade) var(--ease-hover);
  }
  .split .main {
    clip-path: inset(0 0 0 var(--split));
    transition: clip-path var(--dur-base) var(--ease-out);
  }
  .divider {
    position: absolute;
    top: 0;
    bottom: 0;
    left: var(--split);
    width: 2px;
    margin-left: -1px;
    background: var(--media-text);
    box-shadow: 0 0 var(--space-xs) color-mix(in srgb, var(--shadow-ink) 60%, transparent);
    transition: left var(--dur-base) var(--ease-out);
  }
  .overlay {
    position: absolute;
    inset: auto 0 0;
    padding: calc(var(--space-xl) * 2) var(--space-md) var(--space-md);
    background: linear-gradient(
      to top,
      color-mix(in srgb, var(--shadow-ink) 92%, transparent),
      color-mix(in srgb, var(--shadow-ink) 60%, transparent) 45%,
      transparent
    );
    color: var(--media-text);
    font: 700 calc(var(--fs-xl) * 2) / 1 var(--mono);
    letter-spacing: var(--track-tight);
    transition:
      color var(--dur-fade) var(--ease-hover),
      text-shadow var(--dur-base) var(--ease-out);
  }
  :global(.choice:hover) img {
    filter: brightness(1.1);
  }
  .split:hover,
  :global(.choice:hover) .split,
  :global(.choice.selected) .split {
    --split: 30%;
  }
  :global(.choice:hover) .overlay,
  :global(.choice.selected) .overlay {
    color: var(--primary);
    text-shadow: 0 0 var(--space-md) color-mix(in srgb, var(--primary) 70%, transparent);
  }
</style>
