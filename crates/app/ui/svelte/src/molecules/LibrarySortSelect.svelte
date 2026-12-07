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
  import { onDestroy, onMount, tick } from 'svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import { t } from '../lib/library-bridge.js';

  let { options = [], value = '', onchange, subject = '', subjectIcon = '', drop = 'down', compact = false } = $props();

  let open = $state(false);
  let root;
  let trigger;
  let menu = $state(null);

  const selected = $derived(options.find((option) => option.value === value) ?? options[0]);
  // The sort glyph mirrors the direction: bars widen downward for descending, upward for ascending.
  const ascending = $derived(String(selected?.value ?? '').endsWith(':asc'));

  function close(refocus = false) {
    if (!open) return;
    open = false;
    if (refocus) trigger?.focus();
  }

  function choose(option) {
    onchange?.(option.value);
    close(true);
  }

  async function toggle() {
    if (open) {
      close();
      return;
    }
    open = true;
    await tick();
    focusOption(
      Math.max(
        options.findIndex((option) => option.value === value),
        0,
      ),
    );
  }

  function optionButtons() {
    return menu ? [...menu.querySelectorAll('.lib-sortsel-option')] : [];
  }

  function focusOption(index) {
    const buttons = optionButtons();
    if (!buttons.length) return;
    buttons[(index + buttons.length) % buttons.length].focus();
  }

  function onMenuKeydown(event) {
    const buttons = optionButtons();
    const current = buttons.indexOf(document.activeElement);
    if (event.key === 'ArrowDown') focusOption(current + 1);
    else if (event.key === 'ArrowUp') focusOption(current - 1);
    else if (event.key === 'Home') focusOption(0);
    else if (event.key === 'End') focusOption(buttons.length - 1);
    else return;
    event.preventDefault();
  }

  function onDocumentPointerDown(event) {
    if (open && !root?.contains(event.target)) close();
  }

  function onDocumentKeydown(event) {
    if (open && event.key === 'Escape') close(true);
  }

  onMount(() => {
    document.addEventListener('pointerdown', onDocumentPointerDown);
    document.addEventListener('keydown', onDocumentKeydown);
  });
  onDestroy(() => {
    document.removeEventListener('pointerdown', onDocumentPointerDown);
    document.removeEventListener('keydown', onDocumentKeydown);
  });
</script>

<div class="lib-sortsel" class:compact bind:this={root}>
  <button
    type="button"
    class="lib-sortsel-trigger"
    class:open
    bind:this={trigger}
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-label={t('catalog.sortOrderBy')}
    onclick={toggle}
  >
    <svg class="lib-sortsel-glyph" class:asc={ascending} viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
      <path d="M2 4h12M2 8h8M2 12h4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
    </svg>
    {#if subject}
      <span class="lib-sortsel-subject">
        {#if subjectIcon}
          <MenuIcon name={subjectIcon} size={12} />
        {/if}
        {t(subject)}
      </span>
    {/if}
    <span class="lib-sortsel-value">{t(selected.label)}</span>
    <svg class="lib-sortsel-chevron" viewBox="0 0 10 6" width="8" height="5" aria-hidden="true">
      <path d="M1 1l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
    </svg>
  </button>
  {#if open}
    <ul
      class="lib-sortsel-menu"
      class:up={drop === 'up'}
      role="listbox"
      aria-label={t('catalog.sortOrderBy')}
      bind:this={menu}
      onkeydown={onMenuKeydown}
    >
      {#each options as option (option.value)}
        <li role="none">
          <button
            type="button"
            role="option"
            aria-selected={option.value === value}
            class="lib-sortsel-option"
            class:selected={option.value === value}
            onclick={() => choose(option)}
          >
            {t(option.label)}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .lib-sortsel {
    position: relative;
    display: flex;
    flex: none;
  }

  .lib-sortsel-trigger {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-xl);
    padding: var(--space-2xs) var(--space-3xs);
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    white-space: nowrap;
    cursor: pointer;
  }

  .lib-sortsel-trigger:hover,
  .lib-sortsel-trigger.open {
    color: var(--text-bright);
  }

  .lib-sortsel-trigger:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .lib-sortsel-glyph {
    flex: none;
    transition: transform var(--dur-base) var(--ease-out);
  }

  .lib-sortsel-glyph.asc {
    transform: scaleY(-1);
  }

  .lib-sortsel-chevron {
    flex: none;
    opacity: 0.7;
    transition: transform var(--dur-press) var(--ease-out);
  }

  .lib-sortsel-trigger.open .lib-sortsel-chevron {
    transform: rotate(180deg);
  }

  .lib-sortsel-subject {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    color: var(--text-muted);
  }

  .lib-sortsel-value {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .lib-sortsel-menu {
    position: absolute;
    z-index: var(--z-float);
    inset: calc(100% + var(--space-3xs)) 0 auto auto;
    display: grid;
    gap: var(--space-3xs);
    width: max-content;
    min-width: 100%;
    margin: 0;
    padding: var(--space-2xs);
    list-style: none;
    border: 0;
    border-radius: 0;
    background: var(--bg-elevated);
    box-shadow: var(--tooltip-shadow);
  }

  .lib-sortsel-menu.up {
    inset: auto 0 calc(100% + var(--space-3xs)) auto;
  }

  .lib-sortsel.compact { flex: 0 1 auto; min-width: 0; }
  .compact .lib-sortsel-trigger { min-width: 0; min-height: var(--space-lg); padding: var(--space-3xs) 0; }

  .lib-sortsel-option {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    width: 100%;
    padding: var(--space-2xs) var(--space-xs);
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-align: left;
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    white-space: nowrap;
    cursor: pointer;
  }

  .lib-sortsel-option:hover {
    background: var(--bg-subtle);
    color: var(--text);
  }

  .lib-sortsel-option:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  /* Status square: reserved on every row so the labels stay aligned. */
  .lib-sortsel-option::before {
    content: "";
    flex: none;
    width: 4px;
    height: 4px;
  }

  .lib-sortsel-option.selected {
    color: var(--text-bright);
  }

  .lib-sortsel-option.selected::before {
    background: var(--primary);
  }
</style>
