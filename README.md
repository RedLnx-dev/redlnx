<p align="center">
  <a href="https://redlnx.dev/">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/readme/logo-dark.svg" />
      <img src=".github/readme/logo-light.svg" alt="RedLnx" width="420" />
    </picture>
  </a>
</p>

<h3 align="center">Photography stops time. It doesn't steal yours.</h3>

<p align="center">
  A complete workstation for <strong>your photos</strong>, free to use and free software.<br />
  With RedLnx you organize, develop and edit your photos with the same power as proprietary, paid software, all on your computer.
</p>

> [!NOTE]
> **This repository is older than it looks.**
> RedLnx started as a personal project in a private repository, and some of my personal keys and files ended up in its history. So this repository starts from a clean export. The log of those months, 3,816 commits from April to December 2026, is in [HISTORY.md](HISTORY.md). Before that first commit there were experiments and pieces I recycled: they stayed on GitLab and are a different thing from RedLnx. From here on, development happens in the open.
>
> **PLEASE DON'T CONTACT ME PRIVATELY! I LOVE YOU ALL, BUT USE [GITHUB ISSUES](https://github.com/RedLnx-dev/redlnx/issues) OR MAIL ME AT [INFO@REDLNX.DEV](mailto:info@redlnx.dev).**

---

<p align="center">
  <br />
  <a href="https://github.com/RedLnx-dev/redlnx/releases/latest"><img src=".github/readme/buttons/linux.svg" width="190" height="62" alt="Linux: download" /></a>
  <a href="https://github.com/RedLnx-dev/redlnx/releases/download/v0.43.0/RedLnx_0.43.0_x64-setup.exe"><img src=".github/readme/buttons/windows.svg" width="190" height="62" alt="Windows: download" /></a>
  <a href="https://github.com/RedLnx-dev/redlnx/releases/latest"><img src=".github/readme/buttons/macos.svg" width="190" height="62" alt="macOS: download" /></a>
  <a href="#build-from-source"><img src=".github/readme/buttons/source.svg" width="190" height="62" alt="Source: build it yourself" /></a>
</p>

<p align="center">
  No clean-room clone. RedLnx comes from observation, from darktable, from trial and error, and from code.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-e63946?style=for-the-badge&labelColor=101010" alt="License: AGPL-3.0" /></a>
  <img src="https://img.shields.io/badge/version-0.43.0%20beta-e63946?style=for-the-badge&labelColor=101010" alt="Version: 0.43.0 beta" />
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-f0eeea?style=for-the-badge&labelColor=101010" alt="Platforms: Windows, macOS, Linux" />
  <br /><br />
</p>

---

<p align="center">
  <a href="https://redlnx.dev/"><img src="https://img.shields.io/badge/website-redlnx.dev-f0eeea?style=for-the-badge&labelColor=101010" alt="Website: redlnx.dev" /></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-101010?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Tauri_2-101010?style=for-the-badge&logo=tauri&logoColor=24C8DB" alt="Tauri 2" />
  <img src="https://img.shields.io/badge/Svelte-101010?style=for-the-badge&logo=svelte&logoColor=FF3E00" alt="Svelte" />
  <img src="https://img.shields.io/badge/wgpu-101010?style=for-the-badge&logo=webgpu&logoColor=white" alt="wgpu" />
  <img src="https://img.shields.io/badge/ONNX_Runtime-101010?style=for-the-badge&logo=onnx&logoColor=white" alt="ONNX Runtime" />
</p>

<p align="center">
  <a href="#take-a-look-inside"><img src="https://img.shields.io/badge/Take%20a%20look%20inside-e63946?style=for-the-badge" alt="Take a look inside" /></a>
  <a href="#manifesto"><img src="https://img.shields.io/badge/Manifesto-e63946?style=for-the-badge" alt="Manifesto" /></a>
  <a href="#build-from-source"><img src="https://img.shields.io/badge/Build-e63946?style=for-the-badge" alt="Build" /></a>
  <a href="#support"><img src="https://img.shields.io/badge/Support-e63946?style=for-the-badge" alt="Support" /></a>
</p>

<p align="center">
  <img src=".github/readme/screens/develop-hero.webp" alt="Developing a RAW in RedLnx" width="100%" />
</p>

RedLnx is the dream of a photographer and programmer who has less and less time to take
photographs. For years he dreamed of building an alternative to the enterprise applications we all
know, and for years he dreamed of an algorithm that could learn from his own style and do "the
boring part", or at least the baseline.

So, what happens when you put together twenty years of experience as a programmer, a horde of LLM
agents to supervise with the severity of a scrupulous senior developer, and the experience of an
event photographer? Out comes RedLnx! I know there is a bit of pride in saying it, but this
software is a little gem and it has nothing to do with the jungle of vibe coding: there are
adorable open-source projects out there, two days old, with enormous codebases. Well, know that
RedLnx took me AN ENTIRE YEAR OF DEVELOPMENT, with the same agents every other software engineer
out there uses. I put all my experience into this project and I hope I won't let you down.

Here it is, this little gem that smells of freedom. It is a Beta for now, but the release is
really close and it is already 99% usable by most people.

**RedLnx supports the migration of your catalogs from Lightroom.** In the future, from all the other programs too.

## Take a look inside

### <img src=".github/readme/icons/console.svg" width="24" height="24" align="absmiddle" alt="" /> Where were we?

Every photographer knows the problem software houses underrate the most: "what on earth was I editing?" When you come back to RedLnx you get an overview of your latest jobs, whether there is an update, and your favourite photos too!

<p align="center"><img src=".github/readme/screens/console.webp" alt="Console" width="100%" /></p>

### <img src=".github/readme/icons/catalog.svg" width="24" height="24" align="absmiddle" alt="" /> All your memories and all your jobs

Years ago I gave up Capture One because of the way it handles the library. For us photographers it is ESSENTIAL to catalogue, split by folders, find duplicates and missing photos, geolocate, tag faces, use labels, stars, numbers, keywords. To that I added semantic search and a timeline to jump from month to month and from year to year. And in the RedLnx catalog you can switch quickly between workspaces, to keep work and private life apart, or your darkest secrets, like the photos of kittens' toe beans. I know you have them.

<p align="center"><img src=".github/readme/screens/collection.webp" alt="Catalog" width="100%" /></p>

<p align="center"><img src=".github/readme/clips/speed-catalog.webp" alt="Browsing a large catalog" width="100%" /></p>

### <img src=".github/readme/icons/import.svg" width="24" height="24" align="absmiddle" alt="" /> Import your photos without dialogs closing on you

Copy, move, organize. RedLnx knows your catalog and can tell right away if you are about to import a duplicate. You can also set dynamic presets, auto cull and much more!

<p align="center"><img src=".github/readme/screens/import.webp" alt="Import" width="100%" /></p>

### <img src=".github/readme/icons/search.svg" width="24" height="24" align="absmiddle" alt="" /> Good luck finding that photo again!!!

I know what "I need the photo of a bride crying for the IG post" means. I also know what "I need a singer headbanging, where do I find one now..." means. If your smartphone can find a photo for you, and cloud services can, why can't your photo suite? Here we are!

<p align="center"><img src=".github/readme/clips/search-headbanging.webp" alt="Searching by description" width="100%" /></p>

<p align="center"><img src=".github/readme/screens/search.webp" alt="Search results" width="100%" /></p>

### <img src=".github/readme/icons/map.svg" width="24" height="24" align="absmiddle" alt="" /> Where you took them

Photos with GPS sit on the map. It works offline; online tiles stay off until you turn them on.

<p align="center"><img src=".github/readme/clips/catalog-map.webp" alt="Grid, filters and map" width="100%" /></p>

<p align="center"><img src=".github/readme/screens/map.webp" alt="Map" width="100%" /></p>

### <img src=".github/readme/icons/viewer.svg" width="24" height="24" align="absmiddle" alt="" /> A closer look

The viewer opens a photo with its data beside it and keeps your place in the grid. You can cull right here, with flags, stars and colour labels.

<p align="center"><img src=".github/readme/screens/viewer.webp" alt="Viewer" width="100%" /></p>

### <img src=".github/readme/icons/smart.svg" width="24" height="24" align="absmiddle" alt="" /> I dared a little: Smart mode ;)

Many of us work like this: we apply our preset, then move a few sliders just to touch things up. Often a job is "almost good straight out of the camera". Smart mode is what many of us already do, on steroids.

With Smart, a handful of levers give you an edit that is intelligent and aware of the scene in the viewer, so that in a few clicks you have your style and your photo edited with surgical precision!

<p align="center"><img src=".github/readme/clips/smart-edit.webp" alt="Smart edit, then Classic" width="100%" /></p>

<p align="center"><img src=".github/readme/screens/smart-edit.webp" alt="Smart edit" width="100%" /></p>

### <img src=".github/readme/icons/classic.svg" width="24" height="24" align="absmiddle" alt="" /> Some like it classic :)

A RAW pipeline of its own, with Tone Curve, Color Mixer, Color Grading, Detail, Lens, Geometry, Effects, Calibration, film simulations and scopes. Your original is never touched.

<p align="center"><img src=".github/readme/clips/classic-castle.webp" alt="Classic develop" width="100%" /></p>

<p align="center"><img src=".github/readme/clips/smart-colorist.webp" alt="Colorist and Color Grading" width="100%" /></p>

### <img src=".github/readme/icons/masks.svg" width="24" height="24" align="absmiddle" alt="" /> Masks in one click

Subject, person, sky or background from a local model. Then brush, linear and radial masks to add to them or cut from them.

<p align="center"><img src=".github/readme/clips/masks-portrait.webp" alt="Subject mask" width="100%" /></p>

<p align="center"><img src=".github/readme/screens/masks.webp" alt="Masks" width="100%" /></p>

<p align="center"><img src=".github/readme/clips/masks-landscape.webp" alt="Linear mask minus sky" width="100%" /></p>

### <img src=".github/readme/icons/print.svg" width="24" height="24" align="absmiddle" alt="" /> Print your photos

Print your photos, lay them out, make a photo book, use the presets and bring your creativity to life. Remember to support your local photo shops, which need us photographers to keep going: let's bring them our memories and give our shots the dignity they deserve, on paper! RedLnx now supports the common print profiles, enjoy!

<p align="center"><img src=".github/readme/screens/print.webp" alt="Print" width="100%" /></p>

### <img src=".github/readme/icons/retouch.svg" width="24" height="24" align="absmiddle" alt="" /> Retouch on the RAW

Heal and content-aware remove, straight on the RAW. Every spot stays editable.

<p align="center"><img src=".github/readme/clips/retouch-skin.webp" alt="Retouch" width="100%" /></p>

### <img src=".github/readme/icons/denoise.svg" width="24" height="24" align="absmiddle" alt="" /> Noise reduction, done right!

I spent two months refining the algorithms of evil geniuses to get a noise reduction that can fight the enterprise products, FOR REAL! TRY IT!! On computers with a dedicated graphics card you get phantasmagoric results in 1 or 2 seconds: on my 4070, for example, it takes 2 seconds a photo. Not bad, right?

<table>
  <tr>
    <td width="50%"><img src=".github/readme/screens/nr-before.webp" alt="Before noise reduction" /><br /><sub><b>Before.</b></sub></td>
    <td width="50%"><img src=".github/readme/screens/nr-after.webp" alt="After AI noise reduction" /><br /><sub><b>After.</b></sub></td>
  </tr>
</table>

### <img src=".github/readme/icons/alter-ego.svg" width="24" height="24" align="absmiddle" alt="" /> The most important feature: ALTER-EGO!

In a few minutes RedLnx learns from your edits, understands how you post-produce and, with a few clicks, does the heavy lifting for you. On the first jobs it may get a few photos wrong, but over time RedLnx will learn from your corrections and keep getting better. HEY, WITHOUT SENDING YOUR DATA ANYWHERE!

<p align="center"><img src=".github/readme/clips/alter-ego-train.webp" alt="Training a style" width="100%" /></p>

<p align="center"><img src=".github/readme/screens/train.webp" alt="Train" width="100%" /></p>

<p align="center"><img src=".github/readme/screens/styles.webp" alt="What a style learned" width="100%" /></p>

<p align="center"><img src=".github/readme/clips/alter-ego-apply.webp" alt="Applying a style" width="100%" /></p>

<p align="center"><img src=".github/readme/screens/styles-apply.webp" alt="Apply a style" width="100%" /></p>

### <img src=".github/readme/icons/export.svg" width="24" height="24" align="absmiddle" alt="" /> Let's export everything!

For now RedLnx covers JPEG, WebP, AVIF, PNG and TIFF. But there are also features to add your watermarks, metadata, smart renaming and so on! :)

<p align="center"><img src=".github/readme/screens/export.webp" alt="Export" width="100%" /></p>

## What else is inside

- **Cameras:** the RAW decoder knows 738 camera models from 19 makers (Canon, Nikon, Sony, Fujifilm, Panasonic, Olympus, Pentax, Leica, Hasselblad, Phase One and others), and reads DNG.
- **Cull Assist** proposes rejects from faces, closed eyes and technical and aesthetic scores. Nothing is marked until you confirm.
- **Culling by keyboard:** picks, rejects, ratings and colour labels, one key at a time. Copy settings across the keepers and edit them in batch.
- **Lightroom Classic:** your catalog comes in with its organization and the supported XMP adjustments, and stays in sync while you move across.
- **Smart filters** combine search with camera, lens, rating, flags and capture date, and are saved as collections.
- **Virtual copies and full edit history.** Your original is never touched.
- **A RAW pipeline of its own:** Bayer and X-Trans demosaic, camera profiles, a linear wide-gamut working space.
- **GPU rendering** through wgpu on DirectX 12, Vulkan and Metal, with a CPU path when no GPU is available.
- **Range masks** on colour, luminance and depth, and click-to-select.
- **A look from finished JPEGs:** RedLnx can extract a style from photos you already delivered.
- **Mood looks, film simulations, scopes and red-eye detection.**
- **Export** to JPEG, WebP (lossy and lossless), AVIF, PNG 8/16-bit, TIFF 16-bit and 32-bit float.
- **Plugins (beta):** optional photo tools, such as upscaling. Each one asks for your consent before it runs.
- **22 languages.**

## Roadmap

Are you enjoying RedLnx? It can become the definitive suite, even if for many of you it already is! (thank you, folks)

If you write Rust, WGSL or Svelte, pull a piece off the roll and give me a hand. If you don't have a programming background but want to put your agentic compute to work, go right ahead: I'll try to look at the PRs and get the best out of them. For everything else, it's all in [`CONTRIBUTING.md`](CONTRIBUTING.md).

<p align="center"><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+print"><img src=".github/readme/roadmap/print.svg" width="200" height="166" alt="Print: on real paper (done)" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+clipping"><img src=".github/readme/roadmap/warnings.svg" width="200" height="166" alt="Clipping warnings: see what is burnt (done)" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+notarization"><img src=".github/readme/roadmap/notary.svg" width="200" height="166" alt="Stay notarized: signed builds, every release" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22camera+support%22"><img src=".github/readme/roadmap/cameras.svg" width="200" height="166" alt="Cameras and lenses: keep up with the new ones" /></a></p>
<p align="center"><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+tethering"><img src=".github/readme/roadmap/tethering.svg" width="200" height="166" alt="Tethering: shoot, see it big" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+mobile"><img src=".github/readme/roadmap/mobile.svg" width="200" height="166" alt="Tablets and mobile: away from the desk" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+negatives"><img src=".github/readme/roadmap/negatives.svg" width="200" height="166" alt="Film negatives: scan, invert, develop" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+offline"><img src=".github/readme/roadmap/offline.svg" width="200" height="166" alt="Offline editing: keep it outside the web" /></a></p>
<p align="center"><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+relight"><img src=".github/readme/roadmap/relight.svg" width="200" height="166" alt="Relight: move the light afterwards" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22focus+stacking%22"><img src=".github/readme/roadmap/stacking.svg" width="200" height="166" alt="Focus stacking: sharp from front to back" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+masks"><img src=".github/readme/roadmap/masks.svg" width="200" height="166" alt="Definitive mask experience: less brushing afterwards" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22camera+profiles%22"><img src=".github/readme/roadmap/profiles.svg" width="200" height="166" alt="Better camera profiles: from your colour checker" /></a></p>
<p align="center"><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22noise+reduction%22"><img src=".github/readme/roadmap/noise.svg" width="200" height="166" alt="Improve the noise reduction: new shots from the community" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22alter-ego%22"><img src=".github/readme/roadmap/alterego.svg" width="200" height="166" alt="A sharper Alter-Ego: closer to your hand" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+cull"><img src=".github/readme/roadmap/cull.svg" width="200" height="166" alt="A sharper cull: keepers from rejects" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+clipping"><img src=".github/readme/roadmap/clipping.svg" width="200" height="166" alt="Clipping while you drag: hold Alt on a slider" /></a></p>
<p align="center"><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22multi-crop%22"><img src=".github/readme/roadmap/crops.svg" width="200" height="166" alt="Multi-crop export: 1:1, 4:5, 9:16 in one go" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22HDR+export%22"><img src=".github/readme/roadmap/hdr.svg" width="200" height="166" alt="HDR export: the real one" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22web+gallery%22"><img src=".github/readme/roadmap/gallery.svg" width="200" height="166" alt="Web gallery: one link for your client" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+%22control+surfaces%22"><img src=".github/readme/roadmap/controls.svg" width="200" height="166" alt="Control surfaces: MIDI, knobs and faders" /></a></p>
<p align="center"><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+migration"><img src=".github/readme/roadmap/migration.svg" width="200" height="166" alt="Catalog migration: beyond Lightroom" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+updates"><img src=".github/readme/roadmap/updates.svg" width="200" height="166" alt="Updates in the app: no more manual downloads" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues?q=is%3Aissue+plugins"><img src=".github/readme/roadmap/plugins.svg" width="200" height="166" alt="Better plugins: out of beta" /></a><a href="https://github.com/RedLnx-dev/redlnx/issues/new"><img src=".github/readme/roadmap/yours.svg" width="200" height="166" alt="Yours?: open an issue, send a PR" /></a></p>

## Support

<p align="center"><img src=".github/readme/icons/coffee.svg" width="56" height="56" alt="" /></p>

<h3 align="center">Fund the rebellion</h3>

<p align="center">
  <b>€10, or free. Your call.</b><br />
  The whole app is the same either way: no edition to unlock, no subscription.<br />
  If you want to help keep it going, chip in. It also pays for code-signing, so the installers stop triggering security warnings.
</p>

<p align="center">
  <a href="https://ko-fi.com/redlnx"><img src="https://img.shields.io/badge/Buy%20me%20a%20coffee-e63946?style=for-the-badge&logo=kofi&logoColor=white" height="48" alt="Buy me a coffee on Ko-fi" /></a>
</p>

## Local by design

- No account, no telemetry, no upload. Editing, style training and AI run on your hardware.
- RedLnx goes online for three things: the update check, which you can turn off; the models, runtimes and plugins a feature needs, when you install it or first use it; online map tiles, if you turn them on.
- Downloads follow the proxy in Settings > Privacy. One thing is not in my hands: on Windows with an AMD Radeon GPU, Microsoft's engine component may send usage data to Microsoft.

## Manifesto

```text
                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████
       ▒▒▒▒▒▒▀███████████▄██▄
         ▒▒▒▒▄████████████████
            ▄████████████████
           ▄███████████▀▀▀▀▀▀
           ██████▀▒▒▀██▄
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

"The old world is dying, and the new
 world struggles to be born: now is
 the time of monsters."
                          A. Gramsci
```

> **We are not merchandise. We make real memories.**
> Photography belongs to the people who make it. So should the tools.

**Our photographs are not raw material for someone else's empire.** We made photographs of our
friends, our work, our lives. Then came models trained on images gathered at a scale most of us
had barely begun to understand. Now we have to question whether what we're looking at ever
happened. We have a right to take back control of our vision: of what we put on a screen, what we
print, and what we choose to remember.

AI is not the enemy. The manipulation of reality is. So is a business model that treats every
photograph as a resource to extract, every photographer as a recurring payment, and every exit as
a threat to revenue.

**You shouldn't have to rent your way back into your own work.** Your archive holds years of
decisions: the colors you chose, the frames you kept, the way you learned to see. Leaving a piece
of software should not mean abandoning that work. That is why migration matters to RedLnx. Why
the editing happens on your computer. Why the source is open. And why paying is a choice.

**No one left behind.** If you can support the work, thank you. If you can't, use the software.
You get the same tools. Your photographs matter just as much.

```text
════════════════════════════════════
    RedLnx belongs to everyone.
════════════════════════════════════
```

— Daniele Di Egidio, photographer and developer. [Read the full manifesto](https://redlnx.dev/manifesto).

## Status

RedLnx is in **public beta** (`0.43.0`). Installers for Windows, macOS and Linux are on the
[latest release](https://github.com/RedLnx-dev/redlnx/releases/latest), or you can
[build from source](#build-from-source). The macOS app is signed and notarized; the Windows
installer is not signed yet (choose **More info** and **Run anyway** if Windows prompts).
Windows is the most tested platform.

Something breaks, or your camera is missing? [Open an issue](https://github.com/RedLnx-dev/redlnx/issues).

## Requirements

<table>
  <tr>
    <th width="13%"></th>
    <th width="29%"><img src=".github/readme/icons/windows.svg" width="20" height="20" align="absmiddle" alt="" /> Windows</th>
    <th width="29%"><img src=".github/readme/icons/macos.svg" width="20" height="20" align="absmiddle" alt="" /> macOS</th>
    <th width="29%"><img src=".github/readme/icons/linux.svg" width="20" height="20" align="absmiddle" alt="" /> Linux</th>
  </tr>
  <tr>
    <th align="left">System</th>
    <td>Windows 10 or 11, 64-bit</td>
    <td>macOS 15 or later</td>
    <td>x86-64 and ARM64. The <code>.deb</code> and <code>.rpm</code> need glibc 2.39 or later (Ubuntu 24.04, Debian 13, Fedora 40); the Flatpak brings its own runtime</td>
  </tr>
  <tr>
    <th align="left">CPU</th>
    <td>AVX2 and FMA: Intel Haswell (2013) or later, AMD Excavator (2015) or later. Tested on a ten-year-old Core i7: it runs well</td>
    <td>Apple Silicon (M1 or later) and Intel Macs (x86-64)</td>
    <td>x86-64 with AVX2 and FMA (Intel Haswell 2013+ / AMD Excavator 2015+), or 64-bit ARM (ARM64)</td>
  </tr>
  <tr>
    <th align="left">GPU</th>
    <td>Runs well from a GeForce GTX 1060, at its best from an RTX 3060 up</td>
    <td>Built in</td>
    <td>Runs well from a GeForce GTX 1060, at its best from an RTX 3060 up. Needs working Vulkan drivers</td>
  </tr>
  <tr>
    <th align="left">Also</th>
    <td>WebView2 Runtime: Windows 11 has it, the installer adds it when it is missing</td>
    <td></td>
    <td></td>
  </tr>
  <tr>
    <th align="left">Memory</th>
    <td colspan="3">8 GB of RAM at least, 16 GB to be comfortable. RedLnx sizes its work to the RAM and GPU memory it finds, and you set its share in Settings</td>
  </tr>
  <tr>
    <th align="left">Disk</th>
    <td colspan="3">Several GB for the AI models and runtimes. The preview cache is capped at 20 GB by default</td>
  </tr>
</table>

## Uninstall

<details>
<summary>How to remove RedLnx on each system</summary>

An uninstall never removes your catalogs, your photos or their XMP sidecars. New catalogs live in a
`RedLnx` folder in your home folder.
- **Windows:** Settings > Apps > Installed apps > RedLnx > Uninstall. The uninstaller asks before it
  removes the downloaded runtimes, logs, caches and plugins; settings and catalogs stay.
- **macOS:** move RedLnx from Applications to the Bin. Runtimes, models, logs and settings stay in
  `~/Library/Application Support/redlnx` (several GB with the AI models), caches in
  `~/Library/Caches/com.redlnx.client`; delete them by hand.
- **Linux (.deb, .rpm):** remove the package with your package manager (`dpkg -S /usr/bin/redlnx-app`
  or `rpm -qf /usr/bin/redlnx-app` names it). Data stays in `~/.local/share/redlnx`, settings in
  `~/.config/redlnx`, caches in `~/.cache/com.redlnx.client`; delete them by hand.
- **Linux (Flatpak):** `flatpak uninstall com.redlnx.client`. `--delete-data` also deletes
  `~/.var/app/com.redlnx.client`.

</details>

## Build From Source

You need:

- [Rust](https://rustup.rs/). The toolchain version is pinned in `rust-toolchain.toml`.
- [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform, and the
  Tauri CLI: `cargo install tauri-cli --version 2.11.4 --locked`.
- [Bun](https://bun.sh/), which builds the Svelte UI.
- Perl, for the bundled AV1 encoder (on Windows the one that comes with Git is enough, once it is on the PATH).
- CMake, plus NASM on x86/x86-64, for the bundled SIMD JPEG encoder
  (`apt install cmake nasm`, `dnf install cmake nasm`, `brew install cmake nasm`,
  `choco install cmake nasm`; restart the Windows shell afterwards).
- **Linux only:** the `lld` linker (`apt install lld` / `dnf install lld`).

```bash
git clone https://github.com/RedLnx-dev/redlnx.git
cd redlnx/crates/app/ui/svelte
bun install && bun run build             # the Svelte UI
cd ../..
cargo tauri build -- --bin redlnx-app    # optimized build with installer
```

ONNX Runtime, the GPU runtimes and most models are not stored in this repository. The app
downloads them from Settings; the sources are the releases of
[`redlnx-runtime-deps`](https://github.com/RedLnx-deps/redlnx-runtime-deps).

### Linux GPU drivers

<details>
<summary>Vulkan packages for Fedora, Debian, Ubuntu and Arch</summary>

```bash
# Fedora (AMD/Intel)
sudo dnf install vulkan-loader mesa-vulkan-drivers vulkan-tools
# Debian/Ubuntu (AMD/Intel)
sudo apt install libvulkan1 mesa-vulkan-drivers vulkan-tools
# Arch (replace vulkan-radeon with vulkan-intel or nvidia-utils as needed)
sudo pacman -S vulkan-icd-loader vulkan-radeon vulkan-tools

vulkaninfo --summary   # check the driver before testing GPU features
```

</details>

## Contributing

Issues and pull requests are welcome. Read [`CONTRIBUTING.md`](CONTRIBUTING.md) first.

## Thanks

RedLnx exists because other people shared their work.

- [darktable](https://www.darktable.org/): parts of RedLnx's photo engine are Rust ports and
  adaptations of darktable's algorithms (exposure, contrast, dehaze, grain, demosaic and more).
  Per-file attribution is in `NOTICE` and in each ported file's header.
- [Immich](https://immich.app/): a vital reference for the library and local machine learning,
  especially its use of CLIP.
- [RawTherapee](https://www.rawtherapee.com/): the cross-correlation idea behind Auto Lateral CA.
- [CyberTimon/RapidRAW](https://github.com/CyberTimon/RapidRAW) (AGPL-3.0): inspiration for the
  manual edit controls, such as the Temperature/Tint gradient sliders and click-to-reset labels.
  No code was ported.
- The Lumariver Profile Designer community and Pat David's [PIXLS.US](https://pixls.us/)
  skin-tone DCP work: the baseline camera profile shapes.
- Alessio Acunzio ~ octadigital: the rework of the RedLnx logo.

## Star history

<a href="https://star-history.com/#RedLnx-dev/redlnx&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=RedLnx-dev/redlnx&type=Date&theme=dark" />
    <img src="https://api.star-history.com/svg?repos=RedLnx-dev/redlnx&type=Date" alt="Star history chart" width="100%" />
  </picture>
</a>

## License

The source code is licensed under **AGPL-3.0** (see `LICENSE`). Running a modified RedLnx as a
hosted service requires publishing its source. Third-party models, runtimes and assets have their
own terms, listed in `NOTICE`.

### Trademark

The RedLnx name and logo are not covered by the AGPL (GPLv3 §7(b)). You can fork, modify and
redistribute the code, but a fork must use its own name and logo. Descriptive references such as
"a fork of RedLnx" are fine. Full policy in [`TRADEMARK.md`](TRADEMARK.md).

RedLnx is an independent project, not affiliated with, endorsed by or sponsored by Adobe Inc.,
NVIDIA Corporation or any other third party. Adobe, Lightroom and Camera Raw are trademarks of
Adobe Inc. NVIDIA and CUDA are trademarks of NVIDIA Corporation. All trademarks belong to their
respective owners.

<p align="center"><sub>Independent. Made in Italy. Photography belongs to everyone.</sub></p>
