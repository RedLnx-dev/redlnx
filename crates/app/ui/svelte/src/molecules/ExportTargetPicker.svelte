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
  import { tick } from 'svelte';
  import { ICONS } from '../../icons.js';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import ExportMarkToggle from './ExportMarkToggle.svelte';
  import ScrollStrip from './ScrollStrip.svelte';
  import { formatTakesWatermark } from '../lib/export-options.js';
  import { toggleId } from '../lib/export-multi.js';

  // The row of the export dialog where the outputs of a run are ticked: the
  // dialog's own settings and any saved recipe, every photo exported once for
  // each. The row also names the settings into a new recipe, and a recipe of
  // the user's is deleted from its own tile.
  let {
    tr,
    currentLabel = '',
    currentOn = true,
    oncurrent = null,
    headline = '',
    presets = [],
    checkedIds = $bindable([]),
    separateFolders = $bindable(true),
    unmarkedIds = $bindable([]),
    watermarked = false,
    onsave = null,
    ondelete = null,
  } = $props();

  const selectedCount = $derived(presets.filter((preset) => checkedIds.includes(preset.id)).length);

  let strip = $state(null);

  // The dialog keeps its own settings in the run while no recipe is ticked.
  function toggleCurrent(event) {
    oncurrent?.();
    event.currentTarget.checked = currentOn;
  }

  function toggleChecked(id) {
    checkedIds = toggleId(checkedIds, id);
  }

  function toggleMark(id) {
    unmarkedIds = toggleId(unmarkedIds, id);
  }

  // Naming happens in the row, where the new tile will stand.
  let naming = $state(false);
  let name = $state('');
  let field = $state(null);

  async function startNaming() {
    name = '';
    naming = true;
    await tick();
    field?.focus();
  }

  async function save() {
    const saved = onsave?.(name);
    if (!saved) return;
    naming = false;
    await tick();
    strip?.reveal(`[data-recipe="${CSS.escape(saved.id)}"]`);
  }

  // Handled here so Enter does not confirm the dialog nor Escape close it.
  function nameKeydown(event) {
    if (event.key === 'Enter') {
      event.preventDefault();
      void save();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      naming = false;
    }
  }
</script>

<ScrollStrip bind:this={strip} previousLabel={tr('workbench.exportPrevious')} nextLabel={tr('workbench.exportNext')}>
    <div class="recipe" class:on={currentOn}>
      <Checkbox label={currentLabel} checked={currentOn} onchange={toggleCurrent} />
    </div>
    {#each presets as preset (preset.id)}
      <div class="recipe" class:on={checkedIds.includes(preset.id)} data-recipe={preset.id}>
        <Checkbox label={preset.name} checked={checkedIds.includes(preset.id)} onchange={() => toggleChecked(preset.id)} />
        {#if watermarked && formatTakesWatermark(preset.options?.format)}
          <ExportMarkToggle
            {tr}
            marked={!unmarkedIds.includes(preset.id)}
            onchange={() => toggleMark(preset.id)}
          />
        {/if}
        {#if !preset.builtin}
          <button type="button" class="recipe-delete" aria-label={`${tr('post.exportPresetDelete')} ${preset.name}`} onclick={() => ondelete?.(preset.id)}>{@html ICONS.close(11)}</button>
        {/if}
      </div>
    {/each}
</ScrollStrip>
{#if naming}
  <div class="recipe-new">
    <input
      class="form-input"
      type="text"
      spellcheck="false"
      placeholder={tr('post.exportPresetName')}
      aria-label={tr('post.exportPresetName')}
      bind:this={field}
      bind:value={name}
      onkeydown={nameKeydown}
      onblur={() => { if (!name.trim()) naming = false; }}
    />
    <Button variant="secondary" size="sm" disabled={!name.trim()} onclick={save}>{tr('post.exportPresetSave')}</Button>
  </div>
{:else}
  <button type="button" class="recipe-add" onclick={startNaming}>
    <span aria-hidden="true">{@html ICONS.plus(11)}</span>
    {tr('post.exportRecipeNew')}
  </button>
{/if}
{#if selectedCount + (currentOn ? 1 : 0) > 1}
  <div class="recipes-run">
    <span>{headline}</span>
    <Checkbox
      label={tr('post.exportSetSeparateFolders')}
      checked={separateFolders}
      onchange={(event) => (separateFolders = event.currentTarget.checked)}
    />
  </div>
{/if}

<style>
  .recipe {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-xl);
    padding: 0 var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    white-space: nowrap;
  }

  .recipe.on {
    border-color: var(--border-light);
    background: var(--bg-elevated);
  }

  .recipe.on :global(.label) {
    color: var(--text-bright);
  }

  /* Its place is kept so the tile does not change width under the pointer. */
  .recipe-delete {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-hover);
  }

  .recipe:hover .recipe-delete,
  .recipe-delete:focus-visible {
    opacity: 1;
  }

  .recipe-delete:hover,
  .recipe-add:hover {
    color: var(--text-bright);
  }

  .recipe-add {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-xl);
    padding: 0 var(--space-xs);
    border: 1px dashed var(--border-light);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
  }

  .recipe-add span {
    display: inline-flex;
  }

  .recipe-new {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-xs);
  }

  .recipe-new input {
    width: calc(var(--space-xl) * 5);
  }

  .recipes-run {
    display: flex;
    flex: 1 1 100%;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs) var(--space-md);
    color: var(--text-bright);
    font-size: var(--fs-xs);
  }
</style>
