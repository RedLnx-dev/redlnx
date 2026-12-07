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

fn asset() -> HistoryAssetRef {
    HistoryAssetRef {
        content_fingerprint: Some("blake3:test".to_string()),
        raw_path_hint: "C:/photos/a.dng".to_string(),
    }
}

fn origin() -> PhotoVariantOrigin {
    PhotoVariantOrigin {
        source: "redlnx".to_string(),
        catalog_source_id: None,
        external_image_id: None,
        external_global_id: None,
        rating: None,
        color_label: None,
        pick_status: None,
    }
}

fn event(variant_id: Uuid, second: i64, change: PhotoVariantChange) -> PhotoVariantEvent {
    let occurred_at = DateTime::from_timestamp(1_700_000_000 + second, 0).unwrap();
    let mut event = PhotoVariantEvent::new(asset(), variant_id, occurred_at, change);
    event.event_id = format!("event-{second}");
    event
}

#[test]
fn tombstone_merge_is_commutative_and_does_not_resurrect() {
    let id = Uuid::nil();
    let create = event(
        id,
        0,
        PhotoVariantChange::Create {
            kind: "edit".to_string(),
            label: Some("Soft".to_string()),
            sort_order: 1,
            adjustments: DevelopSettings::default(),
            origin: origin(),
            render_version: None,
        },
    );
    let rename = event(
        id,
        1,
        PhotoVariantChange::Rename {
            label: Some("Soft proof".to_string()),
        },
    );
    let delete = event(id, 2, PhotoVariantChange::Delete);
    let late_rename = event(
        id,
        3,
        PhotoVariantChange::Rename {
            label: Some("Must stay deleted".to_string()),
        },
    );
    let left = resolve_photo_variant_events(&[
        create.clone(),
        rename.clone(),
        delete.clone(),
        late_rename.clone(),
    ])
    .unwrap();
    let right = resolve_photo_variant_events(&[late_rename, delete, create, rename]).unwrap();
    assert_eq!(left, right);
    assert!(left[0].deleted_at.is_some());
}
#[test]
fn the_two_sections_of_a_sidecar_do_not_clobber_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("RAW_0101.RAF.redlnx");
    let create = event(
        Uuid::nil(),
        0,
        PhotoVariantChange::Create {
            kind: "edit".to_string(),
            label: Some("Copy".to_string()),
            sort_order: 1,
            adjustments: DevelopSettings::default(),
            origin: origin(),
            render_version: None,
        },
    );
    append_photo_variant_events(&path, std::slice::from_ref(&create)).unwrap();

    let asset = asset();
    let step =
        crate::history_file::HistoryStep::from_input(crate::history_file::HistoryStepInput {
            external_step_id: None,
            parent_step_id: None,
            origin_source_id: None,
            asset: asset.clone(),
            variant: crate::history_file::HistoryVariantRef::new(
                "master", None, None, None, None, &asset,
            ),
            occurred_at: DateTime::from_timestamp(1_700_000_100, 0).unwrap(),
            sequence: 0,
            source: crate::history_file::HistorySource::User,
            label: None,
            source_digest: None,
            source_has_big_data: false,
            adjustments: DevelopSettings::default(),
        })
        .unwrap();
    crate::history_file::append_history_steps(&path, &[step]).unwrap();

    let duplicate = append_photo_variant_events(&path, &[create]).unwrap();
    assert_eq!(duplicate.events_written, 0);
    assert_eq!(read_photo_variants(&path).unwrap().len(), 1);
    assert_eq!(
        crate::history_file::read_history_file(&path).unwrap().len(),
        1
    );
}
