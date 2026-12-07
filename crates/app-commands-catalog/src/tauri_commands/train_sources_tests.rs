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

fn at(value: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(value)
        .unwrap()
        .with_timezone(&Utc)
}

fn edited() -> DevelopSettings {
    DevelopSettings {
        exposure: 0.25,
        ..Default::default()
    }
}

fn row(native: Option<NativeDevelopEnvelope>, xmp_path: Option<&str>) -> TrainSourceDevelop {
    TrainSourceDevelop {
        asset_id: Uuid::nil(),
        raw_path: "C:/photos/a.raw".into(),
        content_fingerprint: Some("abc".into()),
        xmp_path: xmp_path.map(str::to_string),
        adjustments: native.map(|value| serde_json::to_value(value).unwrap()),
        lrcat_touched_unix: None,
    }
}

#[test]
fn native_develop_wins_over_its_xmp() {
    let input = row(
        Some(NativeDevelopEnvelope::new(
            edited(),
            at("2026-07-20T10:00:00Z"),
        )),
        Some("C:/photos/a.xmp"),
    );
    let ResolvedDevelop::Catalog(resolved) = resolve_develop(&input) else {
        panic!("native catalog develop must win");
    };
    assert_eq!(resolved.source, redlnx_catalog::NATIVE_DEVELOP_SOURCE);
    assert!(resolved.saved_at.is_some());
}

#[test]
fn machine_written_develop_stays_out_until_a_lever_is_corrected() {
    let mut written = edited();
    redlnx_engine::develop_record::stamp(&mut written, redlnx_common::Writer::Paste, |_| true);
    let resolve = |adjustments| {
        let saved = NativeDevelopEnvelope::new(adjustments, at("2026-07-20T11:00:00Z"));
        resolve_develop(&row(Some(saved), Some("C:/photos/a.xmp")))
    };
    assert!(matches!(
        resolve(written.clone()),
        ResolvedDevelop::ExcludedBridge
    ));
    written.exposure = 0.75;
    assert!(matches!(resolve(written), ResolvedDevelop::Catalog(_)));
}

#[test]
fn rollback_reactivates_the_older_unmarked_native_state() {
    let input = row(
        Some(NativeDevelopEnvelope::new(
            edited(),
            at("2026-07-20T09:00:00Z"),
        )),
        Some("C:/photos/a.xmp"),
    );
    assert!(matches!(
        resolve_develop(&input),
        ResolvedDevelop::Catalog(_)
    ));
}
