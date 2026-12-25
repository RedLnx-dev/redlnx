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
  let { tabs, active, onselect, renderTab } = $props();

  const activeIndex = $derived(tabs.findIndex((tab) => tab.key === active));

  // One flush strip; the active highlight is a single thumb that glides to the
  // selected tab (and takes its colour) instead of each tab repainting alone.
  function place(node, position) {
    const apply = ({ index, count, color }) => {
      node.style.setProperty('--tab-index', String(Math.max(0, index)));
      node.style.setProperty('--tab-count', String(Math.max(1, count)));
      if (color) node.style.setProperty('--tab-active-color', color);
      else node.style.removeProperty('--tab-active-color');
    };
    apply(position);
    return { update: apply };
  }
</script>

<div
  class="me-tabstrip"
  role="tablist"
  use:place={{ index: activeIndex, count: tabs.length, color: tabs[activeIndex]?.color }}
>
  <span class="me-tabstrip-thumb" class:is-empty={activeIndex < 0} aria-hidden="true"></span>
  {#each tabs as tab (tab.key)}
    <button
      type="button"
      class="me-tabstrip-tab"
      class:is-active={active === tab.key}
      role="tab"
      aria-selected={active === tab.key}
      aria-label={tab.label}
      title={tab.label}
      disabled={tab.disabled}
      onclick={() => onselect(tab.key)}
    >
      <span class="me-tabstrip-label">
        {#if renderTab}
          {@render renderTab(tab)}
        {:else}
          {tab.label}
        {/if}
      </span>
    </button>
  {/each}
</div>

<style>
  .me-tabstrip {
    position: relative;
    display: grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
  }
  .me-tabstrip-thumb {
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    width: calc(100% / var(--tab-count, 1));
    background: var(--bg-elevated);
    box-shadow: inset 0 -2px var(--tab-active-color, var(--primary));
    transform: translateX(calc(var(--tab-index, 0) * 100%));
    transition:
      transform var(--dur-base) var(--ease-out),
      box-shadow var(--dur-fade) var(--ease-hover);
    pointer-events: none;
  }
  .me-tabstrip-thumb:dir(rtl) {
    transform: translateX(calc(var(--tab-index, 0) * -100%));
  }
  .me-tabstrip-thumb.is-empty {
    opacity: 0;
  }
  :global(:root[data-motion='off']) .me-tabstrip-thumb {
    transition: none;
  }
  .me-tabstrip-tab {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 0;
    padding: var(--space-2xs);
    font-size: var(--fs-2xs);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .me-tabstrip-tab.is-active,
  .me-tabstrip-tab:hover:enabled {
    color: var(--text-bright);
  }
  .me-tabstrip-tab:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .me-tabstrip-label {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .me-tabstrip-tab:disabled { opacity: 0.35; filter: grayscale(1); cursor: default; }
</style>
