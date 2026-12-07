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
// `.cube` serialisation (read + write). Free-form float text,
// red axis fastest. f32 values are written with Rust's default `Display`, the
// shortest decimal that round-trips to the same bits, so write -> read is
// lossless.

use std::io::{BufRead, Write};

use super::{Lut3D, LutEncoding, LutError};

/// Serialise `lut` to `.cube` text on `w` (TITLE, LUT_3D_SIZE, DOMAIN_MIN/MAX,
/// then `size^3` data lines, red fastest).
pub fn write_cube<W: Write>(lut: &Lut3D, w: &mut W) -> Result<(), LutError> {
    if let Some(title) = &lut.title {
        // `.cube` TITLE is a quoted string; neutralise embedded quotes.
        writeln!(w, "TITLE \"{}\"", title.replace('"', "'"))?;
    }
    writeln!(w, "LUT_3D_SIZE {}", lut.size)?;
    writeln!(
        w,
        "DOMAIN_MIN {} {} {}",
        lut.domain_min[0], lut.domain_min[1], lut.domain_min[2]
    )?;
    writeln!(
        w,
        "DOMAIN_MAX {} {} {}",
        lut.domain_max[0], lut.domain_max[1], lut.domain_max[2]
    )?;
    for px in &lut.data {
        writeln!(w, "{} {} {}", px[0], px[1], px[2])?;
    }
    Ok(())
}

/// Convenience: serialise `lut` to an owned `String`.
pub fn to_cube_string(lut: &Lut3D) -> String {
    let mut buf = Vec::new();
    write_cube(lut, &mut buf).expect("writing .cube to a Vec is infallible");
    String::from_utf8(buf).expect("the cube writer emits ASCII only")
}

/// Parse `.cube` text from `r`. Comments (`#`), blank lines, and surrounding
/// whitespace are ignored. Only 3D cubes are supported (a `LUT_1D_SIZE`
/// header is rejected).
pub fn read_cube<R: BufRead>(r: R) -> Result<Lut3D, LutError> {
    let mut size: Option<usize> = None;
    let mut title: Option<String> = None;
    let mut domain_min = [0.0_f32; 3];
    let mut domain_max = [1.0_f32; 3];
    let mut data: Vec<[f32; 3]> = Vec::new();

    for line in r.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut tokens = trimmed.split_whitespace();
        // Safe: a non-empty trimmed line yields at least one token.
        let kw = tokens.next().unwrap_or("");
        match kw {
            "TITLE" => {
                let rest = trimmed[kw.len()..].trim();
                title = Some(rest.trim_matches('"').to_string());
            }
            "LUT_3D_SIZE" => {
                let n = parse_usize(tokens.next())?;
                if !(2..=256).contains(&n) {
                    return Err(LutError::Size(n));
                }
                size = Some(n);
                data.reserve(n * n * n);
            }
            "LUT_1D_SIZE" => {
                return Err(LutError::Parse("1D .cube LUTs are not supported".into()));
            }
            "DOMAIN_MIN" => domain_min = parse_triplet(&mut tokens)?,
            "DOMAIN_MAX" => domain_max = parse_triplet(&mut tokens)?,
            "LUT_3D_INPUT_RANGE" => {
                // Some encoders use this instead of DOMAIN_MIN/MAX.
                let lo = parse_f32(tokens.next())?;
                let hi = parse_f32(tokens.next())?;
                domain_min = [lo; 3];
                domain_max = [hi; 3];
            }
            _ => {
                // Data line: `kw` is the first float, two more follow.
                let rv = kw
                    .parse::<f32>()
                    .map_err(|_| LutError::Parse(format!("unexpected token '{kw}'")))?;
                let gv = parse_f32(tokens.next())?;
                let bv = parse_f32(tokens.next())?;
                data.push([rv, gv, bv]);
            }
        }
    }

    let size = size.ok_or_else(|| LutError::Parse("missing LUT_3D_SIZE".into()))?;
    let expected = size * size * size;
    if data.len() != expected {
        return Err(LutError::SampleCount {
            expected,
            got: data.len(),
        });
    }
    Ok(Lut3D {
        size,
        domain_min,
        domain_max,
        title,
        data,
        encoding: LutEncoding::Linear,
    })
}

/// Convenience: parse from a `&str`.
pub fn from_cube_str(s: &str) -> Result<Lut3D, LutError> {
    read_cube(s.as_bytes())
}

fn parse_usize(tok: Option<&str>) -> Result<usize, LutError> {
    tok.and_then(|t| t.parse::<usize>().ok())
        .ok_or_else(|| LutError::Parse("expected integer".into()))
}

fn parse_f32(tok: Option<&str>) -> Result<f32, LutError> {
    tok.and_then(|t| t.parse::<f32>().ok())
        .ok_or_else(|| LutError::Parse("expected float".into()))
}

fn parse_triplet<'a>(tokens: &mut impl Iterator<Item = &'a str>) -> Result<[f32; 3], LutError> {
    Ok([
        parse_f32(tokens.next())?,
        parse_f32(tokens.next())?,
        parse_f32(tokens.next())?,
    ])
}

#[cfg(test)]
#[path = "cube_tests.rs"]
mod tests;
