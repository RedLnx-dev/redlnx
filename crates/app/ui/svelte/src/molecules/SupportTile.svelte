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
  // Support/CTA tile; the host owns the action (`onaction`). `variant`:
  //   • a — copy block (kicker, title, body) over a trailing CTA, pinned to the
  //         bottom so the tile lines its header and CTA up with sibling panels.
  //   • b — receipt: header, key/value rows, footer note + CTA.
  // `rows` (`{ key, value }`) feeds variant b; the body copy is the default slot.
  import Button from '../atoms/Button.svelte';

  // `secondary`/`onsecondary` add a quieter command before the CTA (variant a),
  // with an optional `secondaryIcon` snippet.
  let {
    variant = 'a',
    kicker,
    title,
    action = 'Support',
    titleIcon,
    onaction,
    secondary,
    secondaryIcon,
    onsecondary,
    rows = [],
    note,
    children,
  } = $props();
</script>

{#if variant === 'b'}
  <article class="tile b">
    <header>
      {#if kicker}<span class="kicker">{kicker}</span>{/if}
      <strong>{title}</strong>
    </header>
    <dl>
      {#each rows as r (r.key)}
        <div><dt>{r.key}</dt><dd>{r.value}</dd></div>
      {/each}
    </dl>
    <footer>
      {#if note}<p>{note}</p>{/if}
      <Button variant="primary" size="sm" onclick={onaction}>{action}</Button>
    </footer>
  </article>
{:else}
  <article class="tile a">
    <div class="copy">
      {#if kicker}<span class="kicker">{kicker}</span>{/if}
      <h3>{title}{@render titleIcon?.()}</h3>
      <p>{@render children?.()}</p>
    </div>
    <div class="actions">
      {#if secondary}
        <Button variant="ghost" size="sm" onclick={onsecondary}>{@render secondaryIcon?.()}{secondary}</Button>
      {/if}
      <Button variant="primary" size="sm" onclick={onaction}>{action}</Button>
    </div>
  </article>
{/if}

<style>
  .tile {
    width: 100%;
    font-family: var(--mono);
  }
  .kicker {
    color: var(--primary);
    font-size: var(--fs-2xs);
    font-weight: 700;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  /* ── a, copy + CTA ────────────────────────────────────────────────────── */
  .a {
    position: relative;
    isolation: isolate;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: var(--space-xl);
    padding: var(--panel-pad);
    background: var(--panel-glow), var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .a .copy,
  .a .actions {
    position: relative;
    z-index: 1;
  }
  .a .copy {
    display: grid;
    gap: var(--space-xs);
  }
  /* The CTA's text, not its box, sits on the bottom line, where the sibling
     panels put their text links: the buttons drop by their own sm padding. */
  .a .actions {
    display: flex;
    align-self: flex-end;
    gap: var(--space-2xs);
    margin-bottom: var(--btn-sm-inset);
  }
  .a h3 {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    margin: 0;
    color: var(--text-bright);
    font-family: var(--mono);
    font-size: var(--fs-lg);
    line-height: 1.2;
  }
  .a p {
    margin: 0;
    text-wrap: pretty;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    line-height: 1.65;
  }

  /* ── b, receipt ───────────────────────────────────────────────────────── */
  .b {
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    box-shadow: var(--brut-shadow);
  }
  .b header,
  .b footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-md);
    padding: 1rem 1.2rem;
  }
  .b header {
    border-bottom: 1px solid var(--border);
  }
  .b header strong {
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }
  .b dl {
    margin: 0;
  }
  .b dl div {
    display: grid;
    grid-template-columns: 1fr 1fr;
    padding: 0.65rem 1.2rem;
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-xs);
  }
  .b dt {
    color: var(--text-muted);
  }
  .b dd {
    margin: 0;
    color: var(--text-bright);
    text-align: right;
  }
  .b footer p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
</style>
