//! Reads the two archive kinds `scripts/release/package.py` writes: a zip
//! with deflated members (Windows) and a gzipped tar (Linux). Only what
//! those hold is supported; the archive's SHA-256 was checked before.
use crate::Error;
use flate2::read::{DeflateDecoder, GzDecoder};
use std::io::Read;

/// Largest file or tar read from an archive.
const MAX: u64 = 512 * 1024 * 1024;

const BAD_ZIP: Error = Error::BadAnswer("zip");
const BAD_TAR: Error = Error::BadAnswer("tar.gz");

/// The files of an archive as `(path in it, bytes)`.
pub(crate) fn files(name: &str, data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, Error> {
    if name.ends_with(".zip") {
        zip(data)
    } else {
        tar_gz(data)
    }
}

fn slice(data: &[u8], start: usize, len: usize) -> Option<&[u8]> {
    data.get(start..start.checked_add(len)?)
}

fn number(data: &[u8], start: usize, len: usize) -> Option<usize> {
    let bytes = slice(data, start, len)?;
    Some(
        bytes
            .iter()
            .rev()
            .fold(0usize, |n, b| (n << 8) | usize::from(*b)),
    )
}

fn zip(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, Error> {
    // The end record is the last one with its signature (22 bytes, plus a
    // comment our archives do not have but the format allows).
    let end = data
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or(BAD_ZIP)?;
    let count = number(data, end + 10, 2).ok_or(BAD_ZIP)?;
    let mut at = number(data, end + 16, 4).ok_or(BAD_ZIP)?;
    let mut out = Vec::new();
    for _ in 0..count {
        if slice(data, at, 4) != Some(b"PK\x01\x02") {
            return Err(BAD_ZIP);
        }
        let field = |offset, len| number(data, at + offset, len).ok_or(BAD_ZIP);
        let method = field(10, 2)?;
        let packed = field(20, 4)?;
        let size = field(24, 4)? as u64;
        let name_len = field(28, 2)?;
        let extra = field(30, 2)?;
        let comment = field(32, 2)?;
        let local = field(42, 4)?;
        let name = slice(data, at + 46, name_len)
            .and_then(|n| std::str::from_utf8(n).ok())
            .ok_or(BAD_ZIP)?
            .to_string();
        at += 46 + name_len + extra + comment;
        if name.ends_with('/') {
            continue;
        }
        if slice(data, local, 4) != Some(b"PK\x03\x04") || size > MAX {
            return Err(BAD_ZIP);
        }
        let skip = number(data, local + 26, 2).ok_or(BAD_ZIP)?
            + number(data, local + 28, 2).ok_or(BAD_ZIP)?;
        let body = slice(data, local + 30 + skip, packed).ok_or(BAD_ZIP)?;
        let mut bytes = Vec::new();
        match method {
            0 => bytes.extend_from_slice(body),
            8 => {
                DeflateDecoder::new(body)
                    .take(size + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| BAD_ZIP)?;
            }
            _ => return Err(BAD_ZIP),
        }
        if bytes.len() as u64 != size {
            return Err(BAD_ZIP);
        }
        out.push((name, bytes));
    }
    Ok(out)
}

fn tar_gz(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let mut tar = Vec::new();
    GzDecoder::new(data)
        .take(MAX + 1)
        .read_to_end(&mut tar)
        .map_err(|_| BAD_TAR)?;
    if tar.len() as u64 > MAX {
        return Err(BAD_TAR);
    }
    let text = |bytes: &[u8]| -> Option<String> {
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        std::str::from_utf8(&bytes[..end]).ok().map(str::to_string)
    };
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(header) = slice(&tar, at, 512) {
        if header.iter().all(|b| *b == 0) {
            break;
        }
        let name = text(&header[..100]).ok_or(BAD_TAR)?;
        let prefix = text(&header[345..500]).ok_or(BAD_TAR)?;
        let size = text(&header[124..136])
            .and_then(|octal| usize::from_str_radix(octal.trim(), 8).ok())
            .ok_or(BAD_TAR)?;
        let body = slice(&tar, at + 512, size).ok_or(BAD_TAR)?;
        // '0' (or NUL) is a file; folders and extended headers are skipped.
        if matches!(header[156], b'0' | 0) {
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            out.push((path, body.to_vec()));
        }
        at += 512 + size.div_ceil(512) * 512;
    }
    if out.is_empty() {
        return Err(BAD_TAR);
    }
    Ok(out)
}
