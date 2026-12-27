# Changelog

What changed in RedLnx, release by release.

## [0.43.1] — XMAS PATCH!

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

**RedLnx now runs on Intel Macs and on Linux ARM64!** Official installers for both: a signed and notarized app for macOS Intel, and `.deb`, `.rpm` and Flatpak packages for Linux ARM64.

We have a new version of the retouch tool, with no AI or other devilry: good old content-aware removal, patching every patch on the worn-out clothes of you bad comrades who don’t want anyone spending money on outrageously expensive software. And while you’re here, have the changelog rant that nobody ever reads (:

| Before |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/remove-before.webp" alt="Retouch, before Remove" /> |

| After |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/remove-after.webp" alt="Retouch, after Remove" /> |

Now, how many times have you said “I really ought to print this one”? And how many times have you actually printed it? I know. Me too.

Well, with the **XMAS PATCH!** you can **PRINT IT STRAIGHT FROM REDLNX!** Pick the ICC profile for your paper and see how the photo will look. Put one big print and a few small ones on the same sheet. Keep one for yourself and give the others to the people in the photo. :)

| Print |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/print.webp" alt="The Print window" /> |

| Contact sheet |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/print-contact-sheet.webp" alt="A contact sheet in the Print window" /> |

There’s also IPTC, a second window, named versions of your edits, batch renaming and a round trip to your favourite editor. We’ve fixed the false colours in fine detail on Bayer RAW photos too.

| Batch rename |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/rename.webp" alt="Batch rename" /> |

| IPTC |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/iptc.webp" alt="IPTC fields" /> |

| Clipping warnings |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/clipping.webp" alt="Clipping warnings on the photo" /> |

| Keyboard shortcuts |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/shortcuts.webp" alt="The Keyboard Shortcuts panel" /> |

| Workspaces |
|:-:|
| <img src="https://raw.githubusercontent.com/RedLnx-dev/redlnx/v0.43.0/.github/readme/screens/workspaces.webp" alt="Workspaces in the Library sidebar" /> |

And I had the nerve to call all this a patch. ;)

### Added

- **EXPERIMENTAL (almost finished) — Film negative development:** film photographers can now handle their scanned TIFFs (and RAWs) with the best algorithms from RawTherapee, darktable and NegPy. It’s an experimental feature for now — try it out and let me know!
- Official **macOS Intel (x86-64)** and **Linux ARM64 (aarch64)** installers and AI runtime bundles.
- **Print** a single photo, lay out a contact sheet or make a picture package with the same photo in different sizes. Add frames and captions, choose print sharpening and an ICC profile, then send it to the printer or save a PDF or JPEG.
- **Soft proofing** with ICC profiles. Preview the print, see which colours your printer and paper can’t reproduce, and make a copy to adjust for that paper.
- **IPTC** for one photo or a whole job. Save a template and apply it on import. RedLnx brings IPTC fields over from Lightroom, lets you search them in the Library and includes them in your exports.
- **Batch rename** photos in the catalog using a name template. The sidecars follow.
- **Edit in another app** opens a 16-bit TIFF in your editor. When you save it, the edited photo comes back stacked with the original.
- Save **named versions** of an edit in History. “The one before I decided to try black and white” is a perfectly good name.
- Press `J` or use the histogram to see **clipping warnings** for blown highlights and blocked shadows right on the photo.
- Open a **second window** that follows the selected photo. Zoom in or lock one photo there while you look at another in the main window.
- Choose a **keyboard shortcut preset** to start with, then change individual shortcuts to suit you.
- Search and reorder **Workspaces** in the Library sidebar. Drag folders and collections into a workspace, create a new one or import a `.redlnxworkspace` file or a Lightroom `.lrcat` catalog.
- Save your own **Develop presets** and choose exactly which settings each one carries. Adjust **Preset Strength**, rename or delete presets, and drag in several LUTs or preset files at once. Apply an XMP preset to a whole selection and undo it in one go.
- **Boring Grey** theme with a classic neutral dark grey palette.
- Filter by star rating with `≥`, `=` or `≤` in the Library, Smart Collections and Search.
- Export interrupted halfway through a wedding? Choose **Skip existing** in the Export dialog or on the Export page. RedLnx only renders the missing photos.
- **Capture Time Shift** now lets you shift dates by whole days and checks the time zone offset you enter.
- GitHub star link (`★ GIMME A STAR`) in Console.
- **Any feedback?** in Console tells you where to write.

### Changed

- **Crop** shows straightened photos with their real corners and keeps them at the same size while you turn them. What’s outside the crop fades out.
- Sliders are lighter on slower computers.
- The catalog timeline loads photos while you scroll instead of waiting for you to stop.
- `Ctrl+F` takes you to the catalog search.
- Previews are much faster on photos you’ve straightened and retouched with the brush.
- **Retouch** now blends the edges of a removal more softly where the fill matches the surrounding photo. Where the original subject would show through, the edge stays narrow.
- After a brush stroke, the controls are ready for the next one. To adjust an earlier correction, select it in **Retouch**.
- Scroll or pinch to zoom. With the default brush shortcuts, hold `Shift` and drag left or right to resize the brush, or use `[` and `]`. Add `Shift` to the bracket keys to adjust feather. Hold `V` to paint in straight lines.
- The **Keyboard Shortcuts** panel is now grouped by area, with one view to read them and one to edit them. The info button opens the same panel you’ll find in Settings.
- Redesigned the Library **Catalog** drawer as a compact single-open accordion and restored the **People** and **Map** labels in the Library header.
- Lightroom catalog (`.lrcat`) import dialog now opens immediately with a loading indicator instead of waiting silently while scanning large catalogs.
- Improved **Skin Guard** calibration and UI in both Classic and Smart panels, and extended Skin Guard to protect skin tones during Color Grading as well.
- Faster Library filter queries, collection counts, and NAS/large-folder import inspection.
- Reworked keyboard shortcut handling for macOS and non-US keyboard layouts, including shortcut rebinding focus.

### Fixed

- **0.43.1:** fixed blown highlights turning magenta on DNG files with embedded lens distortion correction (such as Leica Q).
- **0.43.1 (Linux):** fixed a crash on KDE when switching windows in Develop.
- **0.43.1 (Linux):** fixed the catalog not reopening after a crash, including inside the Flatpak sandbox.
- **0.43.1 (Linux):** fixed Auto not finding the face model in Linux packages.
- The crop frame and guides could disappear after you closed and reopened the crop tool.
- **Straighten** showed 0 for photos straightened in Lightroom, and pasting settings left the angle behind.
- Clicking a month in the catalog timeline could send you back to the last photo.
- `F5` reloaded the app.
- Window buttons could disappear on macOS and Linux.
- Face recognition could stop when a GPU returned invalid numbers. RedLnx now switches to the CPU and carries on.
- Output sharpening had almost no effect when you exported a photo at a smaller size than the original.
- If you exported a photo before ever opening it in Edit, the result could look different from what you’d see in Edit.
- RedLnx could close after ten seconds even if it was still saving your edit.
- Two photos with the same name could write their edits to the same XMP file. Undoing a move could leave behind edits you’d made since the move.
- Lightroom sync could stay off after a failed import or overwrite metadata you changed while the sync was running.
- Settings could keep showing the preview sizes from your first visit. Missing interface text has been restored in 21 languages.
- Large **Remove** strokes could leave an outline or a bright patch of colour when you zoomed in or moved a slider. Once the full preview is ready, zooming reuses the same fill.
- Overlapping corrections could give different results depending on which edits you’d turned off and back on. This also affected removals over areas touched up with **Heal** or **Clone**.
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
