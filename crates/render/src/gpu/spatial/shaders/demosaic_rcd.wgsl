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
// RCD Bayer demosaic on the device: the full-frame or banded twin of
// operators::demosaic_bayer_rcd, ported from darktable demosaic_rcd.cl
// (Copyright (C) 2020-2025 darktable developers, GPL-3.0-or-later; used from an
// AGPL-3.0 work under AGPL-3.0 §13). Every expression follows the Rust port,
// which groups the high-pass filters differently from the .cl file.
// Not here: the dual-blend, the detail mask and the box3 fallback.

struct Params {
    w: i32,
    h: i32,
    // PPG fills the outer `ppg_margin` frame; RCD overwrites everything from
    // `write_margin` inwards. Both come from the Rust port's BORDER / MARGIN.
    ppg_margin: i32,
    write_margin: i32,
    cfa00: u32,
    cfa01: u32,
    cfa10: u32,
    cfa11: u32,
    // The band: `h` rows from frame row `y0` of a frame `frame_h` rows tall,
    // writing frame rows [write_lo, write_hi). The scratch planes hold the
    // band's rows; the CFA input and the frame hold the whole frame. The PPG
    // border passes run once on the whole frame (`y0` 0, `h` = `frame_h`).
    y0: i32,
    frame_h: i32,
    write_lo: i32,
    write_hi: i32,
    wb0: f32,
    wb1: f32,
    wb2: f32,
    wb_pad: f32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> cfa_in: array<f32>;
@group(0) @binding(2) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> cfa: array<f32>;
@group(0) @binding(4) var<storage, read_write> rgb0: array<f32>;
@group(0) @binding(5) var<storage, read_write> rgb1: array<f32>;
@group(0) @binding(6) var<storage, read_write> rgb2: array<f32>;
@group(0) @binding(7) var<storage, read_write> vh_dir: array<f32>;
// darktable's declared buffer aliasing, reproduced: `pq_dir` carries the step-2
// low-pass and the step-4.1 P/Q discrimination, `vp_diff`/`hq_diff` carry the
// V/H and then the P/Q high-pass. Eleven separate planes would take the stage
// from 52 to 64 B/px and put it over what the export admission budgets.
@group(0) @binding(8) var<storage, read_write> pq_dir: array<f32>;
@group(0) @binding(9) var<storage, read_write> vp_diff: array<f32>;
@group(0) @binding(10) var<storage, read_write> hq_diff: array<f32>;

const EPS: f32 = 1e-5;
const EPSSQ: f32 = 1e-10;

// darktable FC() folded the way the Rust port folds it: the fourth CFA slot is
// green, so colour 3 never reaches the kernels.
// `row` counts from the band's first row; the pattern is the frame's.
fn fc(row: i32, col: i32) -> i32 {
    let odd_col = (col & 1) == 1;
    let top = select(P.cfa00, P.cfa01, odd_col);
    let bottom = select(P.cfa10, P.cfa11, odd_col);
    return i32(select(top, bottom, ((P.y0 + row) & 1) == 1));
}

fn wb_gain(c: i32) -> f32 {
    if (c == 0) {
        return P.wb0;
    }
    if (c == 1) {
        return P.wb1;
    }
    return P.wb2;
}

fn sqrf(a: f32) -> f32 {
    return a * a;
}

// darktable interpolatef(a,b,c) (common/math.h): a*b + (1-a)*c, in the form the
// Rust port writes it.
fn interpolatef(a: f32, b: f32, c: f32) -> f32 {
    return a * (b - c) + c;
}

fn read_rb(c: i32, idx: i32) -> f32 {
    if (c == 0) {
        return rgb0[idx];
    }
    return rgb2[idx];
}

fn write_rgb(c: i32, idx: i32, value: f32) {
    if (c == 0) {
        rgb0[idx] = value;
    } else if (c == 1) {
        rgb1[idx] = value;
    } else {
        rgb2[idx] = value;
    }
}

fn cfa_at(row: i32, col: i32) -> f32 {
    return max(0.0, cfa_in[row * P.w + col]) * wb_gain(fc(row, col));
}

// Index into the half-width planes (low pass, P/Q high pass and discrimination):
// a row holds ceil(w/2) samples. `idx / 2` is that only at an even width; at an
// odd one it lands every other row on the neighbouring column (darktable
// 976ad65, `_half_idx`).
fn half_idx(row: i32, col: i32) -> i32 {
    return row * ((P.w + 1) / 2) + col / 2;
}

// ---------------------------------------------------------------------------
// PPG border ring (ppg.c:29-225 via the Rust port's demosaic_ppg_border). Three
// passes, because pass 3 reads what pass 2 wrote. Inside a pass the invocations
// are independent: pass 3 only ever reads a channel that no invocation writes at
// that CFA position, so it needs no second buffer.
// ---------------------------------------------------------------------------

// ppg.c:29-55 — 3x3 colour average over the outermost 3 pixels.
@compute @workgroup_size(16, 16)
fn ppg_border_ring(@builtin(global_invocation_id) gid: vec3<u32>) {
    let col = i32(gid.x);
    let row = i32(gid.y);
    if (col >= P.w || row >= P.h) {
        return;
    }
    if (col >= 3 && col < P.w - 3 && row >= 3 && row < P.h - 3) {
        return;
    }
    var sum = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (var y = row - 1; y < row + 2; y = y + 1) {
        for (var x = col - 1; x < col + 2; x = x + 1) {
            if (y >= 0 && x >= 0 && y < P.h && x < P.w) {
                let f = fc(y, x);
                sum[f] = sum[f] + cfa_at(y, x);
                sum[f + 4] = sum[f + 4] + 1.0;
            }
        }
    }
    let f = fc(row, col);
    let centre = cfa_at(row, col);
    var out = array<f32, 3>(centre, centre, centre);
    for (var c = 0; c < 3; c = c + 1) {
        if (c != f && sum[c + 4] > 0.0) {
            out[c] = sum[c] / sum[c + 4];
        }
    }
    rgba[row * P.w + col] = vec4<f32>(out[0], out[1], out[2], 1.0);
}

// ppg.c:69-136 — green at red/blue positions over the outer `ppg_margin + 3`
// frame. Channels the pass does not resolve are zeroed, exactly as the Rust
// port's `color` array: pass 3 fills them back in.
@compute @workgroup_size(16, 16)
fn ppg_border_green(@builtin(global_invocation_id) gid: vec3<u32>) {
    let col = i32(gid.x);
    let row = i32(gid.y);
    if (col < 3 || col >= P.w - 3 || row < 3 || row >= P.h - 3) {
        return;
    }
    let b = P.ppg_margin + 3;
    if (col >= b && col < P.w - b && row >= b && row < P.h - b) {
        return;
    }
    let c = fc(row, col);
    let pc = cfa_at(row, col);
    var out = array<f32, 3>(0.0, 0.0, 0.0);
    if (c == 0 || c == 2) {
        out[c] = pc;
        let pym = cfa_at(row - 1, col);
        let pym2 = cfa_at(row - 2, col);
        let pym3 = cfa_at(row - 3, col);
        let pyp = cfa_at(row + 1, col);
        let pyp2 = cfa_at(row + 2, col);
        let pyp3 = cfa_at(row + 3, col);
        let pxm = cfa_at(row, col - 1);
        let pxm2 = cfa_at(row, col - 2);
        let pxm3 = cfa_at(row, col - 3);
        let pxp = cfa_at(row, col + 1);
        let pxp2 = cfa_at(row, col + 2);
        let pxp3 = cfa_at(row, col + 3);

        let guessx = (pxm + pc + pxp) * 2.0 - pxp2 - pxm2;
        let diffx = ((abs(pxm2 - pc) + abs(pxp2 - pc) + abs(pxm - pxp)) * 3.0)
            + (abs(pxp3 - pxp) + abs(pxm3 - pxm)) * 2.0;
        let guessy = (pym + pc + pyp) * 2.0 - pyp2 - pym2;
        let diffy = ((abs(pym2 - pc) + abs(pyp2 - pc) + abs(pym - pyp)) * 3.0)
            + (abs(pyp3 - pyp) + abs(pym3 - pym)) * 2.0;
        if (diffx > diffy) {
            out[1] = max(min(guessy * 0.25, max(pym, pyp)), min(pym, pyp));
        } else {
            out[1] = max(min(guessx * 0.25, max(pxm, pxp)), min(pxm, pxp));
        }
    } else {
        out[1] = pc;
    }
    rgba[row * P.w + col] = vec4<f32>(out[0], out[1], out[2], 1.0);
}

// ppg.c:138-222 — red/blue over the outer `ppg_margin` frame.
@compute @workgroup_size(16, 16)
fn ppg_border_redblue(@builtin(global_invocation_id) gid: vec3<u32>) {
    let col = i32(gid.x);
    let row = i32(gid.y);
    if (col >= P.w || row >= P.h) {
        return;
    }
    let m = P.ppg_margin;
    if (col >= m && col < P.w - m && row >= m && row < P.h - m) {
        return;
    }
    let o = row * P.w + col;
    var colour = rgba[o];
    if (row > 0 && col > 0 && col < P.w - 1 && row < P.h - 1) {
        let c = fc(row, col);
        if ((c & 1) != 0) {
            let nt = rgba[o - P.w];
            let nb = rgba[o + P.w];
            let nl = rgba[o - 1];
            let nr = rgba[o + 1];
            if (fc(row, col + 1) == 0) {
                colour.z = (nt.z + nb.z + 2.0 * colour.y - nt.y - nb.y) * 0.5;
                colour.x = (nl.x + nr.x + 2.0 * colour.y - nl.y - nr.y) * 0.5;
            } else {
                colour.x = (nt.x + nb.x + 2.0 * colour.y - nt.y - nb.y) * 0.5;
                colour.z = (nl.z + nr.z + 2.0 * colour.y - nl.y - nr.y) * 0.5;
            }
        } else {
            let ntl = rgba[o - P.w - 1];
            let ntr = rgba[o - P.w + 1];
            let nbl = rgba[o + P.w - 1];
            let nbr = rgba[o + P.w + 1];
            if (c == 0) {
                let diff1 = abs(ntl.z - nbr.z) + abs(ntl.y - colour.y) + abs(nbr.y - colour.y);
                let guess1 = ntl.z + nbr.z + 2.0 * colour.y - ntl.y - nbr.y;
                let diff2 = abs(ntr.z - nbl.z) + abs(ntr.y - colour.y) + abs(nbl.y - colour.y);
                let guess2 = ntr.z + nbl.z + 2.0 * colour.y - ntr.y - nbl.y;
                if (diff1 > diff2) {
                    colour.z = guess2 * 0.5;
                } else if (diff1 < diff2) {
                    colour.z = guess1 * 0.5;
                } else {
                    colour.z = (guess1 + guess2) * 0.25;
                }
            } else {
                let diff1 = abs(ntl.x - nbr.x) + abs(ntl.y - colour.y) + abs(nbr.y - colour.y);
                let guess1 = ntl.x + nbr.x + 2.0 * colour.y - ntl.y - nbr.y;
                let diff2 = abs(ntr.x - nbl.x) + abs(ntr.y - colour.y) + abs(nbl.y - colour.y);
                let guess2 = ntr.x + nbl.x + 2.0 * colour.y - ntr.y - nbl.y;
                if (diff1 > diff2) {
                    colour.x = guess2 * 0.5;
                } else if (diff1 < diff2) {
                    colour.x = guess1 * 0.5;
                } else {
                    colour.x = (guess1 + guess2) * 0.25;
                }
            }
        }
    }
    rgba[o] = colour;
}

// Divide the WB bracket back out across the outer `ppg_margin` frame after
// `ppg_border_redblue` has finished reading neighbouring channels.
@compute @workgroup_size(16, 16)
fn ppg_border_unscale(@builtin(global_invocation_id) gid: vec3<u32>) {
    let col = i32(gid.x);
    let row = i32(gid.y);
    if (col >= P.w || row >= P.h) {
        return;
    }
    let m = P.ppg_margin;
    if (col >= m && col < P.w - m && row >= m && row < P.h - m) {
        return;
    }
    let o = row * P.w + col;
    let c = rgba[o];
    rgba[o] = vec4<f32>(c.x / P.wb0, c.y / P.wb1, c.z / P.wb2, 1.0);
}

// ---------------------------------------------------------------------------
// RCD body (rcd.c:154-382 / demosaic_rcd.cl). Domains are the Rust port's, not
// the .cl file's: the two differ by a pixel at several steps, and the fringe
// each one leaves unwritten is read further in.
// ---------------------------------------------------------------------------

// rcd.c:172-180 — WB-balanced cfa plus the rough rgb init.
@compute @workgroup_size(16, 16)
fn rcd_populate(@builtin(global_invocation_id) gid: vec3<u32>) {
    let col = i32(gid.x);
    let row = i32(gid.y);
    if (col >= P.w || row >= P.h) {
        return;
    }
    let idx = row * P.w + col;
    let value = max(0.0, cfa_in[(P.y0 + row) * P.w + col]) * wb_gain(fc(row, col));
    cfa[idx] = value;
    write_rgb(fc(row, 0), idx, value);
    write_rgb(fc(row, 1), idx, value);
}

// rcd.c:185-191 + 202-207 — squared vertical/horizontal high pass on colour
// differences.
@compute @workgroup_size(16, 16)
fn rcd_step_1_1(@builtin(global_invocation_id) gid: vec3<u32>) {
    let col = i32(gid.x);
    let row = i32(gid.y);
    if (col < 3 || col >= P.w - 3 || row < 3 || row >= P.h - 3) {
        return;
    }
    let w1 = P.w;
    let w2 = 2 * P.w;
    let w3 = 3 * P.w;
    let idx = row * P.w + col;
    vp_diff[idx] = sqrf(
        (cfa[idx - w3] - cfa[idx - w1] - cfa[idx + w1] + cfa[idx + w3])
            - 3.0 * (cfa[idx - w2] + cfa[idx + w2])
            + 6.0 * cfa[idx]
    );
    hq_diff[idx] = sqrf(
        (cfa[idx - 3] - cfa[idx - 1] - cfa[idx + 1] + cfa[idx + 3])
            - 3.0 * (cfa[idx - 2] + cfa[idx + 2])
            + 6.0 * cfa[idx]
    );
}

// rcd.c:209-218 — vertical/horizontal local discrimination.
@compute @workgroup_size(16, 16)
fn rcd_step_1_2(@builtin(global_invocation_id) gid: vec3<u32>) {
    let col = i32(gid.x);
    let row = i32(gid.y);
    if (col < 4 || col >= P.w - 4 || row < 4 || row >= P.h - 4) {
        return;
    }
    let idx = row * P.w + col;
    let v_stat = max(EPSSQ, vp_diff[idx - P.w] + vp_diff[idx] + vp_diff[idx + P.w]);
    let h_stat = max(EPSSQ, hq_diff[idx - 1] + hq_diff[idx] + hq_diff[idx + 1]);
    vh_dir[idx] = v_stat / (v_stat + h_stat);
}

// rcd.c:222-231 — low pass over the raw CFA samples, at red/blue positions
// only, packed at half width.
@compute @workgroup_size(16, 16)
fn rcd_step_2_1(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = 2 + i32(gid.y);
    if (row >= P.h - 2) {
        return;
    }
    let col = 2 + (fc(row, 0) & 1) + 2 * i32(gid.x);
    if (col >= P.w - 2) {
        return;
    }
    let idx = row * P.w + col;
    let w1 = P.w;
    pq_dir[half_idx(row, col)] = cfa[idx]
        + 0.5 * (cfa[idx - w1] + cfa[idx + w1] + cfa[idx - 1] + cfa[idx + 1])
        + 0.25 * (cfa[idx - w1 - 1] + cfa[idx - w1 + 1] + cfa[idx + w1 - 1] + cfa[idx + w1 + 1]);
}

// rcd.c:234-265 — green at red/blue positions.
@compute @workgroup_size(16, 16)
fn rcd_step_3_1(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = 4 + i32(gid.y);
    if (row >= P.h - 4) {
        return;
    }
    let col = 4 + (fc(row, 0) & 1) + 2 * i32(gid.x);
    if (col >= P.w - 4) {
        return;
    }
    let w1 = P.w;
    let w2 = 2 * P.w;
    let w3 = 3 * P.w;
    let w4 = 4 * P.w;
    let idx = row * P.w + col;
    let lpindx = half_idx(row, col);
    // Two rows in the half-width plane.
    let hw2 = 2 * ((P.w + 1) / 2);
    let cfai = cfa[idx];

    let n_grad = EPS + abs(cfa[idx - w1] - cfa[idx + w1]) + abs(cfai - cfa[idx - w2])
        + abs(cfa[idx - w1] - cfa[idx - w3]) + abs(cfa[idx - w2] - cfa[idx - w4]);
    let s_grad = EPS + abs(cfa[idx + w1] - cfa[idx - w1]) + abs(cfai - cfa[idx + w2])
        + abs(cfa[idx + w1] - cfa[idx + w3]) + abs(cfa[idx + w2] - cfa[idx + w4]);
    let w_grad = EPS + abs(cfa[idx - 1] - cfa[idx + 1]) + abs(cfai - cfa[idx - 2])
        + abs(cfa[idx - 1] - cfa[idx - 3]) + abs(cfa[idx - 2] - cfa[idx - 4]);
    let e_grad = EPS + abs(cfa[idx + 1] - cfa[idx - 1]) + abs(cfai - cfa[idx + 2])
        + abs(cfa[idx + 1] - cfa[idx + 3]) + abs(cfa[idx + 2] - cfa[idx + 4]);

    // The vertical step is the same-colour sample two rows away, which is what
    // the ratio correction needs.
    let lpfi = pq_dir[lpindx];
    let n_est = cfa[idx - w1] * (lpfi + lpfi) / (EPS + lpfi + pq_dir[lpindx - hw2]);
    let s_est = cfa[idx + w1] * (lpfi + lpfi) / (EPS + lpfi + pq_dir[lpindx + hw2]);
    let w_est = cfa[idx - 1] * (lpfi + lpfi) / (EPS + lpfi + pq_dir[lpindx - 1]);
    let e_est = cfa[idx + 1] * (lpfi + lpfi) / (EPS + lpfi + pq_dir[lpindx + 1]);

    let v_est = (s_grad * n_est + n_grad * s_est) / (n_grad + s_grad);
    let h_est = (w_grad * e_est + e_grad * w_est) / (e_grad + w_grad);

    let vh_c = vh_dir[idx];
    let vh_n = 0.25 * (vh_dir[idx - w1 - 1] + vh_dir[idx - w1 + 1]
        + vh_dir[idx + w1 - 1] + vh_dir[idx + w1 + 1]);
    let vh_disc = select(vh_c, vh_n, abs(0.5 - vh_c) < abs(0.5 - vh_n));
    rgb1[idx] = interpolatef(vh_disc, h_est, v_est);
}

// rcd.c:270-277 — squared P/Q diagonal high pass.
@compute @workgroup_size(16, 16)
fn rcd_step_4_0(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = 3 + i32(gid.y);
    if (row >= P.h - 3) {
        return;
    }
    let col = 3 + 2 * i32(gid.x);
    if (col >= P.w - 3) {
        return;
    }
    let w1 = P.w;
    let w2 = 2 * P.w;
    let w3 = 3 * P.w;
    let idx = row * P.w + col;
    let idx2 = half_idx(row, col);
    vp_diff[idx2] = sqrf(
        (cfa[idx - w3 - 3] - cfa[idx - w1 - 1] - cfa[idx + w1 + 1] + cfa[idx + w3 + 3])
            - 3.0 * (cfa[idx - w2 - 2] + cfa[idx + w2 + 2])
            + 6.0 * cfa[idx]
    );
    hq_diff[idx2] = sqrf(
        (cfa[idx - w3 + 3] - cfa[idx - w1 + 1] - cfa[idx + w1 - 1] + cfa[idx + w3 - 3])
            - 3.0 * (cfa[idx - w2 + 2] + cfa[idx + w2 - 2])
            + 6.0 * cfa[idx]
    );
}

// rcd.c:279-287 — P/Q diagonal discrimination, overwriting the low pass.
@compute @workgroup_size(16, 16)
fn rcd_step_4_1(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = 4 + i32(gid.y);
    if (row >= P.h - 4) {
        return;
    }
    let col = 4 + (fc(row, 0) & 1) + 2 * i32(gid.x);
    if (col >= P.w - 4) {
        return;
    }
    let idx2 = half_idx(row, col);
    let idx3 = half_idx(row - 1, col - 1);
    let idx4 = half_idx(row + 1, col - 1);
    let p_stat = max(EPSSQ, vp_diff[idx3] + vp_diff[idx2] + vp_diff[idx4 + 1]);
    let q_stat = max(EPSSQ, hq_diff[idx3 + 1] + hq_diff[idx2] + hq_diff[idx4]);
    pq_dir[idx2] = p_stat / (p_stat + q_stat);
}

// rcd.c:290-319 — red/blue at blue/red positions.
@compute @workgroup_size(16, 16)
fn rcd_step_4_2(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = 4 + i32(gid.y);
    if (row >= P.h - 4) {
        return;
    }
    let start = 4 + (fc(row, 0) & 1);
    let col = start + 2 * i32(gid.x);
    if (col >= P.w - 4) {
        return;
    }
    let c = 2 - fc(row, start);
    let w1 = P.w;
    let w2 = 2 * P.w;
    let w3 = 3 * P.w;
    let idx = row * P.w + col;
    let pqindx = half_idx(row, col);
    let pqindx2 = half_idx(row - 1, col - 1);
    let pqindx3 = half_idx(row + 1, col - 1);

    let pq_c = pq_dir[pqindx];
    let pq_n = 0.25 * (pq_dir[pqindx2] + pq_dir[pqindx2 + 1]
        + pq_dir[pqindx3] + pq_dir[pqindx3 + 1]);
    let pq_disc = select(pq_c, pq_n, abs(0.5 - pq_c) < abs(0.5 - pq_n));

    let g = rgb1[idx];
    let nw = read_rb(c, idx - w1 - 1);
    let ne = read_rb(c, idx - w1 + 1);
    let sw = read_rb(c, idx + w1 - 1);
    let se = read_rb(c, idx + w1 + 1);

    let nw_grad = EPS + abs(nw - se) + abs(nw - read_rb(c, idx - w3 - 3))
        + abs(g - rgb1[idx - w2 - 2]);
    let ne_grad = EPS + abs(ne - sw) + abs(ne - read_rb(c, idx - w3 + 3))
        + abs(g - rgb1[idx - w2 + 2]);
    let sw_grad = EPS + abs(ne - sw) + abs(sw - read_rb(c, idx + w3 - 3))
        + abs(g - rgb1[idx + w2 - 2]);
    let se_grad = EPS + abs(nw - se) + abs(se - read_rb(c, idx + w3 + 3))
        + abs(g - rgb1[idx + w2 + 2]);

    let nw_est = nw - rgb1[idx - w1 - 1];
    let ne_est = ne - rgb1[idx - w1 + 1];
    let sw_est = sw - rgb1[idx + w1 - 1];
    let se_est = se - rgb1[idx + w1 + 1];

    let p_est = (nw_grad * se_est + se_grad * nw_est) / (nw_grad + se_grad);
    let q_est = (ne_grad * sw_est + sw_grad * ne_est) / (ne_grad + sw_grad);

    write_rgb(c, idx, g + interpolatef(pq_disc, q_est, p_est));
}

// rcd.c:322-366 — red/blue at green positions.
@compute @workgroup_size(16, 16)
fn rcd_step_4_3(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = 4 + i32(gid.y);
    if (row >= P.h - 4) {
        return;
    }
    let col = 4 + (fc(row, 1) & 1) + 2 * i32(gid.x);
    if (col >= P.w - 4) {
        return;
    }
    let w1 = P.w;
    let w2 = 2 * P.w;
    let w3 = 3 * P.w;
    let idx = row * P.w + col;

    let vh_c = vh_dir[idx];
    let vh_n = 0.25 * (vh_dir[idx - w1 - 1] + vh_dir[idx - w1 + 1]
        + vh_dir[idx + w1 - 1] + vh_dir[idx + w1 + 1]);
    let vh_disc = select(vh_c, vh_n, abs(0.5 - vh_c) < abs(0.5 - vh_n));

    let g = rgb1[idx];
    let n1 = EPS + abs(g - rgb1[idx - w2]);
    let s1 = EPS + abs(g - rgb1[idx + w2]);
    let w1v = EPS + abs(g - rgb1[idx - 2]);
    let e1 = EPS + abs(g - rgb1[idx + 2]);

    let g_north = rgb1[idx - w1];
    let g_south = rgb1[idx + w1];
    let g_west = rgb1[idx - 1];
    let g_east = rgb1[idx + 1];

    for (var c = 0; c <= 2; c = c + 2) {
        let north = read_rb(c, idx - w1);
        let south = read_rb(c, idx + w1);
        let west = read_rb(c, idx - 1);
        let east = read_rb(c, idx + 1);
        let sn_abs = abs(north - south);
        let ew_abs = abs(west - east);

        let n_grad = n1 + sn_abs + abs(north - read_rb(c, idx - w3));
        let s_grad = s1 + sn_abs + abs(south - read_rb(c, idx + w3));
        let w_grad = w1v + ew_abs + abs(west - read_rb(c, idx - 3));
        let e_grad = e1 + ew_abs + abs(east - read_rb(c, idx + 3));

        let n_est = north - g_north;
        let s_est = south - g_south;
        let w_est = west - g_west;
        let e_est = east - g_east;

        let v_est = (n_grad * s_est + s_grad * n_est) / (n_grad + s_grad);
        let h_est = (e_grad * w_est + w_grad * e_est) / (e_grad + w_grad);

        write_rgb(c, idx, g + interpolatef(vh_disc, h_est, v_est));
    }
}

// rcd.c:368-382 — the valid interior only; the PPG ring keeps the rest.
@compute @workgroup_size(16, 16)
fn rcd_write_output(@builtin(global_invocation_id) gid: vec3<u32>) {
    let col = i32(gid.x);
    let row = i32(gid.y);
    let m = P.write_margin;
    let frame_row = P.y0 + row;
    if (col < m || col >= P.w - m || frame_row < m || frame_row >= P.frame_h - m
        || frame_row < P.write_lo || frame_row >= P.write_hi) {
        return;
    }
    let idx = row * P.w + col;
    rgba[frame_row * P.w + col] = vec4<f32>(
        max(rgb0[idx], 0.0) / P.wb0,
        max(rgb1[idx], 0.0) / P.wb1,
        max(rgb2[idx], 0.0) / P.wb2,
        1.0
    );
}
