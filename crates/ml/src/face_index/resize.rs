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

//! The detector's input resampling, as the reference pipeline does it with
//! OpenCV: area averaging to shrink, bilinear to enlarge, both rounding to
//! eight bits.

use image::RgbImage;

/// `image` resized to `width` x `height`: OpenCV's `INTER_AREA` where it
/// shrinks, `INTER_LINEAR` where it grows.
pub(super) fn resize_rgb(image: &RgbImage, width: u32, height: u32) -> RgbImage {
    let (src_w, src_h) = image.dimensions();
    if (src_w, src_h) == (width, height) {
        return image.clone();
    }
    if (src_w, src_h) == (width * 2, height * 2) {
        return halve(image);
    }
    if width <= src_w && height <= src_h {
        separable(
            image,
            &area_taps(src_w, width),
            &area_taps(src_h, height),
            width,
            height,
        )
    } else {
        separable(
            image,
            &linear_taps(src_w, width),
            &linear_taps(src_h, height),
            width,
            height,
        )
    }
}

/// OpenCV's exact halving: each pixel the mean of its 2x2 block, rounded half
/// up in integers.
fn halve(image: &RgbImage) -> RgbImage {
    let (width, height) = (image.width() / 2, image.height() / 2);
    let src = image.as_raw();
    let stride = image.width() as usize * 3;
    let mut out = RgbImage::new(width, height);
    for (index, pixel) in out.as_mut().iter_mut().enumerate() {
        let (x, channel) = ((index / 3) % width as usize, index % 3);
        let y = index / 3 / width as usize;
        let top = y * 2 * stride + x * 6 + channel;
        let sum = [top, top + 3, top + stride, top + stride + 3]
            .iter()
            .map(|&at| u32::from(src[at]))
            .sum::<u32>();
        *pixel = ((sum + 2) >> 2) as u8;
    }
    out
}

/// One source sample's weight in one destination sample.
#[derive(Clone, Copy)]
struct Tap {
    src: usize,
    dst: usize,
    weight: f32,
}

/// OpenCV's area table (`computeResizeAreaTab`): each destination sample
/// averages the source cells it covers, the partial ones by their covered
/// fraction. In destination order.
fn area_taps(src_len: u32, dst_len: u32) -> Vec<Tap> {
    let scale = f64::from(src_len) / f64::from(dst_len);
    let src_len = src_len as usize;
    let mut taps = Vec::with_capacity(src_len * 2);
    for dst in 0..dst_len as usize {
        let start = dst as f64 * scale;
        let end = start + scale;
        let cell = scale.min(src_len as f64 - start);
        let last = (end.floor() as usize).min(src_len - 1);
        let first = (start.ceil() as usize).min(last);
        if first as f64 - start > 1e-3 {
            taps.push(Tap {
                src: first - 1,
                dst,
                weight: ((first as f64 - start) / cell) as f32,
            });
        }
        for src in first..last {
            taps.push(Tap {
                src,
                dst,
                weight: (1.0 / cell) as f32,
            });
        }
        if end - last as f64 > 1e-3 {
            taps.push(Tap {
                src: last,
                dst,
                weight: ((end - last as f64).min(1.0).min(cell) / cell) as f32,
            });
        }
    }
    taps
}

/// OpenCV's bilinear taps: pixel centres aligned, the edge sample repeated.
fn linear_taps(src_len: u32, dst_len: u32) -> Vec<Tap> {
    let scale = f64::from(src_len) / f64::from(dst_len);
    let last = src_len as usize - 1;
    let mut taps = Vec::with_capacity(dst_len as usize * 2);
    for dst in 0..dst_len as usize {
        let position = ((dst as f64 + 0.5) * scale - 0.5) as f32;
        let mut src = position.floor() as isize;
        let mut fraction = position - src as f32;
        if src < 0 {
            src = 0;
            fraction = 0.0;
        }
        let src = src as usize;
        if src >= last {
            taps.push(Tap {
                src: last,
                dst,
                weight: 1.0,
            });
            continue;
        }
        taps.push(Tap {
            src,
            dst,
            weight: 1.0 - fraction,
        });
        taps.push(Tap {
            src: src + 1,
            dst,
            weight: fraction,
        });
    }
    taps
}

/// Horizontal taps on each source row, then vertical taps over those rows.
fn separable(
    image: &RgbImage,
    x_taps: &[Tap],
    y_taps: &[Tap],
    width: u32,
    height: u32,
) -> RgbImage {
    let src_w = image.width() as usize;
    let row_len = width as usize * 3;
    let src = image.as_raw();
    let mut out = RgbImage::new(width, height);
    let mut row = vec![0f32; row_len];
    let mut row_of = usize::MAX;
    let mut acc = vec![0f32; row_len];
    let mut acc_of = y_taps.first().map_or(0, |tap| tap.dst);
    for tap in y_taps {
        if tap.dst != acc_of {
            store_row(&mut out, acc_of, &acc);
            acc.fill(0.0);
            acc_of = tap.dst;
        }
        if tap.src != row_of {
            row.fill(0.0);
            let line = &src[tap.src * src_w * 3..(tap.src + 1) * src_w * 3];
            for x in x_taps {
                for channel in 0..3 {
                    row[x.dst * 3 + channel] += f32::from(line[x.src * 3 + channel]) * x.weight;
                }
            }
            row_of = tap.src;
        }
        for (sum, value) in acc.iter_mut().zip(&row) {
            *sum += value * tap.weight;
        }
    }
    store_row(&mut out, acc_of, &acc);
    out
}

fn store_row(out: &mut RgbImage, y: usize, values: &[f32]) {
    let width = out.width() as usize * 3;
    let line = &mut out.as_mut()[y * width..(y + 1) * width];
    for (pixel, value) in line.iter_mut().zip(values) {
        *pixel = value.round_ties_even().clamp(0.0, 255.0) as u8;
    }
}
