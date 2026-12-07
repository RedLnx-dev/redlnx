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
// EXIF orientation is an integer permutation from display coordinates back to
// source coordinates. Tags 5..=8 exchange the output dimensions; no sampling
// or interpolation is involved.

struct OrientationParams {
    // xy = the source buffer; z = the tag.
    src_dims: vec4<u32>,
    // xy = the destination buffer.
    dst_dims: vec4<u32>,
    // xy = the source canvas the tag permutes: the buffer for a full frame.
    canvas: vec4<u32>,
    // Canvas coordinates of the source buffer's (xy) and the destination
    // buffer's (zw) first pixel: 0 for a full frame.
    origin: vec4<u32>,
};

@group(0) @binding(0) var<uniform> P: OrientationParams;
@group(0) @binding(1) var<storage, read> src: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> dst: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn orientation(@builtin(global_invocation_id) gid: vec3<u32>) {
    let sw = P.canvas.x;
    let sh = P.canvas.y;
    let tag = P.src_dims.z;
    let dw = P.dst_dims.x;
    let dh = P.dst_dims.y;
    if (gid.x >= dw || gid.y >= dh) {
        return;
    }

    // The permutation is the canvas's; a region reads its buffer shifted by
    // its origin.
    let x = gid.x + P.origin.z;
    let y = gid.y + P.origin.w;
    var sx = x;
    var sy = y;
    switch tag {
        case 2u: { sx = sw - 1u - x; }
        case 3u: {
            sx = sw - 1u - x;
            sy = sh - 1u - y;
        }
        case 4u: { sy = sh - 1u - y; }
        case 5u: {
            sx = y;
            sy = x;
        }
        case 6u: {
            sx = y;
            sy = sh - 1u - x;
        }
        case 7u: {
            sx = sw - 1u - y;
            sy = sh - 1u - x;
        }
        case 8u: {
            sx = sw - 1u - y;
            sy = x;
        }
        default: {}
    }
    dst[gid.y * dw + gid.x] = src[(sy - P.origin.y) * P.src_dims.x + (sx - P.origin.x)];
}
