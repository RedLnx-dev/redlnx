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
  import { onMount } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import FrameFigure from '../atoms/FrameFigure.svelte';
  import NameTemplateField from './NameTemplateField.svelte';
  import PillSwitch from './PillSwitch.svelte';
  import SearchableCombobox from './SearchableCombobox.svelte';
  import Slider from '../Slider.svelte';
  import TabStrip from '../TabStrip.svelte';
  import { PHOTO_NAME_TOKENS } from '../lib/export-filename.js';
  import { showToast, t } from '../lib/library-bridge.js';
  import {
    changeSettings,
    desk,
    endGesture,
    loadCaptionTemplates,
    saveCaptionTemplates,
    set,
    setCopies,
  } from '../lib/print/desk.svelte.js';
  import {
    AMOUNTS,
    CAPTIONS,
    DPIS,
    MAX_CELLS,
    MEDIA,
    MIN_CELL_MM,
    SIDES,
    cellSize,
    pageSize,
    withCell,
    withCount,
    withGap,
    withMargin,
    withPaper,
  } from '../lib/print/sheet.js';
  import { PAPERS, UNITS, fromUnit, toUnit } from '../lib/print/units.js';
  import { loadPrintSoftProofLut } from '../lib/print-sheet.svelte.js';
  import {
    PROOF_SPACES,
    listProofProfiles,
    pickProofProfiles,
    softProof,
  } from '../lib/soft-proof.svelte.js';
  import {
    pickImageFile,
    watermarkAssetImport,
    watermarkAssetsList,
    watermarkDefinitionsList,
  } from '../lib/watermark-bridge.js';

  let { onplateasset, provable = false } = $props();

  const PAPER_IDS = [...Object.keys(PAPERS), 'custom'];
  const PAGE_BG_SWATCHES = ['#ffffff', '#f5f2eb', '#e6e6e8', '#424246', '#000000'];

  const SHARPEN_AMOUNT_KEYS = {
    off: 'manualEdit.detail.outputSharpenOff',
    low: 'manualEdit.detail.outputSharpenLow',
    standard: 'manualEdit.detail.outputSharpenStandard',
    medium: 'manualEdit.detail.outputSharpenMedium',
    high: 'manualEdit.detail.outputSharpenHigh',
    maximum: 'manualEdit.detail.outputSharpenMaximum',
  };
  const SHARPEN_MEDIA_KEYS = {
    matte: 'manualEdit.detail.outputSharpenMatte',
    glossy: 'manualEdit.detail.outputSharpenGlossy',
    highGloss: 'manualEdit.detail.outputSharpenHighGloss',
    canvas: 'manualEdit.detail.outputSharpenCanvas',
    newsprint: 'manualEdit.detail.outputSharpenNewsprint',
    screen: 'manualEdit.detail.outputSharpenScreen',
  };

  const TABS = ['page', 'photo', 'text', 'output'];
  const FRAMES = ['outline', 'border', 'mat'];

  let tab = $state('page');
  let more = $state(false);

  let watermarkDefs = $state([]);
  let watermarkAssets = $state([]);
  let captionPresets = $state(loadCaptionTemplates());
  let presetName = $state('');

  const settings = $derived(desk.settings);
  const unit = $derived(settings?.unit ?? 'mm');
  const unitMeta = $derived(UNITS[unit]);
  const page = $derived(settings ? pageSize(settings) : { width: 210, height: 297 });
  const cell = $derived(settings ? cellSize(settings) : { width: 100, height: 100 });
  const many = $derived(settings?.kind === 'grid' && settings.grid.rows * settings.grid.columns > 1);
  const framed = $derived(FRAMES.some((part) => settings?.frame[part].on));
  const captioned = $derived(CAPTIONS.some((kind) => settings?.caption[kind]));
  const colorManaged = $derived(Boolean(settings?.output.profile));
  const isCustomProfile = $derived(
    colorManaged && !PROOF_SPACES.some((space) => space.id === settings.output.profile),
  );
  const sampleDate = $derived(desk.printed[0]?.asset?.capture_ts ?? null);

  const profileOptions = $derived.by(() => {
    const rows = [
      { value: '', label: t('print.profilePrinter'), group: '' },
      ...softProof.profiles.filter((profile) => profile.rgb).map((profile) => ({
        value: profile.id,
        label: profile.name,
        group: t(profile.installed ? 'softProof.installed' : 'softProof.imported'),
      })),
      ...PROOF_SPACES.map((space) => ({
        value: space.id,
        label: space.name,
        group: t('softProof.spaces'),
      })),
    ];
    const current = settings?.output.profile;
    if (current && !rows.some((row) => row.value === current)) {
      rows.unshift({ value: current, label: current, group: '' });
    }
    return rows;
  });

  onMount(() => {
    void listProofProfiles();
    void watermarkDefinitionsList()
      .then((res) => (watermarkDefs = res?.definitions ?? []))
      .catch(() => {});
    void watermarkAssetsList()
      .then((list) => (watermarkAssets = list ?? []))
      .catch(() => {});
  });

  // A sheet goes out in RGB: a profile for another space is of use to the editor.
  function takeImported(imported) {
    const profile = imported.find(({ rgb }) => rgb);
    if (profile) {
      set({ output: { profile: profile.id } });
      return;
    }
    // Asked of the writer, which says what it cannot do with it.
    void loadPrintSoftProofLut({ ...settings.output, profile: imported[0].id, paperWhite: false })
      .catch((error) => showToast(String(error), 'error'));
  }

  const setFrame = (part, change, gesture) =>
    set({ frame: { ...settings.frame, [part]: { ...settings.frame[part], ...change } } }, gesture);
  const noFrame = () =>
    set({ frame: Object.fromEntries(FRAMES.map((part) => [part, { ...settings.frame[part], on: false }])) });

  function setUnitValue(mmSetter, rawValue, gesture) {
    const num = Number(rawValue);
    if (!Number.isFinite(num)) return;
    mmSetter(fromUnit(num, unit), gesture);
  }

  async function importLogoAsset() {
    try {
      const picked = await pickImageFile([{ name: 'Images', extensions: ['png', 'webp', 'jpg', 'jpeg', 'tif', 'tiff'] }]);
      if (!picked) return;
      const imported = await watermarkAssetImport(picked);
      watermarkAssets = await watermarkAssetsList();
      set({ plate: { image: imported, kind: 'image', on: true } });
      onplateasset?.(imported);
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  function saveCaptionPreset() {
    const name = presetName.trim();
    const template = settings?.caption.template ?? '';
    if (!name || !template) return;
    const next = [...captionPresets.filter((item) => item.name !== name), { name, template }];
    captionPresets = next;
    saveCaptionTemplates(next);
    presetName = '';
  }

  function deleteCaptionPreset(name) {
    const next = captionPresets.filter((item) => item.name !== name);
    captionPresets = next;
    saveCaptionTemplates(next);
  }
</script>

{#snippet sizeSlider(labelKey, mmValue, minMm, maxMm, defaultMm, onmm, gesture, fine = false)}
  {@const step = fine
    ? unit === 'mm'
      ? 0.1
      : unit === 'pt'
        ? 0.5
        : Number((unitMeta.step / 5).toFixed(3))
    : unitMeta.step}
  <Slider
    variant="develop"
    spec={{
      labelKey,
      min: toUnit(minMm, unit),
      max: toUnit(maxMm, unit),
      step,
      float: step < 1,
      suffix: unit,
      defaultValue: toUnit(defaultMm, unit),
      value: toUnit(mmValue, unit),
      commit: (value) => setUnitValue(onmm, value, gesture),
      onEnd: endGesture,
    }}
  />
{/snippet}

{#snippet slider(labelKey, value, [min, max, defaultValue], commit, gesture, rest = {})}
  <Slider
    variant="develop"
    spec={{ labelKey, min, max, step: 1, defaultValue, value, commit: (next) => commit(next, gesture), onEnd: endGesture, ...rest }}
  />
{/snippet}

{#snippet number(labelKey, value, min, max, onvalue, step = 1)}
  <label class="number">
    <span>{t(labelKey)}</span>
    <input
      class="form-input"
      type="number"
      {min}
      {max}
      {step}
      {value}
      onchange={(event) => onvalue(Number(event.currentTarget.value))}
    />
  </label>
{/snippet}

{#snippet size(labelKey, mmValue, minMm, maxMm, onmm)}
  {@render number(
    labelKey,
    toUnit(mmValue, unit),
    toUnit(minMm, unit),
    toUnit(maxMm, unit),
    (value) => onmm(fromUnit(value, unit)),
    unitMeta.step,
  )}
{/snippet}

{#snippet link(linked, ontoggle)}
  <button type="button" class="link" aria-pressed={linked} aria-label={t('print.linkValues')} title={t('print.linkValues')} onclick={ontoggle}>
    <MenuIcon name="link" size={14} />
  </button>
{/snippet}

{#snippet colour(labelKey, value, oncolour, gesture)}
  <input
    class="colour"
    type="color"
    aria-label={t(labelKey)}
    {value}
    oninput={(event) => oncolour(event.currentTarget.value, gesture)}
    onchange={endGesture}
  />
{/snippet}

{#snippet choice(labelKey, value, options, onvalue)}
  <label class="row">
    <span class="name">{t(labelKey)}</span>
    <select class="kit-select" {value} onchange={(event) => onvalue(event.currentTarget.value)}>
      {#each options as [id, label] (id)}<option value={id}>{label}</option>{/each}
    </select>
  </label>
{/snippet}

{#snippet moreOf(body)}
  <div class="more">
    <button type="button" class="more-head" aria-expanded={more} onclick={() => (more = !more)}>
      <span class="chevron" class:open={more}><MenuIcon name="chevron-right" size={12} /></span>
      {t('print.more')}
    </button>
    {#if more}<div class="group">{@render body()}</div>{/if}
  </div>
{/snippet}

{#snippet pageTab()}
  <div class="group">
    <div class="row">
      <select
        class="kit-select grow"
        aria-label={t('print.paper')}
        value={settings.paper.id}
        onchange={(event) => changeSettings((s) => withPaper(s, { id: event.currentTarget.value }))}
      >
        {#each PAPER_IDS as id (id)}<option value={id}>{t(`print.papers.${id}`)}</option>{/each}
      </select>
      <div class="turns" role="radiogroup" aria-label={t('print.orientation')}>
        {#each [false, true] as landscape (landscape)}
          <button
            type="button"
            role="radio"
            aria-checked={settings.paper.landscape === landscape}
            aria-label={t(landscape ? 'print.landscape' : 'print.portrait')}
            title={t(landscape ? 'print.landscape' : 'print.portrait')}
            onclick={() => changeSettings((s) => withPaper(s, { landscape }))}
          >
            <span class="leaf" class:landscape></span>
          </button>
        {/each}
      </div>
    </div>
    {#if settings.paper.id === 'custom'}
      <div class="pair">
        {@render size('print.width', settings.paper.width, 20, 2000, (width) => changeSettings((s) => withPaper(s, { width })))}
        {@render size('print.height', settings.paper.height, 20, 2000, (height) => changeSettings((s) => withPaper(s, { height })))}
      </div>
    {/if}
    <div class="row">
      <span class="name">{t('print.pageBackground')}</span>
      <div class="swatches">
        {#each PAGE_BG_SWATCHES as hex (hex)}
          <button
            type="button"
            class="paper-colour"
            aria-pressed={settings.page.background === hex}
            aria-label={hex}
            style:background={hex}
            onclick={() => set({ page: { background: hex } })}
          ></button>
        {/each}
        {@render colour('print.pageBackground', settings.page.background, (background, g) => set({ page: { background } }, g), 'page-bg')}
      </div>
    </div>
  </div>

  <div class="group">
    {#if settings.margins.linked}
      <div class="with-end">
        {@render sizeSlider(
          'print.margins',
          settings.margins.top,
          0,
          Math.min(page.width, page.height) * 0.45,
          10,
          (mm, g) => changeSettings((s) => withMargin(s, 'top', mm), g),
          'margin-all',
        )}
        {@render link(true, () => set({ margins: { linked: false } }))}
      </div>
    {:else}
      <div class="row">
        <span class="name">{t('print.margins')}</span>
        {@render link(false, () => set({ margins: { linked: true } }))}
      </div>
      <div class="pair">
        {#each SIDES as side (side)}
          {@render size(`print.${side}`, settings.margins[side], 0, Math.max(page.width, page.height) * 0.8, (mm) =>
            changeSettings((s) => withMargin(s, side, mm)))}
        {/each}
      </div>
    {/if}

    {#if settings.kind === 'grid'}
      <div class="pair">
        {@render number('print.columns', settings.grid.columns, 1, MAX_CELLS, (count) => changeSettings((s) => withCount(s, 'columns', count)))}
        {@render number('print.rows', settings.grid.rows, 1, MAX_CELLS, (count) => changeSettings((s) => withCount(s, 'rows', count)))}
      </div>
      {#if many && settings.grid.linked}
        <div class="with-end">
          {@render sizeSlider('print.spacing', settings.grid.gapX, 0, 50, 5, (mm, g) => changeSettings((s) => withGap(s, 'gapX', mm), g), 'gap-both')}
          {@render link(true, () => set({ grid: { linked: false } }))}
        </div>
      {:else if many}
        <div class="row">
          <span class="name">{t('print.spacing')}</span>
          {@render link(false, () => set({ grid: { linked: true } }))}
        </div>
        <div class="pair">
          {@render size('print.gapX', settings.grid.gapX, 0, 100, (mm) => changeSettings((s) => withGap(s, 'gapX', mm)))}
          {@render size('print.gapY', settings.grid.gapY, 0, 100, (mm) => changeSettings((s) => withGap(s, 'gapY', mm)))}
        </div>
      {/if}
    {/if}
  </div>

  {@render moreOf(pageMore)}
{/snippet}

{#snippet pageMore()}
  {#if many}
    <div class="pair">
      {@render size('print.cellWidth', cell.width, MIN_CELL_MM, page.width, (mm) => changeSettings((s) => withCell(s, 'width', mm)))}
      {@render size('print.cellHeight', cell.height, MIN_CELL_MM, page.height, (mm) => changeSettings((s) => withCell(s, 'height', mm)))}
    </div>
    <Checkbox
      label={t('print.keepSquare')}
      checked={settings.grid.square}
      onchange={(event) => set({ grid: { square: event.currentTarget.checked } })}
    />
    <Checkbox
      label={t('print.repeatOne')}
      checked={settings.photo.repeat}
      onchange={(event) => set({ photo: { repeat: event.currentTarget.checked } })}
    />
  {/if}
  <label class="row">
    <span class="name">{t('print.copies')}</span>
    <input class="form-input short" type="number" min="1" max="99" value={desk.doc.copies} onchange={(event) => setCopies(event.currentTarget.value)} />
  </label>
  <Checkbox label={t('print.cropMarks')} checked={settings.page.marks} onchange={(event) => set({ page: { marks: event.currentTarget.checked } })} />
  <Checkbox label={t('print.jobInfoLine')} checked={settings.page.info} onchange={(event) => set({ page: { info: event.currentTarget.checked } })} />
{/snippet}

{#snippet photoTab()}
  <div class="group">
    <PillSwitch
      label={t('print.framing')}
      options={[
        { id: false, label: t('print.fit') },
        { id: true, label: t('print.fill') },
      ]}
      value={settings.photo.fill}
      onchange={(fill) => set({ photo: { fill } })}
    />
    <Checkbox label={t('print.rotate')} checked={settings.photo.rotate} onchange={(event) => set({ photo: { rotate: event.currentTarget.checked } })} />
  </div>

  <div class="group">
    <span class="head">{t('print.sectionFrames')}</span>
    <div class="frames">
      <button type="button" class="frame" aria-pressed={!framed} onclick={noFrame}>
        <FrameFigure />
        <span>{t('print.none')}</span>
      </button>
      {#each FRAMES as part (part)}
        <button type="button" class="frame" aria-pressed={settings.frame[part].on} onclick={() => setFrame(part, { on: !settings.frame[part].on })}>
          <FrameFigure {part} colour={settings.frame[part].colour} />
          <span>{t(`print.frames.${part}`)}</span>
        </button>
      {/each}
    </div>
    {#if settings.frame.outline.on}
      <div class="with-end">
        {@render sizeSlider('print.frames.outline', settings.frame.outline.width, 0.1, 10, 0.35, (width, g) => setFrame('outline', { width }, g), 'outline-w', true)}
        {@render colour('print.frames.outline', settings.frame.outline.colour, (hex, g) => setFrame('outline', { colour: hex }, g), 'outline-col')}
      </div>
    {/if}
    {#if settings.frame.border.on}
      <div class="with-end">
        {@render sizeSlider('print.frames.border', settings.frame.border.width, 0.5, 40, 3, (width, g) => setFrame('border', { width }, g), 'border-w')}
        {@render colour('print.frames.border', settings.frame.border.colour, (hex, g) => setFrame('border', { colour: hex }, g), 'border-col')}
      </div>
    {/if}
    {#if settings.frame.mat.on}
      <div class="with-end">
        {@render sizeSlider('print.frames.mat', settings.frame.mat.width, 1, 80, 12, (width, g) => setFrame('mat', { width }, g), 'mat-w')}
        {@render colour('print.frames.mat', settings.frame.mat.colour, (hex, g) => setFrame('mat', { colour: hex }, g), 'mat-col')}
      </div>
      <div class="with-end">
        {@render sizeSlider('print.matBottomExtra', settings.frame.mat.bottom, 0, 80, 0, (bottom, g) => setFrame('mat', { bottom }, g), 'mat-b')}
      </div>
      <div class="row">
        <Checkbox label={t('print.matInnerLine')} checked={settings.frame.mat.line} onchange={(event) => setFrame('mat', { line: event.currentTarget.checked })} />
        {#if settings.frame.mat.line}
          {@render colour('print.matInnerLine', settings.frame.mat.lineColour, (hex, g) => setFrame('mat', { lineColour: hex }, g), 'mat-line-col')}
        {/if}
      </div>
    {/if}
  </div>

  {#if watermarkDefs.length}
    <div class="group">
      {@render choice(
        'print.watermark',
        settings.watermark,
        [['', t('print.none')], ...watermarkDefs.map(({ name }) => [name, name])],
        (watermark) => set({ watermark }),
      )}
    </div>
  {/if}
{/snippet}

{#snippet textTab()}
  <div class="group">
    <input
      class="form-input"
      type="text"
      maxlength="120"
      spellcheck="false"
      placeholder={t('print.pageTitle')}
      aria-label={t('print.pageTitle')}
      value={settings.page.title}
      oninput={(event) => set({ page: { title: event.currentTarget.value } }, 'page-title')}
      onchange={endGesture}
    />
    <Checkbox label={t('print.pageNumbers')} checked={settings.page.numbers} onchange={(event) => set({ page: { numbers: event.currentTarget.checked } })} />
  </div>

  {#if settings.kind !== 'package'}
    <div class="group">
      <span class="head">{t('print.underPhotos')}</span>
      <div class="chips">
        {#each CAPTIONS as kind (kind)}
          <button type="button" class="chip" aria-pressed={settings.caption[kind]} onclick={() => set({ caption: { [kind]: !settings.caption[kind] } })}>
            {t(`print.captionFields.${kind}`)}
          </button>
        {/each}
      </div>
      {#if settings.caption.custom}
        <NameTemplateField
          tr={t}
          compact
          tokens={PHOTO_NAME_TOKENS}
          sample={sampleDate}
          label={t('print.captionFields.custom')}
          bind:template={
            () => settings.caption.template,
            (value) => set({ caption: { template: value } }, 'cap-tpl')
          }
        />
        {#if captionPresets.length}
          <div class="chips">
            {#each captionPresets as preset (preset.name)}
              <span class="preset">
                <button type="button" onclick={() => set({ caption: { template: preset.template } })}>{preset.name}</button>
                <button type="button" aria-label={t('print.delete')} onclick={() => deleteCaptionPreset(preset.name)}>
                  <MenuIcon name="reject" size={10} />
                </button>
              </span>
            {/each}
          </div>
        {/if}
        {#if settings.caption.template}
          <div class="row">
            <input class="form-input grow" type="text" maxlength="40" placeholder={t('print.presetNamePlaceholder')} aria-label={t('print.presetNamePlaceholder')} bind:value={presetName} />
            <Button size="sm" variant="ghost" disabled={!presetName.trim()} onclick={saveCaptionPreset}>{t('common.save')}</Button>
          </div>
        {/if}
      {/if}
      {#if captioned}
        {@render slider('print.captionSize', settings.caption.size, [4, 24, 8], (next, g) => set({ caption: { size: next } }, g), 'cap-size', {
          step: 0.5,
          float: true,
          suffix: 'pt',
        })}
      {/if}
    </div>
  {/if}

  <div class="group">
    <Checkbox label={t('print.identityPlate')} checked={settings.plate.on} onchange={(event) => set({ plate: { on: event.currentTarget.checked } })} />
    {#if settings.plate.on}
      <PillSwitch
        label={t('print.identityPlate')}
        options={[
          { id: 'text', label: t('print.plateText') },
          { id: 'image', label: t('print.plateImage') },
        ]}
        value={settings.plate.kind}
        onchange={(kind) => set({ plate: { kind } })}
      />
      <div class="row">
        {#if settings.plate.kind === 'text'}
          <input
            class="form-input grow"
            type="text"
            maxlength="100"
            placeholder={t('print.plateTextPlaceholder')}
            aria-label={t('print.plateText')}
            value={settings.plate.text}
            oninput={(event) => set({ plate: { text: event.currentTarget.value } }, 'plate-text')}
            onchange={endGesture}
          />
          {@render colour('print.plateColour', settings.plate.colour, (hex, g) => set({ plate: { colour: hex } }, g), 'plate-col')}
        {:else}
          <select
            class="kit-select grow"
            aria-label={t('print.plateImage')}
            value={settings.plate.image}
            onchange={(event) => {
              const image = event.currentTarget.value;
              set({ plate: { image } });
              if (image) onplateasset?.(image);
            }}
          >
            <option value="">{t('print.none')}</option>
            {#each watermarkAssets as asset (asset)}<option value={asset}>{asset}</option>{/each}
          </select>
          <Button size="sm" variant="ghost" onclick={importLogoAsset}>{t('print.importLogo')}</Button>
        {/if}
        <Button size="sm" variant="ghost" title={t('print.rotate90')} aria-label={t('print.rotate90')} onclick={() => set({ plate: { turn: (settings.plate.turn + 1) % 4 } })}>
          <MenuIcon name="turn" size={13} />
        </Button>
      </div>
      {@render slider('print.plateScale', Math.round(settings.plate.width * 100), [5, 80, 30], (v, g) => set({ plate: { width: v / 100 } }, g), 'plate-w', { suffix: '%' })}
      {@render slider('print.plateOpacity', Math.round(settings.plate.opacity * 100), [5, 100, 100], (v, g) => set({ plate: { opacity: v / 100 } }, g), 'plate-op', { suffix: '%' })}
      {@render slider('print.plateX', Math.round(settings.plate.x * 100), [0, 100, 50], (v, g) => set({ plate: { x: v / 100 } }, g), 'plate-x', { suffix: '%' })}
      {@render slider('print.plateY', Math.round(settings.plate.y * 100), [0, 100, 95], (v, g) => set({ plate: { y: v / 100 } }, g), 'plate-y', { suffix: '%' })}
      <Checkbox label={t('print.plateEach')} checked={settings.plate.each} onchange={(event) => set({ plate: { each: event.currentTarget.checked } })} />
      {#if !settings.plate.each}
        <Checkbox label={t('print.plateBehind')} checked={settings.plate.behind} onchange={(event) => set({ plate: { behind: event.currentTarget.checked } })} />
      {/if}
    {/if}
  </div>
{/snippet}

{#snippet outputTab()}
  <div class="group">
    <span class="head">{t('print.profile')}</span>
    <div class="row">
      <div class="grow">
        <SearchableCombobox
          id="print-icc-profiles"
          options={profileOptions}
          value={settings.output.profile}
          searchPlaceholder={t('softProof.search')}
          emptyLabel={t('softProof.noMatch')}
          selectedLabel={t('softProof.selected')}
          preserveOrder
          stacked
          onchange={(profile) => {
            set({ output: { profile } });
            if (!profile) desk.softProof = false;
          }}
        />
      </div>
      <Button size="sm" variant="ghost" title={t('softProof.add')} aria-label={t('softProof.add')} onclick={() => void pickProofProfiles(takeImported)}>
        <MenuIcon name="add" size={13} />
      </Button>
    </div>
    {#if colorManaged}
      <Checkbox label={t('print.softProofPreview')} disabled={!provable} checked={desk.softProof && provable} onchange={(event) => (desk.softProof = event.currentTarget.checked)} />
      {#if desk.softProof && provable && isCustomProfile}
        <Checkbox label={t('softProof.paperWhite')} checked={desk.paperWhite} onchange={(event) => (desk.paperWhite = event.currentTarget.checked)} />
      {/if}
      {#if isCustomProfile}<p class="note">{t('print.colorDriverNote')}</p>{/if}
    {/if}
  </div>

  <div class="group">
    {@render choice(
      'manualEdit.detail.outputSharpenSection',
      settings.output.sharpen,
      AMOUNTS.map((id) => [id, t(SHARPEN_AMOUNT_KEYS[id])]),
      (sharpen) => set({ output: { sharpen } }),
    )}
    {#if settings.output.sharpen !== 'off'}
      {@render choice(
        'print.paper',
        settings.output.media,
        MEDIA.map((id) => [id, t(SHARPEN_MEDIA_KEYS[id])]),
        (media) => set({ output: { media } }),
      )}
    {/if}
    {@render slider('print.brightness', settings.output.brightness, [-50, 50, 0], (brightness, g) => set({ output: { brightness } }, g), 'out-bright')}
    {@render slider('print.contrast', settings.output.contrast, [-50, 50, 0], (contrast, g) => set({ output: { contrast } }, g), 'out-contrast')}
  </div>

  <div class="group">
  {@render choice(
    'print.resolution',
    String(settings.output.dpi),
    [...DPIS.map((dpi) => [String(dpi), t('print.dpi', { dpi })]), ['native', t('print.dpiNative')]],
    (dpi) => set({ output: { dpi: dpi === 'native' ? dpi : Number(dpi) } }),
  )}
  {@render slider('print.jpegQuality', settings.output.quality, [60, 100, 92], (quality, g) => set({ output: { quality } }, g), 'out-qual', { suffix: '%' })}
  {#if colorManaged}
    {@render choice(
      'softProof.intent',
      settings.output.intent,
      ['relative', 'perceptual'].map((id) => [id, t(`softProof.${id}`)]),
      (intent) => set({ output: { intent } }),
    )}
    <Checkbox label={t('print.blackPoint')} checked={settings.output.blackPoint} onchange={(event) => set({ output: { blackPoint: event.currentTarget.checked } })} />
    <Checkbox label={t('print.embedProfile')} checked={settings.output.embed} onchange={(event) => set({ output: { embed: event.currentTarget.checked } })} />
  {/if}
  </div>
{/snippet}

{#if settings}
  <aside class="controls" aria-label={t('print.controlsHeading')}>
    <div class="tabs">
      <TabStrip tabs={TABS.map((key) => ({ key, label: t(`print.tabs.${key}`) }))} active={tab} onselect={(next) => (tab = next)} />
    </div>
    <div class="body" role="tabpanel">
      {#if tab === 'page'}
        {@render pageTab()}
      {:else if tab === 'photo'}
        {@render photoTab()}
      {:else if tab === 'text'}
        {@render textTab()}
      {:else}
        {@render outputTab()}
      {/if}
    </div>
  </aside>
{/if}

<style>
  .controls {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    min-height: 0;
    border-inline-start: 1px solid var(--border);
    background: var(--bg-elevated);
  }
  .tabs {
    padding: var(--space-sm);
    border-bottom: 1px solid var(--border);
  }
  .tabs :global(.me-tabstrip-tab) {
    padding-block: var(--space-xs);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .body {
    min-height: 0;
    overflow-y: auto;
    scrollbar-gutter: stable;
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    padding: var(--space-md) var(--space-sm);
  }
  .body > .group + .group,
  .more {
    border-top: 1px solid var(--border);
  }
  .head,
  .name,
  .number {
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.2 var(--mono);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    min-width: 0;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .pair {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-xs) var(--space-sm);
  }
  .number {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    min-width: 0;
  }
  .number span {
    white-space: nowrap;
  }
  .number .form-input,
  .short {
    width: calc(var(--space-xl) * 1.6);
    flex: none;
    padding-inline: var(--space-xs);
    appearance: textfield;
    font-variant-numeric: tabular-nums;
    text-align: end;
  }
  /* The arrows would cover the digits of a field this narrow; the keys step it. */
  :is(.number .form-input, .short)::-webkit-inner-spin-button {
    display: none;
  }
  .controls :is(.form-input, .kit-select) {
    min-height: var(--hit-min);
    padding-block: var(--space-2xs);
    font-size: var(--fs-xs);
  }
  /* A slider and what belongs to its value, in one row; the column stays when
     there is nothing in it, so the sliders end together. */
  .with-end {
    display: grid;
    grid-template-columns: minmax(0, 1fr) var(--space-lg);
    align-items: center;
    gap: var(--space-2xs);
  }
  .controls :global(.me-slider) {
    --me-label-w: 12ch;
    --me-value-w: calc(var(--space-xl) * 1.5);
  }
  .group > :global(.pill-switch) {
    width: 100%;
  }
  .group > :global(.pill-switch button) {
    flex: 1;
    padding-block: var(--space-2xs);
    text-align: center;
  }
  .turns {
    display: flex;
    flex: none;
    gap: var(--space-3xs);
  }
  .turns button,
  .link {
    display: grid;
    place-items: center;
    width: var(--hit-min);
    height: var(--hit-min);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .turns button:hover,
  .link:hover {
    background: var(--surface-hover);
    color: var(--text-bright);
  }
  .turns button[aria-checked='true'] {
    border-color: var(--border-light);
    background: var(--bg-subtle);
    color: var(--text-bright);
  }
  .link[aria-pressed='true'] {
    color: var(--text-bright);
  }
  .leaf {
    width: 10px;
    height: 14px;
    border: 1.5px solid currentColor;
    border-radius: var(--radius-sm);
  }
  .leaf.landscape {
    width: 14px;
    height: 10px;
  }
  .swatches {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }
  .paper-colour,
  .colour {
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    background: transparent;
    cursor: pointer;
  }
  .colour {
    width: var(--space-lg);
  }
  .colour::-webkit-color-swatch-wrapper {
    padding: 0;
  }
  .colour::-webkit-color-swatch {
    border: 0;
    border-radius: var(--radius-sm);
  }
  .paper-colour[aria-pressed='true'] {
    outline: 1px solid var(--primary);
    outline-offset: 2px;
  }
  .frames {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-2xs);
  }
  .frame {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-3xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
    cursor: pointer;
  }
  .frame:hover {
    background: var(--surface-hover);
    color: var(--text-bright);
  }
  .frame[aria-pressed='true'],
  .chip[aria-pressed='true'] {
    border-color: var(--primary-border);
    background: var(--primary-bg);
    color: var(--text-bright);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
  }
  .chip,
  .preset {
    padding: var(--space-2xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
    cursor: pointer;
  }
  .chip:hover {
    background: var(--surface-hover);
    color: var(--text-bright);
  }
  .preset {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
  }
  .preset button {
    display: inline-flex;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .preset button:hover {
    color: var(--text-bright);
  }
  .more-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    width: 100%;
    padding: var(--space-sm);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.2 var(--mono);
    cursor: pointer;
  }
  .more-head:hover {
    color: var(--text-bright);
  }
  .more .group {
    padding-block-start: 0;
  }
  .chevron {
    display: inline-flex;
    transition: transform var(--dur-fast) var(--ease-out);
  }
  .chevron:dir(rtl) {
    transform: scaleX(-1);
  }
  .chevron.open {
    transform: rotate(90deg);
  }
  .note {
    margin: 0;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.4 var(--mono);
  }
</style>
