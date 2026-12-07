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
  let { checked = false, name = '', value, onchange, label = '', disabled = false } = $props();
</script>

<label class="radio" class:disabled>
  <input type="radio" {name} {value} {checked} {disabled} {onchange} />
  {#if label}<span class="label">{label}</span>{/if}
</label>

<style>
  .radio {
    display: inline-flex;
    align-items: center;
    gap: var(--space-sm);
    cursor: pointer;
  }
  .radio.disabled {
    cursor: not-allowed;
    opacity: 0.5;
  }
  .radio input {
    appearance: none;
    position: relative;
    flex: none;
    width: 18px;
    height: 18px;
    background: var(--bg-input);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
    cursor: inherit;
  }
  .radio input:checked {
    border-color: var(--primary);
  }
  .radio input:checked::after {
    content: "";
    position: absolute;
    inset: 4px;
    border-radius: var(--radius-pill);
    background: var(--primary);
  }
  .radio input:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .label {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
</style>
