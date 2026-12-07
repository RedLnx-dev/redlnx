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

//! Catalog-open failure notification. Technical details stay in the backend log;
//! a cached status lets a late WebView recover an event missed during startup.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::Emitter;

pub const ERROR_CODE: &str = "LIBRARY_STORE_UNAVAILABLE";
/// No catalog is open: the UI asks to open or create one.
pub const NO_CATALOG: &str = "NO_CATALOG";
static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
static NEWER_CATALOG: AtomicBool = AtomicBool::new(false);
static BUSY_CATALOG: AtomicBool = AtomicBool::new(false);
static BLOCKED_CATALOG: AtomicBool = AtomicBool::new(false);
static FOREIGN_CATALOG: AtomicBool = AtomicBool::new(false);
static FULL_DISK_CATALOG: AtomicBool = AtomicBool::new(false);

pub fn install(app: tauri::AppHandle) {
    let _ = APP.set(app);
}

pub(super) fn app() -> Option<&'static tauri::AppHandle> {
    APP.get()
}

/// The store was migrated by a newer RedLnx: a restart of this build fails the same way.
pub fn mark_newer_catalog() {
    NEWER_CATALOG.store(true, Ordering::Release);
}

/// Another RedLnx holds the catalog folder.
pub fn mark_busy_catalog() {
    BUSY_CATALOG.store(true, Ordering::Release);
}

/// Another user account of this computer owns the catalog.
pub fn mark_foreign_catalog() {
    FOREIGN_CATALOG.store(true, Ordering::Release);
}

/// The catalog's disk is full: freeing space there and restarting opens it.
pub fn mark_full_disk_catalog() {
    FULL_DISK_CATALOG.store(true, Ordering::Release);
}

/// The OS or security software refused or removed the catalog server
/// (listed by `security_block` when the OS said which).
pub fn mark_blocked_catalog() {
    BLOCKED_CATALOG.store(true, Ordering::Release);
}

/// The failure the dialog names: `newer` for a store from a newer build,
/// `busy` for a catalog open in another RedLnx, `owner` for one another user
/// account owns, `blocked` for a server security software stopped, `space`
/// for a full disk, else `unavailable`.
pub fn kind() -> &'static str {
    if NEWER_CATALOG.load(Ordering::Acquire) {
        "newer"
    } else if BUSY_CATALOG.load(Ordering::Acquire) {
        "busy"
    } else if FOREIGN_CATALOG.load(Ordering::Acquire) {
        "owner"
    } else if BLOCKED_CATALOG.load(Ordering::Acquire) {
        "blocked"
    } else if FULL_DISK_CATALOG.load(Ordering::Acquire) {
        "space"
    } else {
        "unavailable"
    }
}

/// The open catalog's folder is gone (its disk unplugged or ejected): the
/// same event, kind `disconnected`, which the UI shows without a dialog.
pub fn publish_disconnected(root: &std::path::Path) {
    tracing::error!(catalog = %root.display(), "catalog folder disappeared while open");
    if let Some(app) = APP.get() {
        let _ = app.emit("library-store-failed", "disconnected");
    }
}

pub fn publish(error: &str) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        tracing::error!(
            error,
            "catalog open failed; automatic retries disabled until restart"
        );
        if let Some(app) = APP.get() {
            let _ = app.emit("library-store-failed", kind());
        }
    });
}
