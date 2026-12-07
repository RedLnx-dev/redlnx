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
  import FieldGroup from '../atoms/FieldGroup.svelte';
  import WatermarkThumb from './WatermarkThumb.svelte';

  let {
    tr,
    definitions = [],
    selectedName = '',
    thumbs = {},
    thumbKeyOf,
    unreadable = [],
    migrated = [],
    onpick,
    onnew,
    onduplicate,
    ondelete,
    onexport,
    onimport,
  } = $props();
</script>

<FieldGroup title={tr('post.watermarkGroup')}>
  <ul class="library">
    {#each definitions as definition (definition.name)}
      <li class:active={definition.name === selectedName}>
        <button type="button" onclick={() => onpick?.(definition.name)}>
          <WatermarkThumb thumb={thumbs[thumbKeyOf?.(definition)]} size="md" />
          <span class="copy">
            <span class="name">{definition.name}</span>
            <span class="meta">
              {tr('post.watermarkLayerCount', { count: definition.layers.length })}
            </span>
          </span>
        </button>
      </li>
    {/each}
    {#if !definitions.length}
      <li class="empty">{tr('post.watermarkLibraryEmpty')}</li>
    {/if}
  </ul>

  <div class="actions">
    <Button variant="primary" size="sm" block onclick={onnew}>{tr('post.watermarkNew')}</Button>
    <div class="pair">
      <Button variant="secondary" size="sm" block disabled={!selectedName} onclick={onduplicate}>
        {tr('post.watermarkDuplicate')}
      </Button>
      <Button variant="danger-quiet" size="sm" block disabled={!selectedName} onclick={ondelete}>
        {tr('post.watermarkDelete')}
      </Button>
    </div>
  </div>

  <div class="actions package">
    <Button variant="secondary" size="sm" block disabled={!selectedName} onclick={onexport}>
      {tr('post.watermarkPackageExport')}
    </Button>
    <Button variant="secondary" size="sm" block onclick={onimport}>
      {tr('post.watermarkPackageImport')}
    </Button>
  </div>

  {#each unreadable as entry (entry)}
    <p class="line warning">{entry}</p>
  {/each}
  {#if migrated.length}
    <p class="line">{tr('post.watermarkMigrated', { names: migrated.join(', ') })}</p>
  {/if}
</FieldGroup>

<style>
  .library {
    display: grid;
    gap: var(--space-3xs);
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

  li.empty {
    padding: var(--space-2xs);
    background: none;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  li button {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    width: 100%;
    padding: var(--space-3xs);
    border: 0;
    background: none;
    text-align: left;
    cursor: pointer;
  }

  .copy {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .name {
    overflow: hidden;
    color: var(--text);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  li.active .name,
  li button:hover .name {
    color: var(--text-bright);
  }

  .meta {
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
  }

  .actions {
    display: grid;
    gap: var(--space-2xs);
  }

  .pair {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2xs);
  }

  .package {
    padding-top: var(--space-2xs);
    border-top: 1px solid var(--border);
  }

  .line {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .line.warning {
    color: var(--warning);
  }
</style>
