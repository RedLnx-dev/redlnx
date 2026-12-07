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

fn step(index: i64, variant: &HistoryVariantRef) -> HistoryStep {
    let adjustments = DevelopSettings {
        exposure: index as f32 / 10.0,
        ..Default::default()
    };
    HistoryStep::from_input(HistoryStepInput {
        external_step_id: Some(format!("external-{index}")),
        parent_step_id: (index > 0).then(|| format!("parent-{index}")),
        origin_source_id: variant.catalog_source_id,
        asset: HistoryAssetRef {
            content_fingerprint: None,
            raw_path_hint: "C:/photos/a.dng".to_string(),
        },
        variant: variant.clone(),
        occurred_at: DateTime::from_timestamp(1_700_000_000 + index, 0).unwrap(),
        sequence: index,
        source: HistorySource::ImportLr,
        label: Some("Edit".to_string()),
        source_digest: None,
        source_has_big_data: false,
        adjustments,
    })
    .unwrap()
}

fn variant() -> HistoryVariantRef {
    let asset = HistoryAssetRef {
        content_fingerprint: None,
        raw_path_hint: "C:/photos/a.dng".to_string(),
    };
    HistoryVariantRef::new(
        "master",
        None,
        Some(Uuid::nil()),
        Some(7),
        Some("global-7".to_string()),
        &asset,
    )
}
#[test]
fn sidecar_round_trips_and_consecutive_saves_keep_both_steps() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("RAW_0101.RAF.redlnx");
    let variant = variant();
    let first = step(0, &variant);
    let second = step(1, &variant);

    append_history_steps(&path, std::slice::from_ref(&first)).unwrap();
    let report = append_history_steps(&path, std::slice::from_ref(&second)).unwrap();
    assert_eq!(report.steps_written, 1);
    assert_eq!(
        read_history_file(&path).unwrap(),
        vec![first.clone(), second.clone()]
    );

    let duplicate = append_history_steps(&path, &[first, second]).unwrap();
    assert_eq!(duplicate.steps_written, 0);
    assert_eq!(read_history_file(&path).unwrap().len(), 2);
}
