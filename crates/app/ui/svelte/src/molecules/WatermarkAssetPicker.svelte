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
  import WatermarkThumb from './WatermarkThumb.svelte';

  let {
    tr,
    assets = [],
    reference = '',
    thumbs = {},
    thumbKeyOf,
    onpick,
    onimport,
  } = $props();
</script>

<div class="picker">
  {#if assets.length}
    <ul class="tiles">
      {#each assets as asset (asset)}
        <li class:active={asset === reference}>
          <button
            type="button"
            aria-pressed={asset === reference}
            title={asset}
            onclick={() => onpick?.(asset)}
          >
            <WatermarkThumb thumb={thumbs[thumbKeyOf?.(asset)]} size="lg" />
            <span class="name">{asset}</span>
          </button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="line">{tr('post.watermarkAssetsEmpty')}</p>
  {/if}

  <Button variant="secondary" size="sm" onclick={onimport}>
    {tr('post.watermarkAddImage')}
  </Button>
</div>

<style>
  .picker {
    display: grid;
    gap: var(--space-2xs);
    justify-items: start;
    min-width: 0;
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 2), 1fr));
    gap: var(--space-2xs);
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
  }

  li.active {
    border-color: var(--primary);
    background: var(--surface-hover);
  }

  li button {
    display: grid;
    gap: var(--space-3xs);
    width: 100%;
    padding: var(--space-3xs);
    border: 0;
    background: none;
    text-align: left;
    cursor: pointer;
  }

  .name {
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  li.active .name,
  li button:hover .name {
    color: var(--text-bright);
  }

  .line {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
</style>
