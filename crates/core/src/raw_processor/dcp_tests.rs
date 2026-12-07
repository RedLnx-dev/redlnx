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

use super::*;

/// 9 SRATIONAL values (num/den, both i32 LE, den fixed at 1000) = 72 bytes.
fn matrix_data(values: &[f32; 9]) -> Vec<u8> {
    let mut out = Vec::with_capacity(72);
    for &v in values {
        let num = (v * 1000.0).round() as i32;
        out.extend_from_slice(&num.to_le_bytes());
        out.extend_from_slice(&1000i32.to_le_bytes());
    }
    out
}

/// Minimal little-endian DCP: "II" + magic + IFD0 offset, the matrix data
/// at offset 8, then IFD0 declaring `declared_entries` entries but writing
/// exactly ONE real ForwardMatrix2 entry and nothing after it. Passing
/// `declared_entries > 1` makes entry #2 fall past EOF (truncation).
fn build_dcp(values: &[f32; 9], magic: u16, declared_entries: u16) -> Vec<u8> {
    let data_off: u32 = 8;
    let matrix = matrix_data(values); // occupies bytes 8..80
    let ifd0_off: u32 = 8 + 72; // 80

    let mut buf = Vec::new();
    buf.extend_from_slice(b"II"); // 0..2  byte order
    buf.extend_from_slice(&magic.to_le_bytes()); // 2..4  magic
    buf.extend_from_slice(&ifd0_off.to_le_bytes()); // 4..8  IFD0 offset
    buf.extend_from_slice(&matrix); // 8..80 matrix data
    debug_assert_eq!(buf.len() as u32, ifd0_off);

    buf.extend_from_slice(&declared_entries.to_le_bytes()); // IFD0 entry count
    buf.extend_from_slice(&TAG_FORWARD_MATRIX_2.to_le_bytes());
    buf.extend_from_slice(&TYPE_SRATIONAL.to_le_bytes());
    buf.extend_from_slice(&9u32.to_le_bytes());
    buf.extend_from_slice(&data_off.to_le_bytes());
    buf
}

/// Minimal DCP carrying the identity tags: NUL-terminated values from offset
/// 8 on, IFD0 right after them, tags in ascending order as TIFF stores them.
fn build_named_dcp(camera: &str, profile_name: Option<&str>) -> Vec<u8> {
    let mut values = Vec::new();
    let mut entries: Vec<(u16, u32, u32)> = Vec::new();
    for (tag, text) in [
        (TAG_UNIQUE_CAMERA_MODEL, Some(camera)),
        (TAG_PROFILE_NAME, profile_name),
    ] {
        let Some(text) = text else { continue };
        let offset = 8 + values.len() as u32;
        values.extend_from_slice(text.as_bytes());
        values.push(0);
        entries.push((tag, text.len() as u32 + 1, offset));
    }
    let ifd0_off = 8 + values.len() as u32;

    let mut buf = Vec::new();
    buf.extend_from_slice(b"II");
    buf.extend_from_slice(&MAGIC_DCP.to_le_bytes());
    buf.extend_from_slice(&ifd0_off.to_le_bytes());
    buf.extend_from_slice(&values);
    buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, count, offset) in entries {
        buf.extend_from_slice(&tag.to_le_bytes());
        buf.extend_from_slice(&TYPE_ASCII.to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
        buf.extend_from_slice(&offset.to_le_bytes());
    }
    buf
}

fn expected(values: &[f32; 9]) -> [[f32; 4]; 3] {
    let mut m = [[0.0f32; 4]; 3];
    for (k, &v) in values.iter().enumerate() {
        m[k / 3][k % 3] = v;
    }
    m
}

fn assert_matrix_eq(parsed: &[[f32; 4]; 3], exp: &[[f32; 4]; 3]) {
    for (pr, er) in parsed.iter().zip(exp.iter()) {
        for (p, e) in pr.iter().zip(er.iter()) {
            assert!((p - e).abs() < 1e-4, "got {p}, want {e}");
        }
    }
}

#[test]
fn truncated_dcp_preserves_already_read_forward_matrix() {
    // declared_entries = 2 but only one entry is written, so entry #2
    // (offset ifd0+2+12) is past EOF: the parse must keep the matrix, not
    // return None.
    let values = [0.5, 0.25, 0.125, 0.1, 0.2, 0.4, 0.3, 0.6, 0.9];
    let buf = build_dcp(&values, MAGIC_DCP, 2);
    let parsed = parse_dcp_cam_to_xyz(&buf).expect("matrix must survive truncation");
    assert_matrix_eq(&parsed, &expected(&values));
}

/// These failures are silent in the app: a terminator kept or a name invented
/// shows only as a wrong dropdown section, and a `ProfileName` read as absent
/// demotes a camera-matched import below the internal preset it outranks.
#[test]
fn the_identity_tags_read_back_without_their_terminators() {
    let identity = parse_dcp_identity(&build_named_dcp(
        "Fujifilm X-H2",
        Some("Camera CLASSIC Neg"),
    ));
    assert_eq!(identity.camera.as_deref(), Some("Fujifilm X-H2"));
    assert_eq!(identity.profile_name.as_deref(), Some("Camera CLASSIC Neg"));

    // A profile that names only its body: the camera still resolves and the
    // rendering stays unknown.
    let camera_only = parse_dcp_identity(&build_named_dcp("NIKON Z 6", None));
    assert_eq!(camera_only.camera.as_deref(), Some("NIKON Z 6"));
    assert_eq!(camera_only.profile_name, None);

    assert_eq!(
        parse_dcp_identity(&build_dcp(&[0.5; 9], MAGIC_DCP, 1)),
        DcpIdentity::default()
    );
}
