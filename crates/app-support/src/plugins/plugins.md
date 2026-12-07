# Enhancer plugins

Enhancers run as separate local processes after develop, before watermark and final encoding. An export can select one `smart` plugin and one `upscale` plugin; selections and parameters persist in export presets and recipe targets. They do not modify the develop master or RAW. Float TIFF export rejects these display-referred slots.

Settings → Plugins opens the browser. Its RedLnx tab contains the curated index; the Community tab exposes external sources and installation from a folder. Opening the browser is the only index-fetch action. Scanning installed plugins and normal startup do not fetch it. Installation is explicit; installing a folder copies files and verifies the manifest without executing its entry point. The first export using a new manifest asks for consent. Changing the manifest invalidates that consent. The browser can use the embedded index when its remote request fails.

Plugins are **not sandboxed**: consent authorizes native code running with the user's permissions. Hashes detect mismatches against the installed manifest, not publisher identity. The curated index is trusted release metadata fetched over HTTPS; a compromised index can replace its pins. There is no signing/certification infrastructure in this lane. Certification is deferred to separate work. No plugin-identifying tags, keys or signatures are added to exported photos, including anonymous exports.

## Direct protocol

A language-independent plugin needs an executable, optional pinned support files/models, and `plugin.json` in its installation folder. No SDK is required. The host discovers folders using the same directory scanner as packs. User plugins live in the app-data `plugins` directory and override equal IDs in the executable-adjacent plugins directory.

Example manifest (replace the all-zero placeholder hashes with actual BLAKE3 file hashes before installation):

```json
{
  "id": "example-enhancer",
  "name": "Example enhancer",
  "version": "1.0",
  "license": "MIT",
  "source_url": "https://example.org/enhancer",
  "entries": {
    "windows": { "file": "enhancer.exe", "blake3": "0000000000000000000000000000000000000000000000000000000000000000" },
    "linux": { "file": "enhancer", "blake3": "0000000000000000000000000000000000000000000000000000000000000000", "args": [] }
  },
  "capabilities": ["smart"],
  "image_format": "png16",
  "models": [],
  "parameters": {
    "strength": { "type": "number", "label": "Strength", "default": 0.5, "min": 0, "max": 1, "step": 0.1 }
  }
}
```

Platform keys are `windows`, `linux`, `macos`. Each entry can include `files: [{"file": "support.dll", "blake3": "…"}]`; model assets use the same shape. All executable, declared support-file and model hashes are verified before each run. File paths are relative, without parent traversal. Include the actual license notices with the package; a missing or empty manifest `license` is rejected. Parameters support `number`, `boolean` (`label`, `default`) and `choice` (`label`, `default`, `choices`). Unknown parameters, invalid defaults and out-of-range values are rejected. Community authors supply their own labels; application strings remain in `en.js`.

The host starts the entry without a shell, in the plugin directory, writes one newline-terminated JSON job to stdin and closes stdin for direct plugins:

```json
{"protocol":1,"input":"/app-data/plugin-jobs/uuid/input.png","output":"/app-data/plugin-jobs/uuid/output.png","format":"png16","colorspace":"srgb","slot":"smart","parameters":{"strength":0.5},"models":{},"executable":"/app-data/plugins/example-enhancer/enhancer"}
```

`models` maps each declared relative model filename to its absolute installed path. `input` and `output` are unique managed handoff paths. Read the input PNG, write a PNG to the supplied output, and exit successfully. The handoff contains rendered pixels, with no photo metadata. `png8` and `png16` describe the host's input precision; they are not guarantees of a model's output precision. Returning fewer bits cannot recover discarded precision. The host converts the display-referred sRGB result back to the export profile.

Only JSON records belong on stdout, one per line:

```json
{"progress":0.25,"message":""}
{"progress":1.0}
```

Progress must be finite in `[0,1]`. `{"error":"reason"}` fails the export; nonzero exit, invalid JSON, missing output, output escaping the handoff folder, invalid PNG/dimensions or an excessive allocation also fail. Records are bounded to 64 KiB and total stdout to 64 MiB. Direct-plugin stderr is discarded, so diagnostics needed by the caller belong in the JSON error. There is no arbitrary job-duration cutoff. Cancellation terminates the process tree where available; self-detached descendants are outside that guarantee. Managed handoff files are removed on success, error and cancellation. An OS crash/power loss can leave files; this is not a filesystem sandbox.

A numeric `scale` parameter, when present, specifies expected output dimensions relative to input. The host checks known-scale allocation against measured available system memory before encoding/spawning and validates actual dimensions before decoding. Plugins without it may change dimensions, subject to PNG header and available-memory checks. Recipe `upscale.mode = "enhance"` selects `plugin_id`, retains optional `parameters`, and supplies its requested `scale`; fidelity upscale remains deferred. Generic resource importers/DCP installers are outside the current image-in/image-out slots.

## First curated enhancer

Real-ESRGAN x4plus uses the external [NCNN Vulkan executable](https://github.com/xinntao/Real-ESRGAN-ncnn-vulkan) and the [general-image x4plus model](https://github.com/xinntao/Real-ESRGAN/blob/master/docs/model_zoo.md). The selected distribution is [Real-ESRGAN v0.2.5.0](https://github.com/xinntao/Real-ESRGAN/releases/tag/v0.2.5.0), archive date `20220424`. Unlike newer standalone NCNN releases, these archives include the model files. This is an explicitly installed plugin; it replaces no bundled model. Real-HAT-GAN is deferred: its Python/BasicSR dependencies and weights still require a separate portable distribution decision.

The host's early `--enhancer-worker` mode adapts JSON to the upstream executable's CLI. It runs before Tauri/ML startup, using the current application executable rather than copying an app executable and its DLL dependencies into the plugin folder. The manifest's `adapter: "realesrgan_ncnn"` is reserved for this host adapter; omit it for direct third-party JSON plugins. The actual NCNN executable, redistributed DLLs and model files remain pinned.

This provider uses **8-bit sRGB PNG**, fixed **4×** upscale, Vulkan GPU device index, tile size and TTA controls. Selecting an unavailable GPU fails; the adapter never requests CPU fallback. It does not offer a lossless or 16-bit model path, even when final encoding is PNG16/TIFF. A Vulkan loader/driver is an external system prerequisite.

| Platform | Official artifact | SHA-256 | Inspected architecture |
|---|---|---|---|
| Windows | [windows.zip](https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-windows.zip) | `abc02804e17982a3be33675e4d471e91ea374e65b70167abc09e31acb412802d` | x86_64 PE; distributed vcomp140 DLLs pinned |
| Linux | [ubuntu.zip](https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-ubuntu.zip) | `e5aa6eb131234b87c0c51f82b89390f5e3e642b7b70f2b9bbe95b6a285a40c96` | x86_64 ELF; system Vulkan, libgomp and GNU runtime libraries |
| macOS | [macos.zip](https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-macos.zip) | `e0ad05580abfeb25f8d8fb55aaf7bedf552c375b5b4d9bd3c8d59764d2cc333a` | universal x86_64 + arm64 Mach-O |

The installer rejects unlisted host architectures. Archive inspection does not establish runtime compatibility. Linux/macOS execution and Vulkan availability remain unverified. On Windows the adapter attaches its NCNN child to a kill-on-close JobObject; attachment failure aborts and reaps the child. Normal parent EOF/cancellation also kills and reaps it. Linux/macOS normal cancellation is handled, but abrupt adapter termination may leave a GPU child until process-group cleanup runs; no equivalent crash-containment claim is made.

License evidence: the [NCNN wrapper MIT license](https://raw.githubusercontent.com/xinntao/Real-ESRGAN-ncnn-vulkan/master/LICENSE), SHA-256 `5abb941454de437b0e90d78dcb72e3688f74e14bcd4e24393273cb5cd0e9c937`, and [Real-ESRGAN v0.2.5.0 BSD-3-Clause license](https://raw.githubusercontent.com/xinntao/Real-ESRGAN/v0.2.5.0/LICENSE), SHA-256 `4a699ec4863d96a91fc265948a0c90033f7e8735d515524dcf3444736406e0c2`, are downloaded and retained as `LICENSE-ncnn` and `LICENSE-model`. The upstream release distributes the x4plus checkpoints under that repository's BSD license without separate weight terms; [Qualcomm's derivative model license](https://huggingface.co/qualcomm/Real-ESRGAN-x4plus/blob/095e258589b1d44abe2f424331730ddf528f6a37/LICENSE) also identifies the original trained-model license. The selected source URLs and archive/license SHA pins live in `crates/app/assets/plugin-index.json`; installed BLAKE3 pins are computed from the verified archive.

Downloads reuse the runtime downloader: initial HTTPS hosts are allowlisted and SHA-256 must match. Reqwest follows redirects; destination hosts are not revalidated independently. Integrity still depends on the trusted index's pins. Folder/archive installation rejects path traversal/symlinks and uses staging followed by publication; no install scripts run. The plugin's later execution is the explicit consent boundary.
