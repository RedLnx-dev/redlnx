// File - noise_model.rs - ISO-aware Poisson-Gauss sensor-noise model + pluggable (a,b) coefficient data-layer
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
// The NR noise model reads the EXIF ISO through a Poisson-Gauss variance curve:
//
//     var(signal) = a + b * signal          (signal scene-linear, [0,1])
//
// `a` = read + quantisation floor, `b` = shot-noise slope. This is the form a
// darktable noise profile fits, so the `(a, b)` source is pluggable:
//   * measured: per-camera/ISO table, log-ISO interpolated; shipped from the
//     bundled darktable noiseprofiles pack (`crate::noise_profiles_db`). GPL-3.0
//     data in an AGPL-3.0 work (§13 cross-compatible), attribution in
//     assets/noiseprofiles/NOTICE. Bodies measured by PhotonsToPhotos.net
//     (Bill Claff, read noise and full well per ISO, used with permission)
//     come first;
//   * analytic: universal `(a, b)(iso)` fallback for uncovered bodies
//     (`analytic_coeffs`);
//   * user-measured: `MeasuredProfiles::insert` (no UI yet).
//
// No darktable code is copied (denoiseprofile.c is an NLM/wavelet denoiser in
// Lab); only the Poisson-Gauss form and log-ISO interpolation are shared.

/// Poisson-Gauss sensor-noise coefficients: `var(signal) = a + b*signal`,
/// `signal` scene-linear in `[0, 1]`. Same pair a darktable profile fits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseCoeffs {
    /// Signal-independent variance floor (read + quantisation).
    pub a: f32,
    /// Shot-noise (Poisson) variance slope.
    pub b: f32,
}

impl NoiseCoeffs {
    /// Noise sigma (std-dev) at a scene-linear `signal` in `[0, 1]`.
    /// `sigma = sqrt(a + b*signal)`, clamped non-negative.
    pub fn sigma(&self, signal: f32) -> f32 {
        (self.a + self.b * signal.max(0.0)).max(0.0).sqrt()
    }
}

/// Reference base ISO (clean frame).
const ISO_BASE: f32 = 100.0;

// Analytic fallback, measured on reference renders. Both `a` and `b` grow
// linearly with the gain `g = iso/ISO_BASE` so sigma stays smooth and monotone
// (a `g^2` read term explodes at the top of the range).
const ANALYTIC_A0: f32 = 2.0e-6;
const ANALYTIC_B0: f32 = 1.0e-5;

/// Analytic `(a, b)` for a body with no measured profile: monotone in ISO, ~0
/// noise at base ISO, never panics.
pub fn analytic_coeffs(iso: u32) -> NoiseCoeffs {
    let g = (iso.max(1) as f32 / ISO_BASE).max(1.0);
    NoiseCoeffs {
        a: ANALYTIC_A0 * g,
        b: ANALYTIC_B0 * g,
    }
}

// ── measured data-layer (bundled darktable pack + user bodies) ────────────

/// One camera's measured profile: `(a, b)` per ISO bucket, ascending. Log-ISO
/// interpolation between brackets (darktable denoiseprofile.c:2848-2875),
/// clamped to the end buckets.
#[derive(Debug, Clone)]
pub struct CameraNoiseProfile {
    pub make: String,
    pub model: String,
    /// `(iso, a, b)` ascending by iso. Caller keeps it sorted.
    pub buckets: Vec<(u32, f32, f32)>,
}

impl CameraNoiseProfile {
    /// Interpolate `(a, b)` for `iso`. `None` only when there are no buckets.
    pub fn interpolate(&self, iso: u32) -> Option<NoiseCoeffs> {
        let first = self.buckets.first()?;
        let last = self.buckets.last()?;
        let iso = iso.max(1) as f32;
        if iso <= first.0 as f32 {
            return Some(NoiseCoeffs {
                a: first.1,
                b: first.2,
            });
        }
        if iso >= last.0 as f32 {
            return Some(NoiseCoeffs {
                a: last.1,
                b: last.2,
            });
        }
        for w in self.buckets.windows(2) {
            let (lo, hi) = (w[0], w[1]);
            if iso >= lo.0 as f32 && iso <= hi.0 as f32 {
                // log-ISO blend: measured (a,b) vary ~geometrically with ISO.
                let t = (iso.log2() - (lo.0 as f32).log2())
                    / ((hi.0 as f32).log2() - (lo.0 as f32).log2());
                return Some(NoiseCoeffs {
                    a: lo.1 + (hi.1 - lo.1) * t,
                    b: lo.2 + (hi.2 - lo.2) * t,
                });
            }
        }
        // Unreachable given the clamps above, but stay total.
        Some(NoiseCoeffs {
            a: last.1,
            b: last.2,
        })
    }
}

/// Pluggable source of Poisson-Gauss coefficients keyed by camera + ISO.
pub trait NoiseCoeffProvider {
    fn coeffs(&self, make: Option<&str>, model: Option<&str>, iso: u32) -> Option<NoiseCoeffs>;
}

/// Measured per-camera profiles: the bundled darktable pack
/// (`crate::noise_profiles_db::bundled_profiles`) plus user bodies (`insert`).
/// Resolution is measured-first, analytic-fallback.
#[derive(Debug, Clone, Default)]
pub struct MeasuredProfiles {
    profiles: Vec<CameraNoiseProfile>,
}

impl MeasuredProfiles {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_profiles(profiles: Vec<CameraNoiseProfile>) -> Self {
        Self { profiles }
    }

    /// User-measure hook: register a body the photographer measured themselves.
    pub fn insert(&mut self, profile: CameraNoiseProfile) {
        self.profiles.push(profile);
    }

    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    fn find(&self, make: Option<&str>, model: Option<&str>) -> Option<&CameraNoiseProfile> {
        let model = model?;
        self.profiles.iter().find(|p| {
            model_matches(model, &p.model) && make.is_none_or(|mk| make_matches(mk, &p.make))
        })
    }
}

/// Match an EXIF model against a darktable profile model. rawler's
/// `clean_model` is inconsistent (CR3 "EOS R3", CR2 "Canon EOS 6D", Nikon
/// "NIKON D5100") while darktable models are maker-stripped ("EOS 6D"). Match is
/// exact (case-insensitive) or the EXIF model ends with the profile model at a
/// word boundary, so a maker prefix is absorbed but no mid-token match happens.
fn model_matches(exif_model: &str, profile_model: &str) -> bool {
    let e = exif_model.trim();
    let p = profile_model.trim();
    if e.eq_ignore_ascii_case(p) {
        return true;
    }
    let (el, pl) = (e.to_ascii_lowercase(), p.to_ascii_lowercase());
    el.strip_suffix(&pl)
        .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with(' '))
}

/// Match an EXIF make against a darktable maker ("NIKON CORPORATION" vs
/// "Nikon"): equal case-insensitively, or same first whitespace token.
fn make_matches(exif_make: &str, profile_make: &str) -> bool {
    let e = exif_make.trim().to_ascii_lowercase();
    let p = profile_make.trim().to_ascii_lowercase();
    e == p || e.split_whitespace().next() == p.split_whitespace().next()
}

impl NoiseCoeffProvider for MeasuredProfiles {
    fn coeffs(&self, make: Option<&str>, model: Option<&str>, iso: u32) -> Option<NoiseCoeffs> {
        self.find(make, model)?.interpolate(iso)
    }
}

/// Coefficients for a frame: measured when the body is covered, else the
/// analytic fallback. Always returns a value.
pub fn resolve_coeffs(
    measured: &MeasuredProfiles,
    make: Option<&str>,
    model: Option<&str>,
    iso: u32,
) -> NoiseCoeffs {
    measured
        .coeffs(make, model, iso)
        .unwrap_or_else(|| analytic_coeffs(iso))
}

#[cfg(test)]
#[path = "noise_model_tests.rs"]
mod tests;
