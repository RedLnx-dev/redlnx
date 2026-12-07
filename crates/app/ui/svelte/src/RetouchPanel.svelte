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
  import RetouchSpotsPanel from './RetouchSpotsPanel.svelte';
  import SkinPanel from './SkinPanel.svelte';
  import LensBlurSection from './molecules/LensBlurSection.svelte';
  import SidebarSection from './SidebarSection.svelte';
  import { maskData } from './lib/masks.js';
  import { manualEditStore } from './lib/store-bridge.js';
  import { t } from './lib/i18n.js';

  let { showLensBlur = false } = $props();

  let spotsOpen = $state(true);
  let skinOpen = $state(false);
  let lensBlurOpen = $state(false);
  let lensBlurOpenToken = $state(0);
  let lastPhoto = null;

  const skinPeopleCount = $derived.by(() => {
    const masks = $manualEditStore?.adjustments?.masks ?? [];
    const active = new Set();
    for (const mask of masks) {
      const data = maskData(mask);
      if (!data?.adjustments?.retouch) continue;
      const person = data.people_options?.person_index;
      if (person == null) continue;
      const tone = Number(data.adjustments.skin_tone) || 0;
      const match = data.adjustments.skin_match;
      const matched = match && (Number(match.hue) > 0 || Number(match.chroma) > 0 || Number(match.luminance) > 0);
      if (tone > 0 || matched) active.add(person);
    }
    return active.size;
  });

  // Open Lens Blur automatically when switching to a photo that already uses it;
  // leave it collapsed by default otherwise so the panel stays light.
  $effect(() => {
    const path = $manualEditStore?.photoPath ?? null;
    if (!showLensBlur || path === lastPhoto) return;
    lastPhoto = path;
    lensBlurOpen = Boolean($manualEditStore?.adjustments?.lens_blur?.enabled);
  });

  function toggleLensBlur(open) {
    lensBlurOpen = open;
    if (open) lensBlurOpenToken += 1;
  }
</script>

<div class="retouch-stack">
  <SidebarSection id="retouch-spots" title={t('manualEdit.retouch.title')} open={spotsOpen} ontoggle={(open) => (spotsOpen = open)}>
    <RetouchSpotsPanel />
  </SidebarSection>
  <SidebarSection
    id="retouch-skin"
    title={t('manualEdit.retouch.skin.title')}
    badge={skinPeopleCount > 0 ? skinPeopleCount : null}
    open={skinOpen}
    ontoggle={(open) => (skinOpen = open)}
  >
    <SkinPanel active={skinOpen} />
  </SidebarSection>
  {#if showLensBlur}
    <SidebarSection
      id="retouch-lens-blur"
      key="lens-blur"
      title={t('manualEdit.lensBlur.section')}
      open={lensBlurOpen}
      ontoggle={toggleLensBlur}
    >
      <LensBlurSection autoEnableToken={lensBlurOpenToken} />
    </SidebarSection>
  {/if}
</div>

<style>
  .retouch-stack {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .retouch-stack > :global(.sidebar-section + .sidebar-section) {
    border-top: 1px solid var(--border);
  }
  .retouch-stack > :global(.sidebar-section.is-open .sidebar-section-content) {
    padding-bottom: var(--space-xs);
  }
</style>
