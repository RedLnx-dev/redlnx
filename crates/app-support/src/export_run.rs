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

//! The export ledger as the export loops drive it (catalog `export_run`,
//! migration 0050). A run records each file's name before writing it and its
//! photo's fingerprint once written, so a run cut by a crash or a restart
//! resumes with only the files still missing, under the names it already
//! chose. A file is written under a partial name and renamed into place: a cut
//! write never leaves a readable photo behind.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use redlnx_catalog::{ExportRunState, Store};
use uuid::Uuid;

const PARTIAL_SUFFIX: &str = ".part";

pub struct ExportLedger {
    store: Store,
    /// The runtime the store's pool was made on: the export loop is sync and
    /// writes its rows from worker threads.
    runtime: tokio::runtime::Handle,
    run: Uuid,
    /// What earlier passes of this run claimed or wrote, by (photo, target).
    recorded: HashMap<(usize, usize), Recorded>,
}

struct Recorded {
    output: Option<PathBuf>,
    fingerprint: Option<String>,
}

impl ExportLedger {
    /// A new run of `photos` x `targets` files.
    pub async fn begin(
        store: Store,
        request: &serde_json::Value,
        photos: usize,
        targets: usize,
    ) -> Result<Self, String> {
        let run = Uuid::new_v4();
        store
            .export_run_begin(run, request, photos, targets)
            .await
            .map_err(|error| format!("record export run: {error}"))?;
        Ok(Self {
            store,
            runtime: tokio::runtime::Handle::current(),
            run,
            recorded: HashMap::new(),
        })
    }

    /// Run `run` again. A partial file left by the pass that was cut is removed.
    pub async fn resume(store: Store, run: Uuid) -> Result<Self, String> {
        let items = store
            .export_run_items(run)
            .await
            .map_err(|error| format!("read export run: {error}"))?;
        let recorded = items
            .into_iter()
            .filter(|item| item.output_path.is_some())
            .map(|item| {
                let output = item.output_path.map(PathBuf::from);
                if let Some(output) = &output {
                    let _ = std::fs::remove_file(partial_path(output));
                }
                (
                    (item.photo_index, item.target_slot),
                    Recorded {
                        output,
                        fingerprint: item.fingerprint,
                    },
                )
            })
            .collect();
        store
            .export_run_set_state(run, ExportRunState::Running, None)
            .await
            .map_err(|error| format!("resume export run: {error}"))?;
        Ok(Self {
            store,
            runtime: tokio::runtime::Handle::current(),
            run,
            recorded,
        })
    }

    pub fn id(&self) -> Uuid {
        self.run
    }

    /// The file is on disk from this run, for the photo as it is now.
    pub fn written(&self, photo: usize, target: usize, fingerprint: &str) -> bool {
        self.recorded.get(&(photo, target)).is_some_and(|recorded| {
            recorded.fingerprint.as_deref() == Some(fingerprint)
                && recorded.output.as_deref().is_some_and(Path::is_file)
        })
    }

    /// The name an earlier pass claimed for the file.
    pub fn claimed(&self, photo: usize, target: usize) -> Option<&Path> {
        self.recorded
            .get(&(photo, target))
            .and_then(|recorded| recorded.output.as_deref())
    }

    /// Every name the run holds, which a new claim must not take.
    pub fn claimed_paths(&self) -> impl Iterator<Item = &Path> {
        self.recorded
            .values()
            .filter_map(|recorded| recorded.output.as_deref())
    }

    pub fn claim(&self, photo: usize, target: usize, output: &Path) {
        self.record(self.store.export_run_claim(
            self.run,
            photo,
            target,
            &output.to_string_lossy(),
        ));
    }

    /// `Ok(fingerprint)` once the file is in place, `Err(reason)` when it failed.
    pub fn finish(&self, photo: usize, target: usize, outcome: Result<&str, &str>) {
        self.record(
            self.store
                .export_run_finish_item(self.run, photo, target, outcome),
        );
    }

    /// A row the ledger cannot write costs the resume of that file, not the
    /// export: the file is still written.
    fn record(&self, write: impl Future<Output = redlnx_catalog::Result<()>>) {
        if let Err(error) = self.runtime.block_on(write) {
            tracing::warn!(run = %self.run, %error, "export ledger write failed");
        }
    }
}

/// The photo as an export renders it: its source file (size, modified time)
/// and its resolved develop. A run writes a photo again when this moved.
pub fn fingerprint(source: &Path, adjustments: &redlnx_common::DevelopSettings) -> String {
    let mut hasher = blake3::Hasher::new();
    if let Ok(metadata) = std::fs::metadata(source) {
        hasher.update(&metadata.len().to_le_bytes());
        if let Some(since) = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        {
            hasher.update(&since.as_nanos().to_le_bytes());
        }
    }
    if let Ok(develop) = serde_json::to_vec(&adjustments.render_view()) {
        hasher.update(&develop);
    }
    hasher.finalize().to_hex().to_string()
}

/// Where `output` is written before it is renamed into place.
pub fn partial_path(output: &Path) -> PathBuf {
    let mut name = output.file_name().unwrap_or_default().to_os_string();
    name.push(PARTIAL_SUFFIX);
    output.with_file_name(name)
}

/// `write` fills the partial file, which then replaces `output`. On failure the
/// partial file is removed and `output` is left as it was.
pub fn write_atomic<T>(
    output: &Path,
    write: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    let partial = partial_path(output);
    let written = write(&partial).and_then(|value| {
        std::fs::rename(&partial, output)
            .map(|()| value)
            .map_err(|error| format!("place {}: {error}", output.display()))
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    written
}
