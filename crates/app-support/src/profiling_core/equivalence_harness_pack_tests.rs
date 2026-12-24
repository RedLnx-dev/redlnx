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
use crate::profiling_core::pack::{
    self, PackCollectionRequest, PackFamily, PackSource, PackTrainContext, PackTrainRequest,
};
use redlnx_common::StyleLibrary;

struct PackHarness {
    root: PathBuf,
    develops: Vec<CatalogDevelopInput>,
}

fn setup(name: &str, shoots: &[HarnessShoot]) -> PackHarness {
    let root = harness_root().join(name);
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(&root).expect("create pack harness root");
    force_no_models_env(&root);
    let develops = build_multi_shoot_corpus(&root, shoots);
    PackHarness { root, develops }
}

impl PackHarness {
    /// A collection of the photos of `shoots`, declared by their paths.
    fn collection(&self, source_id: &str, name: &str, shoots: &[&str]) -> PackCollectionRequest {
        let dirs: Vec<PathBuf> = shoots.iter().map(|shoot| self.root.join(shoot)).collect();
        PackCollectionRequest {
            source_id: source_id.to_string(),
            name: name.to_string(),
            genre: None,
            member_paths: self
                .develops
                .iter()
                .filter(|develop| {
                    std::path::Path::new(&develop.raw_path)
                        .parent()
                        .is_some_and(|parent| dirs.iter().any(|dir| dir == parent))
                })
                .map(|develop| develop.raw_path.clone())
                .collect(),
        }
    }

    fn run(
        &self,
        collections: Vec<PackCollectionRequest>,
        join: Option<Vec<evidence_store::EvidenceRecord>>,
    ) -> Result<PackFamily, String> {
        self.run_with_flags(collections, join, false, false)
    }

    fn run_with_flags(
        &self,
        collections: Vec<PackCollectionRequest>,
        join: Option<Vec<evidence_store::EvidenceRecord>>,
        cancelled_now: bool,
        paused_now: bool,
    ) -> Result<PackFamily, String> {
        let cancelled = AtomicBool::new(cancelled_now);
        let paused = AtomicBool::new(paused_now);
        let hooks = LrcatTrainHooks {
            cancelled: &cancelled,
            paused: &paused,
            progress: Arc::new(|_| {}),
        };
        let evidence = join.unwrap_or_default();
        pack::train_style_pack(
            PackTrainRequest {
                source: PackSource {
                    xmp_files: Vec::new(),
                    catalog_develops: self.develops.clone(),
                    pre_excluded_bridge_applied: 0,
                },
                pack_id: PACK_ID.to_string(),
                pack_name: "Harness Pack".to_string(),
                join_existing: !evidence.is_empty(),
                genre: None,
                description: None,
                creator: Some("harness".to_string()),
                deep_profile: Some(true),
                collections,
            },
            PackTrainContext {
                settings: RuntimeSettings::default(),
                hooks: &hooks,
                existing_evidence: evidence,
                stage: Arc::new(|_| {}),
            },
        )
    }

    fn commit(&self, family: &mut PackFamily, library: &mut StyleLibrary) -> PathBuf {
        let library_path = self.root.join("style-library.json");
        let evidence_records = evidence_store::update_evidence_file(
            &self.evidence_path(),
            std::mem::take(&mut family.evidence),
        )
        .expect("evidence write must succeed");
        pack::commit_pack_family(
            family,
            library,
            pack::PackCommitPaths {
                style_library_path: &library_path,
            },
            evidence_records,
        )
        .expect("commit must succeed");
        library_path
    }

    fn evidence_path(&self) -> PathBuf {
        evidence_store::evidence_path(&self.root)
    }
}

const PACK_ID: &str = "pack-harness";

#[test]
fn golden_05_failure_before_commit_writes_nothing_ort() {
    let harness = setup(
        "pack-failure",
        &[HarnessShoot {
            name: "shoot_a",
            count: 30,
            mono: false,
        }],
    );
    let mut library = StyleLibrary::default();
    let mut family = harness
        .run(
            vec![harness.collection("c-a", "Shoot A", &["shoot_a"])],
            None,
        )
        .expect("first pack must train");
    let library_path = harness.commit(&mut family, &mut library);

    let library_before = std::fs::read(&library_path).expect("library written");
    let evidence_before = std::fs::read(harness.evidence_path()).expect("evidence written");

    // A declared collection that matches nothing fails during
    // materialization — before a single fit, let alone a commit.
    let failure = harness.run(
        vec![
            harness.collection("c-a", "Shoot A", &["shoot_a"]),
            harness.collection("c-ghost", "Ghost", &["nowhere"]),
        ],
        None,
    );
    let error = failure.err().expect("a ghost collection must fail the run");
    assert!(
        error.contains("matched no record"),
        "loud, not silent: {error}"
    );

    assert_eq!(
        std::fs::read(&library_path).unwrap(),
        library_before,
        "the style library is byte-identical after a failed run"
    );
    assert_eq!(
        std::fs::read(harness.evidence_path()).unwrap(),
        evidence_before,
        "the evidence archive is byte-identical after a failed run"
    );
}
#[test]
fn golden_09_join_on_a_legacy_pack_is_refused_ort() {
    let harness = setup(
        "pack-legacy",
        &[HarnessShoot {
            name: "shoot_a",
            count: 25,
            mono: false,
        }],
    );
    let mut family = harness
        .run(
            vec![harness.collection("c-a", "Shoot A", &["shoot_a"])],
            None,
        )
        .expect("pack must train");
    // A legacy archive: the same records, without the fit payload.
    let legacy: Vec<_> = std::mem::take(&mut family.evidence)
        .into_iter()
        .map(|mut record| {
            record.sample = None;
            record
        })
        .collect();
    assert!(!legacy.is_empty());

    let refused = harness.run(
        vec![harness.collection("c-b", "Shoot B", &["shoot_a"])],
        Some(legacy),
    );
    let error = refused.err().expect("a legacy pack must refuse the join");
    assert_eq!(error, pack::LEGACY_PACK_REFUSAL);
    assert!(
        error.contains("Retrain this pack"),
        "the refusal tells the user what to do"
    );
}
