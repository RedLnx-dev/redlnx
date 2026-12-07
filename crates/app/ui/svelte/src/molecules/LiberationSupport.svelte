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
  import Icon from '../atoms/LiberationIcon.svelte';
  import Brand from '../atoms/LiberationBrand.svelte';
  import { REDIRECT_NGOS, REDIRECT_KOFI } from '../lib/liberation-bridge.js';
  let { tr } = $props();
  let selected = $state('emergency');
  let gallery;
  const links = [...REDIRECT_NGOS, REDIRECT_KOFI];
  const items = [
    { id: 'emergency', name: 'Emergency', title: 'care', message: 'emergencyMessage', action: 'supportEmergency', icon: 'care' },
    { id: 'unrwa', name: 'UNRWA', title: 'refugees', message: 'unrwaMessage', action: 'supportUnrwa', icon: 'shelter' },
    { id: 'fsf', name: 'FSF', title: 'freedom', message: 'fsfMessage', action: 'supportFsf' },
    { id: 'kofi', name: 'RedLnx', title: 'tools', message: 'redlnxMessage', action: 'supportRedlnx' },
  ].map(item => ({ ...item, url: links.find(link => link.id === item.id).url }));
  function hover(id) {
    if (matchMedia('(hover: hover)').matches && !gallery.contains(document.activeElement)) selected = id;
  }
  function navigate(event, index) {
    if (!['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const step = ['ArrowRight', 'ArrowDown'].includes(event.key) ? 1 : -1;
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 : (index + step + items.length) % items.length;
    gallery.querySelectorAll('.support-select')[next].focus();
  }
</script>
<section class="support-section" aria-labelledby="liberation-support-title">
  <div class="support-heading"><div><p class="eyebrow red">{tr('supportChoice')}</p><h2 id="liberation-support-title">{tr('supportTitle')}</h2></div><Brand/></div>
  <div class="support-gallery" bind:this={gallery}>
    {#each items as item, index (item.id)}
      <article class="support-card {item.id}" class:is-active={selected === item.id} onpointerenter={() => hover(item.id)}>
        <button type="button" class="support-select" aria-expanded={selected === item.id} aria-controls="liberation-support-{item.id}" onclick={() => selected = item.id} onfocus={() => selected = item.id} onkeydown={event => navigate(event, index)}><span>{item.name}</span><Icon name="arrow" size={20}/></button>
        <div class="support-body" id="liberation-support-{item.id}" inert={selected !== item.id} aria-hidden={selected !== item.id}>
          {#if item.icon}<span class="support-art"><Icon name={item.icon} size={290}/></span>{:else if item.id === 'fsf'}<pre class="code-art" aria-hidden="true">{'{\n  freedom:\n  true\n}'}</pre>{:else}<Brand mark/>{/if}
          <div class="support-caption"><p>{tr(item.title)}</p><p class="support-message">{tr(item.message)}</p><a href={item.url} target="_blank" rel="noopener noreferrer">{tr(item.action)}<Icon name="external" size={16}/></a></div>
        </div>
      </article>
    {/each}
  </div>
  <p class="support-note">{tr('supportNote')}</p>
</section>
