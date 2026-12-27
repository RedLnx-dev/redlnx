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
  // The white balance picker: the loupe says on hover whether the solver can
  // neutralize the spot.
  import LoupeEyedropper from './LoupeEyedropper.svelte';
  import { manualEdit } from '../lib/store-bridge.js';
  import { neutralPatchIssue } from '../lib/preview-geometry.js';
  import { requestWhiteBalance } from '../lib/wb-request.js';
  import { pickWbSample } from '../../features/manual-edit/api.js';

  const VERDICT = { issue: neutralPatchIssue, accepts: (result) => !!result?.solution };
  const apply = (request) => requestWhiteBalance(manualEdit, request);
</script>

<LoupeEyedropper
  mode="wb"
  shortcut="develop.wbEyedropper"
  labelKey="manualEdit.basic.wb.picker"
  cropToolKey="manualEdit.basic.wb.loupeCropTool"
  unavailableKey="manualEdit.basic.wb.loupeUnavailable"
  sample={pickWbSample}
  {apply}
  verdict={VERDICT}
/>
