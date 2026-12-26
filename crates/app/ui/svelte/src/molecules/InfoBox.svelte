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
  // Callout with three treatments selected by `variant`, token-only:
  //   • a — release-note card: kicker, title, time, body (fills the spare
  //     height), footer meta + links.
  //     `onlink` turns the link into an in-app button; `action`/`onaction` add a
  //     quieter secondary command beside it. `kickerNote` follows the kicker in
  //     parentheses; `aside`/`onaside` put a command in the title's place.
  //   • b — inline notice: glyph badge, title/note, trailing link; `onlink`
  //     turns the link into an in-app button.
  //   • c — animated disclosure with a +/− affordance and slotted body.
  // Presentation only: the host owns the link target and the body (default
  // slot).
  import NoiseTexture from '../atoms/NoiseTexture.svelte';
  import { ICONS } from '../../icons.js';

  let {
    variant = 'a',
    kicker,
    kickerNote,
    title,
    aside,
    onaside,
    time,
    meta,
    glyph = 'i',
    link,
    href = '#',
    onlink,
    action,
    onaction,
    open = false,
    children,
  } = $props();

  let disclosureOpen = $state(false);

  $effect(() => {
    disclosureOpen = open;
  });
</script>

{#if variant === 'a'}
  <article class="info a">
    <NoiseTexture frequency={0.28} octaves={3} opacity={0.2} />
    <header>
      {#if kicker}<span class="kicker">{kicker}</span>{/if}
      {#if kickerNote}<span class="kicker-note">({kickerNote})</span>{/if}
      {#if aside}
        <button type="button" class="link aside" onclick={onaside}>
          {@html ICONS.message(16)}
          <span>{aside}</span>
        </button>
      {:else}
        <strong>{title}</strong>
      {/if}
      {#if time}<time>{time}</time>{/if}
    </header>
    <div class="body">{@render children?.()}</div>
    <footer>
      {#if meta}<small>{meta}</small>{/if}
      <span class="links">
        {#if action}<button type="button" class="link secondary" onclick={onaction}>{action}</button>{/if}
        {#if link && onlink}
          <button type="button" class="link" onclick={onlink}>{link}</button>
        {:else if link}
          <a {href}>{link}</a>
        {/if}
      </span>
    </footer>
  </article>
{:else if variant === 'b'}
  <aside class="info b">
    <i aria-hidden="true">{glyph}</i>
    <div>
      <strong>{title}</strong>
      {#if children}<small>{@render children()}</small>{/if}
    </div>
    {#if link && onlink}
      <button type="button" class="link" onclick={onlink}>{link}</button>
    {:else if link}
      <a {href}>{link}</a>
    {/if}
  </aside>
{:else}
  <section class="info c" class:is-open={disclosureOpen}>
    <button type="button" aria-expanded={disclosureOpen} onclick={() => (disclosureOpen = !disclosureOpen)}>
      <span>{title}</span>
      <i class="disclosure-mark" aria-hidden="true"></i>
    </button>
    <div class="disclosure-reveal" class:is-open={disclosureOpen}>
      <div class="disclosure-clip" inert={!disclosureOpen}>
        <div class="disclosure-body">
          <p>{@render children?.()}</p>
          {#if link}<a {href}>{link}</a>{/if}
        </div>
      </div>
    </div>
  </section>
{/if}

<style>
  .info {
    width: 100%;
    border: 1px dashed var(--border-light);
    border-radius: var(--radius);
    font-family: var(--mono);
  }

  /* ── a, release-note card ─────────────────────────────────────────────── */
  .a {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    isolation: isolate;
    overflow: hidden;
    padding: var(--panel-pad);
    background: var(--panel-glow), color-mix(in srgb, var(--bg-elevated) 64%, transparent);
  }
  .a header,
  .a .body,
  .a footer {
    position: relative;
    z-index: 1;
  }
  .a header {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    padding-bottom: var(--space-sm);
    border-bottom: 1px solid var(--border);
  }
  .kicker {
    color: var(--primary);
    font-size: var(--fs-2xs);
    font-weight: 700;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .kicker-note {
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .a .aside {
    display: inline-flex;
    flex-shrink: 0;
    align-items: center;
    gap: var(--space-2xs);
    margin-left: auto;
    color: var(--text-bright);
    font-size: var(--fs-xs);
  }
  .a .aside :global(svg) {
    color: var(--primary);
  }
  .a .aside span {
    border-bottom: 1px solid var(--border-light);
    transition: border-color var(--dur-fast) var(--ease-out);
  }
  .a .aside:is(:hover, :focus-visible) span {
    border-color: var(--primary);
  }
  .a header strong {
    margin-left: auto;
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }
  .a time {
    margin-left: auto;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  /* The body takes the card's spare height, so a host can fill or scroll it. */
  .a .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    margin: 0.8rem 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    line-height: 1.6;
  }
  .a footer {
    display: flex;
    align-items: center;
    gap: var(--space-md);
    margin-top: auto;
  }
  .a small {
    color: var(--text-muted);
  }

  /* ── b, inline notice ─────────────────────────────────────────────────── */
  .b {
    display: grid;
    grid-template-columns: 2rem 1fr auto;
    align-items: start;
    gap: 0.8rem;
    padding: 0.85rem 0.95rem;
    background: color-mix(in srgb, var(--bg-input) 58%, transparent);
  }
  .b i {
    display: grid;
    place-items: center;
    width: 2rem;
    height: 2rem;
    color: var(--text-muted);
    border: 1px dashed var(--border-light);
    border-radius: 50%;
    font-style: normal;
  }
  .b strong {
    display: block;
    color: var(--text-bright);
    font-size: var(--fs-xs);
  }
  .b small {
    display: block;
    max-width: 58ch;
    margin-top: var(--space-3xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    line-height: 1.5;
  }

  /* ── c, disclosure ────────────────────────────────────────────────────── */
  .c > button {
    display: grid;
    width: 100%;
    grid-template-columns: 1fr auto;
    align-items: center;
    gap: var(--space-md);
    padding: 0.9rem 1rem;
    color: var(--text-bright);
    text-align: left;
    background: transparent;
    border: 0;
    cursor: pointer;
    font-size: var(--fs-xs);
    font-weight: 700;
  }
  .disclosure-mark {
    position: relative;
    width: var(--space-sm);
    height: var(--space-sm);
    color: var(--primary);
    transition: transform var(--dur-base) var(--ease-out);
  }
  .disclosure-mark::before,
  .disclosure-mark::after {
    content: '';
    position: absolute;
    top: 50%;
    left: 50%;
    width: 100%;
    height: 1px;
    background: currentColor;
    transform: translate(-50%, -50%);
    transition: transform var(--dur-base) var(--ease-out);
  }
  .disclosure-mark::after {
    transform: translate(-50%, -50%) rotate(90deg);
  }
  .c.is-open .disclosure-mark::after {
    transform: translate(-50%, -50%) rotate(90deg) scaleX(0);
  }
  .c > button:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .disclosure-reveal {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    transform: translateX(var(--space-2xs));
    transition:
      grid-template-rows var(--dur-base) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out),
      transform var(--dur-base) var(--ease-out);
  }
  .disclosure-reveal.is-open {
    grid-template-rows: 1fr;
    opacity: 1;
    transform: translateX(0);
  }
  .disclosure-clip {
    min-height: 0;
    overflow: hidden;
  }
  .disclosure-body {
    padding: 0.85rem 1rem 1rem;
    border-top: 1px solid var(--border);
  }
  .c p {
    max-width: 68ch;
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    line-height: 1.6;
  }

  .links {
    display: flex;
    align-items: center;
    gap: var(--space-md);
    margin-left: auto;
  }
  /* A 24 px tall hit area (WCAG 2.5.8) from padding the footer gives back. */
  .link {
    margin-block: var(--hit-inset);
    padding: var(--hit-pad) 0;
    background: none;
    border: 0;
    font-family: inherit;
    letter-spacing: normal;
    cursor: pointer;
  }
  .link.secondary {
    color: var(--text-muted);
  }
  .link.secondary:hover {
    color: var(--text-bright);
  }

  /* shared link affordance (all variants) */
  a,
  .link {
    margin-left: auto;
    color: var(--primary);
    font-size: var(--fs-2xs);
    font-weight: 700;
    text-decoration: none;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .c a {
    display: inline-block;
    margin: var(--space-sm) 0 0;
  }
  a:hover,
  a:focus-visible {
    text-decoration: underline;
    outline: none;
  }
  .link:not(.secondary):hover {
    color: var(--primary-hover);
  }
</style>
