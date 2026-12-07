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
  import CollectionGlyph from '../atoms/CollectionGlyph.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';

  let { items = [], label = '' } = $props();

  // Where you are is the title; how you got there is a small trail above it.
  // A deep trail keeps its first step and the two nearest, the rest behind an
  // ellipsis that opens it.
  const TRAIL_KEEP = 3;
  let expanded = $state(false);
  const current = $derived(items.at(-1) ?? null);
  const ancestors = $derived(items.slice(0, -1));
  const folded = $derived(!expanded && ancestors.length > TRAIL_KEEP);
  const hidden = $derived(folded ? ancestors.slice(1, -2) : []);
  const trail = $derived(
    folded ? [ancestors[0], { key: '…', fold: true }, ...ancestors.slice(-2)] : ancestors,
  );
</script>

<nav class="lib-crumbs" aria-label={label}>
  {#if trail.length}
    <ol class="lib-crumbs-trail">
      {#each trail as item (item.key)}
        <li>
          {#if item.fold}
            <button
              type="button"
              class="lib-crumb"
              title={hidden.map((step) => step.label).join(' / ')}
              aria-label={hidden.map((step) => step.label).join(' / ')}
              onclick={() => (expanded = true)}
            >…</button>
          {:else}
            <button type="button" class="lib-crumb" onclick={() => item.onselect?.()}>
              <span class="lib-crumb-text">{item.label}</span>
            </button>
          {/if}
          <svg class="lib-crumbs-sep" viewBox="0 0 8 8" width="7" height="7" aria-hidden="true">
            <path d="M2.5 1L5.5 4L2.5 7" fill="none" stroke="currentColor" stroke-width="1.3" />
          </svg>
        </li>
      {/each}
    </ol>
  {/if}
  {#if current}
    <h2 class="lib-crumbs-title" aria-current="page">
      {#if current.icon === 'folder'}
        <FolderIcon size={16} />
      {:else if current.icon === 'collection'}
        <span class="lib-crumbs-glyph" style:color={current.color}>
          <CollectionGlyph slug={current.glyph} smart={current.smart} size={18} />
        </span>
      {/if}
      <span class="lib-crumb-text">{current.label}</span>
    </h2>
  {/if}
</nav>

<style>
  .lib-crumbs {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
    padding: var(--space-2xs) var(--space-xs) var(--space-sm);
  }

  .lib-crumbs-trail {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .lib-crumbs-trail li {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .lib-crumbs-sep {
    flex: none;
    color: var(--border-light);
  }

  .lib-crumb {
    display: inline-flex;
    align-items: center;
    max-width: 14rem;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.3 var(--mono);
    text-transform: none;
    cursor: pointer;
  }

  .lib-crumb:hover {
    color: var(--text-bright);
  }

  .lib-crumb:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .lib-crumb-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .lib-crumbs-title {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.2 var(--sans, inherit);
    text-transform: none;
  }

  .lib-crumbs-glyph {
    display: inline-flex;
    flex: none;
  }
</style>
