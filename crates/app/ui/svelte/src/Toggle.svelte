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
  // Boolean toggle primitive, same style contract as Slider.svelte: commits a
  // plain boolean to the field/dot-path. `disabled` renders a greyed,
  // non-interactive placeholder with an optional `title` tooltip.
  //
  // Spec: { field | path, labelKey, disabled?, title? }. No enablePath: a
  // toggle usually is the enable.
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { t } from './lib/i18n.js';

  let { spec, checked: externalChecked, onchange } = $props();

  const checked = $derived(
    externalChecked === undefined ? !!readSpecValue($manualEditStore, spec) : !!externalChecked,
  );

  function onChange(e) {
    const v = e.currentTarget.checked;
    if (onchange) onchange(v);
    else if (spec.field) manualEdit.setAdjustmentField(spec.field, v);
    else if (spec.path) manualEdit.setAdjustmentsPath(spec.path, v);
  }

  function readSpecValue(state, s) {
    const adj = state?.adjustments;
    if (!adj) return undefined;
    return s.field ? adj[s.field] : s.path.split('.').reduce((a, k) => (a == null ? a : a[k]), adj);
  }
</script>

<label class="me-toggle" class:is-disabled={spec.disabled}>
  <span class="me-toggle-label">{t(spec.labelKey)}</span>
  <input type="checkbox" {checked} disabled={spec.disabled} onchange={onChange} aria-label={t(spec.labelKey)} />
</label>

<style>
  .me-toggle {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    padding: var(--space-3xs) 0;
    font-size: var(--fs-xs);
    color: var(--text);
    cursor: pointer;
  }
  .me-toggle-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .me-toggle input {
    flex: 0 0 auto;
  }
  .me-toggle.is-disabled {
    color: var(--text-muted);
    cursor: not-allowed;
  }
  .me-toggle.is-disabled input {
    cursor: not-allowed;
  }
</style>
