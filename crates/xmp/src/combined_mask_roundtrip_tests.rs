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

//! Golden contracts for recursive CombinedMask XMP persistence.
//!
//! The suite pins recursive identity, atomic rejection, and surgical merge
//! ownership without changing the renderer or the mask document model.

use super::*;
use crate::xmp_parser::parse_xmp_content;
use redlnx_common::masking::{
    BrushMask, CombinedMask, Mask, MaskAdjustments, MaskCombinationMode, RadialMask, RangeMask,
    SkyMask,
};

fn combined(
    id: &str,
    name: &str,
    enabled: bool,
    mode: MaskCombinationMode,
    components: Vec<Mask>,
    exposure: f32,
) -> Mask {
    Mask::Combined(CombinedMask {
        id: id.to_string(),
        name: name.to_string(),
        enabled,
        components,
        mode,
        adjustments: MaskAdjustments {
            exposure,
            ..MaskAdjustments::default()
        },
    })
}

fn three_level_combined() -> Mask {
    let sky = Mask::Sky(SkyMask {
        id: "sky-child".to_string(),
        name: "Sky child".to_string(),
        enabled: false,
        ..SkyMask::default()
    });
    let radial = Mask::Radial(RadialMask {
        id: "radial-child".to_string(),
        name: "Radial child".to_string(),
        center_x: 0.25,
        center_y: 0.75,
        ..RadialMask::default()
    });
    let brush = Mask::Brush(BrushMask {
        id: "brush-child".to_string(),
        name: "Brush child".to_string(),
        auto_mask: true,
        ..BrushMask::default()
    });
    let range = Mask::Range(RangeMask {
        id: "range-child".to_string(),
        name: "Range child".to_string(),
        ..RangeMask::default()
    });
    let subtract = combined(
        "combined-subtract",
        "Subtract children",
        true,
        MaskCombinationMode::Subtract,
        vec![brush, range],
        -0.25,
    );
    let intersect = combined(
        "combined-intersect",
        "Intersect children",
        false,
        MaskCombinationMode::Intersect,
        vec![radial, subtract],
        0.5,
    );
    combined(
        "combined-root",
        "Root add",
        true,
        MaskCombinationMode::Add,
        vec![sky, intersect],
        0.75,
    )
}

fn sidecar_with_item(item: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/">
   <crs:Mask><rdf:Seq>{item}</rdf:Seq></crs:Mask>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#
    )
}

#[test]
fn combined_write_parse_preserves_three_levels_modes_order_ids_and_fields() {
    let writer = XmpWriter::new();
    let mut adjustments = DevelopSettings::default();
    adjustments.masks.push(three_level_combined());

    let xmp = writer.generate_xmp(&adjustments);
    let parsed = parse_xmp_content(&xmp).expect("recursive CombinedMask XMP parses");
    assert_eq!(parsed.masks.len(), 1);

    let Mask::Combined(root) = &parsed.masks[0] else {
        panic!("expected root CombinedMask, got {:?}", parsed.masks[0]);
    };
    assert_eq!(root.id, "combined-root");
    assert_eq!(root.name, "Root add");
    assert!(root.enabled);
    assert_eq!(root.mode, MaskCombinationMode::Add);
    assert_eq!(root.adjustments.exposure, 0.75);
    assert_eq!(root.components.len(), 2);
    let Mask::Sky(sky) = &root.components[0] else {
        panic!("expected Sky first, got {:?}", root.components[0]);
    };
    assert_eq!(sky.id, "sky-child");
    assert_eq!(sky.name, "Sky child");
    assert!(!sky.enabled);

    let Mask::Combined(intersect) = &root.components[1] else {
        panic!("expected Intersect second, got {:?}", root.components[1]);
    };
    assert_eq!(intersect.id, "combined-intersect");
    assert_eq!(intersect.mode, MaskCombinationMode::Intersect);
    assert!(!intersect.enabled);
    assert_eq!(intersect.adjustments.exposure, 0.5);
    assert!(
        matches!(&intersect.components[0], Mask::Radial(mask) if mask.id == "radial-child" && mask.name == "Radial child")
    );

    let Mask::Combined(subtract) = &intersect.components[1] else {
        panic!(
            "expected nested Subtract second, got {:?}",
            intersect.components[1]
        );
    };
    assert_eq!(subtract.id, "combined-subtract");
    assert_eq!(subtract.mode, MaskCombinationMode::Subtract);
    assert_eq!(subtract.adjustments.exposure, -0.25);
    assert!(
        matches!(&subtract.components[0], Mask::Brush(mask) if mask.id == "brush-child" && mask.name == "Brush child" && mask.auto_mask)
    );
    assert!(
        matches!(&subtract.components[1], Mask::Range(mask) if mask.id == "range-child" && mask.name == "Range child")
    );
}

#[test]
fn combined_merge_replaces_only_edited_tree_and_preserves_foreign_sibling_bytes() {
    let combined_item = r#"<rdf:li><rdf:Description crs:What="Combined Add" crs:MaskID="combined-disk" crs:MaskName="Disk tree" crs:MaskValue="1" crs:LocalExposure2012="0.2500"><crs:Masks><rdf:Seq><rdf:li><rdf:Description crs:What="Sky" crs:MaskID="disk-sky" crs:MaskValue="1" /></rdf:li></rdf:Seq></crs:Masks></rdf:Description></rdf:li>"#;
    let foreign_item = r#"<rdf:li><rdf:Description crs:What="Vendor Secret" crs:MaskID="foreign-1" vendor:Opaque="A&amp;B"><vendor:Payload>keep exactly</vendor:Payload></rdf:Description></rdf:li>"#;
    let existing = sidecar_with_item(&format!("{combined_item}{foreign_item}"));
    let writer = XmpWriter::new();
    let imported = parse_xmp_content(&existing).expect("existing CombinedMask parses");

    let unchanged = writer.merge_or_generate(&existing, &imported);
    assert!(
        unchanged.contains(combined_item),
        "unchanged CombinedMask text was rewritten:\n{unchanged}"
    );
    assert!(unchanged.contains(foreign_item));

    let mut edited = imported;
    let Some(Mask::Combined(combined)) = edited.masks.first_mut() else {
        panic!("expected imported CombinedMask");
    };
    combined.adjustments.exposure = -1.25;
    let merged = writer.merge_or_generate(&existing, &edited);

    assert!(merged.contains(foreign_item));
    assert_eq!(merged.matches(r#"crs:MaskID="combined-disk""#).count(), 1);
    assert!(merged.contains(r#"crs:LocalExposure2012="-1.2500""#));
    let reparsed = parse_xmp_content(&merged).expect("edited CombinedMask re-parses");
    let Some(Mask::Combined(combined)) = reparsed.masks.first() else {
        panic!("expected edited CombinedMask");
    };
    assert_eq!(combined.components.len(), 1);
    assert!(matches!(&combined.components[0], Mask::Sky(mask) if mask.id == "disk-sky"));
}
