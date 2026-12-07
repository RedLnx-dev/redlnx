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
use crate::history_file::{
    HistoryAssetRef, HistorySource, HistoryStep, HistoryStepInput, HistoryVariantRef,
    append_history_steps,
};

fn record(mask_id: &str, raster_key: &str) -> MaskSelectionRecord {
    MaskSelectionRecord::new(mask_id.to_string(), raster_key.to_string(), 8, 8, 42.0)
}

fn step() -> HistoryStep {
    let asset = HistoryAssetRef {
        content_fingerprint: None,
        raw_path_hint: "C:/photos/a.dng".to_string(),
    };
    let variant = HistoryVariantRef::new("master", None, None, None, None, &asset);
    HistoryStep::from_input(HistoryStepInput {
        external_step_id: None,
        parent_step_id: None,
        origin_source_id: None,
        asset,
        variant,
        occurred_at: chrono::DateTime::from_timestamp(1_700_000_000, 0).expect("timestamp"),
        sequence: 0,
        source: HistorySource::User,
        label: None,
        source_digest: None,
        source_has_big_data: false,
        adjustments: Default::default(),
    })
    .expect("step")
}

#[test]
fn owner_writes_preserve_other_slices_and_nested_history_clicks() {
    use crate::photo_variant_file::{
        PhotoVariantChange, PhotoVariantEvent, append_photo_variant_events,
    };
    use redlnx_common::{CombinedMask, Mask, SubjectMask};
    let dir = tempfile::tempdir().unwrap();
    let sidecar = dir.path().join("photo.NEF.redlnx");
    let owner = uuid::Uuid::new_v4();
    let history_id = "ed17ed00-0000-0000-0000-000000000001";
    let event_id = "ed17ed00-0000-0000-0000-000000000002";
    let selection = |id: &str| {
        Mask::Combined(CombinedMask {
            components: vec![Mask::Combined(CombinedMask {
                components: vec![Mask::Subject(SubjectMask {
                    id: id.into(),
                    ..Default::default()
                })],
                ..Default::default()
            })],
            ..Default::default()
        })
    };
    write_mask_selections_for_owner(
        &sidecar,
        None,
        &[
            record(history_id, "history"),
            record(event_id, "event"),
            record("unreferenced", "stale"),
        ],
    )
    .unwrap();
    let mut past = step();
    past.adjustments.masks.push(selection(history_id));
    append_history_steps(&sidecar, &[past.clone()]).unwrap();
    let mut develop = redlnx_common::DevelopSettings::default();
    develop.masks.push(selection(event_id));
    let event = PhotoVariantEvent::new(
        past.asset,
        owner,
        past.occurred_at,
        PhotoVariantChange::Develop {
            adjustments: develop,
            render_version: None,
        },
    );
    append_photo_variant_events(&sidecar, &[event]).unwrap();
    write_mask_selections_for_owner(&sidecar, Some(owner), &[record("variant", "variant")])
        .unwrap();
    let merged = write_mask_selections_for_owner(&sidecar, None, &[]).unwrap();
    assert_eq!(merged.len(), 3);
    assert!(
        merged
            .iter()
            .any(|record| record.mask_id == history_id && record.variant_id.is_none())
    );
    assert!(
        merged
            .iter()
            .any(|record| record.mask_id == event_id && record.variant_id.is_none())
    );
    assert!(
        merged
            .iter()
            .any(|record| record.mask_id == "variant" && record.variant_id == Some(owner))
    );
    for key in ["history", "event", "variant", "stale"] {
        std::fs::write(dir.path().join(format!("{key}.png")), b"asset").unwrap();
    }
    let referenced = referenced_rasters(dir.path(), &HashSet::new()).unwrap();
    assert_eq!(
        collect_unreferenced_assets(dir.path(), &referenced).unwrap(),
        1
    );
    assert!(dir.path().join("history.png").exists());
    assert!(dir.path().join("event.png").exists());
    assert!(dir.path().join("variant.png").exists());
}
