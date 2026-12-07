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
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import HoldButton from '../atoms/HoldButton.svelte';
  import Radio from '../atoms/Radio.svelte';
  import ModalShell from './ModalShell.svelte';
  import { formatBytes } from '../lib/format-bytes.js';
  import { libraryAssetDiskUsage, libraryDeleteFromDisk, t } from '../lib/library-bridge.js';
  import { isPairRole, mergeStacks } from '../lib/library/photo-merge.js';

  let { open = false, targets = [], onclose, onapplied } = $props();

  let usage = $state(null);
  let permanent = $state(false);
  let stopped = $state(null);
  let busy = $state(false);
  let error = $state('');
  // The RAW + JPEG/HEIC pairs among the targets, by RAW id: null while asked.
  let pairs = $state(null);
  // A pair never loses both files without being asked: '' until chosen.
  let pairChoice = $state('');
  let revision = 0;
  let usageRevision = 0;

  const assetIds = $derived.by(() => {
    if (!pairs) return [];
    return targets.flatMap((target) => {
      const pair = pairs[target.asset_id];
      if (!pair) return [String(target.asset_id)];
      if (pairChoice === 'raw') return [String(pair.raw.asset_id)];
      if (pairChoice === 'image') return [String(pair.image.asset_id)];
      return [String(pair.raw.asset_id), String(pair.image.asset_id)];
    });
  });
  const pairList = $derived(Object.values(pairs || {}));
  const choosing = $derived(pairList.length > 0 && !pairChoice);
  // What goes besides the photos themselves: XMP and RedLnx sidecars, masks.
  const sidecars = $derived(usage ? Math.max(0, usage.files - usage.assets) : 0);

  const filename = (asset) => basename(asset.path);
  const more = (count) => (count > 1 ? ` ${t('catalog.deleteDiskPairMore', { count: count - 1 })}` : '');
  const imageKey = $derived(
    pairList.every((pair) => pair.role === 'raw_heic')
      ? 'catalog.deleteDiskPairHeic'
      : pairList.every((pair) => pair.role === 'raw_jpeg')
        ? 'catalog.deleteDiskPairJpeg'
        : 'catalog.deleteDiskPairImage',
  );
  const pairOptions = $derived.by(() => {
    const first = pairList[0];
    if (!first) return [];
    const tail = more(pairList.length);
    return [
      { value: 'pair', label: `${t('catalog.deleteDiskPairBoth')}, ${filename(first.raw)} + ${filename(first.image)}${tail}` },
      { value: 'raw', label: `${t('catalog.deleteDiskPairRaw')}, ${filename(first.raw)}${tail}` },
      { value: 'image', label: `${t(imageKey)}, ${filename(first.image)}${tail}` },
    ];
  });

  $effect(() => {
    if (!open) return;
    void targets;
    revision += 1;
    const current = revision;
    usage = null;
    permanent = false;
    stopped = null;
    busy = false;
    error = '';
    pairs = null;
    pairChoice = '';
    mergeStacks(targets)
      .then((stacks) => {
        if (current !== revision) return;
        const found = {};
        for (const target of targets) {
          const stack = stacks[target.asset_id];
          if (stack?.stacked && isPairRole(stack.role) && stack.sources.length === 1) {
            found[target.asset_id] = { raw: target, image: stack.sources[0], role: stack.role };
          }
        }
        pairs = found;
      })
      .catch((failure) => {
        if (current === revision) error = String(failure);
      });
  });

  $effect(() => {
    if (!open || !pairs || choosing) return;
    const ids = assetIds;
    usageRevision += 1;
    const current = usageRevision;
    usage = null;
    libraryAssetDiskUsage(ids)
      .then((result) => {
        if (current === usageRevision) usage = result;
      })
      .catch((failure) => {
        if (current === usageRevision) error = String(failure);
      });
  });

  async function erase() {
    if (busy) return;
    busy = true;
    error = '';
    try {
      const report = await libraryDeleteFromDisk(assetIds, permanent);
      if (report.stopped) {
        stopped = report.stopped;
        onapplied?.(report);
        return;
      }
      onapplied?.(report);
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
  overlayClass="library-disk-delete-overlay"
  dialogClass="library-disk-delete"
  labelledby="library-disk-delete-title"
  {onclose}
  closeOnBackdrop={!busy}
  closeOnEscape={!busy}
  usePortal
>
  <header>
    <p id="library-disk-delete-title">{t('catalog.deleteDiskKicker')}</p>
    <CloseButton label={t('common.close')} disabled={busy} onclick={onclose} />
  </header>

  <div class="body">
    {#if pairList.length}
      <div class="pair-choice" role="radiogroup" aria-label={t('catalog.deleteDiskKicker')}>
        {#each pairOptions as option (option.value)}
          <Radio
            name="library-disk-delete-pair"
            value={option.value}
            checked={pairChoice === option.value}
            disabled={busy}
            label={option.label}
            onchange={() => (pairChoice = option.value)}
          />
        {/each}
      </div>
    {/if}
    <p class="weight" class:hidden={choosing}>
      {#if usage}
        {t('catalog.deleteDiskFrees', { size: formatBytes(usage.bytes) })}
        {#if sidecars}
          {sidecars === 1
            ? t('catalog.deleteDiskSidecar')
            : t('catalog.deleteDiskSidecars', { count: sidecars })}
        {/if}
      {:else}
        {t('common.loading')}
      {/if}
    </p>
    {#if usage?.sharedRastersKept}
      <p>{t('catalog.deleteDiskSharedMasks', { count: usage.sharedRastersKept })}</p>
    {/if}
    {#if stopped}
      <p class="error">{t('catalog.deleteDiskStopped', { path: stopped.path })}</p>
      <p class="reason">{stopped.reason}</p>
    {/if}
    <Checkbox
      checked={permanent}
      disabled={busy || !usage}
      label={t('catalog.deleteDiskPermanentCheck')}
      onchange={(event) => (permanent = event.currentTarget.checked)}
    />
    {#if error}<p class="error">{error}</p>{/if}
  </div>

  <footer>
    <Button variant="ghost" disabled={busy} onclick={onclose}>{t('common.cancel')}</Button>
    <HoldButton disabled={busy || !usage || choosing} onconfirm={erase}>
      {busy
        ? t('common.working')
        : permanent
          ? t('catalog.deleteDiskConfirmPermanent')
          : t('catalog.deleteDiskConfirm')}
    </HoldButton>
  </footer>
</ModalShell>

<style>
  :global(.library-disk-delete-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.library-disk-delete) {
    width: min(calc(var(--space-xl) * 18), calc(100vw - var(--space-xl)));
    border: 1px solid var(--error);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-sm);
  }

  header {
    border-bottom: 1px solid var(--border);
  }

  header p,
  .body p {
    margin: 0;
  }

  header p {
    color: var(--error);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    padding: var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .hidden {
    display: none;
  }

  .pair-choice {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
  }

  .weight {
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1.4 var(--mono);
  }

  .error {
    color: var(--error);
  }

  .reason {
    color: var(--text);
    font-family: var(--mono);
    overflow-wrap: anywhere;
  }

  footer {
    justify-content: flex-end;
    border-top: 1px solid var(--border);
  }
</style>
