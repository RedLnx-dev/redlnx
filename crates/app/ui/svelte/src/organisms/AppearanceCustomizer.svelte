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
  // Settings > Appearance: the user's logo, fonts and, when the personal theme
  // is selected, its inputs for the variant in use. Storage and application live
  // in features/appearance.js; this panel only edits.
  import Button from '../atoms/Button.svelte';
  import Input from '../atoms/Input.svelte';
  import SettingLabel from '../molecules/SettingLabel.svelte';
  import { invoke } from '../../core/tauri.js';
  import { showToast } from '../lib/settings-bridge.js';
  import {
    APPEARANCE_EVENT, FONT_SOURCES, RADII, THEME_INPUTS, contrastOf, logoSrc, readAppearance, saveAppearance, themeFile,
    withThemeFile,
  } from '../../features/appearance.js';

  let { tr, themeId = 'carbon', scheme = 'dark' } = $props();

  let appearance = $state(readAppearance());
  let fileInput = $state(null);
  $effect(() => {
    const refresh = () => { appearance = readAppearance(); };
    window.addEventListener(APPEARANCE_EVENT, refresh);
    return () => window.removeEventListener(APPEARANCE_EVENT, refresh);
  });

  const INPUT_LABELS = {
    '--bg': 'settings.customBg', '--bg-elevated': 'settings.customPanel', '--border': 'settings.customBorder',
    '--text': 'settings.customText', '--text-muted': 'settings.customTextMuted', '--primary': 'settings.customPrimary',
    '--success': 'settings.customSuccess', '--warning': 'settings.customWarning', '--error': 'settings.customError',
  };
  const FONT_SOURCE_LABELS = { default: 'settings.fontDefault', system: 'settings.fontSystem', file: 'settings.fontFile' };
  const values = $derived(appearance.theme[scheme]);
  const lowContrast = $derived(contrastOf(values) < 4.5);

  function save(next) {
    saveAppearance(next);
    appearance = readAppearance();
  }

  function setInput(token, value) {
    save({ ...appearance, theme: { ...appearance.theme, [scheme]: { ...values, [token]: value } } });
  }

  function setFont(role, patch) {
    save({ ...appearance, fonts: { ...appearance.fonts, [role]: { ...appearance.fonts[role], ...patch } } });
  }

  async function importAsset(kind) {
    try {
      const picked = await invoke('import_appearance_asset', { kind });
      if (!picked) return;
      if (kind === 'logo') save({ ...appearance, logo: { ...picked, rev: Date.now() } });
      else setFont(kind === 'font-ui' ? 'ui' : 'mono', { source: 'file', path: picked.path, name: picked.name });
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function removeLogo() {
    try {
      await invoke('remove_appearance_asset', { kind: 'logo' });
    } catch (error) {
      showToast(String(error), 'error');
    }
    save({ ...appearance, logo: null });
  }

  async function exportTheme() {
    try {
      await invoke('export_appearance_theme', { json: themeFile(appearance) });
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function importTheme(event) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = '';
    if (!file) return;
    const next = withThemeFile(appearance, await file.text());
    if (!next) {
      showToast(tr('settings.customImportInvalid'), 'error');
      return;
    }
    save(next);
  }
</script>

<div class="setting-row">
  <SettingLabel label={tr('settings.logo')} />
  <div class="appearance-actions">
    {#if appearance.logo}<img class="logo-preview" src={logoSrc(appearance.logo)} alt="" />{/if}
    <Button variant="secondary" size="sm" onclick={() => importAsset('logo')}>{tr('settings.logoChoose')}</Button>
    {#if appearance.logo}<Button variant="ghost" size="sm" onclick={removeLogo}>{tr('settings.logoRestore')}</Button>{/if}
  </div>
</div>

{#each [['ui', 'settings.fontUi', 'font-ui'], ['mono', 'settings.fontMono', 'font-mono']] as [role, labelKey, kind] (role)}
  {@const font = appearance.fonts[role]}
  <div class="setting-row">
    <SettingLabel label={tr(labelKey)} />
    <div class="appearance-actions">
      <select class="kit-select setting-select" value={font.source} onchange={(e) => setFont(role, { source: e.currentTarget.value })}>
        {#each FONT_SOURCES as source (source)}<option value={source}>{tr(FONT_SOURCE_LABELS[source])}</option>{/each}
      </select>
      {#if font.source === 'system'}
        <Input value={font.family} placeholder={tr('settings.fontSystemPlaceholder')} aria-label={tr(labelKey)}
          onchange={(e) => setFont(role, { family: e.currentTarget.value })} />
      {:else if font.source === 'file'}
        {#if font.name}<span class="font-name">{font.name}</span>{/if}
        <Button variant="secondary" size="sm" onclick={() => importAsset(kind)}>{tr('settings.fontImport')}</Button>
      {/if}
    </div>
  </div>
{/each}

{#if themeId === 'custom'}
  <div class="setting-row custom-row">
    <SettingLabel label={tr('settings.customTheme')} />
    <div class="custom-grid">
      {#each THEME_INPUTS as token (token)}
        <label class="custom-input">
          <input type="color" value={values[token]} onchange={(e) => setInput(token, e.currentTarget.value)} />
          <span>{tr(INPUT_LABELS[token])}</span>
        </label>
      {/each}
      <label class="custom-input">
        <select class="kit-select" value={values.radius} onchange={(e) => setInput('radius', e.currentTarget.value)}>
          {#each RADII as radius (radius)}<option value={radius}>{radius}</option>{/each}
        </select>
        <span>{tr('settings.customRadius')}</span>
      </label>
    </div>
  </div>
  {#if lowContrast}<p class="custom-warning">{tr('settings.customLowContrast')}</p>{/if}
  <div class="setting-row">
    <span></span>
    <div class="appearance-actions">
      <Button variant="secondary" size="sm" onclick={exportTheme}>{tr('settings.customExport')}</Button>
      <Button variant="secondary" size="sm" onclick={() => fileInput?.click()}>{tr('settings.customImport')}</Button>
      <input class="file-input" type="file" accept="application/json,.json" bind:this={fileInput} onchange={importTheme} />
    </div>
  </div>
{/if}

<style>
  .appearance-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-xs);
  }
  .logo-preview {
    max-width: calc(var(--brand-logo-max-w) / 2);
    max-height: var(--brand-logo-max-h);
    object-fit: contain;
  }
  .font-name {
    color: var(--text-muted);
    font: var(--fs-2xs) var(--mono);
  }
  /* The colours take the full width under their name: a swatch beside each
     label, as many a row as fit. */
  :global(.embedded-settings) .setting-row.custom-row {
    grid-template-columns: minmax(0, 1fr);
  }
  .custom-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(10rem, 1fr));
    gap: var(--space-sm);
  }
  .custom-input {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    color: var(--text-muted);
    font: var(--fs-2xs) var(--mono);
    cursor: pointer;
  }
  .custom-input input[type='color'] {
    flex: none;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: none;
    cursor: pointer;
  }
  .custom-input select {
    flex: none;
  }
  .custom-warning {
    margin: 0;
    color: var(--warning);
    font-size: var(--fs-xs);
  }
  .file-input {
    display: none;
  }
</style>
