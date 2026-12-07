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

//! Bounded stream operations shared by the container demuxers.

use std::io::{self, BufRead, Read};

pub trait ReadExt: Read {
    fn read_exact_len(&mut self, output: &mut Vec<u8>, length: usize) -> io::Result<()> {
        let before = output.len();
        self.take(length as u64).read_to_end(output)?;
        if output.len() - before != length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }
}
impl<R: Read + ?Sized> ReadExt for R {}

pub trait BufReadExt: BufRead {
    fn is_eof(&mut self) -> io::Result<bool> {
        self.fill_buf().map(|bytes| bytes.is_empty())
    }

    fn discard_exact(&mut self, mut length: usize) -> io::Result<()> {
        while length > 0 {
            let available = self.fill_buf()?.len().min(length);
            if available == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.consume(available);
            length -= available;
        }
        Ok(())
    }
}
impl<R: BufRead + ?Sized> BufReadExt for R {}

pub fn read64(reader: &mut impl Read) -> io::Result<u64> {
    let mut bytes = [0; 8];
    reader.read_exact(&mut bytes)?;
    Ok(u64::from_be_bytes(bytes))
}
