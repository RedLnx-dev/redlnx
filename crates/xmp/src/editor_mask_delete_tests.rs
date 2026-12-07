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

//! Golden contracts for editor-owned mask deletion versus merge preservation.

use super::*;
use redlnx_common::{
    DevelopSettings,
    masking::{BrushMask, Mask},
};

fn sidecar(items: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:Exposure2012="0.00">
   <crs:Mask><rdf:Seq>{items}</rdf:Seq></crs:Mask>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#
    )
}

fn brush(id: &str) -> Mask {
    Mask::Brush(BrushMask {
        id: id.to_string(),
        name: id.to_string(),
        ..Default::default()
    })
}

fn write_existing(existing: &str, baseline: &DevelopSettings, current: &DevelopSettings) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("photo.xmp");
    std::fs::write(&path, existing).expect("seed sidecar");
    XmpWriter::new()
        .write_editor(&path, current, baseline)
        .expect("editor write");
    std::fs::read_to_string(path).expect("written sidecar")
}

#[test]
fn editor_deletes_standalone_brush_including_last_mask() {
    let existing = sidecar(
        r#"<rdf:li><rdf:Description crs:What="Brush" crs:MaskID="brush-owned" crs:MaskValue="1" crs:VendorPayload="keep-only-if-mask-survives" /></rdf:li>"#,
    );
    let mut baseline = DevelopSettings::default();
    baseline.masks.push(brush("brush-owned"));

    let written = write_existing(&existing, &baseline, &DevelopSettings::default());

    assert!(!written.contains("brush-owned"));
    assert!(!written.contains("<crs:Mask>"));
    assert!(!written.contains("redlnx:MaskStackOrder"));
    assert_eq!(written.matches("<rdf:Description").count(), 1);
}

#[test]
fn editor_preserves_unknown_mask_outside_baseline() {
    let existing = sidecar(
        r#"
    <rdf:li><rdf:Description crs:What="Brush" crs:MaskID="owned" crs:MaskValue="1" /></rdf:li>
    <rdf:li><rdf:Description crs:What="Vendor Selection" crs:MaskID="foreign" crs:MaskValue="1" crs:VendorPayload="opaque" /></rdf:li>"#,
    );
    let mut baseline = DevelopSettings::default();
    baseline.masks.push(brush("owned"));

    let written = write_existing(&existing, &baseline, &DevelopSettings::default());

    assert!(!written.contains(r#"crs:MaskID="owned""#));
    assert!(written.contains(r#"crs:MaskID="foreign""#));
    assert!(written.contains(r#"crs:VendorPayload="opaque""#));
}
