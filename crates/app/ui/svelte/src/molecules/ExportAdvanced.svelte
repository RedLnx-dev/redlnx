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
  import Checkbox from '../atoms/Checkbox.svelte';
  import GroupHead from '../atoms/GroupHead.svelte';
  import StyleSlab from '../atoms/StyleSlab.svelte';
  import Tooltip from '../atoms/Tooltip.svelte';
  import { styleCover } from './MoodGallery.svelte';
  import RangeSlider from './RangeSlider.svelte';
  import SidebarSearch from './SidebarSearch.svelte';
  import { builtinCover } from '../lib/builtin-covers.js';
  import { coreStore, t } from '../lib/batch-bridge.js';
  import { styleGenreKey } from '../lib/styles-bridge.js';

  // Export's Advanced: an optional style (by default the photos keep their
  // develop; a substyle, at its alter ego's strength, develops them before the
  // export) and noise reduction on every photo. `apply` is the alter ego alone:
  // a style is required and nothing is exported, so no noise reduction.
  let {
    apply = false,
    packs = [],
    styleId = $bindable(null),
    strength = $bindable(100),
    uniform = $bindable(false),
    denoise = $bindable(false),
    oncompare,
    action,
  } = $props();

  const usable = $derived(packs.filter((pack) => pack.substyles?.length));

  // The Styles page's search: a style shows when its name or its pack's holds the query.
  let query = $state('');
  const matches = (text) => String(text || '').toLowerCase().includes(query.trim().toLowerCase());
  const shownPacks = $derived(
    usable
      .map((pack) => ({ ...pack, substyles: matches(pack.name) ? pack.substyles : pack.substyles.filter((style) => matches(style.name)) }))
      .filter((pack) => pack.substyles.length),
  );
</script>

{#if !apply}
  <!-- A row of the export dialog's label / control grid. -->
  <span class="export-label">{t('post.exportStyle')}</span>
  <div class="export-control">
    <select class="kit-select" aria-label={t('post.exportStyle')} value={styleId ?? ''} onchange={(event) => (styleId = event.currentTarget.value || null)}>
      <option value="">{t('post.exportStyleKeep')}</option>
      {#each usable as pack (pack.id)}
        <optgroup label={pack.name}>
          {#each pack.substyles as style (style.id)}<option value={style.id}>{style.name}</option>{/each}
        </optgroup>
      {/each}
    </select>
    {#if styleId}
      <div class="strength">
        <RangeSlider quiet inline label={t('post.exportStyleStrength')} value={strength} min={0} max={100} suffix="%" oninput={(value) => (strength = value)} />
      </div>
      <Tooltip text={t('post.exportStyleUniformHint')} placement="top">
        <Checkbox label={t('post.exportStyleUniform')} checked={uniform} onchange={(event) => (uniform = event.currentTarget.checked)} />
      </Tooltip>
      <Button size="sm" variant="ghost" onclick={oncompare}>{t('post.exportStyleCompare')}</Button>
    {/if}
    <Checkbox label={t('post.exportDenoise')} checked={denoise} onchange={(event) => (denoise = event.currentTarget.checked)} />
  </div>
{:else}
<div class="export-advanced">
  <SidebarSearch bind:value={query} placeholder={t('styles.sidebarSearch')} />
  <div class="export-advanced-styles" role="listbox" aria-label={t('post.exportStyle')}>
    {#each shownPacks as pack (pack.id)}
      <GroupHead label={pack.name} count={pack.substyles.length} />
      <div class="export-advanced-grid">
        {#each pack.substyles as style (style.id)}
          <StyleSlab
            shape="wide"
            name={style.name}
            cover={styleCover(style, $coreStore.styleCovers)}
            coverPosition={builtinCover(style)?.position}
            genre={styleGenreKey(`${style.genre || ''} ${style.name || ''}`)}
            selected={style.id === styleId}
            onselect={() => (styleId = style.id)}
          />
        {/each}
      </div>
    {/each}
  </div>
  <div class="export-advanced-footer">
    {#if styleId}
      <div class="export-advanced-strength">
        <span class="export-advanced-strength-label">{t('post.exportStyleStrength')}</span>
        <RangeSlider quiet inline label={t('post.exportStyleStrength')} value={strength} min={0} max={100} suffix="%" oninput={(value) => (strength = value)} />
      </div>
      <Tooltip text={t('post.exportStyleUniformHint')} placement="top">
        <Checkbox label={t('post.exportStyleUniform')} checked={uniform} onchange={(event) => (uniform = event.currentTarget.checked)} />
      </Tooltip>
      <Button size="sm" variant="ghost" onclick={oncompare}>{t('post.exportStyleCompare')}</Button>
    {/if}
    {#if action}<div class="export-advanced-action">{@render action()}</div>{/if}
  </div>
</div>
{/if}

<style>
  .export-advanced {
    display: grid;
    gap: var(--space-sm);
    min-width: 0;
  }

  .strength {
    flex: 0 1 calc(var(--space-xl) * 8);
    min-width: 0;
  }

  .export-advanced > :global(.sidebar-search) {
    justify-self: stretch;
  }

  /* Fits its tiles cleanly without stretching into an empty void on tall screens. */
  .export-advanced-styles {
    display: grid;
    align-content: start;
    gap: var(--space-2xs);
    max-height: calc(var(--space-xl) * 16);
    overflow-y: auto;
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
  }

  .export-advanced-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 6.5), 1fr));
    gap: var(--space-xs);
  }

  .export-advanced-styles :global(.slab.wide .slab-frame) {
    aspect-ratio: 2 / 1;
  }

  /* Held at the bottom of the scrolling page, so Apply is in reach on a short screen. */
  .export-advanced-footer {
    position: sticky;
    bottom: 0;
    z-index: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-md);
    padding: var(--space-xs) 0;
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .export-advanced-strength {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-sm);
    flex: 0 1 calc(var(--space-xl) * 12);
    min-width: calc(var(--space-xl) * 8);
  }

  .export-advanced-strength-label {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    white-space: nowrap;
  }

  /* A row of its own: a line written beside the button moves nothing else. */
  .export-advanced-action {
    display: flex;
    flex-basis: 100%;
    align-items: center;
    justify-content: flex-end;
  }
</style>
