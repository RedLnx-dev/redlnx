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
  import ColumnResizeHandle from '../atoms/ColumnResizeHandle.svelte';

  let {
    element = $bindable(null),
    width = null,
    min,
    max,
    defaultValue = min,
    label,
    oninput,
    oncommit,
    children,
  } = $props();
</script>

<div
  class="resizable-pane"
  bind:this={element}
  style:--resizable-pane-width={width == null ? null : `${width}px`}
>
  <div class="resizable-pane-content">
    {@render children?.()}
  </div>
  {#if width != null}
    <ColumnResizeHandle
      value={width}
      {min}
      {max}
      {defaultValue}
      {label}
      {oninput}
      {oncommit}
    />
  {/if}
</div>

<style>
  .resizable-pane {
    display: grid;
    grid-template-columns: minmax(0, 1fr) var(--space-2xs);
    flex: 0 0 var(--resizable-pane-width, var(--resizable-pane-fallback-width));
    min-width: 0;
    min-height: 0;
  }

  .resizable-pane-content {
    display: flex;
    min-width: 0;
    min-height: 0;
  }
</style>
