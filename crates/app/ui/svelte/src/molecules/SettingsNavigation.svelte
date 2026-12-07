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

  let { items, active = '', variant = 'sidebar', onselect, label } = $props();
</script>

<nav class:overview={variant === 'overview'} aria-label={label}>
  {#each items as item (item.id)}
    <button
      type="button"
      class:active={active === item.id}
      aria-current={active === item.id ? 'page' : undefined}
      onclick={() => onselect(item.id)}
    >
      <span class="icon" aria-hidden="true">{@html ICONS[item.icon](variant === 'overview' ? 24 : 18)}</span>
      <span class="copy">
        <b>{item.title}</b>
        {#if variant === 'overview'}<small>{item.description}</small>{/if}
      </span>
      {#if variant === 'overview'}
        <span class="arrow" aria-hidden="true">{@html ICONS.chevronRight(16)}</span>
      {/if}
    </button>
  {/each}
</nav>

<style>
  nav {

    display: grid;

    gap: var(--space-2xs);

  }
  button {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    width: 100%;
    padding: var(--space-sm);
    color: var(--text-muted);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    text-align: left;
    cursor: pointer;
  }
  button:hover {
    color: var(--text-bright);
    background: var(--bg-input);
    border-color: var(--border);
  }
  button.active {
    color: var(--primary);
    border-color: var(--border);
    background: var(--bg-input);
  }
  button:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .icon, .arrow {
    display: flex;
    flex-shrink: 0;
  }
  .copy {
    display: grid;
    gap: var(--space-xs);
    min-width: 0;
  }
  b {
    font: 700 var(--fs-xs) / 1.4 var(--mono);
    text-transform: uppercase;
  }
  small {
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--mono);
  }
  .arrow {
    margin-left: auto;
    color: var(--text-muted);
  }
  .overview {
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-md);
  }
  .overview button {
    align-items: flex-start;
    min-height: 8rem;
    padding: var(--space-lg);
    background: var(--bg-elevated);
    border-color: var(--border);
  }
  .overview button:hover {
    border-color: var(--primary);
    background: var(--bg-subtle);
  }
  .overview b {
    color: var(--text-bright);
  }
  .overview .icon {
    color: var(--primary);
  }
  @media (max-width: 85rem) { .overview { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  @media (max-width: 48rem) { .overview { grid-template-columns: 1fr; } }
</style>
