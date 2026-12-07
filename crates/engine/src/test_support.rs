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

//! Shared `BatchJournal` fixture for engine unit tests.

use crate::batch_commit::{BatchJournal, JournalEntry, JournalError, JournalStatus};

#[derive(Default)]
pub(crate) struct MemoryJournal {
    rows: Vec<JournalEntry>,
    pub(crate) fail_mark_committed: bool,
    pub(crate) external_write_after_pending: Option<(std::path::PathBuf, Vec<u8>)>,
}

impl MemoryJournal {
    fn row_mut(&mut self, batch_id: &str, asset_id: &str) -> &mut JournalEntry {
        self.rows
            .iter_mut()
            .find(|row| row.provenance.batch_id == batch_id && row.asset_id == asset_id)
            .expect("journal row exists")
    }
}

impl BatchJournal for MemoryJournal {
    fn record_pending(&mut self, entry: &JournalEntry) -> Result<(), JournalError> {
        self.rows.push(entry.clone());
        if let Some((path, bytes)) = self.external_write_after_pending.take() {
            std::fs::write(path, bytes).map_err(|error| JournalError(error.to_string()))?;
        }
        Ok(())
    }

    fn mark_committed(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError> {
        if self.fail_mark_committed {
            return Err(JournalError("injected finalize failure".to_string()));
        }
        self.row_mut(batch_id, asset_id).status = JournalStatus::Committed;
        Ok(())
    }

    fn mark_aborted(&mut self, batch_id: &str, asset_id: &str) -> Result<(), JournalError> {
        self.row_mut(batch_id, asset_id).status = JournalStatus::Aborted;
        Ok(())
    }

    fn entries(&mut self, batch_id: &str) -> Result<Vec<JournalEntry>, JournalError> {
        Ok(self
            .rows
            .iter()
            .filter(|row| row.provenance.batch_id == batch_id)
            .cloned()
            .collect())
    }

    fn mark_rolled_back(
        &mut self,
        batch_id: &str,
        asset_id: &str,
        rolled_back_at: &str,
    ) -> Result<(), JournalError> {
        self.row_mut(batch_id, asset_id).rolled_back_at = Some(rolled_back_at.to_string());
        Ok(())
    }
}
