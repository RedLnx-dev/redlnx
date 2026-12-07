// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

export function canApplyInDevelop(style) {
  return Boolean(style?.can_apply_in_develop);
}

export function provenanceKey(style) {
  if (style?.is_builtin) return 'manualEdit.stylePacks.provenanceBuiltIn';
  if (style?.is_imported) return 'manualEdit.stylePacks.provenanceImported';
  return 'manualEdit.stylePacks.provenanceTrained';
}

export function planEntryOutcome(entry) {
  if (!entry?.verdict?.adjustments) return 'invalid';
  return abstainReason(entry) ? 'abstain' : 'apply';
}

// Why the plan left the photo as it was, or null when it applies.
function abstainReason(entry) {
  const abstain = entry?.verdict?.decision?.Abstain;
  return abstain ? abstain.reason || 'Abstain' : null;
}

export function activationHasEffect(activation) {
  return Boolean(activation?.key || activation?.adjustments);
}
