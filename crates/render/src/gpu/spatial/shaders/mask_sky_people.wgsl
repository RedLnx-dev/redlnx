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

// The Sky's edge against the people the hair matting drew within reach of
// it, at the photo's own size (`people`, sampled on the frame): on the
// matte's background side (hair strands, the halo the landscape model left
// round a head) the matte decides, the sky behind the person being the
// landscape model's a few pixels out (`behind`, the sky raster dilated past
// its halo); elsewhere the sky stays, less the person. The producer's rule
// for the coarse sky (`sky_without_people`), on the frame. Where the person
// stands on rocks or the sea `behind` is none: the rule drew sky along the
// person's edge there.

struct Params {
    fw: u32,
    fh: u32,
    // Words per row of the packed planes.
    pw: u32,
    // The least matte weight that is part of a person at the sky's edge.
    edge: f32,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> people: array<f32>;
@group(0) @binding(2) var<storage, read> packed_in: array<u32>;
@group(0) @binding(3) var<storage, read_write> packed_out: array<u32>;
@group(0) @binding(4) var<storage, read> behind: array<f32>;

// Two pixels a thread, packed.
@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    if x >= P.fw || id.y >= P.fh {
        return;
    }
    let sky = unpack2x16unorm(packed_in[id.y * P.pw + id.x]);
    var pair = sky;
    for (var k = 0u; k < 2u; k = k + 1u) {
        if x + k < P.fw {
            let i = id.y * P.fw + x + k;
            let p = clamp(people[i], 0.0, 1.0);
            let background = max(sky[k], clamp(behind[i], 0.0, 1.0));
            // From the matte's middle out to its edge the sky moves from the
            // landscape model's to the matte's: no step where p crosses 0.5.
            let t = clamp((0.5 - p) / max(0.5 - P.edge, 1e-6), 0.0, 1.0);
            let blend = mix(sky[k] * (1.0 - p), background * (1.0 - p), t * t * (3.0 - 2.0 * t));
            pair[k] = select(sky[k] * (1.0 - p), blend, p > P.edge && p < 0.5);
        }
    }
    packed_out[id.y * P.pw + id.x] = pack2x16unorm(pair);
}
