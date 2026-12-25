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
  // Standalone (not store-bound, unlike Slider.svelte) so batch config/export rows
  // own their value; bipolar fills from the centre origin.
  let {
    label,
    value = 0,
    min = 0,
    max = 100,
    step = 1,
    disabled = false,
    suffix = '',
    display = null,
    bipolar = false,
    // `quiet` drops the brand red for the neutral fill the develop sliders use,
    // where red would compete with the photo being judged.
    quiet = false,
    // `inline` is for a row that names the value itself: the bar, then the
    // value on its line, no label above.
    inline = false,
    oninput,
    onchange,
  } = $props();

  const fill = $derived(max > min ? Math.min(100, Math.max(0, ((value - min) / (max - min)) * 100)) : 0);
  const badge = $derived(display ?? `${value}${suffix}`);
</script>

<label class="range" class:quiet class:inline>
  {#if !inline}<span class="head"><b>{label}</b><output>{badge}</output></span>{/if}
  <input
    class="track"
    class:bipolar
    type="range"
    {min}
    {max}
    {step}
    {disabled}
    {value}
    style="--fill:{fill}%"
    aria-label={label}
    oninput={(e) => oninput?.(Number(e.currentTarget.value))}
    onchange={(e) => onchange?.(Number(e.currentTarget.value))}
  />
  {#if inline}<output>{badge}</output>{/if}
</label>

<style>
  .range {
    display: grid;
    gap: var(--space-2xs);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
  }
  .head b {
    color: var(--text);
    font-size: var(--fs-xs);
    font-weight: 500;
  }
  .inline {
    grid-template-columns: minmax(0, 1fr) max-content;
    align-items: center;
    gap: var(--space-sm);
  }
  output {
    color: var(--text-muted);
    font-family: var(--mono);
    font-size: var(--fs-2xs);
    font-variant-numeric: tabular-nums;
  }
  /* Left to right in every language: the fill gradient measures from the left. */
  .track {
    direction: ltr;
    -webkit-appearance: none;
    appearance: none;
    width: 100%;
    /* The 5px bar is painted, the input is 24px tall (WCAG 2.5.8): the
       negative margin keeps the row as tall as the bar and its margins. */
    height: 24px;
    --range-hit-margin: calc((5px + 2 * var(--space-2xs) - 24px) / 2);
    margin: var(--range-hit-margin) 0;
    border: 0;
    border-radius: 0;
    background: linear-gradient(90deg, var(--primary) 0 var(--fill), var(--bg-input) var(--fill) 100%);
    cursor: pointer;
  }
  .track.bipolar {
    background: linear-gradient(
      90deg,
      var(--bg-input) 0 min(var(--fill), 50%),
      var(--primary) min(var(--fill), 50%),
      var(--primary) max(var(--fill), 50%),
      var(--bg-input) max(var(--fill), 50%) 100%
    );
  }
  .track,
  .track.bipolar {
    background-position: center;
    background-size: 100% 5px;
    background-repeat: no-repeat;
  }
  /* transparent so the input's fill gradient shows through on the Chromium webview */
  .track::-webkit-slider-runnable-track {
    height: 5px;
    border-radius: 0;
    background: transparent;
  }
  .track::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 12px;
    height: 22px;
    /* centres the 22px shuttle over the 5px track; no token maps to this offset */
    /* stylelint-disable-next-line scale-unlimited/declaration-strict-value */
    margin-top: -9px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--primary);
    cursor: pointer;
  }
  .track::-moz-range-track {
    height: 5px;
    border: 0;
    border-radius: 0;
    background: var(--bg-input);
  }
  .track::-moz-range-progress {
    height: 5px;
    background: var(--primary);
  }
  .track::-moz-range-thumb {
    width: 10px;
    height: 20px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--primary);
    cursor: pointer;
  }
  .track:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .quiet .track {
    height: var(--slider-track-size);
    background: linear-gradient(90deg, var(--text-muted) 0 var(--fill), var(--bg-input) var(--fill) 100%);
  }
  .quiet .track::-webkit-slider-runnable-track {
    height: var(--slider-track-size);
  }
  .quiet .track::-webkit-slider-thumb {
    /* re-centres the 22px shuttle over the thinner quiet track */
    /* stylelint-disable-next-line scale-unlimited/declaration-strict-value */
    margin-top: calc((var(--slider-track-size) - 22px) / 2);
    border-color: var(--border-light);
    box-shadow: none;
  }
  .quiet .track::-moz-range-progress {
    background: var(--text-muted);
  }
  .quiet .track::-moz-range-thumb {
    border-color: var(--border-light);
  }
</style>
