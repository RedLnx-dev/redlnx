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
use std::io::Read;
use std::path::Path;
use std::process::Command;

fn exiftool_fields(path: &Path) -> Vec<String> {
    let output = Command::new("exiftool")
        .args([
            "-T",
            "-n",
            "-EXIF:Make",
            "-EXIF:Model",
            "-EXIF:LensModel",
            "-EXIF:FocalLength",
            "-EXIF:FNumber",
            "-EXIF:ExposureTime",
            "-EXIF:ISO",
            "-EXIF:DateTimeOriginal",
            "-EXIF:ExposureCompensation",
            "-EXIF:Flash",
            "-EXIF:MeteringMode",
            "-EXIF:WhiteBalance",
            "-EXIF:Orientation",
            "-WB_GRBLevels",
        ])
        .arg(path)
        .output()
        .expect("run ExifTool metadata golden");
    assert!(
        output.status.success(),
        "ExifTool metadata failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    let line = String::from_utf8(output.stdout)
        .expect("ExifTool metadata UTF-8")
        .trim_end_matches(['\r', '\n'])
        .to_string();
    let fields: Vec<String> = line.split('\t').map(str::to_string).collect();
    assert_eq!(
        fields.len(),
        14,
        "ExifTool field count for {}",
        path.display()
    );
    fields
}

fn exiftool_preview(path: &Path) -> Vec<u8> {
    let output = Command::new("exiftool")
        .args(["-b", "-PreviewImage"])
        .arg(path)
        .output()
        .expect("run ExifTool preview golden");
    assert!(
        output.status.success(),
        "ExifTool preview failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn required<'a>(fields: &'a [String], index: usize, name: &str, path: &Path) -> &'a str {
    let value = fields[index].as_str();
    assert_ne!(value, "-", "ExifTool {name} missing for {}", path.display());
    value
}

fn parse_f32(fields: &[String], index: usize, name: &str, path: &Path) -> f32 {
    required(fields, index, name, path)
        .parse()
        .unwrap_or_else(|_| panic!("invalid ExifTool {name} for {}", path.display()))
}

fn assert_close(actual: f32, expected: f32, name: &str, path: &Path) {
    assert!(
        (actual - expected).abs() <= 1.0e-4,
        "{name} mismatch for {}: RedLnx={actual} ExifTool={expected}",
        path.display()
    );
}

#[test]
#[ignore = "requires REDLNX_RAF_GOLDEN_PATHS and ExifTool"]
fn raf_exiftool_golden() {
    let paths = std::env::var_os("REDLNX_RAF_GOLDEN_PATHS")
        .map(|value| std::env::split_paths(&value).collect::<Vec<_>>())
        .filter(|paths| !paths.is_empty())
        .expect("REDLNX_RAF_GOLDEN_PATHS must contain canonical RAF paths");

    for path in &paths {
        let mut header = [0u8; 92];
        std::fs::File::open(path)
            .expect("open RAF golden")
            .read_exact(&mut header)
            .expect("read RAF golden header");
        assert_eq!(&header[..15], b"FUJIFILMCCD-RAW");
        let preview_offset = u64::from(u32::from_be_bytes(header[84..88].try_into().unwrap()));
        let preview_len = u64::from(u32::from_be_bytes(header[88..92].try_into().unwrap()));
        let file_len = std::fs::metadata(path).expect("RAF golden metadata").len();
        assert!(
            preview_offset
                .checked_add(preview_len)
                .is_some_and(|end| end <= file_len),
            "preview bounds mismatch for {}",
            path.display()
        );

        let packet = read_embedded_preview_packet(path).expect("RedLnx RAF packet");
        let parsed_wb = read_raf_wb(path)
            .unwrap_or_else(|error| panic!("RAF WB parse failed for {}: {error}", path.display()));
        let packet_wb = packet.raf_wb.expect("same-session RAF WB");
        for index in 0..3 {
            assert_close(packet_wb[index], parsed_wb[index], "packet RAF WB", path);
        }
        let packet_bytes = Arc::clone(&packet.jpeg_bytes);
        assert_eq!(packet_bytes.len() as u64, preview_len);
        assert_eq!(packet_bytes.as_ref(), exiftool_preview(path));

        let decoded = decode_embedded_preview_packet(packet, u16::MAX as u32);
        let metadata = decoded.bundle.expect("decode RAF golden preview").metadata;
        let fields = exiftool_fields(path);
        assert!(
            metadata
                .make
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case(required(&fields, 0, "Make", path)))
        );
        assert_eq!(
            metadata.model.as_deref(),
            Some(required(&fields, 1, "Model", path))
        );
        assert_eq!(
            metadata.lens.as_deref(),
            Some(required(&fields, 2, "LensModel", path))
        );
        assert_close(
            metadata.focal_length.expect("RedLnx focal length"),
            parse_f32(&fields, 3, "FocalLength", path),
            "focal length",
            path,
        );
        assert_close(
            metadata.aperture.expect("RedLnx aperture"),
            parse_f32(&fields, 4, "FNumber", path),
            "aperture",
            path,
        );
        assert_close(
            metadata.shutter_speed.expect("RedLnx exposure time"),
            parse_f32(&fields, 5, "ExposureTime", path),
            "exposure time",
            path,
        );
        assert_eq!(
            metadata.iso,
            Some(
                required(&fields, 6, "ISO", path)
                    .parse()
                    .expect("ExifTool ISO")
            )
        );
        assert_eq!(
            metadata.date_taken.as_deref(),
            Some(required(&fields, 7, "DateTimeOriginal", path))
        );
        assert_close(
            metadata
                .exposure_compensation
                .expect("RedLnx exposure compensation"),
            parse_f32(&fields, 8, "ExposureCompensation", path),
            "exposure compensation",
            path,
        );
        assert_eq!(
            metadata.flash,
            Some(required(&fields, 9, "Flash", path) != "0")
        );
        assert_eq!(
            metadata.metering_mode.as_deref(),
            Some(required(&fields, 10, "MeteringMode", path))
        );
        let expected_wb_mode = match required(&fields, 11, "WhiteBalance", path) {
            "0" => "Auto",
            "1" => "Manual",
            _ => "Unknown",
        };
        assert_eq!(metadata.white_balance.as_deref(), Some(expected_wb_mode));
        assert_eq!(
            metadata.orientation,
            Some(
                required(&fields, 12, "Orientation", path)
                    .parse()
                    .expect("ExifTool orientation")
            )
        );

        let wb_levels: Vec<f32> = required(&fields, 13, "WB_GRBLevels", path)
            .split_whitespace()
            .map(|value| value.parse().expect("ExifTool WB level"))
            .collect();
        assert_eq!(wb_levels.len(), 3, "ExifTool WB channel count");
        let expected_wb = [
            wb_levels[1] / wb_levels[0],
            1.0,
            wb_levels[2] / wb_levels[0],
        ];
        for (index, expected) in expected_wb.into_iter().enumerate() {
            assert_close(packet_wb[index], expected, "as-shot WB", path);
        }

        eprintln!(
            "RAF_GOLDEN file='{}' preview_offset={} preview_len={} orientation={} wb={:.6}/{:.6}/{:.6}",
            path.display(),
            preview_offset,
            preview_len,
            metadata.orientation.unwrap(),
            packet_wb[0],
            packet_wb[1],
            packet_wb[2],
        );
    }

    eprintln!("RAF_GOLDEN summary checked={} mismatches=0", paths.len());
}
