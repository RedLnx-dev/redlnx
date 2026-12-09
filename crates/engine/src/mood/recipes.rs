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

//! The Mood recipes: what each control puts on the levers at full travel, and
//! how a photo's scene and content bend it.
//!
//! Knobs run `-200..=200` (Recovery `0..=200`): `100` is the
//! normal full-travel recipe, past `100` extrapolates cleanly for extreme
//! scenes. Color at its lower stop (`-200`) switches into monochrome (`B&W`).
//!
//! The rose is Cartesian and orthogonal by axis:
//! - X (`Dreamy` − ↔ `Crispy` +): optical light character, micro-contrast and
//!   pastel vs crisp chroma separation.
//! - Y (`Airy` − ↔ `Moody` +): tonal key, highlight protection / shadow
//!   density and framing weight, without injecting hidden colour-wheel casts
//!   or Classic-only HSL edits (so skin stays intact in Colorist mode).

use std::collections::BTreeMap;

use redlnx_common::{DevelopSettings, MOOD_KNOB_LIMIT, MoodFacts, MoodPositions};

/// ISO up to which smart noise reduction is the classic luminance NR.
pub const SMART_NR_CLASSIC_MAX_ISO: u32 = 400;

/// What the controls add, per lever, before clamping.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Contribution {
    pub levers: BTreeMap<&'static str, f32>,
    pub grading: BTreeMap<&'static str, [f32; 2]>,
    /// The as-shot temperature and tint the white balance levers are written
    /// to first, on a photo left As Shot.
    pub wb_seed: Option<[f32; 2]>,
}

impl Contribution {
    fn add(&mut self, key: &'static str, amount: f32) {
        if amount != 0.0 && amount.is_finite() {
            *self.levers.entry(key).or_insert(0.0) += amount;
        }
    }

    /// A bipolar row: `pos` at `+1`, `neg` at `-1` (a key missing from `neg`
    /// mirrors `pos`), scaled by `value`.
    fn row(&mut self, value: f32, pos: &[(&'static str, f32)], neg: &[(&'static str, f32)]) {
        if value >= 0.0 {
            for &(key, amount) in pos {
                self.add(key, amount * value);
            }
        } else {
            for &(key, amount) in pos {
                let amount = neg
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map_or(amount, |&(_, n)| -n);
                self.add(key, amount * value);
            }
        }
    }

    /// Move the grading wheel `key` by `point`.
    fn tint(&mut self, key: &'static str, point: [f32; 2]) {
        if point != [0.0, 0.0] {
            let at = self.grading.entry(key).or_insert([0.0; 2]);
            *at = [at[0] + point[0], at[1] + point[1]];
        }
    }
}

/// How a photo bends the recipes: its facts, or neutral when it has none.
struct Photo {
    scene: String,
    person: bool,
    luma: f32,
    highlights: f32,
    warmth: f32,
    contrast: f32,
}

impl Photo {
    fn of(facts: Option<&MoodFacts>) -> Self {
        match facts {
            Some(f) => Self {
                scene: f.scene.clone(),
                person: f.person,
                luma: f.luma,
                highlights: f.highlights,
                warmth: f.warmth,
                contrast: f.contrast,
            },
            // The rows without scene: mid-key, no clipped lights, neutral
            // colour, average spread.
            None => Self {
                scene: String::new(),
                person: false,
                luma: 0.45,
                highlights: 0.0,
                warmth: 0.0,
                contrast: 0.22,
            },
        }
    }
}

fn ramp(value: f32, from: f32, to: f32) -> f32 {
    ((value - from) / (to - from)).clamp(0.0, 1.0)
}

/// Everything the controls put on the levers of a photo whose levers, with
/// the old Mood taken away, are `base`.
pub(super) fn contribution(
    positions: &MoodPositions,
    monochrome: bool,
    smart_nr: bool,
    facts: Option<&MoodFacts>,
    as_shot: Option<[f32; 2]>,
    base: &DevelopSettings,
) -> Contribution {
    let photo = Photo::of(facts);
    let mut c = Contribution::default();
    white_balance(
        &mut c,
        positions.warmth / 100.0,
        positions.tint / 100.0,
        &photo,
        as_shot,
        base,
    );
    brightness(&mut c, positions.brightness / 100.0, &photo);
    contrast(&mut c, positions.contrast / 100.0, &photo);
    let is_mono = monochrome || positions.color <= -MOOD_KNOB_LIMIT;
    if is_mono {
        c.add("monochrome", 1.0);
    } else {
        color(&mut c, positions.color / 100.0, &photo);
    }
    presence(&mut c, positions.presence / 100.0, &photo);
    recovery(&mut c, positions.recovery / 100.0, &photo);
    rose(
        &mut c,
        positions.rose_x / 100.0,
        positions.rose_y / 100.0,
        &photo,
    );
    for (key, point) in [
        ("cg_shadows", positions.shadows),
        ("cg_midtones", positions.midtones),
        ("cg_highlights", positions.highlights),
        ("cg_global", positions.global),
    ] {
        c.tint(key, point);
    }
    if smart_nr {
        let classic = base.iso.is_none_or(|iso| iso <= SMART_NR_CLASSIC_MAX_ISO);
        if classic {
            c.add(
                "nr_luminance",
                100.0 - base.noise_reduction.luminance as f32,
            );
        } else {
            c.add(
                "ai_denoise_strength",
                100.0 - base.ai_denoise.render_strength() * 100.0,
            );
        }
    }
    c
}

/// Mired shift of Warmth at full travel: a 5500 K photo to about 7300 K
/// warmer, 4400 K cooler.
const WARMTH_MIRED: f32 = 45.0;
/// Tint lever units at full travel.
const TINT_RANGE: f32 = 40.0;

/// White balance from where the photo's stands, `-1..=1` each: Warmth an
/// equal step in mired either way (less toward the cast the photo already
/// has, more away from it), Tint from green to magenta. A photo left As Shot
/// (temperature 0) starts from `as_shot`; without it there is nothing to
/// shift, as on a photo that is not a RAW.
fn white_balance(
    c: &mut Contribution,
    warmth: f32,
    tint: f32,
    photo: &Photo,
    as_shot: Option<[f32; 2]>,
    base: &DevelopSettings,
) {
    if warmth == 0.0 && tint == 0.0 {
        return;
    }
    let kelvin = if base.temperature > 0 {
        base.temperature as f32
    } else {
        match as_shot {
            Some(seed) if seed[0] > 0.0 => {
                c.wb_seed = Some(seed);
                seed[0]
            }
            _ => return,
        }
    };
    let lean = (1.0 - 0.4 * photo.warmth * warmth.signum()).clamp(0.6, 1.4);
    let mired = (1.0e6 / kelvin - WARMTH_MIRED * warmth * lean).clamp(20.0, 500.0);
    c.add("temperature", 1.0e6 / mired - kelvin);
    c.add("tint", TINT_RANGE * tint);
}

/// Global tonal key up or down. Going up on a photo that already carries
/// near-clipped lights holds highlights and whites back right from zero
/// instead of pushing them past clipping; going down pulls highlights cleanly
/// before crushing shadows.
fn brightness(c: &mut Contribution, v: f32, photo: &Photo) {
    if v == 0.0 {
        return;
    }
    let lights = ramp(photo.highlights, 0.0, 0.04);
    let key_gain = if v > 0.0 {
        (1.0 + (0.45 - photo.luma) * 1.6).clamp(0.75, 1.35)
    } else {
        (1.0 - (0.45 - photo.luma) * 1.6).clamp(0.75, 1.35)
    };
    if v > 0.0 {
        let past = ramp(v, 1.0, 2.0);
        c.add("exposure", 0.70 * key_gain * v);
        c.add("shadows", 28.0 * v);
        c.add("blacks", 4.0 * v);
        // Safe on mid-key frames (+8/+10); smoothly switches to protection as
        // soon as the photo carries bright highlights so windows/dresses stay intact.
        c.add("highlights", (8.0 - 33.0 * lights) * v - 25.0 * past);
        c.add("whites", (10.0 - 22.0 * lights) * v - 12.0 * past);
    } else {
        let d = -v;
        c.add("exposure", -0.70 * key_gain * d);
        c.add("highlights", -(18.0 + 14.0 * lights) * d);
        c.add("whites", -14.0 * d);
        c.add("shadows", -10.0 * d);
        c.add("blacks", -4.0 * d);
    }
}

/// Pure tonal contrast: positive adds punch without over-stacking micro-contrast;
/// negative softens tonal separation cleanly via highlight/shadow relief rather
/// than washing midtones into grey mud.
fn contrast(c: &mut Contribution, v: f32, photo: &Photo) {
    if v == 0.0 {
        return;
    }
    let skin = if photo.person { 0.5 } else { 1.0 };
    if v > 0.0 {
        let g = 1.0 - ramp(photo.contrast, 0.26, 0.38) * 0.28;
        let past = ramp(v, 1.0, 2.0);
        let (base_c, base_blacks) = if photo.scene == "event:concert" {
            (32.0, -18.0)
        } else {
            (26.0, -14.0)
        };
        c.add("contrast", base_c * g * v);
        c.add("clarity", 12.0 * g * skin * v);
        c.add("dehaze", (3.0 * v.min(1.0) + 1.0 * past) * g);
        c.add("blacks", base_blacks * g * v);
        c.add("ceq_coarse", 14.0 * g * v);
        c.add("ceq_edge", 8.0 * g * v);
        c.add("highlights", -8.0 * g * v);
        // Past 100 keep shadows open and add chroma contrast rather than crushing blacks.
        c.add("blacks", -0.5 * base_blacks * g * past);
        c.add("shadows", 12.0 * past);
        c.add("chroma_contrast", 16.0 * past * skin_chroma(photo));
    } else {
        let d = -v;
        c.add("contrast", -24.0 * d);
        c.add("highlights", -18.0 * d);
        c.add("shadows", 16.0 * d);
        c.add("blacks", 6.0 * d);
        c.add("ceq_coarse", -8.0 * d);
    }
}

/// Dynamic-range recovery, `0..=2` (unipolar): pulls highlights down and lifts
/// shadows on the orthogonal EIGF bands (`tone_log.rs`), anchored with a light
/// black pin and subtle coarse contrast so rescued frames stay dimensional
/// rather than flat HDR.
fn recovery(c: &mut Contribution, v: f32, photo: &Photo) {
    let v = v.clamp(0.0, 2.0);
    if v == 0.0 {
        return;
    }
    let lights = ramp(photo.highlights, 0.0, 0.06);
    let spread = ramp(photo.contrast, 0.16, 0.32);
    let skin = if photo.person { 0.6 } else { 1.0 };
    c.add("highlights", -(55.0 + 35.0 * lights) * v);
    c.add("shadows", (45.0 + 25.0 * spread) * v);
    c.add("whites", -18.0 * lights * v);
    c.add("blacks", -6.0 * v.min(1.5));
    c.add("ceq_coarse", 5.0 * v.min(1.0) * skin);
}

/// How much colour contrast a photo takes: less on a person.
fn skin_chroma(photo: &Photo) -> f32 {
    if photo.person { 0.6 } else { 1.0 }
}

/// Organic colour richness: positive mixes the Colorist's Purity with skin-safe Vibrance
/// and CAM16 Chroma Contrast; negative glides monotonically toward full
/// desaturation up to `-199`, right before the `-200` stop enters true
/// monochrome (`B&W`).
fn color(c: &mut Contribution, v: f32, photo: &Photo) {
    if v == 0.0 {
        return;
    }
    let chroma = skin_chroma(photo);
    if v > 0.0 {
        let past = ramp(v, 1.0, 2.0);
        let room = if photo.person {
            0.65
        } else if photo.scene == "event:concert" {
            0.70
        } else {
            1.0
        };
        c.add("colorist_purity", (28.0 * v + 26.0 * past) * room);
        c.add("vibrance", 26.0 * v + 18.0 * past);
        c.add("chroma_contrast", (18.0 * v + 12.0 * past) * chroma);
    } else {
        // Smooth monotonic fade across 0..-200 so entering B&W at -200 has no jump.
        let t = (-v / 2.0).clamp(0.0, 1.0);
        c.add("colorist_purity", -35.0 * t);
        c.add("vibrance", -70.0 * t);
        c.add("saturation", -75.0 * t * t);
        c.add("chroma_contrast", -20.0 * t);
    }
}

/// Surface texture and edge bite going up (skin halved); smooth softening and
/// subtle highlight bloom going down.
fn presence(c: &mut Contribution, v: f32, photo: &Photo) {
    if v == 0.0 {
        return;
    }
    let skin = if photo.person && v > 0.0 { 0.5 } else { 1.0 };
    c.row(
        v,
        &[
            ("texture", 36.0 * skin),
            ("clarity", 18.0 * skin),
            ("sharpen_amount", 22.0),
            ("ceq_fine", 32.0 * skin),
            ("ceq_edge", 14.0),
        ],
        &[
            ("texture", -35.0),
            ("clarity", -25.0),
            ("sharpen_amount", -18.0),
            ("ceq_fine", -32.0),
            ("ceq_edge", -16.0),
        ],
    );
    if v < 0.0 {
        let d = -v;
        c.add(
            "bloom_strength",
            8.0 * ramp(d, 0.25, 1.0) + 6.0 * ramp(d, 1.0, 2.0),
        );
    }
}

/// How far along one side of a rose axis the point is: `amount` scales the
/// recipe on a responsive curve (`0.35d + 0.65d²`, no dead zone near the
/// centre), `distance` reads thresholds.
struct Reach {
    amount: f32,
    distance: f32,
}

impl Reach {
    fn along(distance: f32) -> Self {
        let distance = distance.clamp(0.0, 1.0);
        Self {
            amount: 0.35 * distance + 0.65 * distance * distance,
            distance,
        }
    }

    /// A threshold read on the distance from the centre.
    fn between(&self, from: f32, to: f32) -> f32 {
        ramp(self.distance, from, to)
    }

    /// Thresholded travel for optical diffusion and halation effects: stays
    /// off near the centre so gentle moves never trigger glow, ramps cleanly
    /// toward the stop.
    fn optics(&self) -> f32 {
        self.between(0.25, 1.0)
    }
}

/// The rose, Cartesian and orthogonal: Dreamy (−) ↔ Crispy (+) across,
/// Airy (−) ↔ Moody (+) up. Each quadrant adds only a light synergy mix on top.
fn rose(c: &mut Contribution, x: f32, y: f32, photo: &Photo) {
    let (across, up) = (Reach::along(x.abs()), Reach::along(y.abs()));
    match x {
        x if x < 0.0 => dreamy(c, &across, photo),
        x if x > 0.0 => crispy(c, &across, photo),
        _ => {}
    }
    match y {
        y if y > 0.0 => moody(c, &up, photo),
        y if y < 0.0 => airy(c, &up, photo),
        _ => {}
    }
    let corner = across.amount * up.amount;
    if corner > 0.0 {
        match (x < 0.0, y > 0.0) {
            (true, true) => dreamy_moody(c, corner, &across, &up, photo),
            (true, false) => dreamy_airy(c, corner, &across, &up, photo),
            (false, true) => crispy_moody(c, corner, photo),
            (false, false) => crispy_airy(c, corner, &across, &up, photo),
        }
    }
}

/// Optical diffusion and pastel colour softening: Pro-Mist as primary coloured
/// highlight spill + subtle diffusion, warm Halation accent and restrained
/// Orton softness so eyes keep definition, paired with strong pastel chroma
/// compression (`chroma_contrast` negative + skin-safe `vibrance` lift +
/// softened Colorist Purity).
fn dreamy(c: &mut Contribution, reach: &Reach, photo: &Photo) {
    let warm = ramp(photo.warmth, 0.0, 0.2);
    let lights = ramp(photo.highlights, 0.0, 0.04);
    let a = reach.amount;
    let o = reach.optics();
    c.add("pro_mist_strength", o * (12.0 + 4.0 * lights));
    c.add("halation_strength", o * (12.0 + 10.0 * warm));
    c.add("soften_mix", o * 16.0);
    c.add("clarity", a * -16.0);
    c.add("texture", a * -12.0);
    c.add("contrast", a * -8.0);
    c.add("curve_black", a * 0.012);
    c.add("dehaze", a * -6.0);
    // Pastel chroma signature: compresses punchy hues toward luminous pastels.
    c.add("chroma_contrast", a * -26.0);
    c.add("vibrance", a * 14.0);
    c.add("colorist_purity", a * -10.0);
}

/// Halo-free 3D pop and tactile bite: drives the edge-stopped `crisp` operator
/// smoothly from zero with balanced local contrast and clean chroma separation;
/// skin keeps half the texture/clarity and softer chroma contrast.
fn crispy(c: &mut Contribution, reach: &Reach, photo: &Photo) {
    let skin = if photo.person { 0.5 } else { 1.0 };
    let flat = 1.0 - ramp(photo.contrast, 0.15, 0.30);
    let lights = ramp(photo.highlights, 0.0, 0.04);
    let a = reach.amount;
    c.add("crisp_strength", a * 52.0 * (0.7 + 0.3 * flat));
    c.add("clarity", a * 18.0 * skin);
    c.add("texture", a * 16.0 * skin);
    c.add("ceq_fine", a * 18.0 * skin);
    c.add("ceq_edge", a * 14.0);
    c.add("sharpen_amount", a * 14.0);
    c.add("dehaze", a * 6.0);
    c.add("contrast", a * 8.0 * (0.6 + 0.4 * flat));
    c.add("blacks", a * -6.0);
    c.add("whites", a * 6.0 * (1.0 - lights));
    c.add("colorist_purity", a * 8.0);
    c.add("vibrance", a * 8.0);
    c.add("chroma_contrast", a * 18.0 * skin_chroma(photo));
}

/// How much darkening a photo takes: whole at mid key, more on a bright photo,
/// down to 0.3 on one already dark, whose shadows have nowhere left to go.
fn low_key(photo: &Photo) -> f32 {
    (1.0 - (0.45 - photo.luma) * 2.0).clamp(0.3, 1.4)
}

/// Dense, dramatic low key: pulls lights and mid-upper tones down, anchors
/// blacks with a touch of matte toe and Dark Orton depth, frames edges with a
/// progressive vignette, and cools/deepens chroma without hidden wheel casts
/// or Classic-only HSL edits.
fn moody(c: &mut Contribution, reach: &Reach, photo: &Photo) {
    let key = low_key(photo);
    let a = reach.amount;
    c.add("exposure", a * -0.25 * key);
    c.add("tc_param_lights", a * -20.0);
    c.add("highlights", a * -28.0);
    c.add("whites", a * -10.0);
    c.add("contrast", a * 10.0);
    c.add("blacks", a * -10.0 * key);
    c.add("curve_black", a * 0.015);
    c.add("dark_orton_strength", reach.optics() * 26.0 * key);
    c.add("colorist_purity", a * -6.0);
    c.add("vibrance", a * -10.0);
    c.add("chroma_contrast", a * 10.0 * skin_chroma(photo));
    c.add(
        "pcv_amount",
        -32.0 * reach.between(0.35, 1.0) * key.min(1.0),
    );
}

/// Luminous editorial high key: opens shadows and lifts key while protecting
/// highlights strongly (e.g. bright fabrics/windows), keeps clean blacks
/// instead of milky washout, adds subtle highlight Pro-Mist glow, and shifts
/// colour into luminous pastel with skin-safe vibrance.
fn airy(c: &mut Contribution, reach: &Reach, photo: &Photo) {
    let key = (1.0 + (0.45 - photo.luma) * 1.8).clamp(0.6, 1.35)
        * (1.0 - (photo.highlights * 10.0).min(0.55));
    let recovery = 1.0 + (photo.highlights * 20.0).min(2.0);
    let lights = ramp(photo.highlights, 0.0, 0.04);
    let a = reach.amount;
    c.add("exposure", a * 0.45 * key);
    c.add("shadows", a * 48.0);
    c.add("blacks", a * 4.0);
    c.add("highlights", a * -32.0 * recovery);
    c.add("contrast", a * -14.0);
    c.add("clarity", a * -8.0);
    c.add("pro_mist_strength", reach.optics() * 6.0 * lights);
    c.add("chroma_contrast", a * -16.0);
    c.add("vibrance", a * 14.0);
    c.add("colorist_purity", a * -8.0);
}

/// Dreamy + Moody: warm halation glow over deeper low-key density, easing back
/// Pro-Mist slightly so the three diffusion layers stay sculpted, not hazy.
fn dreamy_moody(c: &mut Contribution, corner: f32, across: &Reach, up: &Reach, photo: &Photo) {
    let oc = across.optics() * up.optics();
    c.add("pro_mist_strength", oc * -4.0);
    c.add("halation_strength", oc * 6.0);
    c.add("dark_orton_strength", oc * 6.0 * low_key(photo));
    c.add("chroma_contrast", corner * -6.0);
}

/// Dreamy + Airy: ethereal chromatic bloom and highlight softness without
/// double-stacking Pro-Mist or washing chroma past pastel.
fn dreamy_airy(c: &mut Contribution, corner: f32, across: &Reach, up: &Reach, photo: &Photo) {
    let lights = ramp(photo.highlights, 0.0, 0.04);
    let oc = across.optics() * up.optics();
    c.add("pro_mist_strength", oc * -6.0 * lights);
    c.add("bloom_strength", oc * 12.0);
    c.add("highlights", corner * -10.0);
    c.add("vibrance", corner * 6.0);
}

/// Crispy + Moody: editorial grit with restrained bleach bypass.
fn crispy_moody(c: &mut Contribution, corner: f32, photo: &Photo) {
    let skin = if photo.person { 0.5 } else { 1.0 };
    c.add("bleach_strength", corner * 28.0);
    c.add("contrast", corner * 8.0);
    c.add("clarity", corner * 8.0 * skin);
}

/// Crispy + Airy: clean, bright editorial pop, clearing Airy's Pro-Mist veil
/// so fine detail stays crystal-sharp.
fn crispy_airy(c: &mut Contribution, corner: f32, across: &Reach, up: &Reach, photo: &Photo) {
    let lights = ramp(photo.highlights, 0.0, 0.04);
    c.add(
        "pro_mist_strength",
        across.amount * up.optics() * -6.0 * lights,
    );
    c.add("colorist_purity", corner * 8.0);
    c.add("vibrance", corner * 6.0);
    c.add("chroma_contrast", corner * 12.0 * skin_chroma(photo));
    c.add("dehaze", corner * 6.0);
    c.add("whites", corner * 10.0 * (1.0 - lights));
}
