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
  import { tick, untrack } from 'svelte';
  import { guardClose } from '../../features/manual-edit/close-guard.js';
  import { basename } from '../../shared/path.js';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import KeyCap from '../atoms/KeyCap.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import ModalShell from './ModalShell.svelte';
  import TabStrip from '../TabStrip.svelte';
  import ViewerFilmstrip from './ViewerFilmstrip.svelte';
  import { openContextMenu } from '../lib/context-menu.svelte.js';
  import { formatShortcut } from '../lib/shortcut-bridge.js';
  import { libraryPreviewLarge, previewVariantId, showToast, t } from '../lib/library-bridge.js';
  import { assetThumbnailUrl, requestAssetThumbnails } from '../lib/library/asset-thumbs.svelte.js';
  import { IptcSession } from '../lib/iptc-session.svelte.js';
  import {
    COPYRIGHT_STATUSES, IPTC_FIELDS, IPTC_GROUPS, TEXT_VARIABLES,
    deleteIptcTemplate, hasVariables, iptcClipboard, iptcEditor, iptcSuggestions,
    iptcTemplate, iptcTemplates, saveIptcTemplate,
  } from '../lib/iptc.svelte.js';

  const long = new Set(['caption', 'usageTerms', 'instructions', 'altText']);
  // The rest of a group shows on request, or where a photo already holds it.
  const USUAL = {
    content: ['title', 'caption', 'persons', 'event'],
    creator: ['creator', 'contactEmail', 'contactUrl'],
    rights: ['copyright', 'credit', 'copyrightStatus'],
    location: ['city', 'country', 'sublocation'],
    delivery: ['jobId', 'instructions'],
  };
  const MARKS = { saved: 'check', unsaved: 'rename', saving: 'rename', failed: 'reject', unreadable: 'reject' };
  const fieldLabel = (key) => t(`iptc.fields.${key}`);
  const display = (key, value) => key === 'copyrightStatus'
    ? t(`iptc.${COPYRIGHT_STATUSES.find(([code]) => code === value)?.[1] ?? 'statusUnknown'}`)
    : value || t('iptc.empty');

  let session = $state.raw(null);
  let group = $state('content');
  let more = $state({});
  let large = $state('');
  let previewDone = $state(false);
  let busy = $state(false);
  let tool = $state('');
  let template = $state('');
  let name = $state('');
  let choices = $state.raw({});
  let checked = $state([]);
  let caption = $state();
  let panel = $state();

  $effect(() => {
    const photos = iptcEditor.photos;
    if (!photos) {
      session = null;
      return;
    }
    const opened = untrack(() => new IptcSession(photos));
    session = opened;
    group = 'content';
    more = {};
    tool = template = '';
    const release = guardClose({
      hasPending: () => opened.hasUnwritten(),
      flush: async () => {
        await opened.settle();
        if (Object.keys(opened.shared).length) throw new Error(t('iptc.pending'));
      },
    });
    return () => {
      release();
      opened.dispose();
    };
  });

  const photo = $derived(session?.current);
  const entry = $derived(photo && session.entry(photo.path));
  const all = $derived(session?.scope === 'all');
  const many = $derived(session?.photos.length > 1);
  const pending = $derived(session?.pending.keys.length);
  const failed = $derived(session?.failures.filter(({ path }) => session.stateOf(path) === 'failed') ?? []);
  const locked = $derived(!entry?.fields || (all && session.reading));
  const groupFields = $derived(IPTC_GROUPS.find(([id]) => id === group)?.[1] ?? []);
  const values = $derived.by(() => {
    if (!session || session.reading) return {};
    return Object.fromEntries(groupFields.map((key) => [key, session.valuesOf(key)]));
  });
  const inUse = (key) => all
    ? key in session.shared || values[key]?.values.length > 0
    : key in entry.draft || Boolean(entry.fields?.[key]);
  const shownFields = $derived(groupFields.filter((key) => more[group] || USUAL[group].includes(key) || inUse(key)));
  const last = $derived(!many || session.index === session.photos.length - 1);

  $effect(() => {
    const current = photo;
    if (!current) return;
    large = '';
    previewDone = false;
    let live = true;
    const isCurrent = () => live;
    void requestAssetThumbnails([current], { isCurrent });
    libraryPreviewLarge(current.asset_id, 'interactive', isCurrent, previewVariantId(current))
      .catch(() => null)
      .then((url) => { if (live) large = url; })
      .finally(() => { if (live) previewDone = true; });
    return () => (live = false);
  });

  $effect(() => {
    if (photo) void session.needCameras(all ? session.shared : entry.draft, [photo]);
  });

  function valueOf(key) {
    if (!all) return session.held(photo.path, key);
    const held = values[key] ?? session.valuesOf(key);
    return session.shared[key] ?? (held.values.length === 1 && !held.empty ? held.values[0].value : '');
  }

  function edit(key, value) {
    if (all) session.prepare(key, value);
    else session.edit(photo.path, key, value);
  }

  function scope(next) {
    if (session.scope === next) return;
    if (!all) void session.commit(photo.path);
    session.scope = next;
    tool = '';
    // What tells one photo from the next is written on one, the rest on all.
    group = next === 'all' ? 'creator' : 'content';
  }

  /// What a closed group holds, in a few words.
  function contentOf(id) {
    return USUAL[id].map((key) => {
      if (!all || key in session.shared) return display(key, valueOf(key));
      const { values: found, empty } = session.valuesOf(key);
      const different = found.length + Number(empty > 0);
      return found.length && different > 1 ? t('iptc.values', { count: different }) : display(key, found[0]?.value ?? '');
    }).filter((text) => text !== t('iptc.empty') && text !== t('iptc.statusUnknown')).slice(0, 2).join(', ');
  }

  function openTemplates(event) {
    openContextMenu(event, [
      iptcTemplates.list.map((item) => ({
        id: item.name,
        label: item.name,
        onselect: () => {
          template = item.name;
          pick('template');
        },
      })),
      [{ id: 'save', icon: 'add', label: t('iptc.templateSave'), onselect: () => pick('templateSave') }],
    ]);
  }

  /// The values the photos hold now, each to be given to all of them.
  const openValues = (event, key, { values: found, empty }) =>
    openContextMenu(event, [
      [...found, ...(empty ? [{ value: ' ', count: empty }] : [])].map(({ value, count }) => ({
        id: value,
        label: `${display(key, value.trim())} (${count})`,
        onselect: () => {
          edit(key, value);
          session.replacing.add(key);
        },
      })),
    ]);

  const variableName = (key) => (IPTC_FIELDS.includes(key) ? fieldLabel(key) : t(`nameTokens.${key}`));
  const openVariables = (event) =>
    openContextMenu(event, [TEXT_VARIABLES.map((key) => ({ id: key, label: variableName(key), onselect: () => void insertVariable(key) }))]);

  function navigate(index) {
    if (!busy && !tool) session.go(index);
  }

  function keydown(event) {
    if (event.isComposing) return;
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !event.altKey) {
      event.preventDefault();
      if (!event.repeat) navigate(session.index + (event.shiftKey ? -1 : 1));
    }
  }

  async function close() {
    if (busy) return;
    if (tool) {
      tool = '';
      return;
    }
    busy = true;
    await session.settle();
    busy = false;
    if (failed.length) return visit(failed[0]);
    if (pending) {
      scope('all');
      tool = 'review';
      return;
    }
    iptcEditor.photos = null;
  }

  function visit(item) {
    tool = '';
    scope('one');
    session.go(session.photos.indexOf(item));
  }

  async function write(action) {
    busy = true;
    try {
      await session.settle();
      if (failed.length) return visit(failed[0]);
      const result = await (action === 'undo' ? session.undo() : session.writePending());
      tool = '';
      if (result?.written) showToast(t('iptc.saved', { count: result.written }), 'success');
      if (failed.length) visit(failed[0]);
    } finally {
      busy = false;
    }
  }

  async function insertVariable(key) {
    const at = caption.selectionStart;
    const text = `{${key}}`;
    edit('caption', caption.value.slice(0, at) + text + caption.value.slice(caption.selectionEnd));
    await tick();
    caption.focus();
    caption.setSelectionRange(at + text.length, at + text.length);
  }

  function pick(mode) {
    tool = mode;
    name = template;
    const source = mode === 'paste' ? iptcClipboard.fields : mode === 'template' ? iptcTemplate(template).fields : null;
    choices = source ?? Object.fromEntries(IPTC_FIELDS.map((key) =>
      [key, mode === 'copy' ? session.held(photo.path, key) : valueOf(key)]).filter(([, value]) => value.trim()));
    checked = Object.keys(choices);
    panel.scrollTop = 0;
  }

  function useFields() {
    const fields = Object.fromEntries(checked.map((key) => [key, choices[key]]));
    if (tool === 'copy') {
      iptcClipboard.fields = fields;
      iptcClipboard.name = basename(photo.path);
      showToast(t('iptc.copied', { count: checked.length }), 'success');
    } else if (tool === 'templateSave') {
      template = name.trim();
      saveIptcTemplate(template, fields);
    } else {
      for (const [key, value] of Object.entries(fields)) edit(key, value);
      group = IPTC_GROUPS.find(([, keys]) => keys.some((key) => checked.includes(key)))[0];
    }
    tool = '';
  }
</script>

{#snippet replace(key)}
  {@const stats = session.pending.perField[key]}
  {@const replacing = session.replacing.has(key)}
  {#if stats.kept || replacing}
    <label class="replace">
      <input type="checkbox" checked={replacing}
        onchange={() => replacing ? session.replacing.delete(key) : session.replacing.add(key)} />
      {t('iptc.replace', { count: replacing ? stats.changed : stats.kept })}
    </label>
  {/if}
  <CloseButton label={t('iptc.discard')} onclick={() => session.drop(key)} />
{/snippet}

{#snippet field(key)}
  {@const value = valueOf(key)}
  {@const held = values[key]}
  {@const mixed = all && held && held.values.length + Number(held.empty > 0) > 1}
  {@const suggestions = iptcSuggestions(key, held?.values.slice(0, 20).map((item) => item.value))}
  {@const id = `iptc-${key}`}
  <div class="field" class:wide={long.has(key) || key === 'title'}>
    <div class="line">
      <label for={id}>{fieldLabel(key)}</label>
      {#if mixed && !(key in session.shared)}
        <button type="button" class="variable" onclick={(event) => openValues(event, key, held)}>
          {t('iptc.values', { count: held.values.length + Number(held.empty > 0) })}
          <span class="down"><MenuIcon name="chevron-right" size={11} /></span>
        </button>
      {/if}
      {#if key === 'caption'}
        <button type="button" class="variable" onclick={openVariables}><MenuIcon name="add" size={11} />{t('iptc.variable')}</button>
      {/if}
      {#if all && key in session.shared}
        {@render replace(key)}
      {/if}
    </div>
    {#if key === 'copyrightStatus'}
      <select class="kit-select" {id} {value} onchange={(e) => edit(key, e.currentTarget.value)}>
        {#if mixed && !(key in session.shared)}<option value="" disabled>{t('iptc.mixed')}</option>{/if}
        {#each COPYRIGHT_STATUSES as [code, label] (code)}<option value={code}>{t(`iptc.${label}`)}</option>{/each}
      </select>
    {:else if long.has(key)}
      {#if key === 'caption'}
        <textarea bind:this={caption} class="form-input" {id} rows="4" {value} dir="auto"
          oninput={(e) => edit(key, e.currentTarget.value)}></textarea>
      {:else}
        <textarea class="form-input" {id} rows="2" {value} dir="auto" oninput={(e) => edit(key, e.currentTarget.value)}></textarea>
      {/if}
    {:else}
      <input class="form-input" {id} {value} dir="auto" autocomplete="off" list={suggestions.length ? `${id}-list` : undefined}
        oninput={(e) => edit(key, e.currentTarget.value)} />
      {#if suggestions.length}
        <datalist id={`${id}-list`}>
          {#each suggestions as suggestion (suggestion)}<option value={suggestion}></option>{/each}
        </datalist>
      {/if}
    {/if}
    {#if hasVariables(value)}
      <output dir="auto">{session.preview(key) || t('iptc.empty')}</output>
    {/if}
  </div>
{/snippet}

{#if photo}
  {@const state = session.stateOf(photo.path)}
  {@const src = large || assetThumbnailUrl(photo)}
  <ModalShell usePortal overlayClass="iptc-overlay" dialogClass="iptc-workspace" labelledby="iptc-heading"
    onclose={close} onkeydown={keydown} closeOnBackdrop={false} closeOnEscape={!busy}>
    <header>
      <h2 id="iptc-heading">{t('iptc.edit')}</h2>
      <span>{t(many ? 'catalog.photoCount' : 'catalog.photoCountOne', { count: session.photos.length })}</span>
      <div class="tools" inert={busy || locked || !!tool}>
        <Button size="sm" variant="ghost" onclick={() => pick('copy')}>
          <MenuIcon name="copy" size={14} />{t('iptc.copy')}
        </Button>
        {#if iptcClipboard.fields}
          <Button size="sm" variant="ghost" onclick={() => pick('paste')}>
            <MenuIcon name="paste" size={14} />{t('iptc.paste')}
          </Button>
        {/if}
        <Button size="sm" variant="ghost" onclick={openTemplates}>
          <MenuIcon name="batch" size={14} />{t('iptc.templates')}
        </Button>
      </div>
      <CloseButton label={t('common.close')} disabled={busy} onclick={close} />
    </header>

    <div class="workspace" inert={busy}>
      <section class="stage">
        <div class="preview">
          {#if src}<img {src} alt={basename(photo.path)} draggable="false" />
          {:else if previewDone}{t('common.unavailable')}
          {:else}<Spinner label={t('common.loading')} />{/if}
        </div>
        <div class="navigation" inert={!!tool}>
          <strong dir="auto" title={photo.path}>{basename(photo.path)}</strong>
          {#if state}<span class:bad={entry.error}>{t(`iptc.states.${state}`)}</span>{/if}
          {#if many}
            <Button size="sm" variant="ghost" disabled={!session.index} onclick={() => navigate(session.index - 1)}
              title={formatShortcut('Ctrl+Shift+Enter')} aria-label={t('shortcuts.actions.previousPhoto')}>
              <MenuIcon name="chevron-left" size={14} />
            </Button>
            <bdi>{session.index + 1} / {session.photos.length}</bdi>
            <Button size="sm" variant="ghost" disabled={session.index === session.photos.length - 1} onclick={() => navigate(session.index + 1)}
              title={formatShortcut('Ctrl+Enter')} aria-label={t('shortcuts.actions.nextPhoto')}>
              <MenuIcon name="chevron-right" size={14} />
            </Button>
          {/if}
        </div>
        {#if many}
          <div inert={!!tool}>
            <ViewerFilmstrip items={session.photos} index={session.index} onnavigate={navigate}>
              {#snippet badge(item)}
                {@const status = session.stateOf(item.path)}
                {#if MARKS[status]}
                  <span class="mark {status}" title={session.entry(item.path).error || t(`iptc.states.${status}`)}>
                    <MenuIcon name={MARKS[status]} size={11} />
                  </span>
                {/if}
              {/snippet}
            </ViewerFilmstrip>
          </div>
        {/if}
      </section>

      <aside>
        {#if many}
          <div class="scope" inert={!!tool}>
            <TabStrip
              tabs={[
                { key: 'one', label: t('iptc.one') },
                { key: 'all', label: t('iptc.all', { count: session.photos.length }) },
              ]}
              active={session.scope}
              onselect={scope}
            />
          </div>
        {/if}
        <div class="panel" bind:this={panel}>
          {#if entry.error}
            <div class="problem" role="alert">{entry.error}</div>
          {/if}
          {#if tool === 'review'}
            <div class="choosing">
            {#each session.pending.keys as key (key)}
              <div class="change">
                <div class="line"><strong>{fieldLabel(key)}</strong>{@render replace(key)}</div>
                <span dir="auto">{display(key, session.shared[key])}</span>
                {#if hasVariables(session.shared[key])}<output>{session.preview(key)}</output>{/if}
              </div>
            {/each}
            </div>
          {:else if tool}
            <div class="choosing">
            <h3>{t(`iptc.${tool}`)}</h3>
            {#if tool === 'templateSave'}
              <input class="form-input" aria-label={t('iptc.templateName')} placeholder={t('iptc.templateName')} bind:value={name} />
            {:else}
              <div class="line">
                <strong dir="auto">{tool === 'template' ? template : tool === 'paste' ? iptcClipboard.name : basename(photo.path)}</strong>
                {#if tool === 'template'}
                  <Button size="sm" variant="ghost" onclick={() => { deleteIptcTemplate(template); tool = template = ''; }}>
                    {t('iptc.templateDelete')}
                  </Button>
                {/if}
              </div>
            {/if}
            {#each Object.entries(choices) as [key, value] (key)}
              <label class="choice">
                <input type="checkbox" value={key} bind:group={checked} />
                <span>{fieldLabel(key)}</span><strong dir="auto">{display(key, value)}</strong>
              </label>
            {:else}
              <span>{t('iptc.empty')}</span>
            {/each}
            </div>
          {:else if !locked}
            {#each IPTC_GROUPS as [id, keys] (id)}
              {@const opened = id === group}
              <section class="group">
                <button type="button" class="group-head" aria-expanded={opened} onclick={() => (group = opened ? '' : id)}>
                  <span>{t(`iptc.groups.${id}`)}</span>
                  {#if !opened}<span class="holds"><bdi>{contentOf(id)}</bdi></span>{/if}
                  <span class="chevron"><MenuIcon name="chevron-right" size={13} /></span>
                </button>
                {#if opened}
                  <div class="fields">
                    {#each shownFields as key (key)}{@render field(key)}{/each}
                  </div>
                  {#if shownFields.length < keys.length}
                    <button type="button" class="more" onclick={() => (more[id] = true)}>
                      <MenuIcon name="add" size={11} />{t('iptc.more')}
                    </button>
                  {/if}
                {/if}
              </section>
            {/each}
          {:else if !entry.error}
            <Spinner label={t('common.loading')} />
          {/if}
        </div>
      </aside>
    </div>

    <footer>
      <div class="summary" role="status">
        {#if session.progress}{t('iptc.writing', { count: session.progress.done, total: session.progress.total })}
        {:else if session.reading}{t('iptc.read', { count: session.readCount, total: session.photos.length })}
        {:else if pending}{t('iptc.pending', { count: pending })}{/if}
      </div>
      {#if session.failures.length}
        <Button size="sm" disabled={busy} onclick={() => visit(session.failures[(session.failures.indexOf(photo) + 1) % session.failures.length])}>
          <span class="bad">{t('iptc.failed', { count: session.failures.length })}</span>
        </Button>
      {/if}
      <div class="actions" inert={busy}>
        {#if busy}
          <Spinner label={t('common.working')} />
        {:else if tool && tool !== 'review'}
          <Button variant="ghost" onclick={() => (tool = '')}>{t('common.cancel')}</Button>
          <Button variant="primary" disabled={!checked.length || (tool === 'templateSave' && !name.trim())} onclick={useFields}>
            {t(tool === 'templateSave' ? (iptcTemplate(name.trim()) ? 'iptc.templateUpdate' : 'iptc.save')
              : tool === 'copy' ? 'iptc.copy' : 'iptc.use')}
          </Button>
        {:else if tool === 'review'}
          <Button variant="ghost" onclick={() => (tool = '')}>{t('common.cancel')}</Button>
          <Button onclick={() => { session.dropAll(); tool = ''; }}>{t('iptc.discard')}</Button>
          <Button variant="primary" disabled={locked || !session.pending.changes.length || failed.length > 0}
            onclick={() => write('apply')}>{t('iptc.apply', { count: session.pending.changes.length })}</Button>
        {:else}
          {#if session.undoable?.length && !pending && state !== 'unsaved' && !failed.length}
            <Button onclick={() => write('undo')}><MenuIcon name="undo" size={14} />{t('catalog.fileopsUndo')}</Button>
          {/if}
          {#if !all && (state === 'unsaved' || state === 'failed')}
            <Button variant="ghost" onclick={() => session.discard(photo.path)}>{t('iptc.discard')}</Button>
          {/if}
          {#if pending}
            <Button variant="primary" disabled={session.reading} onclick={() => { scope('all'); tool = 'review'; }}>
              {t('iptc.review')}
            </Button>
          {:else if !all && state === 'failed'}
            <Button variant="primary" onclick={() => session.commit(photo.path)}>{t('iptc.retry')}</Button>
          {:else}
            <Button variant={all || last ? 'primary' : 'secondary'} onclick={close}>{t('common.done')}</Button>
            {#if !all && !last}
              <Button variant="primary" onclick={() => navigate(session.index + 1)}>
                {t('shortcuts.actions.nextPhoto')}
                <KeyCap label={formatShortcut('Ctrl+Enter')} />
              </Button>
            {/if}
          {/if}
        {/if}
      </div>
    </footer>
  </ModalShell>
{/if}

<style>
  :global(.iptc-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    background: var(--modal-scrim);
  }
  :global(.iptc-workspace) {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    width: min(calc(var(--space-xl) * 64), calc(100vw - var(--space-xl)));
    height: min(calc(var(--space-xl) * 38), calc(100vh - var(--space-xl)));
    overflow: hidden;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.4 var(--mono);
  }
  header, footer, .tools, .actions, .navigation, .line, .replace {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
  }
  header, footer {
    gap: var(--space-md);
    padding: var(--space-sm) var(--space-md);
  }
  header { border-block-end: 1px solid var(--border); }
  footer { min-height: calc(var(--space-xl) * 2); border-block-start: 1px solid var(--border); }
  h2, h3 { margin: 0; color: var(--text-bright); }
  h2 { font: 700 var(--fs-lg) / 1.2 var(--mono); white-space: nowrap; }
  .tools, .actions { margin-inline-start: auto; flex-wrap: wrap; }
  .workspace {
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(calc(var(--space-xl) * 12), 34%, calc(var(--space-xl) * 15));
    min-height: 0;
  }
  .stage {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) auto auto;
    min-width: 0;
    min-height: 0;
    background: var(--bg);
  }
  .preview {
    display: grid;
    place-items: center;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    padding: var(--space-md);
  }
  .preview img { width: 100%; height: 100%; object-fit: contain; }
  .navigation {
    padding: var(--space-2xs) var(--space-md);
    font-variant-numeric: tabular-nums;
    background: var(--bg-elevated);
  }
  .navigation strong, .summary {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    margin-inline-end: auto;
  }
  .navigation strong { color: var(--text-bright); }
  .navigation :is(bdi, span) { white-space: nowrap; }
  :global([dir='rtl']) .navigation :global(svg) { transform: scaleX(-1); }
  .mark {
    position: absolute;
    inset-block-start: var(--space-3xs);
    inset-inline-end: var(--space-3xs);
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
  }
  .saved { color: var(--success); }
  .unsaved, .saving, .replace { color: var(--warning); }
  .bad, .failed, .unreadable, .problem { color: var(--error); }
  aside {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--bg-subtle);
    border-inline-start: 1px solid var(--border);
  }
  .scope {
    padding: var(--space-sm);
    border-block-end: 1px solid var(--border);
  }
  .scope :global(.me-tabstrip-tab) {
    padding-block: var(--space-xs);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .group { border-block-end: 1px solid var(--border); }
  .group-head, .more, .variable {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .group-head {
    width: 100%;
    padding: var(--space-sm) var(--space-md);
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1.3 var(--mono);
    text-transform: none;
    letter-spacing: normal;
  }
  .group-head:hover, .more:hover, .variable:hover { color: var(--text-bright); background: var(--surface-hover); }
  .holds {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-muted);
    font-weight: 500;
    text-align: end;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chevron {
    display: inline-flex;
    margin-inline-start: auto;
    color: var(--text-muted);
    transition: transform var(--dur-fast) var(--ease-out);
  }
  .chevron:dir(rtl) { transform: scaleX(-1); }
  .group-head[aria-expanded='true'] .chevron { transform: rotate(90deg); }
  .more, .variable {
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-xs);
    border-radius: var(--radius-sm);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
    text-transform: none;
    letter-spacing: normal;
  }
  .more { margin: 0 var(--space-xs) var(--space-sm); }
  .variable { padding-block: 0; }
  .panel {
    flex: 1;
    min-height: 0;
    overflow: auto;
    overflow-wrap: anywhere;
  }
  .choosing {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    padding: var(--space-md);
  }
  .problem { padding: var(--space-md); }
  .fields {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-md) var(--space-sm);
    padding: var(--space-2xs) var(--space-md) var(--space-md);
  }
  .field { display: grid; align-content: start; gap: var(--space-3xs); }
  .wide { grid-column: 1 / -1; }
  .line { flex-wrap: wrap; gap: var(--space-3xs); }
  .line > :first-child { margin-inline-end: auto; }
  .field:focus-within .line { color: var(--text-bright); }
  .form-input, .kit-select {
    min-width: 0;
    width: 100%;
    padding-block: var(--space-2xs);
    font: 500 var(--fs-xs) / 1.4 var(--mono);
  }
  .down { display: inline-flex; transform: rotate(90deg); }
  textarea { resize: vertical; }
  output { color: var(--text-bright); white-space: pre-wrap; }
  .change, .choice {
    display: grid;
    gap: var(--space-2xs);
    padding-block: var(--space-xs);
    border-block-end: 1px solid var(--border);
    color: var(--text);
  }
  .choice { grid-template-columns: auto 1fr; cursor: pointer; }
  .choice strong { grid-column: 2; color: var(--text-bright); }
  @media (max-width: 56rem) {
    .workspace { grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr); }
    .fields { grid-template-columns: minmax(0, 1fr); }
    .tools, .actions, header, footer { gap: var(--space-3xs); }
  }
</style>
