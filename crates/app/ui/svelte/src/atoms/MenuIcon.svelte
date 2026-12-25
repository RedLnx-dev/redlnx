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
  import CollectionIcon from './CollectionIcon.svelte';
  import FolderIcon from './FolderIcon.svelte';

  let { name = '', size = 16 } = $props();
</script>

{#if name === 'collection'}
  <CollectionIcon {size} />
{:else if name === 'folder'}
  <FolderIcon {size} />
{:else}
  <svg class="menu-icon" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
    {#if name === 'chevron-right'}
      <path d="m9 5 7 7-7 7" />
    {:else if name === 'chevron-left'}
      <path d="M14.5 6 8.5 12l6 6" />
    {:else if name === 'develop'}
      <path d="M4 7h16M4 12h16M4 17h16" />
      <circle cx="9" cy="7" r="2" />
      <circle cx="15" cy="12" r="2" />
      <circle cx="7" cy="17" r="2" />
    {:else if name === 'print'}
      <path d="M7.5 9V4.5h9V9" />
      <path d="M7.5 16.5h-2a1 1 0 01-1-1V10a1 1 0 011-1h13a1 1 0 011 1v5.5a1 1 0 01-1 1h-2" />
      <path d="M7.5 13.5h9v6h-9zM16.5 11.3h.01" />
    {:else if name === 'link'}
      <path d="M10.5 13.5l3-3" />
      <path d="M9.5 10.5l-3 3a2.8 2.8 0 004 4l3-3M14.5 13.5l3-3a2.8 2.8 0 00-4-4l-3 3" />
    {:else if name === 'lock'}
      <path d="M6.5 11h11v8h-11zM9 11V8a3 3 0 016 0v3" />
    {:else if name === 'undo'}
      <path d="M8.5 5L5 8.5 8.5 12" />
      <path d="M5 8.5h9a5 5 0 010 10H9" />
    {:else if name === 'redo'}
      <path d="M15.5 5L19 8.5 15.5 12" />
      <path d="M19 8.5h-9a5 5 0 000 10h5" />
    {:else if name === 'first'}
      <path d="M17.5 6l-6 6 6 6M7 6v12" />
    {:else if name === 'last'}
      <path d="M6.5 6l6 6-6 6M17 6v12" />
    {:else if name === 'move'}
      <path d="M12 4.5v15M4.5 12h15M9.5 7L12 4.5 14.5 7M9.5 17l2.5 2.5 2.5-2.5M7 9.5L4.5 12 7 14.5M17 9.5l2.5 2.5-2.5 2.5" />
    {:else if name === 'turn'}
      <path d="M8 9.5h9.5v9H8z" />
      <path d="M4.5 13V9a4 4 0 014-4H13M10.5 2.5L13 5l-2.5 2.5" />
    {:else if name === 'pick'}
      <path d="M7 4v16M7 5.5h10l-2.6 3.4L17 12.5H7" />
    {:else if name === 'reject'}
      <path d="M6.5 6.5l11 11M17.5 6.5l-11 11" />
    {:else if name === 'heart'}
      <path
        stroke-linejoin="miter"
        d="M6.5 5.4H10.9V7.6H13.1V5.4H17.5V7.6H19.7V12H17.5V14.2H15.3V16.4H13.1V18.6H10.9V16.4H8.7V14.2H6.5V12H4.3V7.6H6.5Z"
      />
    {:else if name === 'unflag'}
      <circle cx="12" cy="12" r="7.5" />
      <path d="M8.5 12h7" />
    {:else if name === 'copy'}
      <path d="M9.5 9.5h10v10h-10z" />
      <path d="M15.5 5.5H5.5v10" />
    {:else if name === 'paste'}
      <path d="M9 5.5H7a1 1 0 00-1 1v12a1 1 0 001 1h10a1 1 0 001-1v-12a1 1 0 00-1-1h-2" />
      <path d="M9.5 3.5h5v3h-5z" />
    {:else if name === 'batch'}
      <path d="M12 4l8 4-8 4-8-4z" />
      <path d="M4 14l8 4 8-4" />
    {:else if name === 'time'}
      <circle cx="12" cy="12" r="7.5" />
      <path d="M12 7.5V12l3 2" />
    {:else if name === 'location'}
      <path d="M19 10c0 5-7 11-7 11S5 15 5 10a7 7 0 0 1 14 0z" />
      <circle cx="12" cy="10" r="2.5" />
    {:else if name === 'map'}
      <path d="m3 5 6-2 6 2 6-2v16l-6 2-6-2-6 2zM9 3v16M15 5v16" />
    {:else if name === 'regroup'}
      <path d="M19 8.5A7.5 7.5 0 0 0 5.6 7M5 15.5A7.5 7.5 0 0 0 18.4 17" />
      <path d="M19.5 4v4.5H15M4.5 20v-4.5H9" />
    {:else if name === 'person'}
      <circle cx="12" cy="8" r="3.5" /><path d="M5 20a7 7 0 0 1 14 0" />
    {:else if name === 'calendar'}
      <path d="M4.5 6.5h15v13h-15zM4.5 10.5h15M9 4.5v4M15 4.5v4" />
    {:else if name === 'compare'}
      <path d="M4.5 5.5h15v13h-15z" />
      <path d="M12 5.5v13" />
    {:else if name === 'reveal'}
      <path d="M18.5 14.5V18a1 1 0 01-1 1H6a1 1 0 01-1-1V6.5a1 1 0 011-1h3.5" />
      <path d="M14 5.5h5v5M19 5.5l-7 7" />
    {:else if name === 'transfer'}
      <path d="M4 8.5h14m-3-3 3 3-3 3" />
      <path d="M20 15.5H6m3-3-3 3 3 3" />
    {:else if name === 'relocate'}
      <path d="M4 6.5a1 1 0 011-1h4.5l2 2h7.5a1 1 0 011 1v9a1 1 0 01-1 1H5a1 1 0 01-1-1z" />
      <path d="M9.5 13h5m-2 -2 2 2-2 2" />
    {:else if name === 'remove'}
      <path d="M5 7.5h14" />
      <path d="M10 7.5v-2h4v2" />
      <path d="M6.8 7.5l.9 11.1a1 1 0 001 .9h6.6a1 1 0 001-.9l.9-11.1" />
      <path d="M10.5 10.5v6M13.5 10.5v6" />
    {:else if name === 'target'}
      <circle cx="12" cy="12" r="7.5" />
      <circle cx="12" cy="12" r="2.5" />
    {:else if name === 'filter'}
      <path d="M4 5h16l-6.5 7.5V18l-3 1.5v-7z" />
    {:else if name === 'rename'}
      <path d="M4.5 19.5l1.2-4.2L15.6 5.4l3 3-10.1 10.1z" />
      <path d="M13.8 7.2l3 3" />
    {:else if name === 'cover'}
      <path d="M4.5 5.5h15v13h-15z" />
      <path d="M4.5 15l4.5-4.5 3.5 3.5 3-3 4 4" />
      <circle cx="9" cy="9" r="1.5" />
    {:else if name === 'cull'}
      <path d="M4.5 5.5h15l-6 7v6.5l-3 1.5v-8z" />
    {:else if name === 'train'}
      <circle cx="12" cy="12" r="7.5" />
      <circle cx="12" cy="12" r="3" />
    {:else if name === 'pin'}
      <path d="M14.5 3.5l6 6-2.5 1-3 3 .5 4-8-8 4 .5 3-3z" />
      <path d="M8.5 15.5L4 20" />
    {:else if name === 'add'}
      <path d="M12 5v14M5 12h14" />
    {:else if name === 'check'}
      <path d="M5 12.5l4.5 4.5L19 7" />
    {:else if name === 'hide'}
      <path d="M2.8 12s3.6-6 9.2-6 9.2 6 9.2 6-3.6 6-9.2 6-9.2-6-9.2-6z" />
      <circle cx="12" cy="12" r="2.5" />
      <path d="M4 20 20 4" />
    {:else if name === 'view'}
      <path d="M2.8 12s3.6-6 9.2-6 9.2 6 9.2 6-3.6 6-9.2 6-9.2-6-9.2-6z" />
      <circle cx="12" cy="12" r="2.5" />
    {:else if name === 'zoom-in'}
      <circle cx="10.5" cy="10.5" r="6" />
      <path d="M15 15l4.5 4.5M10.5 7.5v6M7.5 10.5h6" />
    {:else if name === 'zoom-out'}
      <circle cx="10.5" cy="10.5" r="6" />
      <path d="M15 15l4.5 4.5M7.5 10.5h6" />
    {:else if name === 'collection-add'}
      <path d="M5 5.5h9a1 1 0 011 1v1H4v-1a1 1 0 011-1z" />
      <path d="M3.5 9a1 1 0 011-1h10a1 1 0 011 1v7a1 1 0 01-1 1h-10a1 1 0 01-1-1z" />
      <path d="M19 13.5v5M16.5 16h5" />
    {:else if name === 'collection-remove'}
      <path d="M5 5.5h9a1 1 0 011 1v1H4v-1a1 1 0 011-1z" />
      <path d="M3.5 9a1 1 0 011-1h10a1 1 0 011 1v7a1 1 0 01-1 1h-10a1 1 0 01-1-1z" />
      <path d="M16.5 16h5" />
    {:else if name === 'delete-disk'}
      <path d="M4.5 8h15a1 1 0 011 1v6a1 1 0 01-1 1h-15a1 1 0 01-1-1v-6a1 1 0 011-1z" />
      <path d="M7 10.5l4 4M11 10.5l-4 4" />
      <circle cx="17.5" cy="12" r="1" />
    {:else if name === 'select-all'}
      <path d="M4.5 4.5h6v6h-6zM13.5 4.5h6v6h-6zM4.5 13.5h6v6h-6z" />
      <path d="M13.5 17l2.5 2.5 4-5" />
    {:else if name === 'clear-selection'}
      <path d="M4.5 4.5h6v6h-6zM13.5 4.5h6v6h-6zM4.5 13.5h6v6h-6z" />
      <path d="M14 14l5.5 5.5M19.5 14l-5.5 5.5" />
    {/if}
  </svg>
{/if}

<style>
  .menu-icon {
    display: block;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
