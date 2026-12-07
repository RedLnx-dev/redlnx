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
  // A destructive confirmation that cannot fire by accident: the action runs
  // only after the button is held (pointer, Space or Enter) for `duration` ms.
  // Releasing early cancels. Pure presentation: the host owns `onconfirm`.
  let { duration = 900, disabled = false, onconfirm, children, ...rest } = $props();

  let holding = $state(false);
  let timer = null;

  function start() {
    if (disabled || holding) return;
    holding = true;
    timer = setTimeout(() => {
      holding = false;
      timer = null;
      onconfirm?.();
    }, duration);
  }

  function stop() {
    holding = false;
    clearTimeout(timer);
    timer = null;
  }

  function keydown(event) {
    if (event.repeat || (event.key !== ' ' && event.key !== 'Enter')) return;
    event.preventDefault();
    start();
  }

  function keyup(event) {
    if (event.key === ' ' || event.key === 'Enter') stop();
  }

  $effect(() => stop);
</script>

<button
  type="button"
  class="hold-button"
  class:holding
  style:--hold-duration={`${duration}ms`}
  {disabled}
  onpointerdown={start}
  onpointerup={stop}
  onpointerleave={stop}
  onpointercancel={stop}
  onkeydown={keydown}
  onkeyup={keyup}
  onblur={stop}
  {...rest}
>
  <span class="hold-fill" aria-hidden="true"></span>
  <span class="hold-label">{@render children?.()}</span>
</button>

<style>
  .hold-button {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    padding: var(--space-xs) var(--space-md);
    border: 1px solid var(--error);
    border-radius: var(--radius);
    background: transparent;
    color: var(--error);
    font: 700 var(--fs-xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    white-space: nowrap;
    cursor: pointer;
    user-select: none;
    touch-action: none;
  }

  .hold-button:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .hold-button:focus-visible {
    outline: 1px solid var(--error);
    outline-offset: var(--space-3xs);
  }

  .hold-fill {
    position: absolute;
    inset: 0;
    background: var(--error);
    transform: scaleX(0);
    transform-origin: left center;
  }

  .holding .hold-fill {
    transform: scaleX(1);
    transition: transform var(--hold-duration) linear;
  }

  .hold-label {
    position: relative;
  }

  .holding .hold-label {
    color: var(--text-bright);
  }
</style>
