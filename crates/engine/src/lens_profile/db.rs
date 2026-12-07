// File - db.rs - lensfun lens-correction DB subset: model + clean-room XML parser.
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
// Clean-room parser over the lensfun database XML (quick-xml, event-based;
// no C binding). Parses only what the resolver needs: <lens>
// (maker/model/mount/cropfactor/aspect-ratio) and its <calibration> children
// <distortion>/<tca>/<vignetting>; unknown elements and attributes are
// ignored. The DB *content* is CC-BY-SA (assets/lensfun/NOTICE); this parser
// is AGPL-3.0 RedLnx code.

use flate2::read::GzDecoder;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use std::io::Read;
use std::sync::OnceLock;

use redlnx_common::PhotoStyleError;

/// The bundled lensfun subset, embedded at compile time: the verbatim ground
/// truth of the conversion golden. Parsed first into [`full`], so its records
/// win any maker+model+sensor tie and the golden stays exact if upstream
/// coefficients drift.
const BUNDLED_XML: &str = include_str!("../../../../assets/lensfun/redlnx-subset.xml");

/// The full lensfun DB as one gzip blob: build.rs concatenates every
/// `assets/lensfun/db/*.xml` (in name order) into `OUT_DIR/lensfun-db.gz`.
/// Decompressed + parsed once in [`full`]. Content is CC-BY-SA
/// (assets/lensfun/NOTICE); this code is AGPL-3.0 RedLnx.
const FULL_DB_GZ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/lensfun-db.gz"));

/// Distortion model family (lensfun `<distortion model=…>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DistKind {
    Poly3,
    Poly5,
    PtLens,
}

/// TCA model family (lensfun `<tca model=…>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcaKind {
    Linear,
    Poly3,
}

/// A single distortion calibration entry (one focal). `terms` are the raw DB
/// coefficients in model order: poly3 → [k1,·,·]; poly5 → [k1,k2,·];
/// ptlens → [a,b,c].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistortionCal {
    pub kind: DistKind,
    pub focal: f64,
    /// lensfun `real-focal` if present; else the nominal `focal` is used.
    pub real_focal: Option<f64>,
    pub terms: [f64; 3],
}

impl DistortionCal {
    /// Focal used by the conversion (lensfun's `real-focal` when calibrated,
    /// else the nominal focal). The conversion is focal-invariant, so this only
    /// matters as the consistent unit for both rescale steps.
    pub fn real_focal(&self) -> f64 {
        self.real_focal.unwrap_or(self.focal)
    }
}

/// A single TCA calibration entry (one focal). Engine poly3 order is captured
/// directly; absent poly3 terms default (v=1, c=0, b=0). linear uses kr/kb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TcaCal {
    pub kind: TcaKind,
    pub focal: f64,
    pub real_focal: Option<f64>,
    pub vr: f64,
    pub vb: f64,
    pub cr: f64,
    pub cb: f64,
    pub br: f64,
    pub bb: f64,
    pub kr: f64,
    pub kb: f64,
}

impl TcaCal {
    pub fn real_focal(&self) -> f64 {
        self.real_focal.unwrap_or(self.focal)
    }
}

/// A single pa vignetting calibration entry (focal × aperture × distance).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VignettingCal {
    pub focal: f64,
    pub aperture: f64,
    pub distance: f64,
    pub k1: f64,
    pub k2: f64,
    pub k3: f64,
}

/// One lens record with its mounts, crop, calibration aspect, and calibrations.
#[derive(Clone, Debug)]
pub struct LensRecord {
    pub maker: String,
    /// The identity the matcher compares with EXIF (DB `<model>`).
    pub model: String,
    /// The name the lens is listed under: the DB's English `<model lang="en">`
    /// where the identity is an EXIF spelling ("23mmF1.4XM"), with the maker
    /// in front when the name leaves it out.
    pub name: String,
    pub mounts: Vec<String>,
    pub crop: f64,
    /// Calibration aspect ratio (DB `<aspect-ratio>`, default 3:2 = 1.5).
    pub aspect: f64,
    pub distortion: Vec<DistortionCal>,
    pub tca: Vec<TcaCal>,
    pub vignetting: Vec<VignettingCal>,
}

/// A parsed lens database (one or many `<lens>` records).
#[derive(Clone, Debug, Default)]
pub struct LensDatabase {
    pub records: Vec<LensRecord>,
    pub cameras: Vec<CameraRecord>,
}

#[derive(Clone, Debug)]
pub struct CameraRecord {
    pub maker: String,
    pub model: String,
    pub mounts: Vec<String>,
    pub crop: f64,
}

/// The bundled subset DB (5 lenses), parsed once: the golden's ground truth.
/// Production matching goes through [`full`].
pub fn bundled() -> &'static LensDatabase {
    static DB: OnceLock<LensDatabase> = OnceLock::new();
    DB.get_or_init(|| LensDatabase::parse(BUNDLED_XML).expect("bundled lensfun subset must parse"))
}

/// The full lensfun DB (subset + every embedded `db/*.xml`), parsed and deduped
/// once; the resolver matches against it. The subset comes first so its
/// records win any maker+model+sensor tie during dedup.
pub fn full() -> &'static LensDatabase {
    static DB: OnceLock<LensDatabase> = OnceLock::new();
    DB.get_or_init(|| {
        // Subset first (dedup priority), then the full-DB blob; the parser is
        // root-agnostic and streams across the joined files' boundaries.
        let mut records = LensDatabase::parse(BUNDLED_XML)
            .expect("bundled lensfun subset must parse")
            .records;
        let mut xml = String::new();
        GzDecoder::new(FULL_DB_GZ)
            .read_to_string(&mut xml)
            .expect("lensfun DB blob must gunzip to UTF-8");
        let part = LensDatabase::parse(&xml).expect("lensfun DB blob must parse");
        records.extend(part.records);
        let mut db = LensDatabase {
            records,
            cameras: part.cameras,
        };
        db.dedup_by_maker_model();
        db
    })
}

const DEFAULT_ASPECT: f64 = 1.5;

impl LensDatabase {
    /// Parse a lensfun database XML string into records (subset only).
    pub fn parse(xml: &str) -> Result<LensDatabase, PhotoStyleError> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(true);

        let mut records = Vec::new();
        let mut cameras = Vec::new();
        let mut camera = false;
        let mut cur: Option<Builder> = None;
        let mut text_target: Option<TextTarget> = None;

        loop {
            match reader
                .read_event()
                .map_err(|e| PhotoStyleError::Validation(format!("lensfun XML parse error: {e}")))?
            {
                Event::Start(e) | Event::Empty(e) => {
                    let name = local_name(e.name().as_ref());
                    match name.as_str() {
                        "lens" | "camera" => {
                            camera = name == "camera";
                            cur = Some(Builder::default());
                        }
                        "maker" => text_target = Some(TextTarget::Maker),
                        "model" => {
                            text_target = match get_str(&attrs(&e), "lang") {
                                None => Some(TextTarget::Model),
                                Some("en") => Some(TextTarget::ModelEn),
                                Some(_) => None,
                            }
                        }
                        "mount" => text_target = Some(TextTarget::Mount),
                        "cropfactor" => text_target = Some(TextTarget::Crop),
                        "aspect-ratio" => text_target = Some(TextTarget::Aspect),
                        "distortion" => {
                            if let Some(b) = cur.as_mut()
                                && let Some(c) = parse_distortion(&e)
                            {
                                b.distortion.push(c);
                            }
                        }
                        "tca" => {
                            if let Some(b) = cur.as_mut()
                                && let Some(c) = parse_tca(&e)
                            {
                                b.tca.push(c);
                            }
                        }
                        "vignetting" => {
                            if let Some(b) = cur.as_mut()
                                && let Some(c) = parse_vignetting(&e)
                            {
                                b.vignetting.push(c);
                            }
                        }
                        _ => {}
                    }
                }
                Event::Text(t) => {
                    if let (Some(b), Some(tt)) = (cur.as_mut(), text_target) {
                        let decoded = t.decode().map_err(|e| {
                            PhotoStyleError::Validation(format!("lensfun XML text error: {e}"))
                        })?;
                        let unescaped = quick_xml::escape::unescape(&decoded)
                            .map(|c| c.into_owned())
                            .unwrap_or_else(|_| decoded.into_owned());
                        b.apply_text(tt, unescaped.trim());
                    }
                }
                Event::End(e) => {
                    let name = local_name(e.name().as_ref());
                    text_target = None;
                    if matches!(name.as_str(), "lens" | "camera")
                        && let Some(b) = cur.take()
                        && let Some(rec) = b.finish()
                    {
                        if camera {
                            cameras.push(CameraRecord {
                                maker: rec.maker,
                                model: rec.model,
                                mounts: rec.mounts,
                                crop: rec.crop,
                            });
                        } else {
                            records.push(rec);
                        }
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(LensDatabase { records, cameras })
    }

    /// Keep calibration sensor variants distinct. The first record retains its
    /// coefficients (including the bundled oracle subset); merge duplicate mounts.
    fn dedup_by_maker_model(&mut self) {
        let mut unique: Vec<LensRecord> = Vec::new();
        for record in self.records.drain(..) {
            if let Some(existing) = unique.iter_mut().find(|r| {
                r.maker.eq_ignore_ascii_case(&record.maker)
                    && r.model.eq_ignore_ascii_case(&record.model)
                    && r.crop == record.crop
                    && r.aspect == record.aspect
            }) {
                for mount in record.mounts {
                    if !existing.mounts.contains(&mount) {
                        existing.mounts.push(mount);
                    }
                }
            } else {
                unique.push(record);
            }
        }
        self.records = unique;
    }
}

#[derive(Clone, Copy)]
enum TextTarget {
    Maker,
    Model,
    ModelEn,
    Mount,
    Crop,
    Aspect,
}

#[derive(Default)]
struct Builder {
    maker: Option<String>,
    model: Option<String>,
    model_en: Option<String>,
    mounts: Vec<String>,
    crop: Option<f64>,
    aspect: Option<f64>,
    distortion: Vec<DistortionCal>,
    tca: Vec<TcaCal>,
    vignetting: Vec<VignettingCal>,
}

impl Builder {
    fn apply_text(&mut self, tt: TextTarget, s: &str) {
        if s.is_empty() {
            return;
        }
        match tt {
            // Take the FIRST maker/model text (handles repeated <maker lang=…>).
            TextTarget::Maker if self.maker.is_none() => self.maker = Some(s.to_string()),
            TextTarget::Model if self.model.is_none() => self.model = Some(s.to_string()),
            TextTarget::ModelEn if self.model_en.is_none() => self.model_en = Some(s.to_string()),
            TextTarget::Maker | TextTarget::Model | TextTarget::ModelEn => {}
            TextTarget::Mount => self.mounts.push(s.to_string()),
            TextTarget::Crop => self.crop = s.parse().ok(),
            TextTarget::Aspect => self.aspect = parse_aspect(s),
        }
    }

    fn finish(self) -> Option<LensRecord> {
        // A record with only an English model keeps it as its identity.
        let model = self.model.or_else(|| self.model_en.clone())?;
        let maker = self.maker.unwrap_or_default();
        let listed = self.model_en.unwrap_or_else(|| model.clone());
        let name = if maker.is_empty() || listed.to_lowercase().contains(&maker.to_lowercase()) {
            listed
        } else {
            format!("{maker} {listed}")
        };
        Some(LensRecord {
            maker,
            model,
            name,
            mounts: self.mounts,
            crop: self.crop.unwrap_or(1.0),
            aspect: self.aspect.unwrap_or(DEFAULT_ASPECT),
            distortion: self.distortion,
            tca: self.tca,
            vignetting: self.vignetting,
        })
    }
}

/// "4:3" / "3:2" → ratio; a bare decimal "1.5" → itself. Returns None on junk.
fn parse_aspect(s: &str) -> Option<f64> {
    if let Some((w, h)) = s.split_once(':') {
        let w: f64 = w.trim().parse().ok()?;
        let h: f64 = h.trim().parse().ok()?;
        if h != 0.0 {
            return Some(w / h);
        }
        return None;
    }
    s.trim().parse().ok()
}

/// quick-xml gives qualified names (with any namespace prefix); take the local
/// part and lowercase it for matching.
fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    let local = s.rsplit(':').next().unwrap_or(&s);
    local.to_ascii_lowercase()
}

/// Read an element's attributes into (lowercased-name, value) pairs.
fn attrs(e: &quick_xml::events::BytesStart) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for a in e.attributes().flatten() {
        let key = local_name(a.key.as_ref());
        if let Ok(val) = a.normalized_value(quick_xml::XmlVersion::default()) {
            out.push((key, val.into_owned()));
        }
    }
    out
}

fn get(a: &[(String, String)], key: &str) -> Option<f64> {
    a.iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| v.trim().parse().ok())
}

fn get_str<'a>(a: &'a [(String, String)], key: &str) -> Option<&'a str> {
    a.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn parse_distortion(e: &quick_xml::events::BytesStart) -> Option<DistortionCal> {
    let a = attrs(e);
    let kind = match get_str(&a, "model")? {
        "poly3" => DistKind::Poly3,
        "poly5" => DistKind::Poly5,
        "ptlens" => DistKind::PtLens,
        _ => return None,
    };
    let focal = get(&a, "focal")?;
    let terms = match kind {
        DistKind::Poly3 => [get(&a, "k1").unwrap_or(0.0), 0.0, 0.0],
        DistKind::Poly5 => [
            get(&a, "k1").unwrap_or(0.0),
            get(&a, "k2").unwrap_or(0.0),
            0.0,
        ],
        DistKind::PtLens => [
            get(&a, "a").unwrap_or(0.0),
            get(&a, "b").unwrap_or(0.0),
            get(&a, "c").unwrap_or(0.0),
        ],
    };
    Some(DistortionCal {
        kind,
        focal,
        real_focal: get(&a, "real-focal"),
        terms,
    })
}

fn parse_tca(e: &quick_xml::events::BytesStart) -> Option<TcaCal> {
    let a = attrs(e);
    let kind = match get_str(&a, "model")? {
        "linear" => TcaKind::Linear,
        "poly3" => TcaKind::Poly3,
        _ => return None,
    };
    let focal = get(&a, "focal")?;
    Some(TcaCal {
        kind,
        focal,
        real_focal: get(&a, "real-focal"),
        // poly3 terms default to the no-op (v=1, c=0, b=0) when absent.
        vr: get(&a, "vr").unwrap_or(1.0),
        vb: get(&a, "vb").unwrap_or(1.0),
        cr: get(&a, "cr").unwrap_or(0.0),
        cb: get(&a, "cb").unwrap_or(0.0),
        br: get(&a, "br").unwrap_or(0.0),
        bb: get(&a, "bb").unwrap_or(0.0),
        // linear terms default to 1.0 (no scale) when absent.
        kr: get(&a, "kr").unwrap_or(1.0),
        kb: get(&a, "kb").unwrap_or(1.0),
    })
}

fn parse_vignetting(e: &quick_xml::events::BytesStart) -> Option<VignettingCal> {
    let a = attrs(e);
    // Only the pa model is supported (the only one the engine VignettingPa maps).
    if get_str(&a, "model") != Some("pa") {
        return None;
    }
    Some(VignettingCal {
        focal: get(&a, "focal")?,
        aperture: get(&a, "aperture").unwrap_or(0.0),
        distance: get(&a, "distance").unwrap_or(1000.0),
        k1: get(&a, "k1").unwrap_or(0.0),
        k2: get(&a, "k2").unwrap_or(0.0),
        k3: get(&a, "k3").unwrap_or(0.0),
    })
}
