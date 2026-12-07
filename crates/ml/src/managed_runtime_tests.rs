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

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("redlnx-core-pick-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("sandbox root");
        Self { root }
    }

    /// A directory holding a core dylib, named so the assertions can tell
    /// the three candidates apart by path alone.
    fn core_dir(&self, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        std::fs::create_dir_all(&dir).expect("core dir");
        std::fs::write(dir.join(ORT_DYLIB_FILE), b"core").expect("core dylib");
        dir
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn always_complete(_: &Path) -> bool {
    true
}

/// The precedence that decides which ONNX Runtime flavour the process
/// loads. A wrong order is silent: a WebGPU core losing to the staged CUDA
/// core means the requested Vulkan never registers.
#[test]
fn override_beats_flavour_beats_legacy_beats_staged() {
    let sandbox = Sandbox::new("precedence");
    let runtime = sandbox.core_dir("runtime");
    let flavour = sandbox.core_dir("runtime/webgpu");
    let staged = sandbox.core_dir("staged");
    let valve = sandbox.core_dir("valve");

    let flavours = std::slice::from_ref(&flavour);
    let staged_only = std::slice::from_ref(&staged);
    assert_eq!(
        pick_core_dylib(None, flavours, &always_complete, &runtime, staged_only),
        Some(flavour.join(ORT_DYLIB_FILE)),
        "the selected flavour must win over the legacy root and the staged core"
    );
    assert_eq!(
        pick_core_dylib(
            Some(&valve.join(ORT_DYLIB_FILE)),
            flavours,
            &always_complete,
            &runtime,
            staged_only
        ),
        Some(valve.join(ORT_DYLIB_FILE)),
        "an explicit override must win over everything"
    );
    assert_eq!(
        pick_core_dylib(
            Some(&sandbox.root.join("absent.dll")),
            flavours,
            &always_complete,
            &runtime,
            staged_only
        ),
        Some(flavour.join(ORT_DYLIB_FILE)),
        "an override pointing at nothing must not shadow a real core"
    );
    // macOS: the bundled core comes before the user's runtime folder.
    let unflavoured = if cfg!(target_os = "macos") {
        staged.join(ORT_DYLIB_FILE)
    } else {
        runtime.join(ORT_DYLIB_FILE)
    };
    assert_eq!(
        pick_core_dylib(None, &[], &always_complete, &runtime, staged_only),
        Some(unflavoured),
        "the legacy flat root stays readable when no flavour is installed"
    );
}
