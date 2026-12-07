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
  let { tr } = $props();
</script>

<article class="welcome">
  <h3>{tr('wizard.welcomeHeadline')}</h3>
  <p>{tr('wizard.welcomeFree')}</p>
  <p>{tr('wizard.welcomeHuman')}</p>
  <p>{tr('wizard.welcomePrivate')}</p>
  <p class="loud">{tr('wizard.welcomeSteps')}</p>
  <p>{tr('wizard.welcomeThanks')}</p>
  <p>{tr('wizard.welcomePolitics')}</p>
  <p class="signature">
    {tr('wizard.welcomeSignoff')}
    <strong>{tr('wizard.welcomeSignature')}</strong>
  </p>
</article>

<style>
  .welcome {
    display: grid;
    gap: var(--space-md);
    width: min(100%, 64rem);
    margin: 0 auto;
    padding: var(--space-md) var(--space-md) var(--space-lg);
  }
  h3 {
    margin: 0 0 var(--space-md);
    color: var(--primary);
    /* The whole letter, signature included, fits a 1080p screen. */
    font: 800 min(calc(var(--fs-xl) * 2.8 - 2px), 6.5vh) / 1 var(--sans);
    letter-spacing: calc(var(--track-dense) - 2px);
    text-transform: uppercase;
  }
  p {
    margin: 0;
    color: var(--text);
    font: calc(var(--fs-lg) - 2px) / 1.6 var(--sans);
  }
  .loud {
    padding: var(--space-xs) 0;
    color: var(--text-bright);
    font: 700 min(calc(var(--fs-xl) * 1.2 - 2px), 3.2vh) / 1.3 var(--sans);
    letter-spacing: var(--track-dense);
    text-transform: uppercase;
  }
  .signature {
    display: grid;
    justify-items: end;
    gap: var(--space-3xs);
    margin-top: var(--space-xs);
    color: var(--text-muted);
  }
  .signature strong {
    color: var(--text-bright);
    font: 600 calc(var(--fs-xl) - 2px) / 1.2 var(--sans);
  }
</style>
