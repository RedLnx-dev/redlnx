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

//! Bounded scene-linear warping and Gaussian-mask/Laplacian multiband blending.
//! The pyramid blend follows Enblend's `src/blend.h` (GPL-2.0-or-later); the
//! cylindrical coordinate formula follows OpenPano `src/stitch/warp.cc` (MIT).
//! Spatial seam-label relaxation and the disk-backed tile layout are original.

use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use nalgebra::{DMatrix, DVector};

use super::registration::{self, Connection, Homography, Point};
use super::{
    BLEND_HALO, BLEND_LEVELS, MAX_PATCH_PIXELS, PanoramaProjection, Proxy, RENDER_BAND_ROWS,
    RENDER_TILE_EDGE, SEAM_PROXY_EDGE, Source, bilinear, check_cancelled,
};

pub(super) fn exposure_gains(
    sources: &[Source],
    connections: &[Connection],
    anchor: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<f32>, String> {
    let n = sources.len();
    let mut normal = DMatrix::<f64>::zeros(n, n);
    let mut rhs = DVector::<f64>::zeros(n);
    for c in connections {
        check_cancelled(cancelled)?;
        let mut differences = Vec::new();
        for &(a, b) in &c.matches {
            if let (Some(pa), Some(pb)) = (sources[c.a].preview_at(a), sources[c.b].preview_at(b)) {
                let la = luminance(pa);
                let lb = luminance(pb);
                if la > 0.008
                    && lb > 0.008
                    && pa.iter().all(|v| *v < 0.90)
                    && pb.iter().all(|v| *v < 0.90)
                {
                    differences.push((lb / la).ln() as f64);
                }
            }
        }
        if differences.len() < 12 {
            continue;
        }
        differences.sort_by(f64::total_cmp);
        let median = differences[differences.len() / 2];
        let weight = differences.len().min(500) as f64;
        normal[(c.a, c.a)] += weight;
        normal[(c.b, c.b)] += weight;
        normal[(c.a, c.b)] -= weight;
        normal[(c.b, c.a)] -= weight;
        rhs[c.a] += weight * median;
        rhs[c.b] -= weight * median;
    }
    // A missing usable photometric overlap keeps unity rather than inventing a lift.
    for i in 0..n {
        normal[(i, i)] += 1e-4;
    }
    normal[(anchor, anchor)] += 1e8;
    let solution = normal
        .lu()
        .solve(&rhs)
        .ok_or("Panorama exposure compensation is singular")?;
    let gains: Vec<_> = solution.iter().map(|v| v.exp() as f32).collect();
    if gains
        .iter()
        .any(|g| !g.is_finite() || *g < 0.25 || *g > 4.0)
    {
        return Err("Panorama exposure differences exceed the supported ±2 EV compensation".into());
    }
    Ok(gains)
}

fn luminance(rgb: [f32; 3]) -> f32 {
    0.25 * rgb[0] + 0.5 * rgb[1] + 0.25 * rgb[2]
}

pub(super) struct Geometry {
    pub width: usize,
    pub height: usize,
    pub origin: Point,
    pub original_origin: Point,
    pub original_width: usize,
    pub original_height: usize,
    projection: PanoramaProjection,
    focal: f64,
    center: Point,
    inverse: Vec<Homography>,
    bounds: Vec<[f64; 4]>,
}

impl Geometry {
    pub fn new(
        sources: &[Source],
        transforms: &[Homography],
        projection: PanoramaProjection,
        focal: f64,
        center: Point,
    ) -> Result<Self, String> {
        if !focal.is_finite() || focal <= 0.0 {
            return Err("Panorama focal length is invalid".into());
        }
        let mut this = Self {
            width: 0,
            height: 0,
            origin: [0.0; 2],
            original_origin: [0.0; 2],
            original_width: 0,
            original_height: 0,
            projection,
            focal,
            center,
            inverse: Vec::new(),
            bounds: Vec::new(),
        };
        let mut union = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for (s, h) in sources.iter().zip(transforms) {
            this.inverse.push(
                h.try_inverse()
                    .ok_or("Singular panorama camera transform")?,
            );
            let mut bounds = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            // A projective pole inside a source is not a usable pinhole panorama.
            let corners = [
                [0.0, 0.0],
                [s.width as f64 - 1.0, 0.0],
                [0.0, s.height as f64 - 1.0],
                [s.width as f64 - 1.0, s.height as f64 - 1.0],
            ];
            let denominators = corners.map(|p| h[(2, 0)] * p[0] + h[(2, 1)] * p[1] + h[(2, 2)]);
            if denominators
                .iter()
                .any(|d| !d.is_finite() || d.abs() < 1e-5)
                || denominators
                    .iter()
                    .any(|d| d.signum() != denominators[0].signum())
            {
                return Err(format!(
                    "Panorama field crosses the reference-camera horizon: {}",
                    s.path.display()
                ));
            }
            // Cylinder borders are curved, so four corners alone miss their extrema.
            for i in 0..=64 {
                let x = (s.width as f64 - 1.0) * i as f64 / 64.0;
                let y = (s.height as f64 - 1.0) * i as f64 / 64.0;
                for p in [
                    [x, 0.0],
                    [x, s.height as f64 - 1.0],
                    [0.0, y],
                    [s.width as f64 - 1.0, y],
                ] {
                    let flat =
                        registration::project(h, p).ok_or("Invalid panorama camera projection")?;
                    let world = this.to_world(flat);
                    bounds[0] = bounds[0].min(world[0]);
                    bounds[1] = bounds[1].min(world[1]);
                    bounds[2] = bounds[2].max(world[0]);
                    bounds[3] = bounds[3].max(world[1]);
                }
            }
            for k in 0..2 {
                union[k] = union[k].min(bounds[k]);
                union[k + 2] = union[k + 2].max(bounds[k + 2]);
            }
            this.bounds.push(bounds);
        }
        this.origin = [union[0].floor(), union[1].floor()];
        this.width = (union[2].ceil() - this.origin[0] + 1.0) as usize;
        this.height = (union[3].ceil() - this.origin[1] + 1.0) as usize;
        this.original_origin = this.origin;
        this.original_width = this.width;
        this.original_height = this.height;
        this.validate_size()?;
        Ok(this)
    }
    fn validate_size(&self) -> Result<(), String> {
        if self.width == 0
            || self.height == 0
            || self.width > u16::MAX as usize
            || self.height > u16::MAX as usize
            || self.width as u64 * self.height as u64 * 12 + 16_777_216 >= u32::MAX as u64
        {
            return Err(
                "Panorama geometry exceeds the supported classic TIFF DNG dimensions".into(),
            );
        }
        Ok(())
    }
    pub fn set_crop(&mut self, crop: [usize; 4]) -> Result<(), String> {
        if crop[0] >= crop[2] || crop[1] >= crop[3] || crop[2] > self.width || crop[3] > self.height
        {
            return Err("Panorama automatic crop is empty or invalid".into());
        }
        self.origin[0] += crop[0] as f64;
        self.origin[1] += crop[1] as f64;
        self.width = crop[2] - crop[0];
        self.height = crop[3] - crop[1];
        self.validate_size()
    }
    fn to_world(&self, p: Point) -> Point {
        match self.projection {
            PanoramaProjection::Perspective => p,
            PanoramaProjection::Cylindrical => {
                let x = p[0] - self.center[0];
                [
                    self.center[0] + self.focal * (x / self.focal).atan(),
                    self.center[1] + self.focal * (p[1] - self.center[1]) / x.hypot(self.focal),
                ]
            }
        }
    }
    fn to_flat(&self, p: Point) -> Option<Point> {
        match self.projection {
            PanoramaProjection::Perspective => Some(p),
            PanoramaProjection::Cylindrical => {
                let angle = (p[0] - self.center[0]) / self.focal;
                (angle.abs() < std::f64::consts::FRAC_PI_2 - 1e-4).then(|| {
                    [
                        self.center[0] + self.focal * angle.tan(),
                        self.center[1] + (p[1] - self.center[1]) / angle.cos(),
                    ]
                })
            }
        }
    }
    fn source_point(&self, i: usize, p: Point) -> Option<Point> {
        registration::project(&self.inverse[i], self.to_flat(p)?)
    }
    fn overlaps(&self, i: usize, rect: [f64; 4]) -> bool {
        let b = self.bounds[i];
        b[0] <= rect[2] && b[2] >= rect[0] && b[1] <= rect[3] && b[3] >= rect[1]
    }
}

pub(super) struct Seams {
    width: usize,
    height: usize,
    labels: Vec<u8>,
    origin: Point,
    scale: Point,
    pub crop: [usize; 4],
}

impl Seams {
    pub fn new(
        sources: &[Source],
        geometry: &Geometry,
        gains: &[f32],
        auto_crop: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let longest = geometry.width.max(geometry.height);
        let width = (geometry.width * SEAM_PROXY_EDGE / longest).max(1);
        let height = (geometry.height * SEAM_PROXY_EDGE / longest).max(1);
        let scale = [
            geometry.width as f64 / width as f64,
            geometry.height as f64 / height as f64,
        ];
        let pixels = width * height;
        let mut warped = Vec::with_capacity(sources.len());
        for (i, s) in sources.iter().enumerate() {
            let mut layer = vec![[0_f32; 4]; pixels];
            for y in 0..height {
                check_cancelled(cancelled)?;
                for x in 0..width {
                    let world = [
                        geometry.origin[0] + (x as f64 + 0.5) * scale[0] - 0.5,
                        geometry.origin[1] + (y as f64 + 0.5) * scale[1] - 0.5,
                    ];
                    if let Some(p) = geometry.source_point(i, world)
                        && let Some(rgb) = s.preview_at(p)
                    {
                        layer[y * width + x] = [
                            rgb[0] * gains[i],
                            rgb[1] * gains[i],
                            rgb[2] * gains[i],
                            s.seam_weight(p).max(0.0001),
                        ];
                    }
                }
            }
            warped.push(layer);
        }
        let mut labels = vec![u8::MAX; pixels];
        for (p, label) in labels.iter_mut().enumerate() {
            let best = (0..sources.len())
                .filter(|i| warped[*i][p][3] > 0.0)
                .max_by(|a, b| warped[*a][p][3].total_cmp(&warped[*b][p][3]));
            if let Some(best) = best {
                *label = best as u8;
            }
        }
        // Deterministic checkerboard label relaxation: boundary mismatch steers seams
        // away from moving/high-contrast detail, while an interior preference keeps
        // weak texture from moving the seam onto a poorly sampled source border.
        for _ in 0..8 {
            let mut changed = 0;
            for parity in 0..2 {
                for y in 1..height.saturating_sub(1) {
                    check_cancelled(cancelled)?;
                    for x in 1..width.saturating_sub(1) {
                        if (x + y) % 2 != parity {
                            continue;
                        }
                        let p = y * width + x;
                        if labels[p] == u8::MAX {
                            continue;
                        }
                        let neighbors = [p - 1, p + 1, p - width, p + width];
                        let energy = |candidate: usize, labels: &[u8]| -> f32 {
                            let edge = warped[candidate][p][3];
                            if edge <= 0.0 {
                                return f32::INFINITY;
                            }
                            let mut value = 0.006 / (0.025 + edge);
                            for &neighbor in &neighbors {
                                let other = labels[neighbor] as usize;
                                if other >= sources.len() || other == candidate {
                                    continue;
                                }
                                let a = warped[candidate][p];
                                let b = warped[other][p];
                                let c = warped[candidate][neighbor];
                                let d = warped[other][neighbor];
                                let difference = (0..3)
                                    .map(|k| (a[k] - b[k]).abs() + (c[k] - d[k]).abs())
                                    .sum::<f32>();
                                let brightness = (a[0] + a[1] + a[2] + b[0] + b[1] + b[2]) / 3.0;
                                value += 0.015 + 0.3 * difference / (0.03 + brightness);
                            }
                            value
                        };
                        let mut best = labels[p] as usize;
                        let mut minimum = energy(best, &labels);
                        for (candidate, layer) in warped.iter().enumerate() {
                            if candidate == best || layer[p][3] <= 0.0 {
                                continue;
                            }
                            let next = energy(candidate, &labels);
                            if next + 1e-7 < minimum {
                                minimum = next;
                                best = candidate;
                            }
                        }
                        if best != labels[p] as usize {
                            labels[p] = best as u8;
                            changed += 1;
                        }
                    }
                }
            }
            if changed == 0 {
                break;
            }
        }
        let crop = if auto_crop {
            let mut covered = vec![false; pixels];
            for y in 2..height.saturating_sub(2) {
                for x in 2..width.saturating_sub(2) {
                    covered[y * width + x] = (-2_isize..=2).all(|dy| {
                        (-2_isize..=2).all(|dx| {
                            labels[(y as isize + dy) as usize * width + (x as isize + dx) as usize]
                                != u8::MAX
                        })
                    });
                }
            }
            let r = largest_rectangle(&covered, width, height)
                .ok_or("No completely covered panorama crop")?;
            [
                (r[0] as f64 * scale[0]).ceil() as usize,
                (r[1] as f64 * scale[1]).ceil() as usize,
                (r[2] as f64 * scale[0]).floor() as usize,
                (r[3] as f64 * scale[1]).floor() as usize,
            ]
        } else {
            [0, 0, geometry.width, geometry.height]
        };
        Ok(Self {
            width,
            height,
            labels,
            origin: geometry.origin,
            scale,
            crop,
        })
    }
    fn owner(&self, p: Point) -> Option<usize> {
        let x = ((p[0] - self.origin[0] + 0.5) / self.scale[0]).floor() as isize;
        let y = ((p[1] - self.origin[1] + 0.5) / self.scale[1]).floor() as isize;
        if x < 0 || y < 0 || x >= self.width as isize || y >= self.height as isize {
            return None;
        }
        let owner = self.labels[y as usize * self.width + x as usize];
        (owner != u8::MAX).then_some(owner as usize)
    }
}

fn largest_rectangle(mask: &[bool], width: usize, height: usize) -> Option<[usize; 4]> {
    let mut columns = vec![0_usize; width];
    let mut best = None;
    let mut area = 0;
    for y in 0..height {
        for x in 0..width {
            columns[x] = if mask[y * width + x] {
                columns[x] + 1
            } else {
                0
            };
        }
        let mut stack: Vec<(usize, usize)> = Vec::new();
        for (x, current) in columns
            .iter()
            .copied()
            .chain(std::iter::once(0))
            .enumerate()
        {
            let mut start = x;
            while let Some(&(begin, h)) = stack.last() {
                if h <= current {
                    break;
                }
                stack.pop();
                start = begin;
                if h * (x - begin) > area {
                    area = h * (x - begin);
                    best = Some([begin, y + 1 - h, x, y + 1]);
                }
            }
            if current > 0 {
                stack.push((start, current));
            }
        }
    }
    best
}

struct Patch {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    rgb: Vec<[f32; 3]>,
}
impl Patch {
    fn load(
        file: &mut BufReader<File>,
        s: &Source,
        geometry: &Geometry,
        index: usize,
        rect: [f64; 4],
    ) -> Result<Option<Self>, String> {
        if !geometry.overlaps(index, rect) {
            return Ok(None);
        }
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for y in 0..=16 {
            for x in 0..=16 {
                let world = [
                    rect[0] + (rect[2] - rect[0]) * x as f64 / 16.0,
                    rect[1] + (rect[3] - rect[1]) * y as f64 / 16.0,
                ];
                if let Some(p) = geometry.source_point(index, world) {
                    let p = s.raw_point(p);
                    bounds[0] = bounds[0].min(p[0]);
                    bounds[1] = bounds[1].min(p[1]);
                    bounds[2] = bounds[2].max(p[0]);
                    bounds[3] = bounds[3].max(p[1]);
                }
            }
        }
        if bounds[2] < 0.0
            || bounds[3] < 0.0
            || bounds[0] >= s.raw_width as f64
            || bounds[1] >= s.raw_height as f64
        {
            return Ok(None);
        }
        let x = (bounds[0].floor() - 4.0).max(0.0) as usize;
        let y = (bounds[1].floor() - 4.0).max(0.0) as usize;
        let right = (bounds[2].ceil() + 5.0).max(0.0).min(s.raw_width as f64) as usize;
        let bottom = (bounds[3].ceil() + 5.0).max(0.0).min(s.raw_height as f64) as usize;
        if x >= right || y >= bottom {
            return Ok(None);
        }
        let width = right - x;
        let height = bottom - y;
        if width * height > MAX_PATCH_PIXELS {
            return Err("Panorama warp distortion exceeds the bounded tile reader".into());
        }
        let mut rgb = vec![[0_f32; 3]; width * height];
        let mut bytes = vec![0_u8; width * 12];
        for row in 0..height {
            file.seek(SeekFrom::Start(((y + row) * s.raw_width + x) as u64 * 12))
                .map_err(|e| e.to_string())?;
            file.read_exact(&mut bytes).map_err(|e| e.to_string())?;
            for (p, b) in rgb[row * width..(row + 1) * width]
                .iter_mut()
                .zip(bytes.as_chunks::<12>().0)
            {
                *p = std::array::from_fn(|c| {
                    f32::from_le_bytes(b[c * 4..(c + 1) * 4].try_into().expect("float bytes"))
                });
            }
        }
        Ok(Some(Self {
            x,
            y,
            width,
            height,
            rgb,
        }))
    }
    fn sample(&self, p: Point) -> Option<[f32; 3]> {
        bilinear(
            &self.rgb,
            self.width,
            self.height,
            p[0] - self.x as f64,
            p[1] - self.y as f64,
        )
    }
}

#[derive(Clone)]
struct Level {
    width: usize,
    height: usize,
    rgb: Vec<[f32; 3]>,
    valid: Vec<f32>,
    mask: Vec<f32>,
}

fn reduce_scalar(input: &[f32], width: usize, height: usize) -> Vec<f32> {
    let w = width.div_ceil(2);
    let h = height.div_ceil(2);
    let kernel = [1.0, 4.0, 6.0, 4.0, 1.0];
    let mut horizontal = vec![0_f32; w * height];
    for y in 0..height {
        for x in 0..w {
            let mut value = 0.0;
            for (k, weight) in kernel.iter().enumerate() {
                let xx = (2 * x as isize + k as isize - 2).clamp(0, width as isize - 1) as usize;
                value += input[y * width + xx] * weight;
            }
            horizontal[y * w + x] = value / 16.0;
        }
    }
    let mut output = vec![0_f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut value = 0.0;
            for (k, weight) in kernel.iter().enumerate() {
                let yy = (2 * y as isize + k as isize - 2).clamp(0, height as isize - 1) as usize;
                value += horizontal[yy * w + x] * weight;
            }
            output[y * w + x] = value / 16.0;
        }
    }
    output
}

fn reduce(level: &Level) -> Level {
    let width = level.width.div_ceil(2);
    let height = level.height.div_ceil(2);
    let valid = reduce_scalar(&level.valid, level.width, level.height);
    let mask = reduce_scalar(&level.mask, level.width, level.height);
    let mut rgb = vec![[0_f32; 3]; width * height];
    for c in 0..3 {
        let weighted: Vec<_> = level
            .rgb
            .iter()
            .zip(&level.valid)
            .map(|(p, v)| p[c] * v)
            .collect();
        let channel = reduce_scalar(&weighted, level.width, level.height);
        for (i, value) in channel.into_iter().enumerate() {
            rgb[i][c] = value / valid[i].max(1e-12);
        }
    }
    Level {
        width,
        height,
        rgb,
        valid,
        mask,
    }
}

fn expand(data: &[[f32; 3]], width: usize, height: usize, x: usize, y: usize) -> [f32; 3] {
    // Pyramid samples sit on even source coordinates, including odd-sized edges.
    let xx = x as f64 * 0.5;
    let yy = y as f64 * 0.5;
    bilinear(
        data,
        width,
        height,
        xx.min(width as f64 - 1.0),
        yy.min(height as f64 - 1.0),
    )
    .unwrap_or([0.0; 3])
}

#[allow(clippy::too_many_arguments)]
fn render_tile(
    sources: &[Source],
    files: &mut [BufReader<File>],
    geometry: &Geometry,
    seams: &Seams,
    gains: &[f32],
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<[f32; 3]>, String> {
    const HALO: usize = BLEND_HALO;
    const LEVELS: usize = BLEND_LEVELS;
    let tw = width + 2 * HALO;
    let th = height + 2 * HALO;
    let origin = [
        geometry.origin[0] + x as f64 - HALO as f64,
        geometry.origin[1] + y as f64 - HALO as f64,
    ];
    let rect = [
        origin[0],
        origin[1],
        origin[0] + tw as f64 - 1.0,
        origin[1] + th as f64 - 1.0,
    ];
    let mut accumulated = Vec::new();
    let mut sizes = Vec::new();
    let (mut w, mut h) = (tw, th);
    for _ in 0..LEVELS {
        accumulated.push((vec![[0_f32; 3]; w * h], vec![0_f32; w * h]));
        sizes.push((w, h));
        w = w.div_ceil(2);
        h = h.div_ceil(2);
    }
    let mut covered = vec![false; tw * th];
    for (i, s) in sources.iter().enumerate() {
        check_cancelled(cancelled)?;
        let Some(patch) = Patch::load(&mut files[i], s, geometry, i, rect)? else {
            continue;
        };
        let mut base = Level {
            width: tw,
            height: th,
            rgb: vec![[0_f32; 3]; tw * th],
            valid: vec![0_f32; tw * th],
            mask: vec![0_f32; tw * th],
        };
        for yy in 0..th {
            check_cancelled(cancelled)?;
            for xx in 0..tw {
                let world = [origin[0] + xx as f64, origin[1] + yy as f64];
                if let Some(p) = geometry.source_point(i, world)
                    && let Some(rgb) = patch.sample(s.raw_point(p))
                {
                    let pindex = yy * tw + xx;
                    base.rgb[pindex] = rgb.map(|v| v * gains[i]);
                    base.valid[pindex] = 1.0;
                    covered[pindex] = true;
                    base.mask[pindex] = match seams.owner(world) {
                        Some(owner) if owner == i => 1.0,
                        // Coarse ownership may lie beyond a source's last valid sample.
                        Some(owner)
                            if geometry.source_point(owner, world).is_none_or(|q| {
                                q[0] < 0.0
                                    || q[1] < 0.0
                                    || q[0] > sources[owner].width as f64 - 1.0
                                    || q[1] > sources[owner].height as f64 - 1.0
                            }) =>
                        {
                            s.edge_weight(p).max(0.001)
                        }
                        None => s.edge_weight(p).max(0.001),
                        _ => 0.0,
                    };
                }
            }
        }
        let mut pyramid = vec![base];
        for level in 1..LEVELS {
            pyramid.push(reduce(&pyramid[level - 1]));
        }
        for level in 0..LEVELS {
            let source = &pyramid[level];
            let (sum, weights) = &mut accumulated[level];
            for yy in 0..source.height {
                for xx in 0..source.width {
                    let p = yy * source.width + xx;
                    let weight = source.mask[p] * source.valid[p];
                    if weight <= 1e-12 {
                        continue;
                    }
                    let low = if level + 1 < LEVELS {
                        let next = &pyramid[level + 1];
                        expand(&next.rgb, next.width, next.height, xx, yy)
                    } else {
                        [0.0; 3]
                    };
                    for c in 0..3 {
                        sum[p][c] += (source.rgb[p][c] - low[c]) * weight;
                    }
                    weights[p] += weight;
                }
            }
        }
    }
    for (colors, weights) in &mut accumulated {
        for (color, weight) in colors.iter_mut().zip(weights.iter()) {
            if *weight > 1e-12 {
                for v in color {
                    *v /= *weight;
                }
            }
        }
    }
    let mut reconstructed = accumulated.pop().ok_or("Empty panorama pyramid")?.0;
    for level in (0..LEVELS - 1).rev() {
        let (lw, lh) = sizes[level];
        let (cw, ch) = sizes[level + 1];
        let mut current = std::mem::take(&mut accumulated[level].0);
        for yy in 0..lh {
            for xx in 0..lw {
                let low = expand(&reconstructed, cw, ch, xx, yy);
                for (c, value) in low.into_iter().enumerate() {
                    current[yy * lw + xx][c] += value;
                }
            }
        }
        reconstructed = current;
    }
    let mut result = vec![[0_f32; 3]; width * height];
    for yy in 0..height {
        for xx in 0..width {
            let p = (yy + HALO) * tw + xx + HALO;
            if covered[p] {
                result[yy * width + xx] = reconstructed[p].map(|v| v.max(0.0));
            }
        }
    }
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_canvas(
    sources: &[Source],
    geometry: &Geometry,
    seams: &Seams,
    gains: &[f32],
    path: &Path,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
) -> Result<(Proxy, u32), String> {
    let mut files: Vec<_> = sources
        .iter()
        .map(|s| File::open(&s.spool).map(|f| BufReader::with_capacity(65_536, f)))
        .collect::<std::io::Result<_>>()
        .map_err(|e| e.to_string())?;
    let mut output = BufWriter::with_capacity(
        1_048_576,
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?,
    );
    let longest = geometry.width.max(geometry.height);
    let pw = (geometry.width * 1440 / longest).clamp(1, geometry.width);
    let ph = (geometry.height * 1440 / longest).clamp(1, geometry.height);
    let mut preview = vec![[0_f32; 3]; pw * ph];
    let mut counts = vec![0_u32; pw * ph];
    let mut maximum = 1.0_f32;
    const BAND: usize = RENDER_BAND_ROWS;
    const TILE: usize = RENDER_TILE_EDGE;
    let mut band = vec![[0_f32; 3]; geometry.width * BAND];
    let mut bytes = vec![0_u8; geometry.width * 12];
    for y in (0..geometry.height).step_by(BAND) {
        check_cancelled(cancelled)?;
        let height = BAND.min(geometry.height - y);
        for x in (0..geometry.width).step_by(TILE) {
            let width = TILE.min(geometry.width - x);
            let tile = render_tile(
                sources, &mut files, geometry, seams, gains, x, y, width, height, cancelled,
            )?;
            for row in 0..height {
                band[row * geometry.width + x..row * geometry.width + x + width]
                    .copy_from_slice(&tile[row * width..(row + 1) * width]);
            }
        }
        for row in 0..height {
            check_cancelled(cancelled)?;
            for (x, pixel) in band[row * geometry.width..(row + 1) * geometry.width]
                .iter()
                .enumerate()
            {
                let p = ((y + row) * ph / geometry.height) * pw + x * pw / geometry.width;
                for c in 0..3 {
                    if !pixel[c].is_finite() {
                        return Err("Panorama blending produced nonfinite samples".into());
                    }
                    preview[p][c] += pixel[c];
                    maximum = maximum.max(pixel[c]);
                    bytes[(x * 3 + c) * 4..(x * 3 + c + 1) * 4]
                        .copy_from_slice(&pixel[c].to_le_bytes());
                }
                counts[p] += 1;
            }
            output.write_all(&bytes).map_err(|e| e.to_string())?;
        }
        progress((y + height) as f32 / geometry.height as f32);
    }
    output.flush().map_err(|e| e.to_string())?;
    for (pixel, count) in preview.iter_mut().zip(counts) {
        for v in pixel {
            *v /= count.max(1) as f32;
        }
    }
    if maximum > 131_072.0 {
        return Err("Panorama radiance exceeds the supported DNG normalization".into());
    }
    Ok((
        Proxy {
            width: pw,
            height: ph,
            rgb: preview,
        },
        maximum.ceil() as u32,
    ))
}
