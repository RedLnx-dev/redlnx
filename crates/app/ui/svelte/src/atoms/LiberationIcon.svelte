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
  let { name, size = 24 } = $props();
</script>

{#if name === 'arrow'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14M13 6l6 6-6 6"/></svg>
{:else if name === 'external'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M7 17 17 7M7 7h10v10"/></svg>
{:else if name === 'icon-replay'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M4 10a8 8 0 1 1 1 7M4 4v6h6"/></svg>
{:else if name === 'lock'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3M12 14v3"/></svg>
{:else if name === 'photo'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8" cy="8" r="1.5"/><path d="m3 17 6-6 4 4 3-3 5 5"/></svg>
{:else if name === 'clock'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>
{:else if name === 'chevron'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="m9 5 7 7-7 7"/></svg>
{:else if name === 'close'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="m6 6 12 12M6 18 18 6"/></svg>
{:else if name === 'life-coffee'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9h12v7a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4V9Zm12 1h2a3 3 0 0 1 0 6h-2M7 3v3m5-3v3M2 22h18"/></svg>
{:else if name === 'life-film'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="3" width="18" height="18" rx="2"/><path d="M7 3v18M17 3v18M3 8h4m10 0h4M3 16h4m10 0h4"/></svg>
{:else if name === 'life-tv'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><rect x="2" y="6" width="20" height="14" rx="2"/><path d="m8 2 4 4 4-4M8 23h8"/></svg>
{:else if name === 'life-walk'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><circle cx="13" cy="4" r="2"/><path d="m5 12 4-3 4 1 3 4h4M9 9l-1 7-4 5m6-8 4 4v5"/></svg>
{:else if name === 'life-sleep'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M4 3v18m0-5h17v5M8 12h10a3 3 0 0 1 3 3v1H4V9h4v3Zm7-9h5l-5 5h5"/></svg>
{:else if name === 'life-book'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5C9 3 6 3 2 4v15c4-1 7-1 10 1 3-2 6-2 10-1V4c-4-1-7-1-10 1v15"/></svg>
{:else if name === 'life-run'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><circle cx="15" cy="3" r="2"/><path d="m6 10 4-3 5 3 3 3h4M11 8l-2 6 5 3-2 5M9 14l-4 4H1"/></svg>
{:else if name === 'life-horizon'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M2 18h20M6 18a6 6 0 0 1 12 0M12 4v3M3 9l2 2m14 0 2-2M4 22h16"/></svg>
{:else if name === 'camera'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 20 20" aria-hidden="true"><rect x="1.5" y="5.5" width="17" height="11" rx="2"/><circle class="accent" cx="10" cy="11" r="3"/><path d="M7 5.5 8.5 3h3l1.5 2.5"/></svg>
{:else if name === 'face'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M7 3H3v4m14-4h4v4M3 17v4h4m14-4v4h-4"/><circle class="accent" cx="12" cy="9" r="3"/><path d="M7 18a5 5 0 0 1 10 0"/></svg>
{:else if name === 'location'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><path d="M19 9c0 5-7 12-7 12S5 14 5 9a7 7 0 0 1 14 0Z"/><circle class="accent" cx="12" cy="9" r="2.5"/></svg>
{:else if name === 'processor'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="5" width="14" height="14" rx="2"/><path d="M9 2v3m6-3v3m4 4h3m-3 6h3M9 19v3m6-3v3M2 9h3m-3 6h3"/><path class="accent" d="M9 9h6v6H9z"/></svg>
{:else if name === 'care'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 240 240" aria-hidden="true"><path d="M35 120h45l18-45 32 90 18-45h57"/><circle cx="120" cy="120" r="100"/></svg>
{:else if name === 'shelter'}
<svg class="liberation-icon" width={size} height={size} viewBox="0 0 240 240" aria-hidden="true"><path d="m35 135 85-80 85 80M60 115v90h120v-90M100 205v-65h40v65"/><circle cx="120" cy="120" r="100"/></svg>
{/if}
