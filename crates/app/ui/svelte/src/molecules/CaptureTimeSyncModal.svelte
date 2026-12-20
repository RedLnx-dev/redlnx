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
  import { basename } from '../../shared/path.js';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import CaptureTimeSyncPreview from './CaptureTimeSyncPreview.svelte';
  import ModalShell from './ModalShell.svelte';
  import {
    t,
    libraryCaptureTimeTargets,
    libraryCaptureTimeApply,
  } from '../lib/library-bridge.js';

  let { open, assets = [], onclose, onapplied } = $props();
  let targets = $state([]);
  let mode = $state('shift');
  let days = $state(0);
  let hours = $state(0);
  let minutes = $state(0);
  let seconds = $state(0);
  let timezoneHours = $state(0);
  let referenceId = $state('');
  let correctedReference = $state('');
  let busy = $state(false);
  let error = $state('');
  let loadToken = 0;

  const explicitSeconds = $derived(
    Math.round(
      Number(days || 0) * 86400 +
        Number(hours || 0) * 3600 +
        Number(minutes || 0) * 60 +
        Number(seconds || 0),
    ),
  );
  const timezoneMinutes = $derived(Math.round(Number(timezoneHours || 0) * 60));
  const timezoneInvalid = $derived(
    !Number.isFinite(Number(timezoneHours || 0)) || Math.abs(timezoneMinutes) > 840,
  );
  const reference = $derived(targets.find((row) => row.asset_id === referenceId));
  const referenceShift = $derived.by(() => {
    if (mode !== 'reference' || !reference?.capture_ts || !correctedReference) return 0;
    return Math.round(
      (new Date(correctedReference).getTime() - new Date(reference.capture_ts).getTime()) / 1000,
    );
  });
  const shiftSeconds = $derived(
    (mode === 'reference' ? referenceShift : explicitSeconds) +
      (timezoneInvalid ? 0 : timezoneMinutes * 60),
  );
  const sample = $derived(targets.slice(0, 5));
  const previewRows = $derived(
    sample.map((row) => ({
      name: basename(row.path),
      before: row.capture_ts
        ? new Date(row.capture_ts).toLocaleString()
        : t('catalog.timeSyncUnknown'),
      after: row.capture_ts
        ? new Date(new Date(row.capture_ts).getTime() + shiftSeconds * 1000).toLocaleString()
        : t('catalog.timeSyncUnknown'),
    })),
  );

  $effect(() => {
    if (!open) return;
    const token = ++loadToken;
    mode = 'shift';
    days = 0;
    hours = 0;
    minutes = 0;
    seconds = 0;
    timezoneHours = 0;
    error = '';
    targets = [];
    const ids = [...new Set(assets.map((asset) => String(asset.asset_id)))];
    libraryCaptureTimeTargets(ids)
      .then((rows) => {
        if (token !== loadToken) return;
        targets = rows || [];
        referenceId = targets[0]?.asset_id || '';
        correctedReference = targets[0]?.capture_ts
          ? toLocalInput(targets[0].capture_ts)
          : '';
      })
      .catch((failure) => {
        if (token === loadToken) error = String(failure);
      });
  });

  function toLocalInput(value) {
    const date = new Date(value);
    const local = new Date(date.getTime() - date.getTimezoneOffset() * 60000);
    return local.toISOString().slice(0, 19);
  }

  function deltaLabel(value) {
    if (!value) return t('catalog.timeSyncNoChange');
    const absolute = Math.abs(value);
    const sign = value > 0 ? '+' : '-';
    const deltaDays = Math.floor(absolute / 86400);
    const rem = absolute % 86400;
    const deltaHours = String(Math.floor(rem / 3600)).padStart(2, '0');
    const deltaMinutes = String(Math.floor((rem % 3600) / 60)).padStart(2, '0');
    const deltaSeconds = String(rem % 60).padStart(2, '0');
    return deltaDays
      ? `${sign}${deltaDays}d ${deltaHours}:${deltaMinutes}:${deltaSeconds}`
      : `${sign}${deltaHours}:${deltaMinutes}:${deltaSeconds}`;
  }

  async function apply() {
    if (timezoneInvalid) return;
    busy = true;
    error = '';
    try {
      const result = await libraryCaptureTimeApply({
        assetIds: [...new Set(assets.map((asset) => String(asset.asset_id)))],
        shiftSeconds,
        timezoneOffsetMinutes: timezoneMinutes,
      });
      onapplied?.(result);
      onclose?.();
    } catch (failure) {
      error = String(failure);
    } finally {
      busy = false;
    }
  }
</script>

<ModalShell
  {open}
  overlayClass="time-sync-overlay"
  dialogClass="time-sync"
  labelledby="time-sync-title"
  {onclose}
  closeOnBackdrop={false}
  closeOnEscape={false}
>
      <header>
        <div>
          <p>
            {t(
              assets.length === 1 ? 'catalog.timeSyncKickerOne' : 'catalog.timeSyncKickerMany',
              { count: assets.length },
            )}
          </p>
          <h2 id="time-sync-title">{t('catalog.timeSyncTitle')}</h2>
        </div>
        <CloseButton label={t('common.close')} onclick={onclose} />
      </header>

      <div class="mode" role="group" aria-label={t('catalog.timeSyncMode')}>
        <Button
          size="sm"
          variant="ghost" selected={mode === 'shift'}
          onclick={() => (mode = 'shift')}
        >
          {t('catalog.timeSyncShift')}
        </Button>
        <Button
          size="sm"
          variant="ghost" selected={mode === 'reference'}
          onclick={() => (mode = 'reference')}
        >
          {t('catalog.timeSyncReference')}
        </Button>
      </div>
      <p class="mode-description">
        {t(mode === 'shift' ? 'catalog.timeSyncShiftDescription' : 'catalog.timeSyncReferenceDescription')}
      </p>

      {#if mode === 'shift'}
        <div class="fields four">
          <label>{t('catalog.timeSyncDays')}<input type="number" bind:value={days} /></label>
          <label>{t('catalog.timeSyncHours')}<input type="number" bind:value={hours} /></label>
          <label>{t('catalog.timeSyncMinutes')}<input type="number" bind:value={minutes} /></label>
          <label>{t('catalog.timeSyncSeconds')}<input type="number" bind:value={seconds} /></label>
        </div>
      {:else}
        <div class="fields reference">
          <label
            >{t('catalog.timeSyncReferencePhoto')}
            <select bind:value={referenceId}>
              {#each targets as row}
                <option value={row.asset_id}>{basename(row.path)}</option>
              {/each}
            </select>
          </label>
          <label
            >{t('catalog.timeSyncCorrectTime')}<input
              type="datetime-local"
              step="1"
              bind:value={correctedReference}
            /></label
          >
        </div>
      {/if}

      <div class="timezone-row">
        <label class="timezone"
          >{t('catalog.timeSyncTimezone')}<input
            type="number"
            min="-14"
            max="14"
            step="0.25"
            aria-invalid={timezoneInvalid || undefined}
            bind:value={timezoneHours}
          /></label
        >
        <p>{t('catalog.timeSyncTimezoneHint')}</p>
      </div>

      <CaptureTimeSyncPreview
        rows={previewRows}
        delta={deltaLabel(shiftSeconds)}
        changed={Boolean(shiftSeconds)}
      />

      {#if timezoneInvalid || error}<p class="error">{timezoneInvalid ? t('catalog.timeSyncTimezoneRange') : error}</p>{/if}
      <footer>
        <span>{t('catalog.timeSyncDelta', { delta: deltaLabel(shiftSeconds) })}</span>
        <div class="footer-actions">
          <Button variant="ghost" onclick={onclose}>{t('catalog.timeSyncCancel')}</Button>
          <Button disabled={busy || !targets.length || !shiftSeconds || timezoneInvalid} onclick={apply}
            >{busy ? t('catalog.timeSyncSaving') : t('catalog.timeSyncApply')}</Button
          >
        </div>
      </footer>
</ModalShell>

<style>
  :global(.time-sync-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.time-sync) {
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    width: min(46rem, 92vw);
    max-height: 88vh;
    overflow: auto;
    padding: var(--space-lg);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  header,
  footer,
  .mode,
  .timezone-row,
  .footer-actions {
    display: flex;
    align-items: center;
  }

  header,
  footer {
    justify-content: space-between;
    gap: var(--space-sm);
  }

  header p,
  h2,
  .mode-description,
  .timezone-row p,
  .error {
    margin: 0;
  }

  header p {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  h2 {
    color: var(--text-bright);
    font-size: var(--fs-lg);
  }

  .mode {
    gap: var(--space-2xs);
  }

  .mode-description,
  .timezone-row p {
    max-width: 62ch;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .fields {
    display: grid;
    gap: var(--space-xs);
  }

  .four {
    grid-template-columns: repeat(4, 1fr);
  }

  .reference {
    grid-template-columns: 1fr 1fr;
  }

  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  input,
  select {
    min-width: 0;
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    color: var(--text);
    background: var(--bg-subtle);
    font: inherit;
  }

  input:focus-visible,
  select:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .timezone-row {
    gap: var(--space-sm);
  }

  .timezone {
    flex: none;
    width: 12rem;
  }

  .timezone input[aria-invalid='true'] {
    border-color: var(--error);
  }

  .error {
    color: var(--error);
    font-size: var(--fs-xs);
  }

  footer {
    padding-top: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  footer > span {
    margin-right: auto;
    color: var(--text-muted);
    font: var(--fs-xs) / 1 var(--mono);
  }

  .footer-actions {
    gap: var(--space-2xs);
  }

  @media (max-width: 42rem) {
    .four {
      grid-template-columns: repeat(2, 1fr);
    }

    .reference {
      grid-template-columns: 1fr;
    }

    .timezone-row,
    footer {
      align-items: flex-start;
      flex-direction: column;
    }
  }
</style>
