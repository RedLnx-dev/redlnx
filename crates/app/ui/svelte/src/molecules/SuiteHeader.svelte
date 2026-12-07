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
  import CloseButton from '../atoms/CloseButton.svelte';

  // The suite pages' header bar (Collection, Styles): the page's views on the
  // left, then one block with the search field and the page's tools after it,
  // so the bar and the sidebar under it keep their places between the pages.
  // Tools are separated with `<span class="suite-header-divider"></span>`.
  // With `clearLabel` a typed search shows its way out at the end of the field.
  let { search = $bindable(''), placeholder, clearLabel = '', onsearch, views, tools } = $props();

  function submit(event) {
    event.preventDefault();
    onsearch?.(search.trim());
  }

  function clear() {
    search = '';
    onsearch?.('');
  }
</script>

<header class="suite-header" class:viewless={!views}>
  {#if views}<div class="suite-header-group">{@render views()}</div>{/if}

  <div class="suite-header-group suite-header-search">
    <form class="suite-header-form" onsubmit={submit}>
      <button type="submit" class="suite-header-go" aria-label={placeholder}>
        <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
          <circle cx="7" cy="7" r="4.5" fill="none" stroke="currentColor" stroke-width="1.6" />
          <path d="M10.5 10.5 14.5 14.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
        </svg>
      </button>
      <input class="suite-header-input" type="text" bind:value={search} {placeholder} />
      {#if clearLabel && search}<CloseButton label={clearLabel} onclick={clear} />{/if}
    </form>
    {@render tools?.()}
  </div>
</header>

<style>
  .suite-header {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-md);
    padding: var(--space-xs);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }

  .suite-header.viewless {
    grid-template-columns: minmax(0, 1fr);
  }

  .suite-header-group {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
  }

  /* One block: the field takes what the tools leave. */
  .suite-header-search {
    justify-self: stretch;
    gap: 0;
    padding-right: var(--space-3xs);
    background: var(--bg-input);
  }

  .suite-header :global(.suite-header-divider) {
    flex: none;
    align-self: stretch;
    width: 1px;
    margin: var(--space-2xs) var(--space-3xs);
    background: var(--border);
  }

  .suite-header-form {
    display: flex;
    flex: 1 1 20rem;
    align-items: center;
    min-width: 0;
    gap: var(--space-3xs);
    padding: 0 var(--space-xs) 0 var(--space-3xs);
  }

  /* Borderless field: typing in it lights the app's accent line along the bottom. */
  .suite-header-form:focus-within {
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .suite-header-form:focus-within .suite-header-go {
    color: var(--primary);
  }

  .suite-header-go {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--space-xl);
    height: var(--space-xl);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .suite-header-input {
    flex: 1;
    min-width: 0;
    padding: var(--space-2xs) var(--space-3xs);
    border: 0;
    background: transparent;
    color: var(--text);
    font: var(--fs-xs) / 1 var(--mono);
  }

  .suite-header-input::placeholder {
    color: var(--text-muted);
  }

  .suite-header-input:focus {
    outline: none;
  }

  .suite-header-go:hover {
    color: var(--text-bright);
  }

  .suite-header-go:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
</style>
