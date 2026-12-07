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

//! Tag identity: the context/number pair, the name a field prints under, the
//! formatter its value uses, and the unit appended to it.
//!
//! Ported from kamadak-exif 0.5.5 `tag.rs` (BSD-2-Clause, © 2016-2017 KAMADA
//! Ken'ichi): the whole standard TIFF/Exif/GPS/Interop set, name for name. The
//! full table rather than the subset the local corpus exercises, because the
//! name is the key of `raw_tags` and the vendor fallbacks in `exif_normalizer`
//! match on those keys — a body we have never seen must not silently key its
//! fields under `Tag(Exif, 41493)` instead of `ExposureIndex`.

use std::fmt;

use super::display::{
    COLOR_SPACE, COMPOSITE_IMAGE, COMPRESSION, CONTRAST, CUSTOM_RENDERED, EXPOSURE_MODE,
    EXPOSURE_PROGRAM, FILE_SOURCE, GAIN_CONTROL, GPS_ALTITUDE_REF, GPS_DIFFERENTIAL,
    GPS_DIRECTION_REF, GPS_DISTANCE_REF, GPS_MEASURE_MODE, GPS_SPEED_REF, GPS_STATUS, LIGHT_SOURCE,
    METERING_MODE, ORIENTATION, PHOTOMETRIC, PLANAR_CONFIG, RESOLUTION_UNIT, RESOLUTION_UNIT_INCH,
    SATURATION, SCENE_CAPTURE, SCENE_TYPE, SENSING_METHOD, SENSITIVITY_TYPE, SHARPNESS,
    SUBJECT_DISTANCE_RANGE, WHITE_BALANCE, YCBCR_POSITION,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Context {
    Tiff,
    Exif,
    Gps,
    Interop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tag(pub Context, pub u16);

impl Tag {
    pub fn number(self) -> u16 {
        self.1
    }

    fn info(self) -> Option<&'static TagInfo> {
        TAGS.binary_search_by_key(&(self.0, self.1), |entry| (entry.0, entry.1))
            .ok()
            .map(|index| &TAGS[index].2)
    }

    pub(super) fn display(self) -> Disp {
        self.info().map_or(Disp::Default, |info| info.display)
    }

    pub(super) fn unit(self) -> &'static [UnitPiece] {
        self.info().map_or(NO_UNIT, |info| info.unit)
    }
}

/// An unknown tag prints as its own debug form, so a reader can still tell
/// which number it was.
impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.info() {
            Some(info) => f.pad(info.name),
            None => f.pad(&format!("{self:?}")),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum UnitPiece {
    Value,
    Str(&'static str),
    /// The unit is spelled by another field's value — resolution units, GPS
    /// hemispheres. Absent, the referenced tag's own default applies.
    Tag(Tag),
}

pub(super) const NO_UNIT: &[UnitPiece] = &[];

/// How a value turns into its display string. The three `*Enum` arms carry the
/// code table so the two dozen enumerated tags need no code of their own.
#[derive(Debug, Clone, Copy)]
pub(super) enum Disp {
    Default,
    Decimal,
    OptDecimal,
    UintEnum(&'static str, &'static [(u32, &'static str)]),
    AsciiEnum(&'static str, &'static [(&'static [u8], &'static str)]),
    UndefEnum(&'static str, &'static [(u8, &'static str)]),
    DateTime,
    ExposureTime,
    ExifVersion,
    InteropVersion,
    ComponentsConfig,
    Flash,
    DigitalZoomRatio,
    FocalLength35,
    LensSpec,
    SubjectArea,
    SubjectDistance,
    YCbCrSubSampling,
    CompositeCount,
    GpsVersion,
    GpsDms,
    GpsTimeStamp,
    GpsDateStamp,
    GpsLatLongRef,
    AsciiInUndef,
}

struct TagInfo {
    name: &'static str,
    display: Disp,
    unit: &'static [UnitPiece],
}

/// The default a unit-providing tag falls back to when the file omits it.
/// Only the tags reachable from a `UnitPiece::Tag` carry one: nothing else
/// consults a default.
pub(super) fn unit_default(tag: Tag) -> Option<&'static str> {
    match tag {
        Tag(Context::Tiff, 0x128) | Tag(Context::Exif, 0xa210) => Some(RESOLUTION_UNIT_INCH),
        Tag(Context::Gps, 0x5) => Some("above sea level"),
        Tag(Context::Gps, 0xc) => Some("km/h"),
        Tag(Context::Gps, 0x19) => Some("km"),
        Tag(Context::Gps, 0xe) | Tag(Context::Gps, 0x10) | Tag(Context::Gps, 0x17) => {
            Some("true direction")
        }
        _ => None,
    }
}

#[allow(non_upper_case_globals)]
const TAG_ResolutionUnit: Tag = Tag(Context::Tiff, 0x128);
#[allow(non_upper_case_globals)]
const TAG_FocalPlaneResolutionUnit: Tag = Tag(Context::Exif, 0xa210);
#[allow(non_upper_case_globals)]
const TAG_GPSLatitudeRef: Tag = Tag(Context::Gps, 0x1);
#[allow(non_upper_case_globals)]
const TAG_GPSLongitudeRef: Tag = Tag(Context::Gps, 0x3);
#[allow(non_upper_case_globals)]
const TAG_GPSAltitudeRef: Tag = Tag(Context::Gps, 0x5);
#[allow(non_upper_case_globals)]
const TAG_GPSSpeedRef: Tag = Tag(Context::Gps, 0xc);
#[allow(non_upper_case_globals)]
const TAG_GPSTrackRef: Tag = Tag(Context::Gps, 0xe);
#[allow(non_upper_case_globals)]
const TAG_GPSImgDirectionRef: Tag = Tag(Context::Gps, 0x10);
#[allow(non_upper_case_globals)]
const TAG_GPSDestLatitudeRef: Tag = Tag(Context::Gps, 0x13);
#[allow(non_upper_case_globals)]
const TAG_GPSDestLongitudeRef: Tag = Tag(Context::Gps, 0x15);
#[allow(non_upper_case_globals)]
const TAG_GPSDestBearingRef: Tag = Tag(Context::Gps, 0x17);
#[allow(non_upper_case_globals)]
const TAG_GPSDestDistanceRef: Tag = Tag(Context::Gps, 0x19);

/// Sorted by (context, number) for the binary search above.
#[rustfmt::skip]
static TAGS: &[(Context, u16, TagInfo)] = &[
    (Context::Tiff, 0x100, TagInfo { name: "ImageWidth", display: Disp::Default, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels")] }),
    (Context::Tiff, 0x101, TagInfo { name: "ImageLength", display: Disp::Default, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels")] }),
    (Context::Tiff, 0x102, TagInfo { name: "BitsPerSample", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x103, TagInfo { name: "Compression", display: Disp::UintEnum("compression", COMPRESSION), unit: NO_UNIT }),
    (Context::Tiff, 0x106, TagInfo { name: "PhotometricInterpretation", display: Disp::UintEnum("photometric interpretation", PHOTOMETRIC), unit: NO_UNIT }),
    (Context::Tiff, 0x10e, TagInfo { name: "ImageDescription", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x10f, TagInfo { name: "Make", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x110, TagInfo { name: "Model", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x111, TagInfo { name: "StripOffsets", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x112, TagInfo { name: "Orientation", display: Disp::UintEnum("orientation", ORIENTATION), unit: NO_UNIT }),
    (Context::Tiff, 0x115, TagInfo { name: "SamplesPerPixel", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x116, TagInfo { name: "RowsPerStrip", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x117, TagInfo { name: "StripByteCounts", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x11a, TagInfo { name: "XResolution", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels per "), UnitPiece::Tag(TAG_ResolutionUnit)] }),
    (Context::Tiff, 0x11b, TagInfo { name: "YResolution", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels per "), UnitPiece::Tag(TAG_ResolutionUnit)] }),
    (Context::Tiff, 0x11c, TagInfo { name: "PlanarConfiguration", display: Disp::UintEnum("planar configuration", PLANAR_CONFIG), unit: NO_UNIT }),
    (Context::Tiff, 0x128, TagInfo { name: "ResolutionUnit", display: Disp::UintEnum("resolution unit", RESOLUTION_UNIT), unit: NO_UNIT }),
    (Context::Tiff, 0x12d, TagInfo { name: "TransferFunction", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x131, TagInfo { name: "Software", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x132, TagInfo { name: "DateTime", display: Disp::DateTime, unit: NO_UNIT }),
    (Context::Tiff, 0x13b, TagInfo { name: "Artist", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x13e, TagInfo { name: "WhitePoint", display: Disp::Decimal, unit: NO_UNIT }),
    (Context::Tiff, 0x13f, TagInfo { name: "PrimaryChromaticities", display: Disp::Decimal, unit: NO_UNIT }),
    (Context::Tiff, 0x144, TagInfo { name: "TileOffsets", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x145, TagInfo { name: "TileByteCounts", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x201, TagInfo { name: "JPEGInterchangeFormat", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x202, TagInfo { name: "JPEGInterchangeFormatLength", display: Disp::Default, unit: NO_UNIT }),
    (Context::Tiff, 0x211, TagInfo { name: "YCbCrCoefficients", display: Disp::Decimal, unit: NO_UNIT }),
    (Context::Tiff, 0x212, TagInfo { name: "YCbCrSubSampling", display: Disp::YCbCrSubSampling, unit: NO_UNIT }),
    (Context::Tiff, 0x213, TagInfo { name: "YCbCrPositioning", display: Disp::UintEnum("YCbCr positioning", YCBCR_POSITION), unit: NO_UNIT }),
    (Context::Tiff, 0x214, TagInfo { name: "ReferenceBlackWhite", display: Disp::Decimal, unit: NO_UNIT }),
    (Context::Tiff, 0x8298, TagInfo { name: "Copyright", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x829a, TagInfo { name: "ExposureTime", display: Disp::ExposureTime, unit: &[UnitPiece::Value, UnitPiece::Str(" s")] }),
    (Context::Exif, 0x829d, TagInfo { name: "FNumber", display: Disp::Decimal, unit: &[UnitPiece::Str("f/"), UnitPiece::Value] }),
    (Context::Exif, 0x8822, TagInfo { name: "ExposureProgram", display: Disp::UintEnum("exposure program", EXPOSURE_PROGRAM), unit: NO_UNIT }),
    (Context::Exif, 0x8824, TagInfo { name: "SpectralSensitivity", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x8827, TagInfo { name: "PhotographicSensitivity", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x8828, TagInfo { name: "OECF", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x8830, TagInfo { name: "SensitivityType", display: Disp::UintEnum("sensitivity type", SENSITIVITY_TYPE), unit: NO_UNIT }),
    (Context::Exif, 0x8831, TagInfo { name: "StandardOutputSensitivity", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x8832, TagInfo { name: "RecommendedExposureIndex", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x8833, TagInfo { name: "ISOSpeed", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x8834, TagInfo { name: "ISOSpeedLatitudeyyy", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x8835, TagInfo { name: "ISOSpeedLatitudezzz", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9000, TagInfo { name: "ExifVersion", display: Disp::ExifVersion, unit: NO_UNIT }),
    (Context::Exif, 0x9003, TagInfo { name: "DateTimeOriginal", display: Disp::DateTime, unit: NO_UNIT }),
    (Context::Exif, 0x9004, TagInfo { name: "DateTimeDigitized", display: Disp::DateTime, unit: NO_UNIT }),
    (Context::Exif, 0x9010, TagInfo { name: "OffsetTime", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9011, TagInfo { name: "OffsetTimeOriginal", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9012, TagInfo { name: "OffsetTimeDigitized", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9101, TagInfo { name: "ComponentsConfiguration", display: Disp::ComponentsConfig, unit: NO_UNIT }),
    (Context::Exif, 0x9102, TagInfo { name: "CompressedBitsPerPixel", display: Disp::Decimal, unit: NO_UNIT }),
    (Context::Exif, 0x9201, TagInfo { name: "ShutterSpeedValue", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" EV")] }),
    (Context::Exif, 0x9202, TagInfo { name: "ApertureValue", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" EV")] }),
    (Context::Exif, 0x9203, TagInfo { name: "BrightnessValue", display: Disp::OptDecimal, unit: &[UnitPiece::Value, UnitPiece::Str(" EV")] }),
    (Context::Exif, 0x9204, TagInfo { name: "ExposureBiasValue", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" EV")] }),
    (Context::Exif, 0x9205, TagInfo { name: "MaxApertureValue", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" EV")] }),
    (Context::Exif, 0x9206, TagInfo { name: "SubjectDistance", display: Disp::SubjectDistance, unit: &[UnitPiece::Value, UnitPiece::Str(" m")] }),
    (Context::Exif, 0x9207, TagInfo { name: "MeteringMode", display: Disp::UintEnum("metering mode", METERING_MODE), unit: NO_UNIT }),
    (Context::Exif, 0x9208, TagInfo { name: "LightSource", display: Disp::UintEnum("light source", LIGHT_SOURCE), unit: NO_UNIT }),
    (Context::Exif, 0x9209, TagInfo { name: "Flash", display: Disp::Flash, unit: NO_UNIT }),
    (Context::Exif, 0x920a, TagInfo { name: "FocalLength", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" mm")] }),
    (Context::Exif, 0x9214, TagInfo { name: "SubjectArea", display: Disp::SubjectArea, unit: NO_UNIT }),
    (Context::Exif, 0x927c, TagInfo { name: "MakerNote", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9286, TagInfo { name: "UserComment", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9290, TagInfo { name: "SubSecTime", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9291, TagInfo { name: "SubSecTimeOriginal", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9292, TagInfo { name: "SubSecTimeDigitized", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0x9400, TagInfo { name: "Temperature", display: Disp::OptDecimal, unit: &[UnitPiece::Value, UnitPiece::Str(" degC")] }),
    (Context::Exif, 0x9401, TagInfo { name: "Humidity", display: Disp::OptDecimal, unit: &[UnitPiece::Value, UnitPiece::Str(" %")] }),
    (Context::Exif, 0x9402, TagInfo { name: "Pressure", display: Disp::OptDecimal, unit: &[UnitPiece::Value, UnitPiece::Str(" hPa")] }),
    (Context::Exif, 0x9403, TagInfo { name: "WaterDepth", display: Disp::OptDecimal, unit: &[UnitPiece::Value, UnitPiece::Str(" m")] }),
    (Context::Exif, 0x9404, TagInfo { name: "Acceleration", display: Disp::OptDecimal, unit: &[UnitPiece::Value, UnitPiece::Str(" mGal")] }),
    (Context::Exif, 0x9405, TagInfo { name: "CameraElevationAngle", display: Disp::OptDecimal, unit: &[UnitPiece::Value, UnitPiece::Str(" deg")] }),
    (Context::Exif, 0xa000, TagInfo { name: "FlashpixVersion", display: Disp::ExifVersion, unit: NO_UNIT }),
    (Context::Exif, 0xa001, TagInfo { name: "ColorSpace", display: Disp::UintEnum("color space", COLOR_SPACE), unit: NO_UNIT }),
    (Context::Exif, 0xa002, TagInfo { name: "PixelXDimension", display: Disp::Default, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels")] }),
    (Context::Exif, 0xa003, TagInfo { name: "PixelYDimension", display: Disp::Default, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels")] }),
    (Context::Exif, 0xa004, TagInfo { name: "RelatedSoundFile", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa20b, TagInfo { name: "FlashEnergy", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" BCPS")] }),
    (Context::Exif, 0xa20c, TagInfo { name: "SpatialFrequencyResponse", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa20e, TagInfo { name: "FocalPlaneXResolution", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels per "), UnitPiece::Tag(TAG_FocalPlaneResolutionUnit)] }),
    (Context::Exif, 0xa20f, TagInfo { name: "FocalPlaneYResolution", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels per "), UnitPiece::Tag(TAG_FocalPlaneResolutionUnit)] }),
    (Context::Exif, 0xa210, TagInfo { name: "FocalPlaneResolutionUnit", display: Disp::UintEnum("resolution unit", RESOLUTION_UNIT), unit: NO_UNIT }),
    (Context::Exif, 0xa214, TagInfo { name: "SubjectLocation", display: Disp::SubjectArea, unit: NO_UNIT }),
    (Context::Exif, 0xa215, TagInfo { name: "ExposureIndex", display: Disp::Decimal, unit: NO_UNIT }),
    (Context::Exif, 0xa217, TagInfo { name: "SensingMethod", display: Disp::UintEnum("sensing method", SENSING_METHOD), unit: NO_UNIT }),
    (Context::Exif, 0xa300, TagInfo { name: "FileSource", display: Disp::UndefEnum("file source", FILE_SOURCE), unit: NO_UNIT }),
    (Context::Exif, 0xa301, TagInfo { name: "SceneType", display: Disp::UndefEnum("scene type", SCENE_TYPE), unit: NO_UNIT }),
    (Context::Exif, 0xa302, TagInfo { name: "CFAPattern", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa401, TagInfo { name: "CustomRendered", display: Disp::UintEnum("custom rendered", CUSTOM_RENDERED), unit: NO_UNIT }),
    (Context::Exif, 0xa402, TagInfo { name: "ExposureMode", display: Disp::UintEnum("exposure mode", EXPOSURE_MODE), unit: NO_UNIT }),
    (Context::Exif, 0xa403, TagInfo { name: "WhiteBalance", display: Disp::UintEnum("white balance mode", WHITE_BALANCE), unit: NO_UNIT }),
    (Context::Exif, 0xa404, TagInfo { name: "DigitalZoomRatio", display: Disp::DigitalZoomRatio, unit: NO_UNIT }),
    (Context::Exif, 0xa405, TagInfo { name: "FocalLengthIn35mmFilm", display: Disp::FocalLength35, unit: &[UnitPiece::Value, UnitPiece::Str(" mm")] }),
    (Context::Exif, 0xa406, TagInfo { name: "SceneCaptureType", display: Disp::UintEnum("scene capture type", SCENE_CAPTURE), unit: NO_UNIT }),
    (Context::Exif, 0xa407, TagInfo { name: "GainControl", display: Disp::UintEnum("gain control", GAIN_CONTROL), unit: NO_UNIT }),
    (Context::Exif, 0xa408, TagInfo { name: "Contrast", display: Disp::UintEnum("contrast processing", CONTRAST), unit: NO_UNIT }),
    (Context::Exif, 0xa409, TagInfo { name: "Saturation", display: Disp::UintEnum("saturation processing", SATURATION), unit: NO_UNIT }),
    (Context::Exif, 0xa40a, TagInfo { name: "Sharpness", display: Disp::UintEnum("sharpness processing", SHARPNESS), unit: NO_UNIT }),
    (Context::Exif, 0xa40b, TagInfo { name: "DeviceSettingDescription", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa40c, TagInfo { name: "SubjectDistanceRange", display: Disp::UintEnum("subject distance range", SUBJECT_DISTANCE_RANGE), unit: NO_UNIT }),
    (Context::Exif, 0xa420, TagInfo { name: "ImageUniqueID", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa430, TagInfo { name: "CameraOwnerName", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa431, TagInfo { name: "BodySerialNumber", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa432, TagInfo { name: "LensSpecification", display: Disp::LensSpec, unit: NO_UNIT }),
    (Context::Exif, 0xa433, TagInfo { name: "LensMake", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa434, TagInfo { name: "LensModel", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa435, TagInfo { name: "LensSerialNumber", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa460, TagInfo { name: "CompositeImage", display: Disp::UintEnum("composite image", COMPOSITE_IMAGE), unit: NO_UNIT }),
    (Context::Exif, 0xa461, TagInfo { name: "SourceImageNumberOfCompositeImage", display: Disp::CompositeCount, unit: NO_UNIT }),
    (Context::Exif, 0xa462, TagInfo { name: "SourceExposureTimesOfCompositeImage", display: Disp::Default, unit: NO_UNIT }),
    (Context::Exif, 0xa500, TagInfo { name: "Gamma", display: Disp::Decimal, unit: NO_UNIT }),
    (Context::Gps, 0x0, TagInfo { name: "GPSVersionID", display: Disp::GpsVersion, unit: NO_UNIT }),
    (Context::Gps, 0x1, TagInfo { name: "GPSLatitudeRef", display: Disp::GpsLatLongRef, unit: NO_UNIT }),
    (Context::Gps, 0x2, TagInfo { name: "GPSLatitude", display: Disp::GpsDms, unit: &[UnitPiece::Value, UnitPiece::Str(" "), UnitPiece::Tag(TAG_GPSLatitudeRef)] }),
    (Context::Gps, 0x3, TagInfo { name: "GPSLongitudeRef", display: Disp::GpsLatLongRef, unit: NO_UNIT }),
    (Context::Gps, 0x4, TagInfo { name: "GPSLongitude", display: Disp::GpsDms, unit: &[UnitPiece::Value, UnitPiece::Str(" "), UnitPiece::Tag(TAG_GPSLongitudeRef)] }),
    (Context::Gps, 0x5, TagInfo { name: "GPSAltitudeRef", display: Disp::UintEnum("GPS altitude ref", GPS_ALTITUDE_REF), unit: NO_UNIT }),
    (Context::Gps, 0x6, TagInfo { name: "GPSAltitude", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" meters "), UnitPiece::Tag(TAG_GPSAltitudeRef)] }),
    (Context::Gps, 0x7, TagInfo { name: "GPSTimeStamp", display: Disp::GpsTimeStamp, unit: NO_UNIT }),
    (Context::Gps, 0x8, TagInfo { name: "GPSSatellites", display: Disp::Default, unit: NO_UNIT }),
    (Context::Gps, 0x9, TagInfo { name: "GPSStatus", display: Disp::AsciiEnum("GPS status", GPS_STATUS), unit: NO_UNIT }),
    (Context::Gps, 0xa, TagInfo { name: "GPSMeasureMode", display: Disp::AsciiEnum("GPS measurement mode", GPS_MEASURE_MODE), unit: NO_UNIT }),
    (Context::Gps, 0xb, TagInfo { name: "GPSDOP", display: Disp::Decimal, unit: NO_UNIT }),
    (Context::Gps, 0xc, TagInfo { name: "GPSSpeedRef", display: Disp::AsciiEnum("GPS speed ref", GPS_SPEED_REF), unit: NO_UNIT }),
    (Context::Gps, 0xd, TagInfo { name: "GPSSpeed", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" "), UnitPiece::Tag(TAG_GPSSpeedRef)] }),
    (Context::Gps, 0xe, TagInfo { name: "GPSTrackRef", display: Disp::AsciiEnum("GPS direction ref", GPS_DIRECTION_REF), unit: NO_UNIT }),
    (Context::Gps, 0xf, TagInfo { name: "GPSTrack", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" degrees in "), UnitPiece::Tag(TAG_GPSTrackRef)] }),
    (Context::Gps, 0x10, TagInfo { name: "GPSImgDirectionRef", display: Disp::AsciiEnum("GPS direction ref", GPS_DIRECTION_REF), unit: NO_UNIT }),
    (Context::Gps, 0x11, TagInfo { name: "GPSImgDirection", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" degrees in "), UnitPiece::Tag(TAG_GPSImgDirectionRef)] }),
    (Context::Gps, 0x12, TagInfo { name: "GPSMapDatum", display: Disp::Default, unit: NO_UNIT }),
    (Context::Gps, 0x13, TagInfo { name: "GPSDestLatitudeRef", display: Disp::GpsLatLongRef, unit: NO_UNIT }),
    (Context::Gps, 0x14, TagInfo { name: "GPSDestLatitude", display: Disp::GpsDms, unit: &[UnitPiece::Value, UnitPiece::Str(" "), UnitPiece::Tag(TAG_GPSDestLatitudeRef)] }),
    (Context::Gps, 0x15, TagInfo { name: "GPSDestLongitudeRef", display: Disp::GpsLatLongRef, unit: NO_UNIT }),
    (Context::Gps, 0x16, TagInfo { name: "GPSDestLongitude", display: Disp::GpsDms, unit: &[UnitPiece::Value, UnitPiece::Str(" "), UnitPiece::Tag(TAG_GPSDestLongitudeRef)] }),
    (Context::Gps, 0x17, TagInfo { name: "GPSDestBearingRef", display: Disp::AsciiEnum("GPS direction ref", GPS_DIRECTION_REF), unit: NO_UNIT }),
    (Context::Gps, 0x18, TagInfo { name: "GPSDestBearing", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" degrees in "), UnitPiece::Tag(TAG_GPSDestBearingRef)] }),
    (Context::Gps, 0x19, TagInfo { name: "GPSDestDistanceRef", display: Disp::AsciiEnum("GPS distance ref", GPS_DISTANCE_REF), unit: NO_UNIT }),
    (Context::Gps, 0x1a, TagInfo { name: "GPSDestDistance", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" "), UnitPiece::Tag(TAG_GPSDestDistanceRef)] }),
    (Context::Gps, 0x1b, TagInfo { name: "GPSProcessingMethod", display: Disp::AsciiInUndef, unit: NO_UNIT }),
    (Context::Gps, 0x1c, TagInfo { name: "GPSAreaInformation", display: Disp::Default, unit: NO_UNIT }),
    (Context::Gps, 0x1d, TagInfo { name: "GPSDateStamp", display: Disp::GpsDateStamp, unit: NO_UNIT }),
    (Context::Gps, 0x1e, TagInfo { name: "GPSDifferential", display: Disp::UintEnum("GPS differential correction", GPS_DIFFERENTIAL), unit: NO_UNIT }),
    (Context::Gps, 0x1f, TagInfo { name: "GPSHPositioningError", display: Disp::Decimal, unit: &[UnitPiece::Value, UnitPiece::Str(" m")] }),
    (Context::Interop, 0x1, TagInfo { name: "InteroperabilityIndex", display: Disp::Default, unit: NO_UNIT }),
    (Context::Interop, 0x2, TagInfo { name: "InteroperabilityVersion", display: Disp::InteropVersion, unit: NO_UNIT }),
    (Context::Interop, 0x1000, TagInfo { name: "RelatedImageFileFormat", display: Disp::Default, unit: NO_UNIT }),
    (Context::Interop, 0x1001, TagInfo { name: "RelatedImageWidth", display: Disp::Default, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels")] }),
    (Context::Interop, 0x1002, TagInfo { name: "RelatedImageLength", display: Disp::Default, unit: &[UnitPiece::Value, UnitPiece::Str(" pixels")] }),
];
