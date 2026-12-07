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
  import { onDestroy, untrack } from 'svelte';
  import Icon from '../atoms/LiberationIcon.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';
  let { tr, active, motion, ondetails } = $props();
  let running = $state(false);
  // Each replay remounts the zero cards' effects from the start.
  let plays = $state(0);
  let timer;
  const zeros = [
    ['camera', 'photosUploaded', 'photoNote'], ['face', 'facesShared', 'faceNote'],
    ['location', 'coordsSent', 'coordsNote'], ['processor', 'cloudJobs', 'cloudNote'],
  ];
  // Effect seconds; the shaders count their own seconds as t / 0.578. The odometer has turned and
  // its red slash has faded by 4.9. The signal's wave has folded into the core by 1.47, when the
  // core starts to light and the ring to leave it; from there it blinks, resting lit until 3.6.
  const ZERO_REST = 4.9 * 0.578;
  const SIGNAL_BLINK = [1.47 * 0.578, 3.6 * 0.578];
  function stop() {
    clearTimeout(timer); running = false;
  }
  function replay() {
    stop();
    if (!active || !motion) return;
    running = true;
    plays += 1;
    timer = setTimeout(() => { running = false; }, 2450);
  }
  $effect(() => { if (active && motion) untrack(replay); else stop(); return stop; });
  onDestroy(stop);
</script>
<section class="privacy" class:running aria-labelledby="liberation-privacy-title">
  <div class="section-heading"><div><p class="eyebrow">{tr('kept')}</p><h2 id="liberation-privacy-title" class="arrival">{tr('stayed')}</h2></div>
    <div class="privacy-tools"><span class="seal"><Icon name="lock" size={14}/>{tr('local')}</span><button type="button" class="icon-button" onclick={replay} disabled={running || !motion} aria-label={tr('replay')}><Icon name="icon-replay" size={16}/></button></div>
  </div>
  <div class="zero-grid">
    {#each zeros as [icon, label, note] (icon)}
      {@const shown = active && (plays > 0 || !motion)}
      <div class="zero-card"><div class="number-row"><div class="digit-window"><span class="sr-only">0</span>{#key plays}{#if shown}<MotionOverlay effect={presets.zeroroll.effectId} settings={presets.zeroroll.settings} until={ZERO_REST}/>{/if}{/key}</div><span class="metric-icon"><Icon name={icon} size={48}/></span></div><p class="zero-label">{tr(label)}</p>
        <div class="signal" aria-hidden="true">{#key plays}{#if shown}<MotionOverlay effect={presets.zerosignal.effectId} settings={presets.zerosignal.settings} loop={SIGNAL_BLINK}/>{/if}{/key}</div>
        <p class="zero-state">{tr(note)}</p>
      </div>
    {/each}
  </div>
  <div class="privacy-footer"><p>{tr('privacyFooter')}</p><button type="button" class="text-link" onclick={ondetails}>{tr('zeroMeaning')}<Icon name="arrow" size={16}/></button></div>
</section>
