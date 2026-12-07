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

#[derive(Default)]
struct CountingJournal {
    pending: usize,
}

impl BatchJournal for CountingJournal {
    fn record_pending(
        &mut self,
        _entry: &JournalEntry,
    ) -> Result<(), crate::batch_commit::JournalError> {
        self.pending += 1;
        Ok(())
    }

    fn mark_committed(
        &mut self,
        _batch_id: &str,
        _asset_id: &str,
    ) -> Result<(), crate::batch_commit::JournalError> {
        Ok(())
    }

    fn mark_aborted(
        &mut self,
        _batch_id: &str,
        _asset_id: &str,
    ) -> Result<(), crate::batch_commit::JournalError> {
        Ok(())
    }

    fn entries(
        &mut self,
        _batch_id: &str,
    ) -> Result<Vec<JournalEntry>, crate::batch_commit::JournalError> {
        Ok(Vec::new())
    }

    fn mark_rolled_back(
        &mut self,
        _batch_id: &str,
        _asset_id: &str,
        _rolled_back_at: &str,
    ) -> Result<(), crate::batch_commit::JournalError> {
        Ok(())
    }
}

fn with_exposure(value: f32) -> DevelopSettings {
    let mut adjustments = DevelopSettings::default();
    adjustments.exposure = value;
    adjustments
}

#[test]
fn corrupt_donor_aborts_before_journal_or_trash_targets() {
    let dir = tempfile::tempdir().unwrap();
    let keeper_raw = dir.path().join("keeper.arw");
    let donor_raw = dir.path().join("donor.arw");
    let donor_xmp = donor_raw.with_extension("xmp");
    std::fs::write(&keeper_raw, b"raw").unwrap();
    std::fs::write(&donor_raw, b"raw").unwrap();
    std::fs::write(&donor_xmp, b"\xffcorrupt").unwrap();
    let original = std::fs::read(&donor_xmp).unwrap();
    let mut journal = CountingJournal::default();
    let stamp = CommitStamp {
        batch_id: "batch-corrupt-donor".to_string(),
        ts: "2026-07-19T00:00:00Z".to_string(),
    };

    let error = merge_group_sidecars(
        &keeper_raw,
        std::slice::from_ref(&donor_raw),
        &mut journal,
        &stamp,
    )
    .unwrap_err();

    assert!(error.contains("parse donor sidecar"), "{error}");
    assert_eq!(journal.pending, 0, "merge must abort before persistence");
    assert_eq!(std::fs::read(&donor_xmp).unwrap(), original);
}

#[test]
fn keeper_fields_always_win_over_donors() {
    let keeper = with_exposure(0.5);
    let mut donor = with_exposure(-1.0);
    donor.contrast = 40;
    let merged = merge_adjustments(&keeper, &[donor]);
    assert_eq!(merged.exposure, 0.5, "keeper's non-default value wins");
    assert_eq!(
        merged.contrast, 40,
        "keeper's default field fills from donor"
    );
}

#[test]
fn disjoint_donor_fields_all_land_on_the_keeper() {
    let keeper = with_exposure(0.3);
    let mut donor_a = DevelopSettings::default();
    donor_a.rating = Some(4);
    let mut donor_b = DevelopSettings::default();
    donor_b.contrast = -20;
    donor_b.temperature = 5600;
    let merged = merge_adjustments(&keeper, &[donor_a, donor_b]);
    assert_eq!(merged.exposure, 0.3);
    assert_eq!(merged.rating, Some(4));
    assert_eq!(merged.contrast, -20);
    assert_eq!(merged.temperature, 5600);
}

#[test]
fn donor_provenance_marker_is_never_copied() {
    let keeper = DevelopSettings::default();
    let mut donor = with_exposure(1.0);
    crate::develop_record::stamp(&mut donor, redlnx_common::Writer::Paste, |_| true);
    let merged = merge_adjustments(&keeper, &[donor]);
    assert_eq!(merged.exposure, 1.0);
    assert!(
        merged.record.is_none(),
        "a donor's record describes the donor's file, not the keeper"
    );
}
