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

//! An lrcat develop as RedLnx reads it: the parsed settings with the
//! geometry the catalog keeps in the unrotated sensor frame moved onto the
//! oriented canvas, spot removal with it. Every catalog path that stores a
//! develop goes through here, so an import, a sync and an adoption agree on
//! the same envelope.

use std::collections::HashMap;

use redlnx_common::{
    BrushPoint, DevelopSettings, RetouchMode, RetouchPoint, RetouchSourceMode, RetouchSpot,
    RetouchStroke,
};
use redlnx_interop::lrcat::{
    LrcatImageRecord, LrcatSpot, orient_sensor_geometry, orientation_exif_from_lr_code,
    parse_adjustments, parse_lrcat_spots, sensor_to_oriented,
};

/// The frame a catalog image was developed in.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LrcatFrame {
    exif_orientation: u16,
    /// The lrcat orientation when its code maps: the file's, or a rotation
    /// recorded in the catalog.
    lrcat_orientation: Option<u16>,
    sensor: Option<(u32, u32)>,
}

impl LrcatFrame {
    pub(crate) fn of(image: &LrcatImageRecord) -> Self {
        let dimension = |value: Option<i64>| value.filter(|value| *value > 1).map(|v| v as u32);
        let lrcat_orientation = image
            .orientation
            .as_deref()
            .and_then(orientation_exif_from_lr_code)
            .map(|orientation| orientation as u16);
        Self {
            exif_orientation: lrcat_orientation.unwrap_or(1),
            lrcat_orientation,
            sensor: dimension(image.file_width).zip(dimension(image.file_height)),
        }
    }
}

pub(crate) fn frames_by_image(images: &[LrcatImageRecord]) -> HashMap<i64, LrcatFrame> {
    images
        .iter()
        .map(|image| (image.image_id, LrcatFrame::of(image)))
        .collect()
}

/// The develop a catalog image arrives with, for diagnostics.
pub fn lrcat_image_develop(
    settings_blob: &str,
    image: &LrcatImageRecord,
) -> Result<DevelopSettings, String> {
    lrcat_develop(settings_blob, LrcatFrame::of(image))
}

pub(crate) fn lrcat_develop(
    settings_blob: &str,
    frame: LrcatFrame,
) -> Result<DevelopSettings, String> {
    let mut adjustments = parse_adjustments(settings_blob)?;
    orient_sensor_geometry(&mut adjustments, frame.exif_orientation);
    adjustments.transform.orientation = frame.lrcat_orientation;
    if let Some((width, height)) = frame.sensor {
        let spots: Vec<RetouchSpot> = parse_lrcat_spots(settings_blob)
            .iter()
            .enumerate()
            .map(|(index, spot)| canvas_spot(spot, index, frame.exif_orientation, width, height))
            .collect();
        if !spots.is_empty() {
            adjustments.spots = spots;
        }
    }
    Ok(adjustments)
}

fn canvas_spot(
    spot: &LrcatSpot,
    index: usize,
    exif_orientation: u16,
    sensor_width: u32,
    sensor_height: u32,
) -> RetouchSpot {
    let oriented = |(x, y): (f32, f32)| {
        let (x, y) = sensor_to_oriented(x, y, exif_orientation);
        RetouchPoint { x, y }
    };
    // The lrcat radius is a fraction of the long side; RedLnx keeps one of
    // the short side.
    let radius = spot.radius * sensor_width.max(sensor_height) as f32
        / sensor_width.min(sensor_height).max(1) as f32;
    let stroke = (!spot.dabs.is_empty()).then(|| RetouchStroke {
        points: spot
            .dabs
            .iter()
            .enumerate()
            .map(|(order, dab)| {
                let point = oriented(*dab);
                BrushPoint {
                    x: point.x,
                    y: point.y,
                    pressure: 1.0,
                    timestamp: order as u64,
                }
            })
            .collect(),
        flow: (spot.flow * 100.0).clamp(0.0, 100.0),
    });

    RetouchSpot {
        id: format!("lrcat-spot-{index}"),
        enabled: true,
        center: oriented(spot.center),
        source_point: oriented(spot.source),
        radius,
        feather: spot.feather.clamp(0.0, 1.0),
        opacity: spot.opacity.clamp(0.0, 1.0),
        mode: if spot.clone {
            RetouchMode::Clone
        } else {
            RetouchMode::Heal
        },
        source_mode: RetouchSourceMode::Independent,
        source_quad: None,
        stroke,
    }
}
