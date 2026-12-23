//! Reads and edits Word, Excel and PowerPoint files in place.
//!
//! Nothing here touches the network, the clock or a database. Give it the bytes of a file and an
//! edit, and it gives back the bytes of the edited file with everything else as it was.

pub mod chart;
pub mod checks;
pub mod color;
pub mod docx;
mod error;
pub mod figures;
mod file;
pub mod ops;
pub mod package;
pub mod pptx;
pub mod redline;
pub mod refs;
pub mod xlsx;
pub mod xml;

pub use error::{Error, Result};
pub use file::{File, blank, diff, prepare};
pub use package::{Kind, Package};

pub fn base64_encode(data: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |a, b| (a << 8) | *b as u32) << (8 * (3 - c.len()));
        (0..4).for_each(|k| out.push(if k <= c.len() { SET[(n >> (18 - 6 * k)) as usize & 63] as char } else { '=' }));
    }
    out
}

/// Standard base64, with or without padding. Returns nothing for anything else.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}
