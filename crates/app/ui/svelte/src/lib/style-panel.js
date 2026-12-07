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

// Styles drawer reads whose errors are silent: why Apply is refused, which
// styles are built-in vs pack, and which style layers a profile carries.

const LEVER_KEYS = [
  'exposure',
  'contrast',
  'highlights',
  'shadows',
  'clarity',
  'texture',
  'vibrance',
  'saturation',
  'sharpness',
];

/// Built-in strip and pack groups; empty packs are dropped.
export function groupStylesForPanel(packs) {
  const builtins = [];
  const groups = [];
  for (const pack of packs || []) {
    const styles = pack.substyles || [];
    if (!styles.length) continue;
    if (pack.is_builtin) {
      builtins.push(...styles.map((style) => ({ style, packName: pack.name })));
      continue;
    }
    groups.push({ id: pack.id, name: pack.name, imported: Boolean(pack.is_imported), styles });
  }
  return { builtins, groups };
}

/// Layers the profile drives, as {id, count}: parametric levers off neutral,
/// look only with LUT looks, spatial only with masks.
export function styleLayers(style) {
  if (!style) return [];
  const rows = [];
  const preview = style.adjustment_preview;
  if (preview) {
    const moved = LEVER_KEYS.filter((key) => Number(preview[key] || 0) !== 0).length;
    if (moved > 0) rows.push({ id: 'levers', count: moved });
  }
  const looks = Number(style.collection_variant_count || 0);
  if (looks > 0) rows.push({ id: 'look', count: looks });
  if (Number(style.mask_reliance_score || 0) > 0) rows.push({ id: 'masks', count: 0 });
  return rows;
}
