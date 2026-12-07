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
  let { value, title = '', icon = null } = $props();
</script>

<span class="count-chip" {title}>
  {#if icon === 'photo'}
    <svg viewBox="0 0 12 12" width="8" height="8" aria-hidden="true">
      <rect x="0.9" y="2.1" width="10.2" height="7.8" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.1" />
      <circle cx="4.2" cy="5" r="0.9" fill="currentColor" />
      <path d="M2 9.2l2.7-2.6 2 1.9 1.6-1.5 1.7 2.2z" fill="currentColor" />
    </svg>
  {/if}
  <b>{value}</b>
</span>

<style>
  .count-chip {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-pill);
    background: color-mix(in srgb, var(--bg-subtle) 80%, transparent);
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-dense);
    font-variant-numeric: tabular-nums;
  }

  svg {
    flex: none;
    opacity: 0.75;
  }

  b {
    color: var(--text-muted);
    font-weight: 700;
  }
</style>
