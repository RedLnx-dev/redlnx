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
  import CoverPlaceholder from '../atoms/CoverPlaceholder.svelte';
  import { contextTarget } from '../lib/context-menu.svelte.js';
  import { t } from '../lib/styles-bridge.js';

  // A community style as a card: what it is called, who made it, and Try. A
  // cover photo may carry its author's credit.
  let { name, author = '', cover = null, credit = '', active = false, onselect, ontry, contextRows } = $props();
</script>

<article class="community-card" class:active use:contextTarget={contextRows}>
  <button type="button" class="community-card-main" onclick={onselect}>
    <span class="community-card-art">
      {#if cover}
        <img class="community-card-cover" src={cover} alt="" />
      {:else}
        <span class="community-card-cover"><CoverPlaceholder {name} dense /></span>
      {/if}
      {#if credit}<small class="community-card-credit">{credit}</small>{/if}
    </span>
    <span class="community-card-text">
      <strong>{name}</strong>
      {#if author}<span>{author}</span>{/if}
    </span>
  </button>
  {#if ontry}
    <div class="community-card-actions">
      <Button size="sm" onclick={ontry}>{t('styles.try')}</Button>
    </div>
  {/if}
</article>

<style>
  .community-card {
    display: grid;
    grid-template-rows: auto auto;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  .community-card.active {
    outline: 1px solid var(--primary-border);
    outline-offset: 1px;
  }

  .community-card-main {
    display: grid;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }

  .community-card-art {
    position: relative;
    display: grid;
  }

  .community-card-credit {
    position: absolute;
    right: var(--space-xs);
    bottom: var(--space-xs);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--modal-scrim);
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1 var(--mono);
  }

  .community-card-cover {
    display: grid;
    width: 100%;
    aspect-ratio: 3 / 2;
    object-fit: cover;
    background: var(--bg-subtle);
  }

  .community-card-text {
    display: grid;
    gap: var(--space-3xs);
    padding: var(--space-sm) var(--space-sm) 0;
    min-width: 0;
  }

  .community-card-text strong {
    overflow: hidden;
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .community-card-text span {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
  }

  .community-card-actions {
    display: flex;
    justify-content: flex-end;
    padding: var(--space-xs) var(--space-sm) var(--space-sm);
  }
</style>
