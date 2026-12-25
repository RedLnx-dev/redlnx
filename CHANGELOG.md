# Changelog

What changed in RedLnx, release by release.

## [0.43.0] — XMAS PATCH!

    ⁠                   ▄▄▄▄▄▄▄                                                ⁠
    ⁠                 ▄█████████▄                                              ⁠
    ⁠                █████████████▄      ░░                                    ⁠
    ⁠               ███████████████▄▄▄▄▄░░░░                                   ⁠
    ⁠              ████████████████████▀ ░░                                    ⁠
    ⁠             ░░░░░░░░░░░░░░░░░░░░░                                        ⁠
    ⁠             ░  ▄▄▄         ▄▄▄  ░                                        ⁠
    ⁠    ▄     ▄  │ █████       █████ │  ▄     ▄                               ⁠
    ⁠    █     █  │ ▀███▀  ▄█▄  ▀███▀ │  █     █                               ⁠
    ⁠    █ ▄▄▄ █  │        ▀ ▀        │  █ ▄▄▄ █                               ⁠
    ⁠    █▄███▄█  │  ▀▄ █ █ █ █ █ ▄▀  │  █▄███▄█                               ⁠
    ⁠    ███████  │   ▀▀▀ ▀ ▀ ▀ ▀▀▀   │  ███████                               ⁠
    ⁠     ▀███▀   ░░░░░░░░░░░░░░░░░░░░░   ▀███▀                                ⁠
    ⁠       █    ░░░░░░░░░░░░░░░░░░░░░░░    █                                  ⁠
    ⁠       ▀▄▄ ░░░░░░░░░░░░░░░░░░░░░░░░░ ▄▄▀                                  ⁠
    ⁠           ░░░░░░░░░░░░░░░░░░░░░░░░░                                      ⁠
    ⁠             ░░░░░░░░░░░░░░░░░░░░░                                        ⁠
    ⁠               ░░░░░░░░░░░░░░░░░                                          ⁠
    ⁠                  ░░░░░░░░░░░                                             ⁠
    ⁠                     ░░░░░                                                ⁠

Happy holidays! The **XMAS PATCH!** brings a major fix for Bayer RAW demosaicing (eliminating color aliasing and fringing), official macOS Intel and Linux ARM64 builds, a reworked Workspaces sidebar, full preset saving & strength, Skin Guard improvements, and a huge sweep of library, sidecar and preview fixes.

### Added

- Official **macOS Intel (x86-64)** and **Linux ARM64 (aarch64)** installers and AI runtime bundles.
- Reorderable **Workspaces** section in the Library sidebar, with live search, drag-and-drop folder and collection assignment, and quick creation or import of `.redlnxworkspace` and Lightroom `.lrcat` catalogs.
- Full preset workflow in Develop: save custom presets (`+ Save preset`), adjust **Preset Strength**, apply XMP presets to multiple photos at once with undo, rename/delete presets, and drag-and-drop multiple LUT/preset files together.
- **Boring Grey** theme with a classic neutral dark grey palette.
- `≥`, `=`, and `≤` comparison operators on all star rating filters across Library, Smart Collections, and Search.
- **Skip existing** policy in Export (both the Export dialog and Export page) so interrupted large batches can resume by exporting only the missing files without re-rendering existing ones.
- Days offset field and timezone offset validation in the Capture Time Shift dialog.
- GitHub star link (`★ GIMME A STAR`) in Console.

### Changed

- Redesigned the Library **Catalog** drawer as a compact single-open accordion and restored the **People** and **Map** labels in the Library header.
- Lightroom catalog (`.lrcat`) import dialog now opens immediately with a loading indicator instead of waiting silently while scanning large catalogs.
- Improved **Skin Guard** calibration and UI in both Classic and Smart panels, and extended Skin Guard to protect skin tones during Color Grading as well.
- Faster Library filter queries, collection counts, and NAS/large-folder import inspection.
- Reworked keyboard shortcut handling for macOS and non-US keyboard layouts, including shortcut rebinding focus.

### Fixed

- **Bayer sensor demosaicing:** fixed color aliasing and fringing on Bayer RAW files by white-balancing the CFA inside RCD demosaicing (`RENDER_VERSION` 5), plus IEEE-compliant Metal shader math on macOS.
- Startup GPU crashes and blank windows on broken Vulkan drivers (isolated GPU probe with automatic DirectX 12 fallback on Windows, software fallback on Linux, and NVIDIA Wayland `< 555` DMA-BUF gating).
- Virtual copies sharing the master preview in the filmstrip, library grid, viewer, and compare view, and edited photos keeping stale previews after navigating away, renaming, or zooming in the Viewer.
- Develop Navigator showing the unedited camera thumbnail instead of the edited preview in Native GPU mode.
- Develop History missing the first save's changes after a restart, recording unrelated grading or JPEG re-reads as develop changes, or losing masks, range mask settings, brush density, Upright modes, and film simulation removals in XMP sidecars.
- Sidecars containing only ratings, flags, or keywords opening as neutral develops, damaged sidecars being overwritten without warning, and stale sidecar errors persisting across subsequent photos.
- Capture time shift failing on request parsing, leaving sidecars rewritten after a refusal, or showing stale paths after renames.
- Collection counts disagreeing with the grid on stacked photos, parent keyword filters missing sub-keywords, and search misclassifying repeated dates, apertures, focal lengths, ISO values, or `.png`/`.heic` filenames.
- File moves overwriting same-named photos from different folders, leaving empty `redlnx-edits` folders on undo, keeping training flags on old paths, or reporting unplugged disks as online.
- Catalog backups made before October 22 failing to restore, catalog folders inside imported directories being scanned as photos, and missing translations in the Copy/Paste Settings panel across all languages.

### Notes

Special thanks to **Marco P.** for his huge contribution of library, sidecar, history and preview fixes and test coverage in this release.

First public beta overview: [0.42.0 Battaglia](https://github.com/RedLnx-dev/redlnx/releases/tag/v0.42.0). The macOS apps (Apple Silicon and Intel) are signed and notarized; the Windows installer is not signed yet (choose **More info** and **Run anyway** if SmartScreen prompts).

## [0.42.2]

### Added

- Maximum file size limit (KB) for lossy exports (JPEG, WebP, AVIF, JPEG XL), automatically picking the highest quality that fits within the target size.
- Existing-file policy in Export: choose between unique names, a custom collision suffix with live preview, or atomic overwrite.
- Hold-to-delete in Settings to remove downloaded AI and search models and free disk space.

### Changed

- Faster JPEG exports (SIMD libjpeg-turbo, parallel banded 4:4:4 at quality 80+, 4:2:0 with optimal Huffman below 80 and for size-capped exports) and a compact sRGB ICC profile (~1 KB instead of ~23 KB).
- Removed the automatic ISO noise-reduction toggle from Develop, which could apply overly aggressive denoising on some camera bodies.
- Reduced overly strong defaults for Smart optical effects, full-scale contrast dehaze, and Classic effect activation.

### Fixed

- Silent GPU banding bugs that degraded quality or slowed down exports and previews.
- Duplicate cleanup failing on burst groups when photos were transitively similar to the kept photo rather than directly matched to it.
- Overlapping labels in Develop panels on smaller screens and longer translations.
- Development render-version indicator cluttering the EXIF bar and blocking the UI as a persistent toast on export (now shown in the Develop kebab menu and photo info panel, with a timed toast on export).

### Notes

First public beta overview: [0.42.0 Battaglia](https://github.com/RedLnx-dev/redlnx/releases/tag/v0.42.0). The macOS app is signed and notarized; the Windows installer is not signed yet (choose **More info** and **Run anyway** if SmartScreen prompts).

## [0.42.1]

### Added

- Import and editing of TIFF, PNG, WebP, AVIF and JPEG XL.
- JPEG XL export and ProPhoto RGB export color space.
- EXIF, XMP and wide color spaces for WebP and AVIF exports.
- `A` shortcut for Auto (crop aspect-ratio lock moved to `L` by default).
- Startup error dialog on Linux when the window cannot open.

### Fixed

- First-start crash on Linux distributions without a system ONNX Runtime installed; startup now enters onboarding setup as expected.
- 16-bit PNG exports writing wrong colors (byte-swapped samples).
- Export completion notice always saying JPG, and info panel labelling rendered formats as JPEG.
- Smart mode edits not being saved on photos with virtual copies, or saving to the wrong copy during a preview or style change.
- Import using file dates instead of capture dates, reading whole files without camera metadata (or not stopping when closed), and reordering by date mid-load.
- Mask files from a renamed folder being imported as photos.
- Onboarding model counter showing `10/8` (counted downloaded files instead of models).
- Closed develop filmstrip stopping around the 60th photo or looping when the photo count was stale.
- Pasting Sensor denoise from Library queuing photos that already had it, or skipping the last photo edited in Develop.

### Notes

First public beta overview: [0.42.0 Battaglia](https://github.com/RedLnx-dev/redlnx/releases/tag/v0.42.0). The macOS app is signed and notarized; the Windows installer is not signed yet (choose **More info** and **Run anyway** if SmartScreen prompts).

## [0.42.0] Battaglia

First public beta. The answer is always 42.

RedLnx is a complete workstation for your photos, free to use and free software. You organize, develop and edit on your computer, and your photos stay there.

### What's inside

- **Where were we?** You come back and find your latest jobs, your favourite photos and whether there is an update.
- **The catalog:** folders, duplicates, missing photos, faces, labels, stars, keywords, a timeline, and workspaces to keep work and private life apart.
- **Import** that copies, moves and organizes, and tells you right away when a photo is a duplicate.
- **Good luck finding that photo again!!!** Search by describing it: "a bride crying", "a singer headbanging". On your computer.
- **Map** for the photos with GPS. It works offline.
- **Viewer and cull** with flags, stars and colour labels. Cull Assist proposes the rejects, you confirm.
- **Smart mode ;)** A handful of levers that know the scene you are looking at.
- **Some like it classic :)** Tone Curve, Color Mixer, Color Grading, Detail, Lens, Geometry, Effects, Calibration, film simulations and scopes.
- **Masks in one click:** subject, person, sky, background. Then brush, linear, radial and range masks.
- **Retouch on the RAW:** heal and content-aware remove. Every spot stays editable.
- **Noise reduction, done right!** One or two seconds a photo on a dedicated graphics card.
- **ALTER-EGO!** RedLnx learns from your edits and does the heavy lifting for you. WITHOUT SENDING YOUR DATA ANYWHERE.
- **Lightroom Classic:** your catalog comes in with its organization and its adjustments.
- **Export** to JPEG, WebP, AVIF, PNG and TIFF, with watermarks, metadata and smart renaming.
- **738 cameras from 19 makers. 22 languages.**

### It is a beta

It works on my photos and my machines. Yours will find what mine did not: open an issue.
The macOS app is signed and notarized. The Windows installer is not signed yet: Windows shows "Windows protected your PC", you choose **More info** and then **Run anyway**. A signed one comes next.

Dedicated to Letizia Battaglia.
