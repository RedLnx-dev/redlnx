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

//! One name for one maker, camera or lens. EXIF writers spell the same thing
//! several ways ("NIKON CORPORATION" and "Nikon", "Canon EOS 6D" and
//! "EOS 6D"), and a body is sold under different names by market; the facet
//! lists and the filters fold those into one entry through the tables below.

/// The name a `Make` is listed and filtered under.
pub(crate) fn make_label(raw: &str) -> String {
    let spelling = raw.trim().to_lowercase();
    MAKE_ALIASES
        .iter()
        .find(|(_, spellings)| spellings.contains(&spelling.as_str()))
        .map_or_else(|| raw.trim().to_string(), |(label, _)| (*label).to_string())
}

/// The name a `Model` is listed and filtered under: without the maker some
/// writers put in front of it, and by its international name.
pub(crate) fn model_label(raw: &str) -> String {
    let model = raw.trim();
    let bare = MODEL_MAKE_PREFIXES
        .iter()
        .find_map(|prefix| {
            let head = model.get(..prefix.len())?;
            head.eq_ignore_ascii_case(prefix)
                .then(|| model[prefix.len()..].trim())
        })
        .filter(|bare| !bare.is_empty())
        .unwrap_or(model);
    let spelling = bare.to_lowercase();
    MODEL_ALIASES
        .iter()
        .find(|(label, aliases)| {
            label.to_lowercase() == spelling || aliases.contains(&spelling.as_str())
        })
        .map_or_else(|| bare.to_string(), |(label, _)| (*label).to_string())
}

/// What two spellings of one lens share, or `None` for a string that names no
/// lens: lowercase, without a maker in front, without a product code in
/// brackets at the end, without spaces.
pub(crate) fn lens_key(raw: &str) -> Option<String> {
    let spelling = raw.trim().to_lowercase();
    if LENS_PLACEHOLDERS.contains(&spelling.as_str()) {
        return None;
    }
    let mut name = spelling.as_str();
    if let Some(prefix) = LENS_NAME_PREFIXES
        .iter()
        .find(|prefix| name.starts_with(**prefix))
    {
        name = &name[prefix.len()..];
    }
    if name.ends_with(')')
        && let Some(open) = name.rfind(" (")
    {
        name = &name[..open];
    }
    Some(name.chars().filter(|c| !c.is_whitespace()).collect())
}

/// Canonical brand name, then every EXIF `Make` spelling that means it,
/// lowercased and trimmed.
pub(crate) const MAKE_ALIASES: &[(&str, &[&str])] = &[
    // Interchangeable-lens and compact camera makers.
    ("Canon", &["canon"]),
    ("Nikon", &["nikon", "nikon corporation"]),
    ("Sony", &["sony"]),
    (
        "Fujifilm",
        &[
            "fujifilm",
            "fujifilm corporation",
            "fuji photo film co., ltd.",
        ],
    ),
    // Olympus-branded bodies across the company's corporate names.
    (
        "Olympus",
        &[
            "olympus",
            "olympus optical co.,ltd",
            "olympus imaging corp.",
            "olympus corporation",
        ],
    ),
    // Bodies sold under the OM System brand after the imaging division
    // left Olympus; kept as a separate brand.
    ("OM System", &["om digital solutions"]),
    ("Panasonic", &["panasonic"]),
    ("Leica", &["leica", "leica camera ag"]),
    // Pentax-branded bodies across Asahi Optical, Pentax and the Pentax Ricoh
    // joint name.
    (
        "Pentax",
        &[
            "pentax",
            "pentax corporation",
            "asahi optical co.,ltd.",
            "pentax ricoh imaging",
        ],
    ),
    // Written by Pentax K bodies and by GR compacts alike: the make alone
    // cannot tell the two brands apart, so the spelling keeps its own entry.
    ("Ricoh Imaging", &["ricoh imaging company, ltd."]),
    // Ricoh-branded cameras written with the plain company name
    // (GR Digital, GXR, Caplio, THETA).
    ("Ricoh", &["ricoh"]),
    ("Sigma", &["sigma"]),
    ("Hasselblad", &["hasselblad"]),
    ("Phase One", &["phase one"]),
    ("Leaf", &["leaf"]),
    ("Mamiya", &["mamiya"]),
    ("Sinar", &["sinar"]),
    // Minolta-branded and Konica Minolta-branded cameras form one product
    // line (DiMAGE, Dynax/Maxxum); Konica's own pre-merger cameras are a
    // separate line and stay a separate brand.
    (
        "Konica Minolta",
        &[
            "konica minolta",
            "konica minolta camera, inc.",
            "minolta",
            "minolta co., ltd.",
        ],
    ),
    ("Konica", &["konica", "konica corporation"]),
    (
        "Samsung",
        &["samsung", "samsung techwin", "samsung techwin co., ltd."],
    ),
    ("Kodak", &["kodak", "eastman kodak company"]),
    (
        "Casio",
        &["casio", "casio computer co.,ltd.", "casio computer co.,ltd"],
    ),
    ("Epson", &["epson", "seiko epson corp."]),
    ("Contax", &["contax"]),
    ("Kyocera", &["kyocera"]),
    ("Sanyo", &["sanyo", "sanyo electric co.,ltd."]),
    ("Toshiba", &["toshiba"]),
    ("Sharp", &["sharp"]),
    ("HP", &["hp", "hewlett-packard"]),
    ("Agfa", &["agfa", "agfaphoto"]),
    ("Polaroid", &["polaroid"]),
    ("Zeiss", &["zeiss"]),
    // Action, cinema and 360 cameras.
    ("GoPro", &["gopro"]),
    ("Blackmagic", &["blackmagic", "blackmagic design"]),
    ("Yi", &["yi"]),
    ("Insta360", &["insta360"]),
    // Drones.
    ("DJI", &["dji"]),
    ("Parrot", &["parrot"]),
    ("Skydio", &["skydio"]),
    // Phones.
    ("Apple", &["apple"]),
    ("Google", &["google"]),
    ("Huawei", &["huawei"]),
    ("Honor", &["honor"]),
    ("Xiaomi", &["xiaomi"]),
    ("OnePlus", &["oneplus"]),
    ("Oppo", &["oppo"]),
    ("Vivo", &["vivo"]),
    ("Realme", &["realme"]),
    ("Motorola", &["motorola"]),
    ("LG", &["lg electronics", "lge"]),
    ("HTC", &["htc"]),
    ("Nokia", &["nokia"]),
    // Nokia-branded phones built by HMD write their own company name;
    // HMD also sells phones under its own brand, so it stays separate.
    ("HMD Global", &["hmd global"]),
    ("Sony Ericsson", &["sony ericsson"]),
    ("BlackBerry", &["blackberry"]),
    ("Microsoft", &["microsoft"]),
    ("Asus", &["asus"]),
    ("Lenovo", &["lenovo"]),
    ("ZTE", &["zte"]),
    ("Meizu", &["meizu"]),
    ("Fairphone", &["fairphone"]),
];

/// Make prefixes that some writers put in front of the EXIF `Model`
/// ("Canon EOS 6D", "NIKON D3100"), lowercased, with the trailing space.
/// Stripping one gives the bare model ("EOS 6D", "D3100").
pub(crate) const MODEL_MAKE_PREFIXES: &[&str] = &[
    "canon ", "nikon ", "pentax ", "ricoh ", "leica ", "sigma ", "kodak ", "oneplus ",
];

/// One camera body sold under several names: the canonical name first (the
/// European / international one), then the other regional names. Bare model
/// names (no make prefix), lowercased for the aliases, display case for the
/// canonical.
pub(crate) const MODEL_ALIASES: &[(&str, &[&str])] = &[
    // Canon EOS DSLRs: international xxxD / xxxxD name, "Rebel" in the
    // Americas, "Kiss" in Japan, a few extra Asian market names. The first
    // three generations write "DIGITAL" in the model string.
    (
        "EOS 300D",
        &["eos 300d digital", "eos digital rebel", "eos kiss digital"],
    ),
    (
        "EOS 350D",
        &[
            "eos 350d digital",
            "eos digital rebel xt",
            "eos kiss digital n",
        ],
    ),
    (
        "EOS 400D",
        &[
            "eos 400d digital",
            "eos digital rebel xti",
            "eos kiss digital x",
        ],
    ),
    ("EOS 450D", &["eos digital rebel xsi", "eos kiss x2"]),
    ("EOS 1000D", &["eos digital rebel xs", "eos kiss f"]),
    ("EOS 500D", &["eos rebel t1i", "eos kiss x3"]),
    ("EOS 550D", &["eos rebel t2i", "eos kiss x4"]),
    ("EOS 600D", &["eos rebel t3i", "eos kiss x5"]),
    ("EOS 1100D", &["eos rebel t3", "eos kiss x50"]),
    ("EOS 650D", &["eos rebel t4i", "eos kiss x6i"]),
    ("EOS 700D", &["eos rebel t5i", "eos kiss x7i"]),
    ("EOS 100D", &["eos rebel sl1", "eos kiss x7"]),
    ("EOS 1200D", &["eos rebel t5", "eos kiss x70"]),
    ("EOS 750D", &["eos rebel t6i", "eos kiss x8i"]),
    ("EOS 760D", &["eos rebel t6s", "eos 8000d"]),
    ("EOS 1300D", &["eos rebel t6", "eos kiss x80"]),
    ("EOS 800D", &["eos rebel t7i", "eos kiss x9i"]),
    ("EOS 77D", &["eos 9000d"]),
    ("EOS 200D", &["eos rebel sl2", "eos kiss x9"]),
    ("EOS 2000D", &["eos rebel t7", "eos kiss x90", "eos 1500d"]),
    ("EOS 4000D", &["eos rebel t100", "eos 3000d"]),
    (
        "EOS 250D",
        &["eos rebel sl3", "eos kiss x10", "eos 200d ii"],
    ),
    ("EOS 850D", &["eos rebel t8i", "eos kiss x10i"]),
    // Canon EOS M mirrorless: "Kiss" in Japan. The Mark II writes "M50m2".
    ("EOS M50", &["eos kiss m"]),
    ("EOS M50 Mark II", &["eos m50m2", "eos kiss m2"]),
    // Panasonic Lumix G mirrorless: European, American and Japanese names
    // of the same body. "DMC-" models predate 2017, "DC-" models follow.
    ("DMC-G7", &["dmc-g70"]),
    ("DMC-G80", &["dmc-g81", "dmc-g85", "dmc-g8"]),
    ("DC-G90", &["dc-g91", "dc-g95", "dc-g99"]),
    ("DC-G100", &["dc-g110"]),
    ("DMC-GX80", &["dmc-gx85", "dmc-gx7mk2"]),
    ("DC-GX9", &["dc-gx7mk3"]),
    ("DC-GX800", &["dc-gx850", "dc-gf9"]),
    ("DC-GX880", &["dc-gf10", "dc-gf90"]),
    // Panasonic Lumix compacts and bridge cameras: TZ in Europe, ZS in the
    // Americas, TX in Japan for the 1-inch models.
    ("DMC-TZ7", &["dmc-zs3"]),
    ("DMC-TZ10", &["dmc-zs7"]),
    ("DMC-TZ20", &["dmc-zs10"]),
    ("DMC-TZ30", &["dmc-zs20"]),
    ("DMC-TZ40", &["dmc-zs30"]),
    ("DMC-TZ60", &["dmc-zs40"]),
    ("DMC-TZ70", &["dmc-zs50"]),
    ("DMC-TZ80", &["dmc-zs60"]),
    ("DC-TZ90", &["dc-zs70"]),
    ("DC-TZ95", &["dc-zs80"]),
    ("DMC-TZ100", &["dmc-tz101", "dmc-zs100", "dmc-tx1"]),
    ("DC-TZ200", &["dc-tz202", "dc-zs200", "dc-tx2"]),
    ("DMC-LX15", &["dmc-lx10", "dmc-lx9"]),
    ("DMC-FZ300", &["dmc-fz330"]),
    ("DMC-FZ2000", &["dmc-fz2500", "dmc-fzh1"]),
    ("DC-FZ82", &["dc-fz80"]),
    // Konica Minolta DSLRs: Dynax in Europe, Maxxum in the Americas,
    // Alpha in Japan.
    ("DYNAX 7D", &["maxxum 7d", "alpha-7 digital"]),
    ("DYNAX 5D", &["maxxum 5d", "alpha sweet digital"]),
    // Pentax: K-m in Europe, K2000 in the Americas.
    ("K-m", &["k2000"]),
    // Fujifilm FinePix bridge cameras: European name, then American name.
    ("FinePix S5500", &["finepix s5100"]),
    ("FinePix S5600", &["finepix s5200"]),
    ("FinePix S6500fd", &["finepix s6000fd"]),
    ("FinePix S9500", &["finepix s9000"]),
    ("FinePix S9600", &["finepix s9100"]),
];

/// Lens strings that are not a lens: placeholders and garbage some cameras
/// or converters write. Lowercased, trimmed.
pub(crate) const LENS_PLACEHOLDERS: &[&str] = &[
    "",
    "----",
    "-- mm f/--",
    "0.0 mm f/0.0",
    "0 mm f/0",
    "0mm f/0",
    "0000000000",
    "\"0000000000\"",
    // Focal range field left at its 16-bit maximum.
    "1-65535mm",
    "65535",
    // Unknown lens on an A-mount or adapted body: zero focal, zero aperture.
    "dt 0mm f0 sam",
    "unknown",
    "unknown lens",
    "no lens",
    "none",
    "n/a",
];

/// Prefixes some writers put in front of a lens name that the camera itself
/// omits ("Fujifilm Fujinon XF16-55mmF2.8 R LM WR" vs "XF16-55mmF2.8 R LM WR").
/// Lowercased, with the trailing space. Longer prefixes come first so that
/// "fujifilm fujinon " wins over "fujifilm ".
pub(crate) const LENS_NAME_PREFIXES: &[&str] = &[
    "fujifilm fujinon ",
    "fujifilm ",
    "sony ",
    "canon ",
    "nikon ",
    "sigma ",
    "tamron ",
    "samyang ",
];
