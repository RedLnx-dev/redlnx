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

use super::*;

// The RedLnx-native B&W signature (ColorlessLnx) round-trips through the
// sidecar by its own name. A maker's "Camera Monochrome" stays a maker variant,
// so this exact string is unambiguous. Grouped with the other
// profile-string-only mappings (no tiff:Make present).

#[test]
fn test_parse_rejected_and_pick_metadata() {
    let rejected = r#"<?xml version="1.0"?>
<x:xmpmeta>
 <rdf:RDF>
  <rdf:Description xmp:Rating="-1" xmp:Label="Red">
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;
    let rejected_adj = parse_xmp_content(rejected).unwrap();
    assert_eq!(rejected_adj.rating, Some(-1));
    assert_eq!(rejected_adj.label.as_deref(), Some("Red"));
    assert_eq!(rejected_adj.pick_status, Some(-1));

    let picked = r#"<?xml version="1.0"?>
<x:xmpmeta>
 <rdf:RDF>
  <rdf:Description xmp:Rating="5" xmp:Pick="picked">
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;
    let picked_adj = parse_xmp_content(picked).unwrap();
    assert_eq!(picked_adj.rating, Some(5));
    assert_eq!(picked_adj.pick_status, Some(1));
}

#[test]
fn test_parse_mask_group_based_semantic_masks_from_xmp() {
    let xmp = r#"<?xml version="1.0"?>
<x:xmpmeta>
 <rdf:RDF>
  <rdf:Description>
   <crs:MaskGroupBasedCorrections>
<rdf:Seq>
 <rdf:li>
  <rdf:Description crs:CorrectionAmount="1" crs:LocalExposure2012="0.4545" crs:LocalClarity2012="0.43316">
   <crs:CorrectionMasks>
    <rdf:Seq>
     <rdf:li crs:What="Mask/Image" crs:MaskActive="true" crs:MaskName="Cielo 1" crs:MaskSubType="1" crs:MaskID="subj-1" />
    </rdf:Seq>
   </crs:CorrectionMasks>
  </rdf:Description>
 </rdf:li>
 <rdf:li>
  <rdf:Description crs:CorrectionAmount="1" crs:LocalExposure2012="-0.615" crs:LocalHighlights2012="-0.66845" crs:LocalWhites2012="-0.46524">
   <crs:CorrectionMasks>
    <rdf:Seq>
     <rdf:li crs:What="Mask/Image" crs:MaskActive="true" crs:MaskName="Sfondo 1" crs:MaskSubType="2" crs:MaskID="sky-1" />
    </rdf:Seq>
   </crs:CorrectionMasks>
  </rdf:Description>
 </rdf:li>
 <rdf:li>
  <rdf:Description crs:CorrectionAmount="1" crs:LocalExposure2012="0.1445" crs:LocalSaturation="-0.74332" crs:LocalTint="-0.45455">
   <crs:CorrectionMasks>
    <rdf:Seq>
     <rdf:li crs:What="Mask/Image" crs:MaskActive="true" crs:MaskName="Soggetto 空" crs:MaskSubType="0" crs:MaskID="bg-1" />
    </rdf:Seq>
   </crs:CorrectionMasks>
  </rdf:Description>
 </rdf:li>
</rdf:Seq>
   </crs:MaskGroupBasedCorrections>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    let adj = parse_xmp_content(xmp).unwrap();

    // Semantic masks land in the one list the render and the panel read.
    assert!(
        adj.sky_mask.is_none() && adj.subject_masks.is_empty() && adj.background_mask.is_none()
    );
    let sky = adj
        .masks
        .iter()
        .find_map(|mask| match mask {
            Mask::Sky(sky) => Some(sky),
            _ => None,
        })
        .expect("expected sky mask");
    assert_eq!(sky.id, "sky-1");
    assert!((sky.adjustments.exposure + 0.615).abs() < 0.001);
    assert!((sky.adjustments.highlights + 66.845).abs() < 0.01);
    assert!((sky.adjustments.whites + 46.524).abs() < 0.01);

    let subjects: Vec<_> = adj
        .masks
        .iter()
        .filter_map(|mask| match mask {
            Mask::Subject(subject) => Some(subject),
            _ => None,
        })
        .collect();
    assert_eq!(subjects.len(), 1);
    assert_eq!(subjects[0].id, "subj-1");
    assert!((subjects[0].adjustments.exposure - 0.4545).abs() < 0.001);
    assert!((subjects[0].adjustments.clarity - 43.316).abs() < 0.01);

    let background = adj
        .masks
        .iter()
        .find_map(|mask| match mask {
            Mask::Background(background) => Some(background),
            _ => None,
        })
        .expect("expected background mask");
    assert_eq!(background.id, "bg-1");
    assert!((background.adjustments.exposure - 0.1445).abs() < 0.001);
    assert!((background.adjustments.saturation + 74.332).abs() < 0.01);
    assert!((background.adjustments.tint + 45.455).abs() < 0.01);
}

#[test]
fn detects_ai_training_poison_markers() {
    let ai_look = r#"<rdf:Description crs:AILook="portrait-v1" />"#;
    assert_eq!(
        detect_ai_training_poison_content(ai_look),
        Some("Adobe AI Look")
    );

    let adaptive = r#"<rdf:Description crs:Name="Adaptive Color" />"#;
    assert_eq!(
        detect_ai_training_poison_content(adaptive),
        Some("Adobe Adaptive Color")
    );

    let adaptive_profile = r#"<rdf:Description crs:CameraProfile="Adobe Adaptive" />"#;
    assert_eq!(
        detect_ai_training_poison_content(adaptive_profile),
        Some("Adobe Adaptive Profile")
    );
}

#[test]
fn xmp_load_distinguishes_absent_unreadable_and_malformed() {
    use crate::{XmpLoadError, XmpLoadState, load_xmp};

    let temp = tempfile::tempdir().unwrap();
    let absent = temp.path().join("absent.xmp");
    assert!(matches!(load_xmp(&absent), XmpLoadState::Absent));

    let unreadable = temp.path().join("directory.xmp");
    std::fs::create_dir(&unreadable).unwrap();
    assert!(matches!(
        load_xmp(&unreadable),
        XmpLoadState::Invalid(XmpLoadError::Io(_))
    ));

    let malformed = temp.path().join("malformed.xmp");
    std::fs::write(&malformed, "<x:xmpmeta><rdf:RDF></x:xmpmeta>").unwrap();
    assert!(matches!(
        load_xmp(&malformed),
        XmpLoadState::Invalid(XmpLoadError::Malformed(_))
    ));
}
