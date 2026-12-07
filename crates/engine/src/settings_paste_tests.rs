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

fn group_fields(group: &str) -> Option<&'static [&'static str]> {
    PASTE_GROUPS
        .iter()
        .find(|(key, _)| *key == group)
        .map(|(_, fields)| *fields)
}

use crate::batch_commit::{BatchJournal, CommitStamp, JournalEntry, JournalError, commit_batch};
use redlnx_common::{Mask, RadialMask};

fn source_adjustments() -> DevelopSettings {
    let mut src = DevelopSettings::default();
    src.exposure = 1.25;
    src.contrast = 33;
    src.temperature = 4200;
    src.tint = 12;
    src.tone_curve = vec![(0.0, 24.0), (128.0, 150.0), (255.0, 235.0)];
    src.hsl.red.saturation = -40;
    src.shadows_tint.hue = 210;
    src.shadows_tint.saturation = 25;
    src.split_toning_balance = -15;
    src.sharpening.amount = 77;
    src.texture = 21;
    src.dehaze = 9;
    src.lens_corrections.enable_profile_corrections = true;
    src.calibration.red_hue = 5.0;
    src.transform.rotation = 2.5;
    src.transform.crop.enabled = true;
    src.transform.crop.left = 0.1;
    src.masks = vec![Mask::Radial(RadialMask::default())];
    src
}

fn dest_adjustments() -> DevelopSettings {
    let mut dest = DevelopSettings::default();
    dest.exposure = -0.5;
    dest.tone_curve = vec![(0.0, 0.0), (255.0, 255.0)];
    dest.hsl.blue.hue = 18;
    dest.highlights_tint.hue = 45;
    dest.sharpening.amount = 25;
    dest.texture = -10;
    dest.transform.crop.enabled = true;
    dest.transform.crop.right = 0.8;
    dest.masks = vec![
        Mask::Radial(RadialMask::default()),
        Mask::Radial(RadialMask::default()),
    ];
    dest.iso = Some(800);
    dest.camera_make = Some("DestMake".to_string());
    dest
}

fn field(adj: &DevelopSettings, name: &str) -> serde_json::Value {
    serde_json::to_value(adj).unwrap()[name].clone()
}

/// In-memory journal with an injectable per-asset snapshot failure — the
/// honest-recap oracle (one photo fails, the rest applies).
#[derive(Default)]
struct MemJournal {
    rows: Vec<JournalEntry>,
    fail_asset: Option<String>,
}

impl BatchJournal for MemJournal {
    fn record_pending(&mut self, entry: &JournalEntry) -> Result<(), JournalError> {
        if self.fail_asset.as_deref() == Some(entry.asset_id.as_str()) {
            return Err(JournalError("injected journal failure".to_string()));
        }
        self.rows.push(entry.clone());
        Ok(())
    }
    fn mark_committed(&mut self, _batch_id: &str, _asset_id: &str) -> Result<(), JournalError> {
        Ok(())
    }
    fn mark_aborted(&mut self, _batch_id: &str, _asset_id: &str) -> Result<(), JournalError> {
        Ok(())
    }
    fn entries(&mut self, _batch_id: &str) -> Result<Vec<JournalEntry>, JournalError> {
        Ok(self.rows.clone())
    }
    fn mark_rolled_back(
        &mut self,
        _batch_id: &str,
        _asset_id: &str,
        _rolled_back_at: &str,
    ) -> Result<(), JournalError> {
        Ok(())
    }
}

#[test]
fn paste_commit_writes_subset_xmp_and_reports_injected_failure() {
    // Copy from A → paste a Tone+Color subset onto 3
    // photos → the written XMPs reflect only the chosen groups
    // (field-by-field), Geometry/crop/Masks intact, recap honest with one
    // injected failure.
    let dir = tempfile::tempdir().unwrap();
    let src = source_adjustments();
    let groups = ["basic", "toneCurve", "hsl", "colorGrading"]
        .map(String::from)
        .to_vec();

    // The XMP round-trip normalizes some carriers (tone-curve settings are
    // rebuilt from the emitted curve blocks), so the field oracle is the
    // ROUND-TRIPPED source/destination — "the same XMP a manual edit of
    // those fields would produce", which is the paste contract.
    let src_sidecar = dir.path().join("source.xmp");
    redlnx_xmp::XmpWriter::new()
        .write(&src_sidecar, &src)
        .unwrap();
    let src_expected = redlnx_xmp::parse_xmp(&src_sidecar).unwrap();

    let dest = dest_adjustments();
    let mut photos = Vec::new();
    for index in 0..3 {
        let raw = dir.path().join(format!("photo{index}.arw"));
        std::fs::write(&raw, b"raw").unwrap();
        redlnx_xmp::XmpWriter::new()
            .write(&raw.with_extension("xmp"), &dest)
            .unwrap();
        photos.push(PastePhoto {
            id: format!("photo-{index}"),
            raw_path: raw,
            base: dest.clone(),
            facts: None,
        });
    }
    let dest_expected = redlnx_xmp::parse_xmp(&photos[0].raw_path.with_extension("xmp")).unwrap();

    let plan = paste_plan(&photos, &src, &groups).unwrap();
    assert_eq!(plan.pack_id, PASTE_PACK_ID);
    let mut journal = MemJournal {
        fail_asset: Some("photo-1".to_string()),
        ..Default::default()
    };
    let stamp = CommitStamp {
        batch_id: "paste-test-batch".to_string(),
        ts: "2026-07-17T00:00:00Z".to_string(),
    };
    let report = commit_batch(&plan, &mut journal, &stamp);
    assert_eq!(report.applied, 2, "recap: {report:?}");
    assert_eq!(report.failed, 1, "recap must declare the injected failure");

    for photo in [&photos[0], &photos[2]] {
        let written = redlnx_xmp::parse_xmp(&photo.raw_path.with_extension("xmp")).unwrap();
        for group in &groups {
            for name in group_fields(group).unwrap() {
                assert_eq!(
                    field(&written, name),
                    field(&src_expected, name),
                    "{}: pasted field {name} must round-trip the source",
                    photo.id
                );
            }
        }
        for name in group_fields("geometry")
            .unwrap()
            .iter()
            .chain(group_fields("masks").unwrap())
        {
            assert_eq!(
                field(&written, name),
                field(&dest_expected, name),
                "{}: geometry/masks field {name} must stay intact",
                photo.id
            );
        }
    }
    // The failed photo's sidecar is untouched (journal failed BEFORE the
    // canonical write — D3 order).
    let untouched = redlnx_xmp::parse_xmp(&photos[1].raw_path.with_extension("xmp")).unwrap();
    assert_eq!(
        field(&untouched, "exposure"),
        field(&dest_expected, "exposure")
    );
}
