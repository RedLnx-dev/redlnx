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
  import AlertMark from '../atoms/AlertMark.svelte';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import DedupGroupCard from './DedupGroupCard.svelte';
  import Modal from './Modal.svelte';
  import ModalShell from './ModalShell.svelte';
  import TransferReadout from './TransferReadout.svelte';
  import { formatBytes } from '../lib/format-bytes.js';
  import { basename, dirname } from '../../shared/path.js';
  import {
    libraryDedupGroups,
    libraryDedupMergeGroups,
    libraryDedupPause,
    libraryDedupProgress,
    libraryNeardupGroups,
    libraryNeardupMerge,
    libraryNeardupProgress,
    libraryNeardupScanPause,
    libraryNeardupScanStart,
    libraryThumbnail,
    libraryThumbnailUrl,
    libraryVolumeSpace,
    onDedupProgress,
    onNeardupProgress,
    showToast,
    t,
  } from '../lib/library-bridge.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import { openMissingPanel } from '../lib/library/library-missing.svelte.js';

  let { onclose } = $props();

  // One decision per folder pair: keep where the work is (rated, edited,
  // collected), then the name that does not look like a copy. Copies on cards
  // or network drives only leave the catalog (no system trash there). Pairs
  // across two real disks are likely a backup: folded away, out of totals and
  // "select all".
  const PEEK = 3;
  const COPY_NAME = /\b(copia|copie|copy|test|varie|misc|tmp|temp|backup)\b|_\d+$|\(\d+\)$/i;
  const COPY_FILE = /(_\d+|\s\(\d+\)|[-_ ](copy|copia))(\.[^.]+)$/i;
  const CARD_DIR = /^([a-z]:|\/(volumes|mnt)\/[^/]+|\/(run\/)?media\/[^/]+\/[^/]+)\/dcim(\/|$)/i;

  let loading = $state(true);
  let error = $state('');
  let report = $state(null);
  let nearReport = $state(null);
  let kept = $state({});
  let selected = $state(new Set());
  let expanded = $state(new Set());
  let nearKeepers = $state({});
  let confirmPairs = $state(false);
  let confirmNearGroup = $state(null);
  let merging = $state(false);
  let batch = $state(null);
  let scan = $state(null);
  let scanRunning = $state(false);
  let thumbRevision = $state(0);
  let driveKinds = $state({});
  let showBackups = $state(false);
  let runBytes = $state(0);
  let speed = $state(0);
  let sample = null;
  const SPEED_SMOOTHING = 0.3;
  const pendingThumbs = new Set();
  const failedThumbs = new Set();

  const batchRunning = $derived(Boolean(batch && batch.phase === 'dedup'));

  // The batch reports freed bytes per photo: smooth the rate across samples
  // so the readout does not jump with every merge.
  $effect(() => {
    const bytes = batch?.reclaimed_bytes ?? 0;
    const now = performance.now();
    if (!batchRunning) {
      sample = null;
      speed = 0;
      return;
    }
    if (sample && bytes > sample.bytes && now > sample.at) {
      const rate = ((bytes - sample.bytes) * 1000) / (now - sample.at);
      speed = speed ? speed + (rate - speed) * SPEED_SMOOTHING : rate;
    }
    if (!sample || bytes !== sample.bytes) sample = { bytes, at: now };
  });
  const busy = $derived(merging || batchRunning);

  function isCard(dir) {
    return driveKinds[dir] === 'removable' || CARD_DIR.test(String(dir).replace(/\\/g, '/'));
  }

  function staysInPlace(dir) {
    return isCard(dir) || driveKinds[dir] === 'network';
  }

  function workIn(copies) {
    return {
      rated: copies.filter((copy) => copy.rated).length,
      developed: copies.filter((copy) => copy.developed).length,
      collected: copies.filter((copy) => copy.collected).length,
    };
  }

  const pairs = $derived.by(() => {
    const byKey = new Map();
    for (const group of report?.groups || []) {
      const dirs = [...new Set(group.copies.map((copy) => dirname(copy.path)))].sort();
      const key = dirs.join('\n');
      const pair = byKey.get(key) || { key, dirs, groups: [], crossVolume: false, votes: new Map() };
      pair.groups.push(group);
      pair.crossVolume ||= group.cross_volume;
      const oldest = group.copies.find((copy) => copy.asset_id === group.default_keeper_asset_id);
      const vote = dirname(oldest?.path);
      pair.votes.set(vote, (pair.votes.get(vote) || 0) + 1);
      byKey.set(key, pair);
    }
    return [...byKey.values()].map((pair) => {
      const copies = pair.groups.flatMap((group) => group.copies);
      const work = Object.fromEntries(
        pair.dirs.map((dir) => [dir, workIn(copies.filter((copy) => dirname(copy.path) === dir))]),
      );
      // Work decides only whether a folder has any: when both do, the real
      // shoot name wins over a dumping or copy-like one.
      const score = (dir) => Number(work[dir].rated + work[dir].developed + work[dir].collected > 0);
      const ranked = [...pair.dirs].sort(
        (a, b) =>
          score(b) - score(a) ||
          Number(COPY_NAME.test(basename(a))) - Number(COPY_NAME.test(basename(b))) ||
          Number(isCard(a)) - Number(isCard(b)) ||
          (pair.votes.get(b) || 0) - (pair.votes.get(a) || 0),
      );
      const card = pair.dirs.some(isCard) && pair.dirs.some((dir) => !isCard(dir));
      return {
        ...pair,
        work,
        sameFolder: pair.dirs.length === 1,
        backup: pair.crossVolume && !card,
        defaultDir: ranked[0],
      };
    });
  });
  const cleanPairs = $derived(
    pairs.filter((pair) => !pair.backup).sort((a, b) => pairTotals(b).bytes - pairTotals(a).bytes),
  );
  const backupPairs = $derived(pairs.filter((pair) => pair.backup));
  const cleanTotals = $derived(sumTotals(cleanPairs));
  const selectedPairs = $derived(pairs.filter((pair) => selected.has(pair.key)));
  const selectedTotals = $derived(sumTotals(selectedPairs));
  const nearGroupCount = $derived(nearReport?.groups.length ?? 0);

  function keptDir(pair) {
    return kept[pair.key] ?? pair.defaultDir;
  }

  // Inside one folder the copy without a copy-like suffix stays, then the
  // shorter name; across folders, the copy in the kept folder.
  function keeperOf(group, pair) {
    if (pair.sameFolder) {
      const ranked = [...group.copies].sort(
        (a, b) =>
          Number(COPY_FILE.test(basename(a.path))) - Number(COPY_FILE.test(basename(b.path))) ||
          basename(a.path).length - basename(b.path).length,
      );
      return ranked[0]?.asset_id ?? group.default_keeper_asset_id;
    }
    const inDir = group.copies.filter((copy) => dirname(copy.path) === keptDir(pair));
    const preferred = inDir.find((copy) => copy.asset_id === group.default_keeper_asset_id) ?? inDir[0];
    return preferred?.asset_id ?? group.default_keeper_asset_id;
  }

  function pairTotals(pair) {
    let files = 0;
    let bytes = 0;
    let inPlace = 0;
    for (const group of pair.groups) {
      const keeper = keeperOf(group, pair);
      for (const copy of group.copies) {
        if (copy.asset_id === keeper) continue;
        files += 1;
        if (staysInPlace(dirname(copy.path))) inPlace += 1;
        else bytes += copy.bytes ?? 0;
      }
    }
    return { files, bytes, inPlace };
  }

  function sumTotals(list) {
    return list.reduce(
      (sum, pair) => {
        const totals = pairTotals(pair);
        return {
          photos: sum.photos + pair.groups.length,
          files: sum.files + totals.files,
          bytes: sum.bytes + totals.bytes,
          inPlace: sum.inPlace + totals.inPlace,
        };
      },
      { photos: 0, files: 0, bytes: 0, inPlace: 0 },
    );
  }

  function removedDirs(pair) {
    return pair.dirs.filter((dir) => dir !== keptDir(pair));
  }

  function swap(pair) {
    const others = removedDirs(pair);
    if (others.length) kept = { ...kept, [pair.key]: others[0] };
  }

  function workLine(work) {
    return ['rated', 'developed', 'collected']
      .filter((key) => work[key] > 0)
      .map((key) => t(`catalog.dedupWork_${key}`, { count: work[key] }))
      .join(', ');
  }

  // What the removed side holds, or where its copies stay.
  function removedNote(pair) {
    const dirs = removedDirs(pair);
    if (dirs.some(isCard)) return t('catalog.dedupStaysOnCard');
    if (dirs.some((dir) => driveKinds[dir] === 'network')) return t('catalog.dedupStaysOnNetwork');
    return dirs
      .map((dir) => workLine(pair.work[dir]))
      .filter(Boolean)
      .join(', ');
  }

  function toggleSelected(pair, on) {
    const next = new Set(selected);
    if (on) next.add(pair.key);
    else next.delete(pair.key);
    selected = next;
  }

  function toggleAll(on) {
    selected = on ? new Set(cleanPairs.map((pair) => pair.key)) : new Set();
  }

  function toggleExpanded(pair) {
    const next = new Set(expanded);
    if (next.has(pair.key)) next.delete(pair.key);
    else {
      next.add(pair.key);
      loadThumbs(pairAssets(pair));
    }
    expanded = next;
  }

  // One picture per photo: the copies of a group are the same bytes.
  function pairAssets(pair, limit = Infinity) {
    return pair.groups.slice(0, limit).map((group) => keeperOf(group, pair));
  }

  function loadThumbs(ids) {
    for (const id of ids) {
      if (libraryThumbnailUrl(id) || pendingThumbs.has(id) || failedThumbs.has(id)) continue;
      pendingThumbs.add(id);
      libraryThumbnail(id, 'visible')
        .then(() => (thumbRevision += 1))
        .catch(() => failedThumbs.add(id))
        .finally(() => pendingThumbs.delete(id));
    }
  }

  function thumbOf(id) {
    void thumbRevision;
    return libraryThumbnailUrl(id);
  }

  // A row asks for its peek pictures when it scrolls into view, not before.
  function peekWhenVisible(node, pair) {
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      loadThumbs(pairAssets(pair, PEEK));
      observer.disconnect();
    });
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }

  async function refresh() {
    loading = true;
    error = '';
    try {
      report = await libraryDedupGroups();
      nearReport = await libraryNeardupGroups();
      const dirs = [...new Set(report.groups.flatMap((group) => group.copies.map((copy) => dirname(copy.path))))];
      driveKinds = dirs.length
        ? Object.fromEntries(((await libraryVolumeSpace(dirs).catch(() => [])) || []).map((row) => [row.path, row.kind]))
        : {};
      kept = {};
      selected = new Set();
      nearKeepers = {};
    } catch (err) {
      error = String(err);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    refresh();
    libraryDedupProgress()
      .then((st) => {
        if (st.last) batch = st.last;
      })
      .catch(() => {});
    libraryNeardupProgress()
      .then((st) => {
        scanRunning = st.running;
        if (st.last) scan = st.last;
      })
      .catch(() => {});
    let offDedup;
    let offNear;
    onDedupProgress((payload) => {
      if (payload?.phase === 'error') {
        error = String(payload.message || 'dedup failed');
        batch = null;
        refresh();
        return;
      }
      batch = payload;
      if (payload.phase === 'done' || payload.phase === 'paused') {
        const failed = Number(payload.failed_groups || 0);
        const left = Number(payload.left_in_place || 0);
        const recap = t(payload.phase === 'paused' ? 'catalog.dedupPaused' : 'catalog.dedupDone', {
          size: formatBytes(payload.reclaimed_bytes),
          files: payload.trashed_files,
        });
        showToast(
          [
            recap,
            left ? t('catalog.dedupLeftInPlace', { count: left }) : '',
            failed ? t('catalog.dedupGroupsFailed', { count: failed }) : '',
          ]
            .filter(Boolean)
            .join(' '),
          failed || payload.phase === 'paused' ? 'warning' : 'success',
        );
        bumpLibraryData();
        refresh();
      }
    }).then((fn) => {
      offDedup = fn;
    });
    onNeardupProgress((payload) => {
      if (payload?.phase === 'error') {
        error = String(payload.message || 'scan failed');
        scanRunning = false;
        return;
      }
      scan = payload;
      scanRunning = payload.phase === 'neardup';
      if (payload.phase === 'done') refresh();
    }).then((fn) => {
      offNear = fn;
    });
    return () => {
      offDedup?.();
      offNear?.();
    };
  });

  async function mergePairs() {
    confirmPairs = false;
    const keepers = selectedPairs.flatMap((pair) => pair.groups.map((group) => keeperOf(group, pair)));
    if (!keepers.length) return;
    runBytes = selectedTotals.bytes;
    try {
      await libraryDedupMergeGroups(keepers);
      batch = { phase: 'dedup', done: 0, total: keepers.length, reclaimed_bytes: 0 };
    } catch (err) {
      error = String(err);
    }
  }

  function confirmMessage() {
    return [
      t('catalog.dedupPairsConfirmMessage', {
        files: selectedTotals.files - selectedTotals.inPlace,
        size: formatBytes(selectedTotals.bytes),
      }),
      selectedTotals.inPlace ? t('catalog.dedupConfirmLeftInPlace', { count: selectedTotals.inPlace }) : '',
      selectedPairs.some((pair) => pair.backup) ? t('catalog.dedupConfirmCrossVolume') : '',
    ]
      .filter(Boolean)
      .join(' ');
  }

  function nearKey(group) {
    return group.copies.map((copy) => copy.asset_id).join('+');
  }

  function nearKeeperFor(group) {
    return nearKeepers[nearKey(group)] ?? group.default_keeper_asset_id;
  }

  function nearConfirmMessage(group) {
    const keeper = nearKeeperFor(group);
    const keptCopy = group.copies.find((copy) => copy.asset_id === keeper);
    const bytes = group.copies
      .filter((copy) => copy.asset_id !== keeper)
      .reduce((sum, copy) => sum + (copy.bytes ?? 0), 0);
    return t('catalog.dedupConfirmMessage', {
      keeper: basename(keptCopy?.path),
      files: group.copies.length - 1,
      size: formatBytes(bytes),
    });
  }

  async function mergeNearGroup(group) {
    confirmNearGroup = null;
    merging = true;
    try {
      const keeper = nearKeeperFor(group);
      const duplicates = group.copies.filter((copy) => copy.asset_id !== keeper).map((copy) => copy.asset_id);
      const recap = await libraryNeardupMerge(keeper, duplicates);
      showToast(
        [
          t('catalog.dedupMergedToast', { size: formatBytes(recap.reclaimed_bytes), files: recap.trashed_files }),
          recap.left_in_place ? t('catalog.dedupLeftInPlace', { count: recap.left_in_place }) : '',
        ]
          .filter(Boolean)
          .join(' '),
        'success',
      );
      if (recap.trash_failures.length > 0) {
        showToast(t('catalog.dedupTrashWarn', { count: recap.trash_failures.length }), 'error');
      }
      bumpLibraryData();
      await refresh();
    } catch (err) {
      error = String(err);
    } finally {
      merging = false;
    }
  }

  async function toggleScan() {
    try {
      if (scanRunning) {
        await libraryNeardupScanPause();
      } else {
        await libraryNeardupScanStart();
        scanRunning = true;
      }
    } catch (err) {
      error = String(err);
    }
  }

  function reviewMissing() {
    openMissingPanel();
    onclose?.();
  }
</script>

<ModalShell
  overlayClass="dedup-overlay"
  dialogClass={batchRunning ? 'dedup-modal transferring' : 'dedup-modal'}
  labelledby="dedup-title"
  usePortal
  {onclose}
>
  <header class="dedup-head">
    <div class="dedup-heading">
      <h2 id="dedup-title">{t('catalog.dedupTitle')}</h2>
      {#if report}
        {#if cleanTotals.photos}
          <p class="hero"><strong>{formatBytes(cleanTotals.bytes)}</strong> {t('catalog.dedupRecoverable')}</p>
          <p class="detail">{t('catalog.dedupHeroDetail', { photos: cleanTotals.photos })}</p>
        {:else}
          <p class="detail">{t('catalog.dedupNothing')}</p>
        {/if}
      {/if}
    </div>
    <CloseButton label={t('common.close')} onclick={onclose} />
  </header>

  {#if error}<p class="dedup-error">{t('catalog.dedupFailed', { error })}</p>{/if}
  {#if batch?.failed_groups > 0}
    <p class="dedup-error" role="status">{t('catalog.dedupGroupsFailed', { count: batch.failed_groups })}</p>
  {/if}

  {#if loading}
    <div class="dedup-busy"><Spinner /></div>
  {:else if batchRunning}
    <div class="dedup-transfer">
      <p class="transfer-route">
        <span>{t('catalog.dedupRouteFrom', { count: batch.total })}</span>
        <svg viewBox="0 0 36 16" width="24" height="12" aria-hidden="true">
          <path d="M2 8h29M25 2l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.5" />
        </svg>
        <strong>{t('catalog.dedupRouteTo')}</strong>
      </p>
      <TransferReadout
        phase={t('catalog.dedupPhase')}
        count={t('catalog.transferPhotos', { done: batch.done, total: batch.total })}
        bytesDone={batch.reclaimed_bytes ?? 0}
        totalBytes={runBytes}
        bytesPerSecond={speed}
      />
    </div>
    <footer class="dedup-footer">
      <Button variant="ghost" size="sm" onclick={onclose}>{t('catalog.transferBackground')}</Button>
      <Button variant="secondary" size="sm" onclick={() => libraryDedupPause()}>{t('catalog.dedupPause')}</Button>
    </footer>
  {:else}
    <div class="dedup-scroll">
      {#snippet pairRow(pair)}
        {@const totals = pairTotals(pair)}
        {@const open = expanded.has(pair.key)}
        {@const keep = keptDir(pair)}
        <li class="pair" class:selected={selected.has(pair.key)}>
          <div class="pair-row" use:peekWhenVisible={pair}>
            <Checkbox
              ariaLabel={pair.dirs.join(', ')}
              checked={selected.has(pair.key)}
              disabled={busy}
              onchange={(event) => toggleSelected(pair, event.currentTarget.checked)}
            />
            <span class="peek" aria-hidden="true">
              {#each Array.from({ length: PEEK }, (_, index) => pairAssets(pair, PEEK)[index]) as id, index (index)}
                {@const src = id ? thumbOf(id) : null}
                {#if src}<img {src} alt="" />{:else}<span class:blank={!id}></span>{/if}
              {/each}
            </span>
            {#if pair.sameFolder}
              <div class="cell" title={keep}>
                <strong>{basename(keep)}</strong>
                <span class="work">{t('catalog.dedupOriginalNames')}</span>
              </div>
              <span></span>
              <div class="cell">
                <span class="other">{t('catalog.dedupSameFolder')}</span>
                <span class="work">{t('catalog.dedupRenamedCopies', { count: pair.groups.length })}</span>
              </div>
            {:else}
              <div class="cell" title={keep}>
                <strong>{basename(keep)}</strong>
                <span class="work">{workLine(pair.work[keep])}</span>
              </div>
              <button
                type="button"
                class="swap"
                title={t('catalog.dedupSwap')}
                aria-label={t('catalog.dedupSwap')}
                disabled={busy}
                onclick={() => swap(pair)}
              >
                <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2 5h11l-3-3M14 11H3l3 3" /></svg>
              </button>
              <div class="cell" title={removedDirs(pair).join('\n')}>
                <span class="other">{removedDirs(pair).map((dir) => basename(dir)).join(', ')}</span>
                <span class="work">{removedNote(pair)}</span>
              </div>
            {/if}
            <span class="pair-size">
              <strong>{totals.bytes ? formatBytes(totals.bytes) : t('catalog.dedupCatalogOnly')}</strong>
              <span>{t('catalog.dedupPhotos', { count: pair.groups.length })}</span>
            </span>
            <button
              type="button"
              class="expand"
              class:open
              aria-expanded={open}
              aria-label={t('catalog.dedupShowPhotos')}
              onclick={() => toggleExpanded(pair)}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M6 4l4 4-4 4" /></svg>
            </button>
          </div>
          {#if open}
            <ul class="pair-photos">
              {#each pair.groups as group (group.fingerprint)}
                {@const keeper = keeperOf(group, pair)}
                {@const copy = group.copies.find((entry) => entry.asset_id === keeper) ?? group.copies[0]}
                {@const src = thumbOf(keeper)}
                <li title={group.copies.map((entry) => entry.path).join('\n')}>
                  {#if src}<img {src} alt={basename(copy.path)} />{:else}<span class="thumb-empty"></span>{/if}
                  <span>{basename(copy.path)}</span>
                </li>
              {/each}
            </ul>
          {/if}
        </li>
      {/snippet}

      {#if cleanPairs.length}
        <section>
          <h3 class="section-title">{t('catalog.dedupToClean')}</h3>
          <div class="pair-row columns">
            <Checkbox
              ariaLabel={t('catalog.dedupSelectAll')}
              checked={selected.size > 0 && cleanPairs.every((pair) => selected.has(pair.key))}
              indeterminate={selected.size > 0 && !cleanPairs.every((pair) => selected.has(pair.key))}
              disabled={busy}
              onchange={(event) => toggleAll(event.currentTarget.checked)}
            />
            <span></span>
            <span>{t('catalog.dedupKeep')}</span>
            <span></span>
            <span>{t('catalog.dedupRemoveFrom')}</span>
            <span class="right">{t('catalog.dedupSpace')}</span>
            <span></span>
          </div>
          <ul class="pairs">
            {#each cleanPairs as pair (pair.key)}{@render pairRow(pair)}{/each}
          </ul>
        </section>
      {/if}

      {#if backupPairs.length}
        <section>
          <button type="button" class="fold" aria-expanded={showBackups} onclick={() => (showBackups = !showBackups)}>
            <span>{t('catalog.dedupBackups', { count: backupPairs.length })}</span>
            <svg class:open={showBackups} viewBox="0 0 16 16" aria-hidden="true"><path d="M6 4l4 4-4 4" /></svg>
          </button>
          {#if showBackups}
            <ul class="pairs">
              {#each backupPairs as pair (pair.key)}{@render pairRow(pair)}{/each}
            </ul>
          {/if}
        </section>
      {/if}

      <section class="near">
        <header class="section-head">
          <div class="near-title">
            <h3>{t('catalog.neardupTitle')}</h3>
            <span class="work">
              {#if scanRunning && scan}
                {t('catalog.neardupRunning', { done: scan.done, total: scan.total })}
              {:else if nearGroupCount > 0}
                {t('catalog.neardupStatus', { count: nearGroupCount })}
              {:else if scan?.phase === 'done'}
                {t('catalog.neardupEmpty')}
              {:else}
                {t('catalog.neardupHint')}
              {/if}
            </span>
          </div>
          <Button variant="secondary" size="sm" disabled={busy} onclick={toggleScan}>
            {scanRunning ? t('catalog.dedupPause') : t('catalog.neardupScan')}
          </Button>
        </header>
        {#if nearReport && nearReport.groups.length > 0}
          <div class="near-groups">
            {#each nearReport.groups as group (nearKey(group))}
              <DedupGroupCard
                {group}
                keeper={nearKeeperFor(group)}
                similarity={group.min_cosine}
                disabled={busy}
                onkeeper={(assetId) => (nearKeepers = { ...nearKeepers, [nearKey(group)]: assetId })}
                onmerge={() => (confirmNearGroup = group)}
              />
            {/each}
          </div>
        {/if}
      </section>

      {#if report?.missing_copy_groups > 0 || report?.skipped_offline_groups > 0}
        <div class="notes">
          {#if report.missing_copy_groups > 0}
            <p class="note">
              <AlertMark size={13} />
              <span>{t('catalog.dedupMissingCopies', { count: report.missing_copy_groups })}</span>
              <Button variant="ghost" size="sm" onclick={reviewMissing}>{t('catalog.dedupReviewMissing')}</Button>
            </p>
          {/if}
          {#if report.skipped_offline_groups > 0}
            <p class="note">
              <AlertMark size={13} />
              <span>{t('catalog.dedupOffline', { count: report.skipped_offline_groups })}</span>
              <Button variant="ghost" size="sm" disabled={busy} onclick={refresh}>{t('catalog.dedupRescan')}</Button>
            </p>
          {/if}
        </div>
      {/if}
    </div>

    {#if selectedPairs.length}
      <footer class="dedup-footer">
        <span class="detail">
          {t('catalog.dedupSelectionFolders', { count: selectedPairs.length, photos: selectedTotals.photos })}{#if selectedTotals.bytes},
            <strong>{t('catalog.dedupFrees', { size: formatBytes(selectedTotals.bytes) })}</strong>{/if}
        </span>
        <Button variant="danger" size="sm" disabled={merging} onclick={() => (confirmPairs = true)}>
          {selectedTotals.bytes ? t('catalog.dedupMoveToTrash') : t('catalog.dedupCleanCatalog')}
        </Button>
      </footer>
    {/if}
  {/if}

  <!-- The confirmations live inside the portaled dialog: rendered where
       the review was opened, they would sit under it. -->
  <Modal
    open={confirmPairs}
    kicker={t('catalog.dedupConfirmKicker')}
    title={t('catalog.dedupConfirmTitle')}
    message={confirmMessage()}
    confirmLabel={selectedTotals.bytes ? t('catalog.dedupMoveToTrash') : t('catalog.dedupCleanCatalog')}
    cancelLabel={t('catalog.dedupConfirmCancel')}
    onconfirm={mergePairs}
    oncancel={() => (confirmPairs = false)}
  />

  {#if confirmNearGroup}
    <Modal
      kicker={t('catalog.dedupConfirmKicker')}
      title={t('catalog.neardupConfirmTitle')}
      message={nearConfirmMessage(confirmNearGroup)}
      confirmLabel={t('catalog.dedupConfirmAction', { files: confirmNearGroup.copies.length - 1 })}
      cancelLabel={t('catalog.dedupConfirmCancel')}
      onconfirm={() => mergeNearGroup(confirmNearGroup)}
      oncancel={() => (confirmNearGroup = null)}
    />
  {/if}
</ModalShell>

<style>
  :global(.dedup-overlay) {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 2);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.dedup-modal) {
    display: flex;
    flex-direction: column;
    /* Wide enough for two folder names a column, no wider: empty room
       pulls apart what is read together. */
    width: min(calc(var(--space-xl) * 22), 100%);
    max-height: 85vh;
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
    font-family: var(--mono);
  }

  h2,
  h3,
  p {
    margin: 0;
  }

  .dedup-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-md) var(--space-sm) var(--space-sm) var(--space-md);
    border-bottom: 1px solid var(--border);
  }

  .dedup-heading {
    display: grid;
    gap: var(--space-2xs);
    min-width: 0;
  }

  h2 {
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  .hero {
    color: var(--text-muted);
    font: 600 var(--fs-sm) / 1.2 var(--mono);
  }

  .hero strong {
    color: var(--text-bright);
    font: 700 var(--fs-xl) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .detail {
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.4 var(--mono);
  }

  .dedup-error {
    padding: var(--space-xs) var(--space-md);
    color: var(--error);
    font-size: var(--fs-xs);
  }

  .dedup-busy {
    display: grid;
    place-items: center;
    padding: var(--space-lg);
  }

  .dedup-scroll {
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    min-height: 0;
    padding: var(--space-sm) var(--space-md) var(--space-md);
    overflow-y: auto;
  }

  .section-head {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    padding: 0 var(--space-xs) var(--space-xs);
  }

  h3 {
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
  }

  .pairs {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .pair {
    border-radius: var(--radius);
  }

  .pair:hover {
    background: var(--surface-hover);
  }

  .pair.selected {
    background: var(--primary-bg);
  }

  /* One template for every row and the column heads: the columns line up
     and nothing shifts when a pair is swapped. */
  .pair-row {
    display: grid;
    grid-template-columns:
      auto calc(var(--space-lg) * 3 + var(--space-3xs) * 2) minmax(0, 1fr) var(--space-xl)
      minmax(0, 1fr) calc(var(--space-xl) * 3) var(--space-md);
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-xs);
  }

  .columns {
    padding-top: 0;
    padding-bottom: var(--space-2xs);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  .columns .right {
    text-align: right;
  }

  .section-title {
    padding: 0 var(--space-xs) var(--space-sm);
  }

  .peek {
    display: flex;
    gap: var(--space-3xs);
  }

  .peek img,
  .peek span {
    flex: none;
    width: var(--space-lg);
    height: var(--space-lg);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    object-fit: cover;
  }

  .peek span.blank {
    background: none;
  }

  .cell {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .cell > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cell strong {
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1.3 var(--mono);
  }

  .other {
    color: var(--text);
    font: 500 var(--fs-xs) / 1.3 var(--mono);
  }

  .work {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.3 var(--mono);
    /* An empty line keeps its height: rows stay the same size. */
    min-height: 1lh;
  }

  .swap {
    display: grid;
    place-items: center;
    justify-self: center;
    width: var(--space-xl);
    height: var(--space-xl);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: none;
    color: var(--text-muted);
    cursor: pointer;
  }

  .swap:hover:not(:disabled) {
    border-color: var(--primary-border);
    background: var(--primary-bg);
    color: var(--primary);
  }

  .expand {
    display: inline-grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-muted);
    cursor: pointer;
  }

  .expand:hover {
    color: var(--primary);
  }

  .swap svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
  }

  .expand svg,
  .fold svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    transition: transform var(--dur-base) var(--ease-in-out);
  }

  .expand.open svg,
  .fold svg.open {
    transform: rotate(90deg);
  }

  .pair-size {
    display: grid;
    justify-items: end;
    gap: var(--space-3xs);
    white-space: nowrap;
  }

  .pair-size strong {
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1.3 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .pair-size span {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.3 var(--mono);
  }

  .pair-photos {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 3), 1fr));
    gap: var(--space-xs);
    max-height: calc(var(--space-xl) * 12);
    margin: 0;
    padding: var(--space-2xs) var(--space-xs) var(--space-sm) var(--space-2xl);
    overflow-y: auto;
    list-style: none;
  }

  .pair-photos li {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .pair-photos img,
  .thumb-empty {
    width: 100%;
    aspect-ratio: 1;
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    object-fit: cover;
  }

  .pair-photos span:last-child {
    overflow: hidden;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fold {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: 0 var(--space-xs);
    border: 0;
    background: none;
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
    cursor: pointer;
  }

  .fold:hover {
    color: var(--text-bright);
  }

  .near {
    display: grid;
    gap: var(--space-xs);
    padding-top: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  .near .section-head {
    justify-content: space-between;
  }

  .near-title {
    display: grid;
    gap: var(--space-3xs);
  }

  .near-groups {
    display: grid;
    gap: var(--space-sm);
  }

  .notes {
    display: grid;
    gap: var(--space-2xs);
  }

  .note {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .note :global(svg) {
    flex: none;
    color: var(--warning);
  }

  .note span {
    flex: 1;
    min-width: 0;
  }

  :global(.dedup-modal.transferring) {
    width: min(calc(var(--space-xl) * 16), 100%);
  }

  .dedup-transfer {
    display: grid;
    gap: var(--space-md);
    padding: var(--space-lg) var(--space-md);
  }

  .transfer-route {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    min-width: 0;
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
  }

  .transfer-route strong {
    color: var(--text-bright);
  }

  .dedup-footer strong {
    color: var(--text-bright);
  }

  .dedup-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-xs) var(--space-sm) var(--space-xs) var(--space-md);
    border-top: 1px solid var(--border);
  }
</style>
