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
  import { coreStore, invoke, t, getLanguage } from '../lib/liberation-bridge.js';
  import { uiMotionEnabled } from '../motion-preference.js';
  import Button from '../atoms/Button.svelte';
  import FieldGroup from '../atoms/FieldGroup.svelte';
  import Input from '../atoms/Input.svelte';
  import Icon from '../atoms/LiberationIcon.svelte';
  import ModalShell from '../molecules/ModalShell.svelte';
  import Hero from '../molecules/LiberationHero.svelte';
  import Privacy from '../molecules/LiberationPrivacy.svelte';
  import Support from '../molecules/LiberationSupport.svelte';

  let lang = $state(getLanguage());
  let motion = $state(false);
  let summary = $state(null), status = $state(null), profile = $state(null);
  let busy = $state(false), failed = $state(false), openError = $state(false), detailsOpen = $state(false), paceError = $state(false);
  let request = 0;
  const active = $derived($coreStore.currentSection === 'liberation');
  const savedProfile = $derived($coreStore.userProfile);
  const tr = (key, params) => { void lang; return t(`liberation.page.${key}`, params); };
  const format = (value, digits = 1) => new Intl.NumberFormat(lang, { maximumFractionDigits: digits }).format(value);
  const currency = value => new Intl.NumberFormat(lang, { style: 'currency', currency: 'EUR' }).format(value);
  const duration = seconds => seconds < 60 ? `${format(seconds, 0)} ${t('liberation.unitSec')}` : seconds < 3600 ? `${format(seconds / 60, 0)} ${t('liberation.unitMin')}` : `${format(seconds / 3600)} ${t('liberation.unitHour')}`;
  async function loadAll() {
    const id = ++request;
    busy = true;
    try {
      const [s, st, p] = await Promise.all([invoke('get_liberation_summary'), invoke('user_profile_status'), invoke('load_user_profile')]);
      if (id !== request) return;
      summary = s; status = st; profile = p; failed = false;
    } catch (_) { if (id === request) failed = true; }
    finally { if (id === request) busy = false; }
  }
  $effect(() => { void savedProfile; if (active) void loadAll(); });
  onMount(() => {
    const sync = () => { lang = getLanguage(); motion = uiMotionEnabled(); };
    const observer = new MutationObserver(sync);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['lang', 'data-motion'] });
    sync();
    return () => { request++; observer.disconnect(); };
  });
  // Read again right before the write: a finished batch rewrites the profile.
  async function savePace(key, input) {
    paceError = false;
    const value = Math.round(Number(input));
    try {
      const fresh = await invoke('load_user_profile');
      fresh.workload = { ...fresh.workload, [key]: value > 0 ? value : null };
      await invoke('save_user_profile', { profile: fresh });
      await loadAll();
    } catch (_) { paceError = true; }
  }
  async function openProfile() {
    openError = false;
    try { await invoke('open_path', { path: status.profilePath || status.profile_path }); }
    catch (_) { openError = true; }
  }
  const view = $derived.by(() => {
    void lang;
    const s = summary;
    const seconds = Math.max(0, Number(s?.secondsSaved) || 0);
    const manual = Math.max(0, Number(s?.manualSecondsEstimate) || 0);
    const runtime = Math.max(0, Number(s?.redlnxSeconds) || 0);
    const divisor = seconds >= 86400 ? 86400 : seconds >= 3600 ? 3600 : seconds >= 60 ? 60 : 1;
    const units = { 86400: t('home.liberationDays'), 3600: t('liberation.unitHour'), 60: t('liberation.unitMin'), 1: t('liberation.unitSec') };
    const date = profile?.liberationCounters?.firstProcessedAt;
    const parsedDate = date ? new Date(date) : null;
    const rate = Number(s?.manualSecondsPerPhoto) || 0;
    const explicitBaseline = profile?.workload?.photosPerSession > 0 && profile?.workload?.minutesPerSession > 0;
    return { seconds, manual, runtime, rate, photos: Number(s?.photosProcessedTotal) || 0,
      value: seconds / divisor, precision: divisor === 86400 ? 2 : divisor === 3600 ? 1 : 0, unit: units[divisor],
      date: parsedDate && Number.isFinite(parsedDate.getTime()) ? parsedDate.toLocaleDateString(lang) : '',
      baseline: tr(explicitBaseline ? 'manualBaseline' : 'defaultBaseline', { rate: format(rate) }),
      path: status?.profilePath || status?.profile_path || '',
    };
  });
  const equivalents = [
    ['coffee', 240, 'coffee', 4], ['film', 5400, 'film', 90], ['tv', 2700, 'tv', 45], ['walk', 1800, 'walkUnit', 30],
    ['sleep', 28800, 'sleep', 8], ['book', 1800, 'book', 30], ['run', 2400, 'run', 40], ['horizon', 60, 'away', 0],
  ];
  const count = (seconds, unit) => !view.photos ? '—' : seconds > 0 && seconds / unit < .1 ? `<${format(.1)}` : format(seconds / unit, unit === 60 ? 0 : 1);
</script>
<main class="liberation-page" class:motion-off={!motion} aria-busy={busy}>
  <div class="page-heading">
<h1>{tr('title')}
</h1>
<span class="date">{view.date ? tr('since', {date: view.date}) : ''}
</span>
</div>
  {#if failed}
<p class="load-error" role="alert">{tr('loadError')} <Button size="sm" onclick={loadAll} disabled={busy}>{t('liberation.actionRefresh')}
</Button>
</p>{/if}
  {#if busy && !summary}
<p class="muted">{t('common.loading')}
</p>{:else if summary}
    <Hero {tr} value={view.value} precision={view.precision} unit={view.unit} photos={view.photos} seconds={view.seconds} {active} {motion} {format}/>
    <Privacy {tr} {active} {motion} ondetails={() => detailsOpen = true}/>
    <div class="lower-grid">
<section class="time-panel">
<p class="eyebrow muted">{tr('yourTime')}
</p>
<h2>{tr('lessWork')}
</h2>
      <div class="bar-row">
<span>{tr('manual')}
</span>
<svg class="bar-track" viewBox="0 0 100 7" preserveAspectRatio="none" aria-hidden="true">
<rect class="manual-bar" width={view.manual ? 100 * view.manual / Math.max(view.manual, view.runtime) : 0} height="7"/>
</svg>
<strong>{duration(view.manual)}
</strong>
</div>
      <div class="bar-row">
<span class="app-name">RedLnx</span>
<svg class="bar-track" viewBox="0 0 100 7" preserveAspectRatio="none" aria-hidden="true">
<rect class="app-bar" width={view.runtime ? Math.max(.4, 100 * view.runtime / Math.max(view.manual, view.runtime)) : 0} height="7"/>
</svg>
<strong>{duration(view.runtime)}
</strong>
</div>
<p class="footnote">{view.baseline}
</p>
      <div class="pace">
<FieldGroup title={tr('adjust')}>
<Input label={t('wizard.workloadPhotosLabel')} type="number" min="1" step="1" value={profile?.workload?.photosPerSession || ''} onchange={event => savePace('photosPerSession', event.currentTarget.value)}/>
<Input label={t('wizard.workloadMinutesLabel')} type="number" min="1" step="1" value={profile?.workload?.minutesPerSession || ''} onchange={event => savePace('minutesPerSession', event.currentTarget.value)}/>
</FieldGroup>
{#if paceError}
<p class="footnote" role="alert">{t('common.actionFailed')}
</p>{/if}
</div>
    </section>
<section class="finance">
<p class="eyebrow muted">{tr('spending')}
</p>
<h2>{tr('spendingTitle')}
</h2>
<div class="annual-cost">—</div>
<p class="finance-result">{tr('subscriptionUnknown')}
</p>
<div class="finance-bottom">
<span>{tr('redlnxSubscription')}
</span>
<b>{currency(0)}
</b>
</div>
<p class="footnote">{tr('subscriptionNote')}
</p>
</section>
</div>
    <section class="life-panel" aria-labelledby="liberation-life-title">
<div class="life-heading">
<h2 id="liberation-life-title">{tr('lifeTitle')}
</h2>
<p>{tr('lifeNote')}
</p>
</div>
<div class="life-grid">
      {#each equivalents as [icon, unit, label, amount] (icon)}
<div class="life-item">
<Icon name="life-{icon}" size={26}/>
<div>
<strong class="life-value">{count(view.seconds, unit)}
</strong>
<span class="life-label">{tr(label)}
</span>
<small>{amount ? tr(icon === 'sleep' ? 'hoursEach' : 'minutesEach', { hours: amount, minutes: amount }) : tr('awayNote')}
</small>
</div>
</div>{/each}
    </div>
</section>
    <div class="page-actions">
<details>
<summary>
<Icon name="chevron" size={14}/>{tr('details')}
</summary>
<div class="details-content">
<p>
<strong>{tr('recorded', {photos: format(view.photos, 0), time: duration(view.runtime)})}
</strong> {tr('method')}
</p>
<p>
<code>{view.path}
</code>
</p>
<div class="detail-actions">
<Button size="sm" onclick={loadAll} disabled={busy}>{t('liberation.actionRefresh')}
</Button>
<Button size="sm" onclick={openProfile} disabled={!view.path}>{t('liberation.actionOpenProfile')}
</Button>
</div>
{#if openError}
<p role="alert">{tr('openError')}
</p>{/if}
</div>
</details>
</div>
    <Support {tr}/>
<footer class="page-footer">
<span class="footer-mark">{tr('license')}
</span>
<span>{tr('footer')}
</span>
</footer>
  {/if}
</main>
<ModalShell open={detailsOpen} usePortal overlayClass="liberation-modal" dialogClass="liberation-dialog" labelledby="liberation-dialog-title" onclose={() => detailsOpen = false}>
  <div class="dialog-heading">
<h2 id="liberation-dialog-title">{tr('zeroChoice')}
</h2>
<button type="button" class="icon-button" onclick={() => detailsOpen = false} aria-label={t('common.close')}>
<Icon name="close" size={16}/>
</button>
</div>
  <div class="manifesto-copy">
<p>{tr('privacyBody')}
</p>
<p>{tr('privacyScope')}
</p>
<p class="visual-note">{tr('animationNote')}
</p>
</div>
<a class="text-link" href="https://redlnx.dev/manifesto" target="_blank" rel="noopener noreferrer">{tr('manifesto')}
<Icon name="external" size={16}/>
</a>
</ModalShell>
