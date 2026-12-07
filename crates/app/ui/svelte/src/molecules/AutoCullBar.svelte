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
  import Spinner from '../atoms/Spinner.svelte';
  import { autoCullAssist, t } from '../lib/library-bridge.js';
  import {
    cullAssist,
    setCullAssist,
    setCullLoading,
    setCullOpen,
  } from '../lib/library/cull-assist.svelte.js';

  // `targets` resolves the scope's photos (library cards) in view order.
  let { targets, scope = '' } = $props();

  let loading = $state(false);
  let loadToken = 0;

  const current = $derived(Boolean(scope) && cullAssist.scope === scope);
  const isOpen = $derived(current && cullAssist.open);
  const isAnalyzing = $derived(current && cullAssist.analyzing);
  const hasPhotos = $derived(current && cullAssist.hits.length > 0);

  const summary = $derived.by(() => {
    if (!current || !cullAssist.active) return '';
    let keep = 0;
    for (const hit of cullAssist.hits) {
      const decision = cullAssist.decisions[hit.path];
      if (decision === 'keep') {
        keep += 1;
        continue;
      }
      if (decision === 'drop') continue;
      const proposal = cullAssist.proposals[hit.path];
      if (!proposal || proposal.role === 'best' || proposal.role === 'single') {
        keep += 1;
      }
    }
    return `${keep}/${cullAssist.hits.length}`;
  });

  async function load(targetScope) {
    const token = ++loadToken;
    loading = true;
    setCullLoading(true);
    try {
      const hits = (await targets?.()) || [];
      if (token !== loadToken) return;
      if (!hits.length) {
        setCullAssist(null, { hits: [], scope: targetScope, open: false });
        return;
      }
      const report = await autoCullAssist(hits.map((hit) => hit.path));
      if (token !== loadToken) return;
      const keepOpen = cullAssist.scope === targetScope && cullAssist.open;
      setCullAssist(report, { hits, scope: targetScope, open: keepOpen });
    } catch (error) {
      console.debug('smart cull state unavailable', error);
    } finally {
      if (token === loadToken) {
        loading = false;
        setCullLoading(false);
      }
    }
  }

  $effect(() => {
    const nextScope = String(scope ?? '');
    if (!nextScope) return;
    void load(nextScope);
  });

  function toggle() {
    if (!current || !hasPhotos) return;
    setCullOpen(!cullAssist.open);
  }
</script>

<div class="smart-cull-trigger">
  <Button
    variant={isOpen ? 'secondary' : 'primary'}
    size="sm"
    disabled={loading || !hasPhotos}
    aria-pressed={isOpen}
    onclick={toggle}
  >
    {#if loading || isAnalyzing}
      <Spinner size="var(--space-sm)" />
    {:else}
      <svg class="cull-icon" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M2 5.5V2.5H5M11 2.5H14V5.5M14 10.5V13.5H11M5 13.5H2V10.5" />
        <path d="M5.5 8.2L7.3 10L10.8 6.2" />
      </svg>
    {/if}
    <span>{t('catalog.smartCull')}</span>
    {#if isAnalyzing}
      <span class="cull-badge">{cullAssist.progress.current}/{cullAssist.progress.total}</span>
    {:else if summary}
      <span class="cull-badge">{summary}</span>
    {/if}
  </Button>
</div>

<style>
  .smart-cull-trigger {
    display: inline-flex;
    align-items: center;
    min-width: 0;
  }

  .cull-icon {
    flex: none;
    width: var(--fs-md);
    height: var(--fs-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .cull-badge {
    margin-left: var(--space-3xs);
    padding-left: var(--space-xs);
    border-left: 1px solid currentColor;
    opacity: 0.85;
    font-size: var(--fs-2xs);
    font-variant-numeric: tabular-nums;
  }
</style>
