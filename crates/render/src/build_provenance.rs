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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Which source produced this binary, and whether it is the checkout the
// process runs in.
//
// The binary's identity is baked at compile time by build.rs
// (`REDLNX_RENDER_BUILD_COMMIT` / `_DIRTY`): `git rev-parse HEAD` at runtime
// would stamp a stale binary's numbers with the fresh checkout's SHA. The
// checkout's identity is a separate field and the two are compared. Only
// `render-audit` builds bake it; others report `unknown`.
//
// An unresolvable sha is `unknown`, never substituted, and a comparison
// involving `unknown` is `Unknown`, not a pass.

use std::path::Path;
use std::process::Command;

use serde::Serialize;

/// The one spelling of "no sha could be established".
pub const UNKNOWN_COMMIT: &str = "unknown";

/// Commit of the source this crate was compiled from, or [`UNKNOWN_COMMIT`].
pub const BUILD_COMMIT: &str = match option_env!("REDLNX_RENDER_BUILD_COMMIT") {
    Some(commit) => commit,
    None => UNKNOWN_COMMIT,
};

/// Whether the tree had uncommitted changes at compile time; also `true` when
/// that is unknown, since unclear provenance weighs the same as dirty.
pub const BUILD_DIRTY_OR_UNKNOWN: bool = match option_env!("REDLNX_RENDER_BUILD_DIRTY") {
    Some(flag) => flag.as_bytes()[0] == b'1',
    None => true,
};

/// Verdict of binary-vs-checkout, with `Unknown` as its own answer so a missing
/// sha can never read as agreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BinaryVsCheckout {
    Match,
    Mismatch,
    Unknown,
}

/// The provenance block a harness report carries.
#[derive(Debug, Clone, Serialize)]
pub struct BuildProvenance {
    pub binary_commit: String,
    pub binary_dirty_or_unknown: bool,
    pub runtime_checkout_commit: String,
    pub binary_vs_checkout: BinaryVsCheckout,
}

impl BuildProvenance {
    /// Pair this binary's baked identity with an already-known checkout sha.
    pub fn from_checkout_commit(runtime_checkout_commit: String) -> Self {
        Self {
            binary_vs_checkout: compare(BUILD_COMMIT, &runtime_checkout_commit),
            binary_commit: BUILD_COMMIT.to_owned(),
            binary_dirty_or_unknown: BUILD_DIRTY_OR_UNKNOWN,
            runtime_checkout_commit,
        }
    }

    /// Same, resolving the checkout sha from `checkout_dir`.
    pub fn probe(checkout_dir: &Path) -> Self {
        Self::from_checkout_commit(checkout_commit(checkout_dir))
    }

    /// Same, from the process working directory — what a CLI harness wants.
    pub fn probe_current_dir() -> Self {
        match std::env::current_dir() {
            Ok(dir) => Self::probe(&dir),
            Err(_) => Self::from_checkout_commit(UNKNOWN_COMMIT.to_owned()),
        }
    }

    /// A known disagreement: the binary was NOT built from the source lying in
    /// the checkout it is running in.
    pub fn is_mismatch(&self) -> bool {
        self.binary_vs_checkout == BinaryVsCheckout::Mismatch
    }

    /// The one line a harness prints so the operator sees the provenance
    /// without opening the JSON.
    pub fn summary_line(&self) -> String {
        format!(
            "binary {}{} | checkout {} | {}",
            self.binary_commit,
            if self.binary_dirty_or_unknown {
                " (dirty-or-unknown)"
            } else {
                ""
            },
            self.runtime_checkout_commit,
            match self.binary_vs_checkout {
                BinaryVsCheckout::Match => "match",
                BinaryVsCheckout::Mismatch => "MISMATCH",
                BinaryVsCheckout::Unknown => "unknown",
            }
        )
    }
}

/// HEAD of the checkout in `dir`, or [`UNKNOWN_COMMIT`]. Describes a directory,
/// never the running binary: [`BUILD_COMMIT`] is the only answer to that.
pub fn checkout_commit(dir: &Path) -> String {
    Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| UNKNOWN_COMMIT.to_owned())
}

fn compare(binary: &str, checkout: &str) -> BinaryVsCheckout {
    if binary == UNKNOWN_COMMIT || checkout == UNKNOWN_COMMIT {
        BinaryVsCheckout::Unknown
    } else if binary == checkout {
        BinaryVsCheckout::Match
    } else {
        BinaryVsCheckout::Mismatch
    }
}
