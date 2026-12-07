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
  import { onDestroy } from 'svelte';
  import Icon from '../atoms/LiberationIcon.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';
  let { tr, value, precision, unit, photos, seconds, active, motion, format } = $props();
  let displayed = $state(0);
  let frame;
  $effect(() => {
    cancelAnimationFrame(frame);
    const target = value;
    if (!active || !motion || photos === 0) { displayed = target; return; }
    const start = performance.now();
    function draw(now) {
      const progress = Math.min(1, (now - start) / 1500);
      displayed = target * (1 - Math.pow(1 - progress, 3));
      if (progress < 1) frame = requestAnimationFrame(draw);
    }
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
  });
  onDestroy(() => cancelAnimationFrame(frame));
  // The decimals sit smaller than the whole part and keep `precision` digits, so the figure does
  // not jump sideways while it counts up (0.5, 0.51, 0.52 ...).
  const separator = $derived(format(1.5, 1).slice(1, -1));
  function figure(n) {
    if (!precision) return [format(n, 0), ''];
    const full = format(n, precision);
    const whole = format(Math.trunc(Number(n.toFixed(precision))), 0);
    if (!full.startsWith(whole)) return [full, ''];
    return [whole, (full.slice(whole.length) || separator).padEnd(separator.length + precision, '0')];
  }
  const parts = $derived(photos ? figure(displayed) : ['—', '']);
</script>
<section class="hero">
  <div><blockquote><h2>{tr('quote')}</h2><cite>{tr('author')}</cite></blockquote><p class="work-caption"><Icon name="photo" size={22}/><b>{format(photos, 0)}</b>{tr('photos')}</p></div>
  <div class="hero-stat" class:long-figure={format(value, precision).length > 4}><div class="hero-number"><span class="hero-clock">{#if active}<MotionOverlay effect={presets.dialorbit.effectId} settings={presets.dialorbit.settings}/>{/if}</span><span class="hero-value" aria-hidden="true">{parts[0]}<span class="hero-decimals">{parts[1]}</span></span><span class="sr-only">{photos ? format(value, precision) : '—'}</span><small>{unit}</small></div><p class="stat-label">{tr('reclaimed')}<small>{tr('estimated')}</small></p><p class="human"><Icon name="clock" size={17}/><span>{tr(!photos ? 'empty' : seconds >= 1800 && seconds <= 2700 ? 'walk' : 'timeYours')}</span></p></div>
</section>
