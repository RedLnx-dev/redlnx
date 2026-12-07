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

// SPDX-License-Identifier: AGPL-3.0-only
//
// One XMP Point Color, decoded. The XMP stores it as 19 numbers in a
// fixed order; the catalog stores the same fields as a named Lua table. The
// order was read off a photo that carries both forms, and every meaning below
// was measured on reference renders of known colours.

/// The picked colour in the format's own terms, its three corrections and the
/// three bars that shape its selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrsPointColor {
    /// HSV of linear ProPhoto RGB after the `crs:` tone stage: hue in sextants
    /// `[0, 6)`, saturation `[0, 1]`, value linear.
    pub src_hue: f32,
    pub src_sat: f32,
    pub src_lum: f32,
    /// Slider positions over 100.
    pub hue_shift: f32,
    pub sat_scale: f32,
    pub lum_scale: f32,
    pub range_amount: f32,
    /// Each bar is `[LowerNone, LowerFull, UpperFull, UpperNone]`. Hue is a
    /// window centred on the source; saturation is absolute HSV saturation;
    /// luminance is the value after an sRGB-shaped encoding.
    pub hue_range: [f32; 4],
    pub sat_range: [f32; 4],
    pub lum_range: [f32; 4],
}

const FIELDS: usize = 19;
const SCALARS: [&str; 7] = [
    "SrcHue",
    "SrcSat",
    "SrcLum",
    "HueShift",
    "SatScale",
    "LumScale",
    "RangeAmount",
];
const BARS: [&str; 3] = ["HueRange", "SatRange", "LumRange"];
const BAR_POINTS: [&str; 4] = ["LowerNone", "LowerFull", "UpperFull", "UpperNone"];

impl CrsPointColor {
    /// Either stored form: the XMP's 19 numbers or the catalog's named table.
    pub fn parse(entry: &str) -> Option<Self> {
        if entry.contains('=') {
            Self::parse_named(entry)
        } else {
            Self::parse_positional(entry)
        }
    }

    fn parse_positional(entry: &str) -> Option<Self> {
        let values = entry
            .split(',')
            .map(|value| value.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
            .collect::<Option<Vec<_>>>()?;
        (values.len() == FIELDS).then(|| Self::from_fields(&values))
    }

    fn parse_named(entry: &str) -> Option<Self> {
        let mut values = Vec::with_capacity(FIELDS);
        for key in SCALARS {
            values.push(named_number(entry, key)?);
        }
        for bar in BARS {
            let table = named_table(entry, bar)?;
            for point in BAR_POINTS {
                values.push(named_number(table, point)?);
            }
        }
        Some(Self::from_fields(&values))
    }

    /// The record the format writes for an empty slot: all 19 fields at -1.
    /// It selects no colour and corrects nothing.
    pub fn is_placeholder(&self) -> bool {
        [
            self.src_hue,
            self.src_sat,
            self.src_lum,
            self.hue_shift,
            self.sat_scale,
            self.lum_scale,
            self.range_amount,
        ]
        .into_iter()
        .chain(self.hue_range)
        .chain(self.sat_range)
        .chain(self.lum_range)
        .all(|value| value == -1.0)
    }

    fn from_fields(v: &[f32]) -> Self {
        Self {
            src_hue: v[0],
            src_sat: v[1],
            src_lum: v[2],
            hue_shift: v[3],
            sat_scale: v[4],
            lum_scale: v[5],
            range_amount: v[6],
            hue_range: [v[7], v[8], v[9], v[10]],
            sat_range: [v[11], v[12], v[13], v[14]],
            lum_range: [v[15], v[16], v[17], v[18]],
        }
    }

    /// The XMP form, whichever form it was read from.
    pub fn to_xmp(&self) -> String {
        [
            self.src_hue,
            self.src_sat,
            self.src_lum,
            self.hue_shift,
            self.sat_scale,
            self.lum_scale,
            self.range_amount,
        ]
        .into_iter()
        .chain(self.hue_range)
        .chain(self.sat_range)
        .chain(self.lum_range)
        .map(|value| format!("{value:.6}"))
        .collect::<Vec<_>>()
        .join(", ")
    }
}

/// `key = <number>` as a whole word.
fn named_number(text: &str, key: &str) -> Option<f32> {
    let rest = after_key(text, key)?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(rest.len());
    rest[..end].parse::<f32>().ok().filter(|v| v.is_finite())
}

/// The inside of `key = { ... }`.
fn named_table<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let rest = after_key(text, key)?.strip_prefix('{')?;
    Some(&rest[..rest.find('}')?])
}

fn after_key<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(found) = text[from..].find(key) {
        let start = from + found;
        let end = start + key.len();
        let word_start = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric());
        let rest = text[end..].trim_start();
        if word_start && let Some(value) = rest.strip_prefix('=') {
            return Some(value.trim_start());
        }
        from = end;
    }
    None
}
