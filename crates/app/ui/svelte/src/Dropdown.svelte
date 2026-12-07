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
  // Select primitive, same style contract as Slider.svelte. Commits enum
  // variant names verbatim as strings to the field/dot-path; a non-default pick
  // also sets `enablePath`.
  //
  // Spec: { field | path, labelKey, options: [{ value, labelKey? | label? }],
  //         enablePath?, defaultValue?, disabled? }.
  import { manualEditStore } from './lib/store-bridge.js';
  import { commitSpecValue } from './lib/spec-commit.js';
  import { t } from './lib/i18n.js';

  let { spec, value, onchange, showLabel = true } = $props();

  const options = $derived(spec.options ?? []);
  // Stringified current value; falls back to the first option for display only
  // when the store has no value yet (matches the browser's default-select).
  const current = $derived.by(() => {
    if (value !== undefined) return String(value);
    const adj = $manualEditStore?.adjustments;
    const v = !adj
      ? undefined
      : spec.field
        ? adj[spec.field]
        : spec.path.split('.').reduce((a, k) => (a == null ? a : a[k]), adj);
    if (v === undefined || v === null) return String(options[0]?.value ?? '');
    return String(v);
  });

  function onChange(e) {
    const v = e.currentTarget.value;
    if (onchange) {
      onchange(v);
      return;
    }
    commitSpecValue(spec, v);
  }

  const optLabel = (o) => (o.labelKey ? t(o.labelKey) : (o.label ?? String(o.value)));
</script>

<label class="me-dropdown" class:unlabelled={!showLabel}>
  {#if showLabel}<span class="me-dropdown-label">{t(spec.labelKey)}</span>{/if}
  <select
    class="kit-select me-dropdown-select"
    value={current}
    disabled={spec.disabled}
    onchange={onChange}
    aria-label={t(spec.labelKey)}
  >
    {#each options as o (o.value)}
      <option value={String(o.value)}>{optLabel(o)}</option>
    {/each}
  </select>
</label>

<style>
  .me-dropdown {
    --me-label-w: 80px;
    display: grid;
    grid-template-columns: var(--me-label-w) 1fr;
    align-items: center;
    column-gap: var(--space-xs);
    padding: var(--space-3xs) 0;
    font-size: var(--fs-xs);
    color: var(--text);
  }
  .me-dropdown-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .me-dropdown.unlabelled {
    grid-template-columns: minmax(0, 1fr);
  }
  .me-dropdown-select {
    min-width: 0;
    width: 100%;
  }
</style>
