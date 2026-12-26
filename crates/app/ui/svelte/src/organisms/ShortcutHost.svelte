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
  import CommandPalette from '../molecules/CommandPalette.svelte';
  import ShortcutOverlay from '../molecules/ShortcutOverlay.svelte';
  import { getShortcutContext, registerShortcutHandler } from '../lib/shortcut-bridge.js';

  let paletteOpen = $state(false);
  let overlayOpen = $state(false);
  let overlayScope = $state('global');

  $effect(() => registerShortcutHandler('global.palette', {
    run: () => {
      overlayOpen = false;
      paletteOpen = true;
    },
  }));
  $effect(() => registerShortcutHandler('global.overlay', {
    run: () => {
      paletteOpen = false;
      overlayScope = getShortcutContext();
      overlayOpen = true;
    },
  }));
  $effect(() => registerShortcutHandler('global.dismiss', {
    when: () => paletteOpen || overlayOpen,
    run: () => {
      paletteOpen = false;
      overlayOpen = false;
    },
  }));
</script>

<CommandPalette open={paletteOpen} onclose={() => paletteOpen = false} />
<ShortcutOverlay open={overlayOpen} scope={overlayScope} onclose={() => overlayOpen = false} />
