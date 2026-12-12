# Changelog

What changed in RedLnx, release by release.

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
