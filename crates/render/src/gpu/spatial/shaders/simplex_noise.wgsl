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
// Fixed-permutation 3D simplex noise from darktable grain.c (GPL-3.0-or-later),
// based on Stefan Gustavson's public-domain reference implementation. Operation
// order and constants match the CPU grain reference.

@group(0) @binding(3) var<storage, read> simplex_perm_values: array<u32>;
@group(0) @binding(4) var<storage, read> simplex_gradients: array<vec4<f32>>;

fn simplex_perm(index: u32) -> u32 {
    return simplex_perm_values[index & 255u];
}

fn simplex_perm_mod(index: u32) -> u32 {
    return simplex_perm_values[index & 255u] % 12u;
}

fn simplex_fastfloor(value: f32) -> i32 {
    let truncated = i32(value);
    return select(truncated - 1, truncated, value > 0.0);
}

fn simplex_corner(tc: f32, gradient: u32, position: vec3<f32>) -> f32 {
    if (tc < 0.0) {
        return 0.0;
    }
    let tc2 = tc * tc;
    let g = simplex_gradients[gradient].xyz;
    let projection = g.x * position.x + g.y * position.y + g.z * position.z;
    return tc2 * tc2 * projection;
}

fn simplex_noise_3d(input: vec3<f32>) -> f32 {
    let f3 = 1.0 / 3.0;
    let skew = (input.x + input.y + input.z) * f3;
    let i = simplex_fastfloor(input.x + skew);
    let j = simplex_fastfloor(input.y + skew);
    let k = simplex_fastfloor(input.z + skew);
    let g3 = 1.0 / 6.0;
    let unskew = f32(i + j + k) * g3;
    let p0 = input - (vec3<f32>(f32(i), f32(j), f32(k)) - vec3<f32>(unskew));

    var s1 = vec3<i32>(0);
    var s2 = vec3<i32>(0);
    if (p0.x >= p0.y) {
        if (p0.y >= p0.z) {
            s1 = vec3<i32>(1, 0, 0);
            s2 = vec3<i32>(1, 1, 0);
        } else if (p0.x >= p0.z) {
            s1 = vec3<i32>(1, 0, 0);
            s2 = vec3<i32>(1, 0, 1);
        } else {
            s1 = vec3<i32>(0, 0, 1);
            s2 = vec3<i32>(1, 0, 1);
        }
    } else if (p0.y < p0.z) {
        s1 = vec3<i32>(0, 0, 1);
        s2 = vec3<i32>(0, 1, 1);
    } else if (p0.x < p0.z) {
        s1 = vec3<i32>(0, 1, 0);
        s2 = vec3<i32>(0, 1, 1);
    } else {
        s1 = vec3<i32>(0, 1, 0);
        s2 = vec3<i32>(1, 1, 0);
    }

    let p1 = p0 - vec3<f32>(s1) + vec3<f32>(g3);
    let p2 = p0 - vec3<f32>(s2) + vec3<f32>(2.0 * g3);
    let p3 = p0 - vec3<f32>(1.0) + vec3<f32>(3.0 * g3);
    let ii = u32(i & 255);
    let jj = u32(j & 255);
    let kk = u32(k & 255);
    let g0 = simplex_perm_mod(ii + simplex_perm(jj + simplex_perm(kk)));
    let g1 = simplex_perm_mod(
        ii + u32(s1.x) + simplex_perm(jj + u32(s1.y) + simplex_perm(kk + u32(s1.z)))
    );
    let g2 = simplex_perm_mod(
        ii + u32(s2.x) + simplex_perm(jj + u32(s2.y) + simplex_perm(kk + u32(s2.z)))
    );
    let g3_index = simplex_perm_mod(ii + 1u + simplex_perm(jj + 1u + simplex_perm(kk + 1u)));
    let n0 = simplex_corner(0.6 - p0.x * p0.x - p0.y * p0.y - p0.z * p0.z, g0, p0);
    let n1 = simplex_corner(0.6 - p1.x * p1.x - p1.y * p1.y - p1.z * p1.z, g1, p1);
    let n2 = simplex_corner(0.6 - p2.x * p2.x - p2.y * p2.y - p2.z * p2.z, g2, p2);
    let n3 = simplex_corner(0.6 - p3.x * p3.x - p3.y * p3.y - p3.z * p3.z, g3_index, p3);
    return 32.0 * (n0 + n1 + n2 + n3);
}

fn simplex_noise_2d(x: f32, y: f32, zoom: f32, tilt: f32) -> f32 {
    var total = simplex_noise_3d(vec3<f32>(x * 0.4910 / zoom, y * 0.4910 / zoom, 0.0))
        * 0.2340 * (1.0 - 0.6 * tilt);
    total = total + simplex_noise_3d(vec3<f32>(x * 0.9441 / zoom, y * 0.9441 / zoom, 1.0))
        * 0.7850;
    total = total + simplex_noise_3d(vec3<f32>(x * 1.7280 / zoom, y * 1.7280 / zoom, 2.0))
        * 1.2150 * (1.0 + 0.8 * tilt);
    return total;
}
