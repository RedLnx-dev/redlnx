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
  import CloseButton from '../atoms/CloseButton.svelte';
  import ModalShell from '../molecules/ModalShell.svelte';
  import OnboardingConsentStep from '../molecules/OnboardingConsentStep.svelte';
  import OnboardingIdentityStep from '../molecules/OnboardingIdentityStep.svelte';
  import OnboardingImportStep from '../molecules/OnboardingImportStep.svelte';
  import OnboardingStepRail from '../molecules/OnboardingStepRail.svelte';
  import OnboardingTasteStep from '../molecules/OnboardingTasteStep.svelte';
  import {
    catalogImport,
    closeCatalogSetup,
    openCatalogSetup,
    runScopedCatalogImport,
  } from '../lib/library/catalog-import.svelte.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import LrcatImportSetup from '../molecules/LrcatImportSetup.svelte';
  import {
    DEFAULT_CATALOG_NAME,
    catalogFolder,
    createCatalog,
    loadCatalogStatus,
    pickFolder,
    placementNotes,
    placementOf,
  } from '../lib/catalog-folder.svelte.js';
  import { holdRuntimeRestart, releaseRuntimeRestart, resumeGpuPreparation } from '../lib/system-check.svelte.js';
  import OnboardingCatalogStep from '../molecules/OnboardingCatalogStep.svelte';
  import OnboardingCardImport from '../molecules/OnboardingCardImport.svelte';
  import OnboardingSetupStep from '../molecules/OnboardingSetupStep.svelte';
  import OnboardingWelcomeStep from '../molecules/OnboardingWelcomeStep.svelte';
  import {
    core,
    invoke,
    listen,
    t,
    createEmptyWizardState,
    mergeSavedProfile,
    userProfileStatus,
    loadUserProfile,
    completeWizard,
    selectCatalogFile,
    selectFolders,
    addFoldersInPlace,
    pickStyleImportFiles,
    importStyleFiles,
    showToast,
    ONBOARDING_OPEN_EVENT,
  } from '../lib/onboarding-bridge.js';
  import {
    IDENTITY_PATHS,
    TASTE_COUNTS,
    applyTasteAnswers,
    normalizeOnboardingProfile,
    tasteQuestionAt,
    tastePhotoAt,
  } from '../lib/onboarding-v2.js';

  let lang = $state(document.documentElement.lang || 'en');
  $effect(() => {
    const observer = new MutationObserver(() => (lang = document.documentElement.lang || 'en'));
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['lang'] });
    return () => observer.disconnect();
  });
  const tr = (key, params) => {
    void lang;
    return t(key, params);
  };

  let open = $state(false);
  let saving = $state(false);
  let profile = $state(normalizeOnboardingProfile(createEmptyWizardState().profile));
  let current = $state('welcome');
  let routeError = $state('');
  let saveError = $state('');
  let tasteIndex = $state(0);
  let tasteCount = $state(TASTE_COUNTS[TASTE_COUNTS.length - 1]);
  let tasteAnswers = $state([]);
  let tasteBase = $state({});
  let importBusy = $state('');
  const catalogImporting = $derived(
    Boolean(catalogImport.progress) && !catalogImport.progress?.error,
  );
  // The setup step gates the rest: the wizard cannot be skipped or closed
  // before it is resolved, installed or declined in so many words.
  let setupStep = $state(null);
  let setupResolved = $state(false);
  let setupInstalling = $state(false);
  let setupReading = $state(true);
  let setupSummary = $state('');
  const setupGate = $derived(!setupResolved && (current === 'welcome' || current === 'setup'));
  // The setup takes the whole window: the rail folds away while it runs.
  const takeover = $derived(current === 'setup');
  let presetOutcomes = $state([]);
  let catalogResult = $state('');
  let importError = $state('');
  let photosAdded = $state(null);
  let folderProgress = $state(null);

  const identity = $derived(profile.onboarding.identityPath);
  const consents = $derived(profile.onboarding.ingestConsents);
  const identityOptions = $derived(
    IDENTITY_PATHS.map((option) => ({
      ...option,
      title: tr(option.titleKey),
      body: tr(option.bodyKey),
      notes: option.noteKeys.map((key) => tr(key)),
    })),
  );
  const tasteQuestion = $derived.by(() => {
    const question = tasteQuestionAt(tasteIndex);
    return {
      ...question,
      title: tr(question.titleKey),
      choices: question.choices.map((choice) => ({
        ...choice,
        title: tr(choice.titleKey),
        body: tr(choice.bodyKey),
        photo: tastePhotoAt(tasteIndex, choice.id),
      })),
    };
  });
  // Photos and imports land in a catalog: the second step makes it, and every
  // step after it needs it.
  const needsCatalog = $derived(Boolean(catalogFolder.status && !catalogFolder.status.path));
  const catalogMissing = $derived(catalogFolder.status?.missing ?? '');
  let catalogName = $state(DEFAULT_CATALOG_NAME);
  let catalogParent = $state('');
  let catalogBusy = $state(false);
  // The catalog folder picked or dropped whose placement carries a risk:
  // shown inline in the step, opened only on "Open anyway" unless refused.
  let riskyCatalog = $state('');
  let riskyRefused = $state(false);
  // The import step can switch inline to card import; a card inserted while
  // the setup is open is taken there as its source.
  let cardImport = $state(false);
  let cardSource = $state('');
  let insertedCard = $state('');
  // Import adds the import step before "Your look"; every user sets their look.
  const steps = $derived([
    { id: 'welcome', title: tr('wizard.welcomeTitle') },
    { id: 'setup', title: tr('wizard.setupTitle') },
    { id: 'catalog', title: tr(catalogMissing ? 'settings.catalogNotFound' : 'wizard.catalogTitle') },
    { id: 'identity', title: tr('wizard.identityTitle') },
    ...(identity === 'import' ? [{ id: 'import', title: tr('wizard.importTitle') }] : []),
    { id: 'taste', title: tr('wizard.tasteTitle') },
    { id: 'consent', title: tr('wizard.consentTitle') },
  ]);
  const stepIndex = $derived(Math.max(0, steps.findIndex((step) => step.id === current)));
  const lastStep = $derived(stepIndex === steps.length - 1);

  async function hydrate() {
    let fresh = normalizeOnboardingProfile(createEmptyWizardState().profile);
    try {
      const saved = await loadUserProfile();
      if (saved && typeof saved === 'object' && (saved.createdAt || saved.wizardCompleted || saved.wizardSkipped)) {
        mergeSavedProfile(fresh, saved);
        fresh = normalizeOnboardingProfile({ ...fresh, onboarding: saved.onboarding });
      }
    } catch (_) {
      void 0;
    }
    profile = fresh;
    current = 'welcome';
    routeError = '';
    saveError = '';
    tasteIndex = 0;
    tasteCount = TASTE_COUNTS[TASTE_COUNTS.length - 1];
    tasteAnswers = [];
    tasteBase = fresh.editingPreferences;
    importBusy = '';
    presetOutcomes = [];
    catalogResult = '';
    importError = '';
    photosAdded = null;
    folderProgress = null;
    cardImport = false;
    cardSource = '';
  }

  // Opening or making a catalog restarts the app on it: the onboarding picks
  // up at the step after the catalog, keeping the Step 2 consent choices.
  const RESUME_KEY = 'redlnx.onboarding.resume';
  const RESUME_CONSENTS_KEY = 'redlnx.onboarding.consents';

  function rememberResume() {
    try {
      localStorage.setItem(RESUME_KEY, 'identity');
      localStorage.setItem(RESUME_CONSENTS_KEY, JSON.stringify(profile.onboarding.ingestConsents));
    } catch (_) {
      void 0;
    }
  }

  function takeResume() {
    try {
      const step = localStorage.getItem(RESUME_KEY);
      const rawConsents = localStorage.getItem(RESUME_CONSENTS_KEY);
      localStorage.removeItem(RESUME_KEY);
      localStorage.removeItem(RESUME_CONSENTS_KEY);
      const savedConsents = rawConsents ? JSON.parse(rawConsents) : null;
      return { step, consents: savedConsents };
    } catch (_) {
      return { step: null, consents: null };
    }
  }

  async function show() {
    catalogFolder.onboarding = true;
    holdRuntimeRestart();
    await hydrate();
    await loadCatalogStatus().catch(() => null);
    catalogName = DEFAULT_CATALOG_NAME;
    catalogParent = catalogFolder.status?.defaultParent ?? '';
    catalogBusy = false;
    riskyCatalog = '';
    riskyRefused = false;
    const resume = takeResume();
    if (resume.consents && typeof resume.consents === 'object') {
      profile = {
        ...profile,
        onboarding: {
          ...profile.onboarding,
          ingestConsents: { ...profile.onboarding.ingestConsents, ...resume.consents },
        },
      };
    }
    if (resume.step && catalogFolder.status?.path) current = resume.step;
    resumeGpuPreparation();
    open = true;
  }

  function close() {
    open = false;
    catalogFolder.onboarding = false;
    releaseRuntimeRestart();
  }

  // Inspect a picked or dropped .redlnxcatalog folder: a risky placement waits
  // inline for "Open anyway"; a refused network share cannot be opened.
  async function inspectExistingCatalog(path) {
    if (!path) return;
    routeError = '';
    riskyCatalog = '';
    riskyRefused = false;
    const notes = placementNotes(await placementOf(path));
    if (notes.length) {
      riskyCatalog = path;
      riskyRefused = notes.some((note) => note.key === 'settings.catalogPlaceNetwork');
      return;
    }
    await openStepCatalogAt(path);
  }

  async function openStepCatalog() {
    const path = await pickFolder();
    if (path) await inspectExistingCatalog(path);
  }

  async function openStepCatalogAt(path) {
    if (catalogBusy) return;
    catalogBusy = true;
    routeError = '';
    rememberResume();
    try {
      await invoke('catalog_open', { path });
    } catch (error) {
      takeResume();
      routeError = String(error);
      catalogBusy = false;
    }
  }

  async function chooseCatalogParent() {
    const picked = await pickFolder(catalogParent || null);
    if (picked) catalogParent = picked;
  }

  // Next on the catalog step makes it; the app restarts on it.
  async function createStepCatalog() {
    if (catalogBusy) return;
    if (!catalogName.trim() || !catalogParent) {
      routeError = tr('wizard.catalogRequired');
      return;
    }
    catalogBusy = true;
    routeError = '';
    rememberResume();
    try {
      await createCatalog(catalogParent, catalogName.trim());
    } catch (error) {
      takeResume();
      routeError = String(error);
      catalogBusy = false;
    }
  }

  onMount(() => {
    const onOpen = () => void show();
    const onMedia = (event) => {
      if (open && !cardImport) insertedCard = event.detail?.mountPath || event.detail?.paths?.[0] || '';
    };
    window.addEventListener(ONBOARDING_OPEN_EVENT, onOpen);
    window.addEventListener('redlnx:media-inserted', onMedia);
    void userProfileStatus()
      .then((status) => {
        if (status?.needed) return show();
        if (status?.wizardCompleted) {
          return loadUserProfile()
            .then((saved) => {
              if (saved) core.state.userProfile = saved;
            })
            .catch(() => {});
        }
      })
      .catch(() => {});
    return () => {
      window.removeEventListener(ONBOARDING_OPEN_EVENT, onOpen);
      window.removeEventListener('redlnx:media-inserted', onMedia);
    };
  });

  $effect(() => {
    if (current !== 'import' || !insertedCard || cardImport) return;
    cardSource = insertedCard;
    insertedCard = '';
    cardImport = true;
  });

  function selectIdentity(value) {
    profile = {
      ...profile,
      onboarding: { ...profile.onboarding, identityPath: value },
    };
    routeError = '';
  }

  function setConsent(key, value) {
    profile = {
      ...profile,
      onboarding: {
        ...profile.onboarding,
        ingestConsents: { ...profile.onboarding.ingestConsents, [key]: value },
      },
    };
  }

  function applyTaste(answers) {
    tasteAnswers = answers;
    profile = applyTasteAnswers({ ...profile, editingPreferences: tasteBase }, answers);
  }

  function selectTaste(value) {
    const answers = [...tasteAnswers];
    answers[tasteIndex] = value;
    applyTaste(answers);
    routeError = '';
  }

  function setTasteCount(count) {
    tasteCount = count;
    tasteIndex = Math.min(tasteIndex, count - 1);
    applyTaste(tasteAnswers.slice(0, count));
  }

  function goTo(id) {
    const order = (stepId) => steps.findIndex((step) => step.id === stepId);
    if (needsCatalog && order(id) > order('catalog')) {
      current = 'catalog';
      routeError = tr('wizard.catalogRequired');
      return;
    }
    if (id !== 'import') {
      cardImport = false;
      cardSource = '';
      if (!catalogImporting) closeCatalogSetup();
    }
    current = id;
    routeError = '';
  }

  function next() {
    if (current === 'catalog' && needsCatalog) {
      void createStepCatalog();
      return;
    }
    if (current === 'identity' && !identity) {
      routeError = tr('wizard.identityRequired');
      return;
    }
    if (current === 'taste') {
      if (!tasteAnswers[tasteIndex]) {
        routeError = tr('wizard.tasteRequired');
        return;
      }
      if (tasteIndex < tasteCount - 1) {
        tasteIndex += 1;
        routeError = '';
        return;
      }
    }
    goTo(steps[stepIndex + 1].id);
  }

  function back() {
    if (current === 'taste' && tasteIndex > 0) {
      tasteIndex -= 1;
      routeError = '';
      return;
    }
    goTo(steps[stepIndex - 1].id);
  }

  async function importPresetPaths(paths) {
    if (importBusy || !paths?.length) return;
    importError = '';
    importBusy = 'presets';
    try {
      presetOutcomes = await importStyleFiles(paths);
    } catch (error) {
      importError = String(error);
    } finally {
      importBusy = '';
    }
  }

  async function importPresets() {
    if (importBusy) return;
    importError = '';
    const paths = await pickStyleImportFiles();
    if (paths?.length) await importPresetPaths(paths);
  }

  // The same setup as the Import, inside this step: which folders and
  // collections, into the whole catalog or as a workspace of its own.
  async function importCatalogPath(path) {
    if (importBusy || !path) return;
    importError = '';
    if (catalogImport.progress?.error) catalogImport.progress = null;
    await openCatalogSetup(path);
  }

  async function importCatalog() {
    if (importBusy) return;
    importError = '';
    const path = await selectCatalogFile();
    if (path) await importCatalogPath(path);
  }

  $effect(() => {
    if (catalogImport.report?.succeeded) catalogResult = tr('wizard.catalogImported');
    if (catalogImport.progress?.error) importError = catalogImport.progress.error;
  });

  // Folders are taken in where they are; nothing is copied.
  async function addFolderPaths(paths) {
    if (importBusy || !paths?.length) return;
    importError = '';
    if (catalogImport.progress?.error) catalogImport.progress = null;
    importBusy = 'folders';
    folderProgress = null;
    const unlisten = await listen('library-ingress-progress', (event) => {
      folderProgress = event?.payload ?? null;
    }).catch(() => null);
    try {
      const report = await addFoldersInPlace(paths);
      photosAdded = (photosAdded ?? 0) + (report?.added ?? 0);
      bumpLibraryData();
    } catch (error) {
      importError = String(error);
    } finally {
      unlisten?.();
      folderProgress = null;
      importBusy = '';
    }
  }

  async function addFolders() {
    if (importBusy) return;
    importError = '';
    const paths = await selectFolders();
    if (paths?.length) await addFolderPaths(paths);
  }

  // A setup completed before, reopened from the tutorial, stays completed.
  async function skip() {
    if (saving) return;
    saving = true;
    saveError = '';
    try {
      const done = await completeWizard(true, null);
      close();
      if (!done.profile.wizardCompleted) showToast(tr('wizard.toastSkipped'), 'info');
    } catch (error) {
      saveError = tr('wizard.toastSkipFailed', { error });
    } finally {
      saving = false;
    }
  }

  // Once the profile is saved the setup closes; analysis choices the catalog
  // did not take are said apart.
  async function finish() {
    if (saving) return;
    saving = true;
    saveError = '';
    try {
      const done = await completeWizard(false, profile);
      core.state.userProfile = done.profile;
      close();
      showToast(tr('wizard.toastSaved'), 'success');
      if (done.consentError) showToast(tr('wizard.toastConsentFailed', { error: done.consentError }), 'error', { persistent: true });
    } catch (error) {
      saveError = tr('wizard.toastSaveFailed', { error });
    } finally {
      saving = false;
    }
  }
</script>

<ModalShell
  {open}
  overlayClass={takeover ? 'ob-overlay ob-takeover' : 'ob-overlay'}
  dialogClass={takeover ? 'ob-modal ob-takeover' : 'ob-modal'}
  labelledby="ob-step-title"
  onclose={skip}
  closeOnBackdrop={false}
  closeOnEscape={false}
>
  <OnboardingStepRail {steps} current={stepIndex} ongo={goTo} />

  <section class="ob-main">
    {#if takeover}
      <header class="ob-takeover-head">
        <Button variant="ghost" size="sm" disabled={saving} onclick={back}>{tr('wizard.back')}</Button>
        <h2 id="ob-step-title" class="ob-sr-only">{steps[stepIndex].title}</h2>
      </header>
    {:else}
      <header class="ob-head">
        <h2 id="ob-step-title">{steps[stepIndex].title}</h2>
        {#if !setupGate}<CloseButton label={tr('wizard.skip')} disabled={saving} onclick={skip} />{/if}
      </header>
    {/if}

    <div class="ob-body">
      {#if current === 'welcome'}
        <OnboardingWelcomeStep {tr} />
      {:else if current === 'setup'}
        <OnboardingSetupStep
          bind:this={setupStep}
          bind:resolved={setupResolved}
          bind:installing={setupInstalling}
          bind:reading={setupReading}
          bind:summary={setupSummary}
          {tr}
          {consents}
          onconsent={setConsent}
        />
      {:else if current === 'catalog'}
        <OnboardingCatalogStep
          {tr}
          {needsCatalog}
          activeName={catalogFolder.status?.name ?? ''}
          activePath={catalogFolder.status?.path ?? ''}
          missing={catalogMissing}
          bind:name={catalogName}
          parent={catalogParent}
          busy={catalogBusy}
          {riskyCatalog}
          {riskyRefused}
          onchooseparent={chooseCatalogParent}
          onpickexisting={openStepCatalog}
          ondropexisting={inspectExistingCatalog}
          onopenrisky={openStepCatalogAt}
          onclearrisky={() => { riskyCatalog = ''; riskyRefused = false; }}
        />
      {:else if current === 'identity'}
        <OnboardingIdentityStep
          options={identityOptions}
          selected={identity}
          onselect={(value) => {
            selectIdentity(value);
            next();
          }}
        />
      {:else if current === 'import' && catalogImport.manifest}
        <div class="ob-subview">
          <p class="ob-lead">{catalogImport.manifest.label}</p>
          <LrcatImportSetup
            manifest={catalogImport.manifest}
            busy={Boolean(catalogImport.progress) && !catalogImport.progress?.error}
            stage={catalogImport.progress?.stage ?? null}
            error={catalogImport.progress?.error ?? ''}
            oncancel={closeCatalogSetup}
            onimport={runScopedCatalogImport}
          />
        </div>
      {:else if current === 'import' && cardImport}
        <div class="ob-subview">
          <OnboardingCardImport {tr} source={cardSource} oncancel={() => { cardImport = false; cardSource = ''; }} />
        </div>
      {:else if current === 'import'}
        <OnboardingImportStep
          {tr}
          busy={importBusy}
          catalogBusy={Boolean(catalogImport.progress) && !catalogImport.progress?.error}
          {folderProgress}
          added={photosAdded}
          outcomes={presetOutcomes}
          {catalogResult}
          error={importError}
          onfolders={addFolders}
          ondropfolders={addFolderPaths}
          oncatalog={importCatalog}
          ondropcatalog={importCatalogPath}
          onpresets={importPresets}
          ondroppresets={importPresetPaths}
          oncard={() => (cardImport = true)}
        />
      {:else if current === 'taste'}
        <OnboardingTasteStep
          {tr}
          question={tasteQuestion}
          selected={tasteAnswers[tasteIndex] || ''}
          index={tasteIndex}
          total={tasteCount}
          counts={TASTE_COUNTS}
          onselect={(value) => {
            selectTaste(value);
            next();
          }}
          oncount={setTasteCount}
        />
      {:else if current === 'consent'}
        <OnboardingConsentStep
          {tr}
          {consents}
          editingPreferences={profile.editingPreferences}
          answeredCount={tasteAnswers.filter(Boolean).length}
          onchange={setConsent}
        />
      {/if}
    </div>

    {#if !(current === 'setup' && setupReading)}
    <footer class="ob-foot">
      {#if current === 'setup' && !setupResolved}
        <button type="button" class="ob-without" disabled={setupInstalling} onclick={() => setupStep?.continueWithout()}>{tr('wizard.setupWithout')}</button>
      {:else if !setupGate}
        <Button variant="ghost" size="sm" disabled={saving} onclick={skip}>{tr('wizard.skip')}</Button>
      {/if}
      {#if routeError || saveError}
        <p class="ob-error" role="alert">{routeError || saveError}</p>
      {:else}
        <span class="ob-spacer"></span>
      {/if}
      {#if stepIndex > 0 && !takeover}
        <Button variant="secondary" size="sm" disabled={saving} onclick={back}>{tr('wizard.back')}</Button>
      {/if}
      {#if lastStep}
        <span class="ob-install-cta">
          <Button variant="primary" size="md" disabled={saving} onclick={finish}>
            {tr('wizard.finish')}
          </Button>
        </span>
      {:else if current === 'setup' && !setupResolved}
        {#if setupSummary && !setupInstalling}<span class="ob-summary">{setupSummary}</span>{/if}
        <span class="ob-install-cta">
          <Button variant="primary" size="md" disabled={setupInstalling} onclick={() => setupStep?.start()}>
            {setupInstalling ? tr('wizard.setupInstalling') : tr('wizard.setupInstall')}
          </Button>
        </span>
      {:else if current === 'catalog' && needsCatalog}
        <span class="ob-install-cta">
          <Button variant="primary" size="md" disabled={saving || catalogBusy} onclick={next}>
            {catalogBusy ? tr('wizard.catalogRestarting') : tr('wizard.catalogCreateRestart')}
          </Button>
        </span>
      {:else if !(current === 'identity' && !identity) && !(current === 'taste' && !tasteAnswers[tasteIndex])}
        <Button variant="primary" size="sm" disabled={saving || catalogBusy || setupInstalling || Boolean(importBusy) || catalogImporting} onclick={next}>
          {tr('wizard.next')}
        </Button>
      {/if}
    </footer>
    {/if}
  </section>
</ModalShell>

<style>
  :global(.ob-overlay) {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 1);
    display: grid;
    padding: var(--space-md);
    place-items: center;
    background: var(--modal-scrim);
    transition: padding var(--dur-morph) var(--ease-morph);
  }
  :global(.ob-modal) {
    display: grid;
    width: min(calc(var(--space-xl) * 64), calc(100vw - var(--space-xl)));
    height: min(calc(var(--space-xl) * 38), calc(100vh - var(--space-xl)));
    grid-template-columns: calc(var(--space-xl) * 8) minmax(0, 1fr);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
    color: var(--text);
    overflow: hidden;
    transition:
      width var(--dur-morph) var(--ease-morph),
      height var(--dur-morph) var(--ease-morph),
      grid-template-columns var(--dur-morph) var(--ease-morph),
      border-radius var(--dur-morph) var(--ease-morph);
  }
  :global(.ob-overlay.ob-takeover) {
    padding: 0;
  }
  :global(.ob-modal.ob-takeover) {
    width: 100vw;
    height: 100vh;
    grid-template-columns: 0 minmax(0, 1fr);
    border-color: transparent;
    border-radius: 0;
  }
  :global(.ob-modal.ob-takeover) > :global(.rail) {
    overflow: hidden;
    opacity: 0;
    pointer-events: none;
  }
  :global(.ob-modal.ob-takeover) .ob-foot {
    gap: var(--space-md);
    padding: var(--space-md) var(--space-xl);
  }
  .ob-takeover-head {
    display: flex;
    align-items: center;
    padding: var(--space-md) var(--space-xl) 0;
  }
  .ob-sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    padding: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  :global(.ob-modal:focus) {
    outline: none;
  }
  .ob-main {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    min-width: 0;
    min-height: 0;
  }
  .ob-head,
  .ob-foot {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-sm) var(--space-md);
  }
  .ob-head {
    justify-content: space-between;
    border-bottom: 1px solid var(--border);
  }
  h2 {
    margin: 0;
    color: var(--text-bright);
    font: 400 var(--fs-lg) / 1.2 var(--sans);
  }
  .ob-body {
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-md);
  }
  .ob-foot {
    border-top: 1px solid var(--border);
  }
  .ob-subview {
    box-sizing: border-box;
    width: min(100%, 64rem);
    margin: 0 auto;
    padding: var(--space-md);
  }
  .ob-lead {
    max-width: 70ch;
    margin: 0 0 var(--space-md);
    color: var(--text-muted);
    font: var(--fs-sm) / 1.6 var(--mono);
  }
  .ob-error {
    flex: 1;
    margin: 0;
    color: var(--error);
    font: var(--fs-xs) / 1.4 var(--mono);
    text-align: right;
  }
  .ob-without {
    padding: var(--space-xs) var(--space-md);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    opacity: 0.7;
    cursor: pointer;
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  .ob-without:hover:not(:disabled) {
    opacity: 1;
  }
  .ob-without:disabled {
    cursor: default;
    opacity: 0.35;
  }
  .ob-summary {
    color: var(--text);
    font: var(--fs-xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .ob-install-cta :global(.kit-btn.primary) {
    --kit-fill: var(--primary-bg);
    padding: var(--space-sm) var(--space-lg);
    border: 1px solid var(--primary-border);
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }
  .ob-install-cta :global(.kit-btn.primary .kit-corners) {
    --corner: var(--space-xs);
  }
  .ob-install-cta :global(.kit-btn.primary .kit-corners::before),
  .ob-install-cta :global(.kit-btn.primary .kit-corners::after) {
    border-color: var(--primary);
  }
  .ob-install-cta :global(.kit-btn.primary:not(:disabled):hover) {
    --kit-fill: var(--primary-bg);
    border-color: var(--primary);
    color: var(--text-bright);
  }
  .ob-spacer {
    flex: 1;
  }
  @media (max-width: 48rem) {
    :global(.ob-modal) {
      grid-template-columns: minmax(0, 1fr);
    }
    :global(.ob-modal) > :global(.rail) {
      display: none;
    }
  }
</style>
