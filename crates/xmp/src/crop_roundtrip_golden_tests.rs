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

//! Golden round-trip tests for the crop rectangle on the user's sidecar files.
//!
//! The crop is develop state that must survive a reopen, and `crs:HasCrop` is
//! the flag that says whether the rect on disk is live. A stale rect read as
//! live switches the straighten autofit off and the photo comes back with
//! black wedges, so these cases pin what a save leaves on disk and what the
//! next open reads back from it.

use super::*;
use crate::xmp_parser::parse_xmp;
use redlnx_common::DevelopSettings;
use std::path::{Path, PathBuf};
const CROPPED_SIDECAR: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 9.0">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    crs:Version="17.4"
    crs:Exposure2012="0.00"
    crs:HasCrop="True"
    crs:CropTop="0.007000"
    crs:CropLeft="0.237000"
    crs:CropBottom="0.993000"
    crs:CropRight="0.763000"
    crs:CropAngle="1.10"
    crs:StraightenAngle="1.10">
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

fn seed_sidecar(dir: &Path, content: Option<&str>) -> PathBuf {
    let path = dir.join("photo.xmp");
    if let Some(content) = content {
        std::fs::write(&path, content).expect("seed sidecar");
    }
    path
}

fn cropped(left: f32, top: f32, right: f32, bottom: f32, angle: f32) -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    adj.transform.crop.enabled = true;
    adj.transform.crop.left = left;
    adj.transform.crop.top = top;
    adj.transform.crop.right = right;
    adj.transform.crop.bottom = bottom;
    adj.transform.crop.angle = angle;
    adj
}

#[track_caller]
fn assert_rect(adj: &DevelopSettings, expected: [f32; 5]) {
    let crop = &adj.transform.crop;
    let actual = [crop.left, crop.top, crop.right, crop.bottom, crop.angle];
    assert!(crop.enabled, "crop must come back enabled");
    for (got, want) in actual.iter().zip(expected.iter()) {
        assert!(
            (got - want).abs() < 1e-5,
            "crop rect diverged: got {actual:?}, want {expected:?}"
        );
    }
}

#[test]
fn redlnx_crop_survives_a_reopen_on_both_writer_paths() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = seed_sidecar(dir.path(), None);
    let writer = XmpWriter::new();

    writer
        .write(&path, &cropped(0.1, 0.2, 0.85, 0.9, -3.1))
        .expect("generate a fresh sidecar");
    assert_rect(
        &parse_xmp(&path).expect("reopen"),
        [0.1, 0.2, 0.85, 0.9, -3.1],
    );

    // Second save on the now-existing file: the merge path must move the rect,
    // not leave the first one behind.
    writer
        .write(&path, &cropped(0.25, 0.05, 0.7, 0.6, 12.5))
        .expect("merge into the existing sidecar");
    assert_rect(
        &parse_xmp(&path).expect("reopen"),
        [0.25, 0.05, 0.7, 0.6, 12.5],
    );

    // A rotated photo: the rect goes on disk in the `crs:` sensor frame and
    // reopens on the oriented canvas it was saved from, on both paths.
    let rotated = seed_sidecar(&dir.path().join("rotated"), None);
    std::fs::create_dir_all(rotated.parent().unwrap()).unwrap();
    let writer = XmpWriter::new().with_orientation(Some(6));
    for rect in [(0.1, 0.2, 0.85, 0.9), (0.3, 0.05, 0.6, 0.7)] {
        writer
            .write(&rotated, &cropped(rect.0, rect.1, rect.2, rect.3, 4.0))
            .expect("write rotated sidecar");
        assert_rect(
            &parse_xmp(&rotated).expect("reopen rotated"),
            [rect.0, rect.1, rect.2, rect.3, 4.0],
        );
    }
    let on_disk = std::fs::read_to_string(&rotated).unwrap();
    assert!(on_disk.contains(r#"tiff:Orientation="6""#));
    assert!(on_disk.contains(r#"crs:CropLeft="0.050000""#));
}

#[test]
fn foreign_attrs_survive_a_crop_write_verbatim() {
    let dir = tempfile::tempdir().expect("temp dir");
    let foreign_attr = r#"acme:SecretSauce="42.5""#;
    let foreign_block = "<acme:Payload>opaque</acme:Payload>";
    let path = seed_sidecar(
        dir.path(),
        Some(&CROPPED_SIDECAR.replace(
            r#"crs:StraightenAngle="1.10">"#,
            &format!(
                "crs:StraightenAngle=\"1.10\"\n    xmlns:acme=\"http://ns.acme.test/1.0/\"\n    {foreign_attr}>\n   {foreign_block}"
            ),
        )),
    );

    XmpWriter::new()
        .write(&path, &cropped(0.3, 0.3, 0.6, 0.6, 0.0))
        .expect("save over the third-party sidecar");

    let written = std::fs::read_to_string(&path).expect("read back");
    assert!(written.contains(foreign_attr), "foreign attr dropped");
    assert!(written.contains(foreign_block), "foreign block dropped");
}
