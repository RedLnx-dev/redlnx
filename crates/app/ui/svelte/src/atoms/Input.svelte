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
  // Input atom: a labelled text field on a bottom rule that lights to --primary
  // on focus. Presentation only: validation and store writes live in the
  // container. Design tokens only; variants via `variant`.
  //
  // `variant="with-choice-line"` adds the rule-topped choice row below the field,
  // populated by the default slot (radios/checkboxes the host composes) — the same
  // atom, one extra region, never a near-duplicate component.
  let {
    label,
    value = $bindable(''),
    type = 'text',
    placeholder,
    variant = 'text',
    disabled = false,
    children,
    ...rest
  } = $props();
</script>

<label class="kit-field" class:labelled={Boolean(label)}>
  {#if label}<span class="kit-field-label">{label}</span>{/if}
  <!-- Web-isms off by default (desktop-native field), overridable via `rest`:
       anything the host passes wins because `{...rest}` is spread last. -->
  <input
    class="kit-field-input"
    {type}
    {placeholder}
    {disabled}
    autocomplete="off"
    spellcheck={false}
    autocapitalize="off"
    autocorrect="off"
    bind:value
    {...rest}
  />
</label>
{#if variant === 'with-choice-line' && children}
  <div class="kit-choice-line">{@render children()}</div>
{/if}

<style>
  .kit-field {
    display: grid;
    grid-template-columns: 1fr;
    align-items: center;
    gap: var(--space-md);
    color: var(--text-muted);
    font-family: var(--mono);
  }
  .kit-field.labelled {
    grid-template-columns: 9rem 1fr;
  }
  .kit-field-label {
    font-size: var(--fs-xs);
    font-weight: 700;
    text-transform: uppercase;
  }
  .kit-field-input {
    padding: var(--space-sm) var(--space-xs);
    background: transparent;
    border: 0;
    border-bottom: 1px solid var(--border-light);
    border-radius: 0;
    color: var(--text);
    font: var(--fs-sm) / 1 var(--mono);
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  .kit-field-input::placeholder {
    color: var(--text-muted);
  }
  .kit-field-input:focus {
    outline: none;
    border-bottom-color: var(--primary);
  }
  .kit-field-input:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .kit-choice-line {
    display: flex;
    flex-wrap: wrap;
    gap: 1.2rem 2rem;
    margin-top: 1.5rem;
    padding-top: var(--space-md);
    border-top: 1px solid var(--border);
  }

  @media (max-width: 520px) {
    .kit-field.labelled {
      grid-template-columns: 1fr;
    }
  }
</style>
