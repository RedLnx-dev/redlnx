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
  import { libraryFaceCrop, libraryFaceCropUrl } from '../lib/library-bridge.js';
  import { faceCrops } from '../lib/library/face-crops.svelte.js';

  let { detectionId } = $props();
  let url = $state(null);
  let node = $state(null);

  // The crop loads once the face nears the viewport, and a face that left
  // the page drops its request from the shared preview queue.
  $effect(() => {
    void faceCrops.revision;
    const id = String(detectionId);
    url = libraryFaceCropUrl(id);
    if (url || !node) return;
    let live = true;
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        libraryFaceCrop(id, () => live)
          .then(() => live && (url = libraryFaceCropUrl(id)))
          .catch(() => {});
      },
      { rootMargin: '400px' },
    );
    observer.observe(node);
    return () => {
      live = false;
      observer.disconnect();
    };
  });
</script>

<span class="face" bind:this={node}>
  {#if url}<img src={url} alt="" draggable="false" />{/if}
</span>

<style>
  .face {
    display: block;
    width: 100%;
    height: 100%;
  }

  .face img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
