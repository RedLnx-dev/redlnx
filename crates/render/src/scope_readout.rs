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
// Scope measurement shared by CPU fallback, GPU reduction and wire. The tap
// reads the display-linear terminal before monitor colour management. Bucket
// geometry and thresholds are identical on both processors; sampling changes
// coverage, never bucket math.

use rayon::prelude::*;

use crate::pipeline::LinearImage;

pub const HISTOGRAM_BINS: usize = 256;
/// Horizontal waveform buckets, capped at the image width: on a narrower frame
/// empty buckets paint as gaps that read as image structure.
pub const WAVEFORM_COLUMNS: usize = 256;
pub const VECTORSCOPE_SIZE: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ScopePrimaries {
    Srgb = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ScopeTransfer {
    Srgb = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ScopeWhitePoint {
    D65 = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ScopeRange {
    Full = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScopeDomain {
    pub primaries: ScopePrimaries,
    pub transfer: ScopeTransfer,
    pub white_point: ScopeWhitePoint,
    pub range: ScopeRange,
    pub histogram_bins: u16,
    pub waveform_columns: u16,
    pub waveform_bins: u16,
    pub vectorscope_size: u16,
}

impl ScopeDomain {
    pub const CURRENT: Self = Self {
        primaries: ScopePrimaries::Srgb,
        transfer: ScopeTransfer::Srgb,
        white_point: ScopeWhitePoint::D65,
        range: ScopeRange::Full,
        histogram_bins: HISTOGRAM_BINS as u16,
        waveform_columns: WAVEFORM_COLUMNS as u16,
        waveform_bins: HISTOGRAM_BINS as u16,
        vectorscope_size: VECTORSCOPE_SIZE as u16,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum ScopeQuality {
    Instant = 0,
    Interactive = 1,
    Settled = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ScopeSourceTier {
    Thumbnail = 0,
    Progressive = 1,
    Full = 2,
}

/// What the consumer asked for: one scope is visible at a time and the tone
/// curve needs only the luma histogram, so the rest is not binned or shipped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScopeDemand {
    pub histogram: bool,
    pub waveform: bool,
    pub vectorscope: bool,
}

impl ScopeDemand {
    pub const fn is_empty(self) -> bool {
        !self.histogram && !self.waveform && !self.vectorscope
    }

    /// Bit set the device kernel reads, kept next to the flags it encodes so
    /// the shader's `WANT_*` constants have exactly one place to match.
    pub const fn bits(self) -> u32 {
        (self.histogram as u32) | ((self.waveform as u32) << 1) | ((self.vectorscope as u32) << 2)
    }
}

/// Counts per channel. `luma` is a channel in its own right here: the parade
/// draws it alongside R/G/B rather than deriving it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelBins {
    pub r: Vec<u32>,
    pub g: Vec<u32>,
    pub b: Vec<u32>,
    pub luma: Vec<u32>,
}

impl ChannelBins {
    fn zeroed(len: usize) -> Self {
        Self {
            r: vec![0; len],
            g: vec![0; len],
            b: vec![0; len],
            luma: vec![0; len],
        }
    }

    /// Split a flat `[r | g | b | luma]` plane buffer — the layout the device
    /// kernel writes and the wire format carries.
    pub fn from_planes(flat: &[u32], plane: usize) -> Option<Self> {
        if plane == 0 || flat.len() < plane * 4 {
            return None;
        }
        Some(Self {
            r: flat[..plane].to_vec(),
            g: flat[plane..2 * plane].to_vec(),
            b: flat[2 * plane..3 * plane].to_vec(),
            luma: flat[3 * plane..4 * plane].to_vec(),
        })
    }

    fn merge(&mut self, other: &Self) {
        for (dst, src) in [
            (&mut self.r, &other.r),
            (&mut self.g, &other.g),
            (&mut self.b, &other.b),
            (&mut self.luma, &other.luma),
        ] {
            for (d, s) in dst.iter_mut().zip(src) {
                *d += s;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waveform {
    pub columns: u32,
    pub bins: u32,
    pub channels: ChannelBins,
}

/// One read-out plus its sample shape; `pixels_covered` tells 44k sampled
/// pixels from 2.8 M binned ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeReadout {
    pub generation: u64,
    pub coherence_id: u64,
    pub source_tier: ScopeSourceTier,
    pub quality: ScopeQuality,
    pub domain: ScopeDomain,
    pub width: u32,
    pub height: u32,
    pub pixels_covered: u64,
    /// More samples than any photo has by chance sit at or under [`BLACK_CODE`]
    /// in all three channels.
    pub has_black: bool,
    pub histogram: Option<ChannelBins>,
    pub waveform: Option<Waveform>,
    pub vectorscope: Option<Vec<u32>>,
}

impl ScopeReadout {
    pub const fn empty(width: u32, height: u32) -> Self {
        Self {
            generation: 0,
            coherence_id: 0,
            source_tier: ScopeSourceTier::Thumbnail,
            quality: ScopeQuality::Instant,
            domain: ScopeDomain::CURRENT,
            width,
            height,
            pixels_covered: 0,
            has_black: false,
            histogram: None,
            waveform: None,
            vectorscope: None,
        }
    }

    /// Sampling step that keeps a read-out under `max_pixels`. 1 means every
    /// pixel, which is what the device path always uses.
    pub fn stride_for(image: &LinearImage, max_pixels: u64) -> usize {
        let total = u64::from(image.width) * u64::from(image.height);
        if max_pixels == 0 || total <= max_pixels {
            return 1;
        }
        // Each step of the stride divides the visited count by stride squared.
        ((total as f64 / max_pixels as f64).sqrt().ceil() as usize).max(1)
    }

    /// Bin `image` through the display transform, one pixel every `stride` per
    /// axis. Measured before monitor colour management, so scopes describe the
    /// pixels every consumer shares; `cm` is accepted for call-site
    /// compatibility and ignored.
    pub fn of(
        image: &LinearImage,
        _cm: Option<[[f32; 3]; 3]>,
        demand: ScopeDemand,
        stride: usize,
    ) -> Self {
        let src_w = image.width as usize;
        let src_h = image.height as usize;
        let stride = stride.max(1);
        if demand.is_empty() || src_w == 0 || src_h == 0 || image.pixels.is_empty() {
            return Self::empty(image.width, image.height);
        }
        let width = (src_w / stride).max(1);
        let height = (src_h / stride).max(1);
        let columns = WAVEFORM_COLUMNS.min(width);
        let grid = SampleGrid {
            src_w,
            src_h,
            stride,
            width,
            columns,
        };
        // One accumulator per worker, not per row: the waveform's is 1 MB, and
        // letting rayon split adaptively is what made the measured 246 ms.
        let tasks = rayon::current_num_threads().max(1);
        let rows_per_task = height.div_ceil(tasks);
        let total = (0..tasks)
            .into_par_iter()
            .map(|task| {
                let mut accum = Accum::zeroed(demand, columns);
                let first = task * rows_per_task;
                for row in first..(first + rows_per_task).min(height) {
                    accum.absorb_row(image, &grid, row);
                }
                accum
            })
            .reduce(|| Accum::zeroed(demand, columns), Accum::merged);
        Self {
            generation: 0,
            coherence_id: 0,
            source_tier: ScopeSourceTier::Thumbnail,
            quality: ScopeQuality::Instant,
            domain: ScopeDomain {
                waveform_columns: columns as u16,
                ..ScopeDomain::CURRENT
            },
            width: width as u32,
            height: height as u32,
            pixels_covered: (width * height) as u64,
            has_black: has_black(total.black, (width * height) as u64),
            histogram: total.histogram,
            waveform: total.waveform.map(|channels| Waveform {
                columns: columns as u32,
                bins: HISTOGRAM_BINS as u32,
                channels,
            }),
            vectorscope: total.vectorscope,
        }
    }

    pub fn identify(
        mut self,
        generation: u64,
        coherence_id: u64,
        source_tier: ScopeSourceTier,
        quality: ScopeQuality,
    ) -> Self {
        self.generation = generation;
        self.coherence_id = coherence_id;
        self.source_tier = source_tier;
        self.quality = quality;
        self
    }

    pub fn supersedes(&self, current: &Self) -> bool {
        self.generation > current.generation
            || self.generation == current.generation
                && self.coherence_id == current.coherence_id
                && self.quality >= current.quality
    }
}

/// Sample positions. At `stride == 1` every pixel; above it each axis' phase
/// walks with the other axis' index, since a fixed grid locks onto periods
/// dividing the stride (a checkerboard at stride 8 reads pure black). Samples
/// are real pixels, so clipping still reaches the histogram.
struct SampleGrid {
    src_w: usize,
    src_h: usize,
    stride: usize,
    width: usize,
    columns: usize,
}

impl SampleGrid {
    fn source(&self, column: usize, row: usize) -> usize {
        let x = (column * self.stride + row % self.stride).min(self.src_w - 1);
        let y = (row * self.stride + column % self.stride).min(self.src_h - 1);
        y * self.src_w + x
    }

    /// Waveform bucket of a sampled column, by integer division so the device
    /// kernel gets the same bucket. The last column is pinned, or truncation
    /// leaves the rightmost bucket empty.
    fn bucket(&self, column: usize) -> usize {
        if column + 1 == self.width {
            self.columns - 1
        } else {
            column * self.columns / self.width
        }
    }
}

struct Accum {
    black: u64,
    histogram: Option<ChannelBins>,
    waveform: Option<ChannelBins>,
    vectorscope: Option<Vec<u32>>,
}

impl Accum {
    fn zeroed(demand: ScopeDemand, columns: usize) -> Self {
        Self {
            black: 0,
            histogram: demand
                .histogram
                .then(|| ChannelBins::zeroed(HISTOGRAM_BINS)),
            waveform: demand
                .waveform
                .then(|| ChannelBins::zeroed(columns * HISTOGRAM_BINS)),
            vectorscope: demand
                .vectorscope
                .then(|| vec![0; VECTORSCOPE_SIZE * VECTORSCOPE_SIZE]),
        }
    }

    fn merged(mut self, other: Self) -> Self {
        self.black += other.black;
        if let (Some(dst), Some(src)) = (self.histogram.as_mut(), other.histogram.as_ref()) {
            dst.merge(src);
        }
        if let (Some(dst), Some(src)) = (self.waveform.as_mut(), other.waveform.as_ref()) {
            dst.merge(src);
        }
        if let (Some(dst), Some(src)) = (self.vectorscope.as_mut(), other.vectorscope.as_ref()) {
            for (d, s) in dst.iter_mut().zip(src) {
                *d += s;
            }
        }
        self
    }

    fn absorb_row(&mut self, image: &LinearImage, grid: &SampleGrid, row: usize) {
        for column in 0..grid.width {
            let code = display_code(image.pixels[grid.source(column, row)]);
            // HISTOGRAM_BINS == 256, so the 8-bit value IS its bin.
            let bins = [
                code[0] as usize,
                code[1] as usize,
                code[2] as usize,
                luma_code(code) as usize,
            ];
            if let Some(histogram) = self.histogram.as_mut() {
                self.black += u64::from(code.iter().all(|channel| *channel <= BLACK_CODE));
                histogram.r[bins[0]] += 1;
                histogram.g[bins[1]] += 1;
                histogram.b[bins[2]] += 1;
                histogram.luma[bins[3]] += 1;
            }
            if let Some(waveform) = self.waveform.as_mut() {
                let base = grid.bucket(column) * HISTOGRAM_BINS;
                waveform.r[base + bins[0]] += 1;
                waveform.g[base + bins[1]] += 1;
                waveform.b[base + bins[2]] += 1;
                waveform.luma[base + bins[3]] += 1;
            }
            if let Some(vectorscope) = self.vectorscope.as_mut() {
                vectorscope[vectorscope_cell(code)] += 1;
            }
        }
    }
}

/// Rec.709 luma over encoded codes, rounded half up; weights as exact rationals
/// over 10000 so the shader reaches the same integer.
pub fn luma_code(code: [u8; 3]) -> u8 {
    let [r, g, b] = code.map(u32::from);
    ((2126 * r + 7152 * g + 722 * b + 5000) / 10000) as u8
}

/// Rec.709-derived chroma over encoded sRGB codes. Cr is inverted so red reads
/// above neutral. Integer ratios keep CPU and GPU bucket identity exact.
pub fn vectorscope_cell(code: [u8; 3]) -> usize {
    let [r, g, b] = code.map(i32::from);
    let cb = -2126 * r - 7152 * g + 9278 * b;
    let cr = 7874 * r - 7152 * g - 722 * b;
    chroma_cell(-cr, 15_748 * 255) * VECTORSCOPE_SIZE + chroma_cell(cb, 18_556 * 255)
}

fn chroma_cell(num: i32, denominator: i32) -> usize {
    let span = VECTORSCOPE_SIZE as i32 - 1;
    let scaled = span * (2 * num + denominator) + denominator;
    if scaled <= 0 {
        return 0;
    }
    (scaled as usize / (2 * denominator) as usize).min(VECTORSCOPE_SIZE - 1)
}

/// The darkest a photo gets on screen: the tone curve's own black lands on code
/// 8 to 10 by its contrast (measured on reference renders), never on 0. A pixel
/// with no channel above it has no detail left.
pub const BLACK_CODE: u8 = 10;

/// Blocked shadows are told once they are more than one pixel in this many:
/// any photo has a few.
const BLACK_ONE_IN: u64 = 2000;

pub(crate) fn has_black(black: u64, covered: u64) -> bool {
    black * BLACK_ONE_IN > covered
}

pub fn srgb_code_thresholds() -> &'static [f32; 255] {
    static THRESHOLDS: std::sync::OnceLock<[f32; 255]> = std::sync::OnceLock::new();
    THRESHOLDS.get_or_init(|| {
        std::array::from_fn(|index| {
            let encoded = (index as f32 + 0.5) / 255.0;
            crate::color::srgb_decode(encoded)
        })
    })
}

pub fn linear_to_srgb_code(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    srgb_code_thresholds().partition_point(|threshold| value >= *threshold) as u8
}

fn display_code(px: [f32; 3]) -> [u8; 3] {
    px.map(linear_to_srgb_code)
}

#[cfg(test)]
#[path = "scope_readout_tests.rs"]
mod tests;
