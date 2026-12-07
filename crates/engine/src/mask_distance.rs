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

/// Exact squared Euclidean distance to the nearest background sample.
///
/// This is the separable lower-envelope algorithm from Felzenszwalb and
/// Huttenlocher, independently implemented from the formulation also used by
/// darktable's GPL-3.0 `src/common/distance_transform.c`.
pub(crate) fn squared_distance_to_background(
    support: &[bool],
    width: usize,
    height: usize,
) -> Vec<f32> {
    if support.is_empty() {
        return Vec::new();
    }

    let sentinel = width.saturating_mul(width) as f64 + height.saturating_mul(height) as f64 + 1.0;
    let mut vertical = vec![0.0_f64; support.len()];
    let mut distance = vec![0.0_f64; support.len()];
    let max_axis = width.max(height);
    let mut input = vec![0.0_f64; max_axis];
    let mut output = vec![0.0_f64; max_axis];
    let mut sites = vec![0_usize; max_axis];
    let mut boundaries = vec![0.0_f64; max_axis + 1];

    for x in 0..width {
        for y in 0..height {
            input[y] = if support[y * width + x] {
                sentinel
            } else {
                0.0
            };
        }
        squared_distance_transform_1d(
            &input[..height],
            &mut output[..height],
            &mut sites[..height],
            &mut boundaries[..=height],
        );
        for y in 0..height {
            vertical[y * width + x] = output[y];
        }
    }

    for y in 0..height {
        let row_start = y * width;
        input[..width].copy_from_slice(&vertical[row_start..row_start + width]);
        squared_distance_transform_1d(
            &input[..width],
            &mut output[..width],
            &mut sites[..width],
            &mut boundaries[..=width],
        );
        distance[row_start..row_start + width].copy_from_slice(&output[..width]);
    }

    distance.into_iter().map(|value| value as f32).collect()
}

fn squared_distance_transform_1d(
    input: &[f64],
    output: &mut [f64],
    sites: &mut [usize],
    boundaries: &mut [f64],
) {
    if input.is_empty() {
        return;
    }

    let mut envelope_end = 0_usize;
    sites[0] = 0;
    boundaries[0] = f64::NEG_INFINITY;
    boundaries[1] = f64::INFINITY;

    for sample in 1..input.len() {
        let mut intersection = parabola_intersection(input, sample, sites[envelope_end]);
        while intersection <= boundaries[envelope_end] {
            envelope_end -= 1;
            intersection = parabola_intersection(input, sample, sites[envelope_end]);
        }
        envelope_end += 1;
        sites[envelope_end] = sample;
        boundaries[envelope_end] = intersection;
        boundaries[envelope_end + 1] = f64::INFINITY;
    }

    let mut envelope_index = 0_usize;
    for (sample, output_value) in output.iter_mut().enumerate().take(input.len()) {
        while boundaries[envelope_index + 1] < sample as f64 {
            envelope_index += 1;
        }
        let delta = sample as f64 - sites[envelope_index] as f64;
        *output_value = delta * delta + input[sites[envelope_index]];
    }
}

fn parabola_intersection(input: &[f64], right_index: usize, left_index: usize) -> f64 {
    let right = right_index as f64;
    let left = left_index as f64;
    ((input[right_index] + right * right) - (input[left_index] + left * left))
        / (2.0 * (right - left))
}
