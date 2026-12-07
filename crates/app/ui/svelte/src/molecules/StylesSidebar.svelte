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
  import SidebarTree from './SidebarTree.svelte';
  import Button from '../atoms/Button.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import StateMark from '../atoms/StateMark.svelte';
  import { t } from '../lib/styles-bridge.js';

  // The library sidebar with the framed "Your Smart AlterEgo" entry on top
  // (using EditModeSwitch's viewfinder corner brackets), followed by trained
  // alter-ego styles (plus Your AlterEgo base) and RedLnx Essentials.
  let {
    alterEgo = [],
    community = [],
    selectedKey = '',
    onselect,
    contextRows,
    dots = null,
    ontrain = null,
    alterEgoSummary = null,
    exploreSelected = false,
    onexplore = null,
    showPersonal = false,
    personalSelected = false,
    onpersonal = null,
    oneditstyle = null,
    oneditpersonal = null,
    invitation = null,
    oninvite = null,
  } = $props();

  let openSections = $state(['alterego', 'community']);
  let openPath = $state([]);

  function toggleSection(section) {
    openSections = openSections.includes(section)
      ? openSections.filter((open) => open !== section)
      : [...openSections, section];
  }
</script>

<aside class="styles-sidebar">
  <div class="styles-sidebar-scroll">
    {#if onexplore && alterEgoSummary}
      <button
        type="button"
        class="ae-chip"
        class:selected={exploreSelected}
        class:empty={alterEgoSummary.empty}
        aria-pressed={exploreSelected}
        onclick={onexplore}
      >
        <span class="ae-chip-corners" aria-hidden="true"></span>
        <span class="ae-chip-head">
          <span class="ae-chip-badge" class:warn={alterEgoSummary.empty}>
            <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
              <path d="M4.1 11.9a5.5 5.5 0 1 1 7.8 0" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
              <path d="M8 8 11.1 4.9" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
              <circle cx="8" cy="8" r="1.2" fill="currentColor" />
            </svg>
            <span>{t('styles.smartAlterEgo')}</span>
          </span>
        </span>

        <span class="ae-chip-foot">
          <span class="ae-chip-metrics">
            {#if alterEgoSummary.empty}
              <span>{t('styles.classicAuto')}</span>
            {:else}
              <span>{t('styles.inAuto')} <strong>{alterEgoSummary.activeAuto}/{alterEgoSummary.totalStyles}</strong></span>
              <span><strong>{alterEgoSummary.totalPhotos.toLocaleString()}</strong></span>
            {/if}
          </span>
          <StateMark state={exploreSelected ? 'active' : 'idle'}>
            {exploreSelected ? t('styles.exploreOpen') : t('styles.explore')}
          </StateMark>
        </span>
      </button>
    {/if}

    {#each [['alterego', 'styles.sidebarAlterEgo', alterEgo], ['community', 'styles.sidebarCommunity', community]] as [section, labelKey, nodes] (section)}
      <section class="styles-sidebar-section">
        <button
          type="button"
          class="styles-sidebar-toggle"
          class:open={openSections.includes(section)}
          aria-expanded={openSections.includes(section)}
          onclick={() => toggleSection(section)}
        >
          <svg viewBox="0 0 8 8" width="8" height="8" aria-hidden="true">
            <path d="M2 1l4 3-4 3z" fill="currentColor" />
          </svg>
          <span class="styles-sidebar-icon"><MenuIcon name={section === 'alterego' ? 'train' : 'batch'} size={14} /></span>
          <span class="styles-sidebar-head">{t(labelKey)}</span>
        </button>
        {#if openSections.includes(section)}
          {#each nodes as node (node.key)}
            <SidebarTree
              {node}
              {selectedKey}
              {openPath}
              onopenchange={(next) => (openPath = next)}
              {onselect}
              onaction={section === 'alterego' && oneditstyle ? (target) => oneditstyle(target) : undefined}
              actionLabel={t('styles.quickEdit')}
              {contextRows}
              {dots}
            />
          {:else}
            <p class="styles-sidebar-empty">{t('styles.emptyTitle')}</p>
            {#if section === 'alterego' && ontrain}
              <div class="styles-sidebar-action">
                <Button size="sm" onclick={ontrain}>{t('styles.emptyTrain')}</Button>
              </div>
            {/if}
          {/each}

          {#if section === 'alterego' && showPersonal && onpersonal}
            <div class="styles-sidebar-personal">
              <button
                type="button"
                class="personal-row"
                class:active={personalSelected}
                onclick={onpersonal}
              >
                <span class="personal-name">{t('styles.personalBase')}</span>
                <span class="personal-tag" class:active={personalSelected}>
                  {t('styles.personalBaseTag')}
                </span>
              </button>
              {#if oneditpersonal}
                <button
                  type="button"
                  class="personal-edit"
                  aria-label={t('styles.quickEdit')}
                  title={t('styles.quickEdit')}
                  onclick={oneditpersonal}
                >
                  <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
                    <path d="M3 13l1-4 7-7 3 3-7 7-4 1z" fill="none" stroke="currentColor" stroke-width="1.4" />
                  </svg>
                </button>
              {/if}
            </div>
          {/if}
        {/if}
      </section>
    {/each}

    {#if invitation && oninvite}
      <section class="styles-sidebar-invite">
        <span class="invite-kicker">{t('styles.inviteKicker')}</span>
        <p>{t('styles.inviteBody', { count: invitation.count, scene: invitation.label })}</p>
        <Button size="sm" variant="primary" onclick={oninvite}>{t('styles.inviteAction', { scene: invitation.label })}</Button>
      </section>
    {/if}
  </div>
</aside>

<style>
  .styles-sidebar {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-xs);
    min-width: 0;
    height: 100%;
    min-height: 0;
    padding: var(--space-xs);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }

  .styles-sidebar-scroll {
    display: flex;
    min-height: 0;
    flex: 1;
    flex-direction: column;
    gap: var(--space-sm);
    overflow-x: hidden;
    overflow-y: auto;
  }

  /* Viewfinder corner frame echoing EditModeSwitch in the top navbar. */
  .ae-chip {
    --bracket: var(--space-sm);
    --chip-ink: var(--primary);
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    width: 100%;
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: 0;
    background: transparent;
    color: inherit;
    text-align: left;
    isolation: isolate;
    cursor: pointer;
  }

  .ae-chip.empty {
    --chip-ink: var(--warning);
  }

  .ae-chip:hover {
    --bracket: var(--space-md);
  }

  .ae-chip-corners {
    position: absolute;
    inset: 0;
    z-index: -1;
    background: linear-gradient(155deg, var(--primary-bg), var(--bg-elevated) 72%);
    pointer-events: none;
  }

  .ae-chip.empty .ae-chip-corners {
    background: linear-gradient(155deg, var(--warning-bg), var(--bg-elevated) 72%);
  }

  .ae-chip-corners::before,
  .ae-chip-corners::after {
    content: '';
    position: absolute;
    width: var(--bracket);
    height: var(--bracket);
    border: 0 solid var(--chip-ink);
    transition:
      width var(--dur-base) var(--ease-out),
      height var(--dur-base) var(--ease-out);
  }

  .ae-chip-corners::before {
    top: 0;
    left: 0;
    border-top-width: 1.5px;
    border-left-width: 1.5px;
  }

  .ae-chip-corners::after {
    right: 0;
    bottom: 0;
    border-right-width: 1.5px;
    border-bottom-width: 1.5px;
  }

  .ae-chip.selected .ae-chip-corners::before,
  .ae-chip.selected .ae-chip-corners::after {
    width: 100%;
    height: 100%;
  }

  .ae-chip-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
  }

  .ae-chip-badge {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--text-bright);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .ae-chip-badge svg {
    flex: none;
    color: var(--primary);
  }

  .ae-chip-badge.warn svg {
    color: var(--warning);
  }

  .ae-chip-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
  }

  .ae-chip-metrics {
    display: flex;
    align-items: baseline;
    gap: var(--space-sm);
    color: var(--text-muted);
    font: 400 var(--fs-3xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .ae-chip-metrics strong {
    color: var(--text-bright);
    font-weight: 700;
  }

  .styles-sidebar-invite {
    display: grid;
    justify-items: start;
    gap: var(--space-xs);
    padding: var(--space-sm);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
  }

  .styles-sidebar-invite p {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-xs);
    line-height: 1.45;
  }

  .invite-kicker {
    color: var(--text-bright);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .styles-sidebar-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
  }

  .styles-sidebar-toggle {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-lg);
    padding: var(--space-3xs) var(--space-2xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  .styles-sidebar-toggle > svg {
    flex: none;
    transition: transform var(--dur-press) var(--ease-out);
  }

  .styles-sidebar-toggle.open > svg {
    transform: rotate(90deg);
  }

  .styles-sidebar-toggle:hover {
    background: var(--surface-hover);
  }

  .styles-sidebar-icon {
    display: inline-flex;
    color: var(--primary);
  }

  .styles-sidebar-head {
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .styles-sidebar-empty {
    margin: 0;
    padding: var(--space-2xs) var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .styles-sidebar-action {
    padding: 0 var(--space-sm) var(--space-2xs);
  }

  .styles-sidebar-personal {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    margin-top: var(--space-3xs);
    padding-top: var(--space-3xs);
    border-top: 1px solid var(--border);
  }

  .personal-row {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    min-width: 0;
    padding: var(--space-3xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 500 var(--lib-sidebar-fs-row) / 1.2 var(--mono);
    text-align: left;
    cursor: pointer;
  }

  .personal-row:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .personal-row.active {
    background: var(--primary-bg);
    color: var(--text-bright);
  }

  .personal-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .personal-tag {
    flex: none;
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }

  .personal-tag.active {
    border-color: var(--primary-border);
    background: linear-gradient(
      115deg,
      var(--bg-input) 50%,
      color-mix(in srgb, var(--primary) 18%, var(--bg-input))
    );
    color: var(--text-bright);
  }

  .personal-edit {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    visibility: hidden;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  .styles-sidebar-personal:hover .personal-edit,
  .styles-sidebar-personal:focus-within .personal-edit {
    visibility: visible;
    opacity: 1;
  }

  .personal-edit:hover {
    color: var(--text-bright);
  }
</style>
