//! Exact bytes, exact newline bytes, and conservative same-directory saves.
//! Text is edited as UTF-8; files in UTF-16 (with a BOM) or a legacy code
//! page are decoded strictly on open and encoded back to the same encoding
//! on save (a character the encoding cannot hold refuses the save).
#[cfg(windows)]
use std::io::Seek;
use std::{
    fs::{self, File, Metadata},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    thread,
};

use guinea_core::{ContentSnapshot, Document, Fingerprint, TextEncoding};
mod platform;
pub mod recovery;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use thiserror::Error;
use xxhash_rust::xxh3::Xxh3;

const BOM: &[u8] = b"\xef\xbb\xbf";

#[derive(Debug, Error)]
pub enum FileError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("unsupported encoding: only strict UTF-8 (optionally BOM) can be edited")]
    Encoding,
    /// The bytes are not valid in the encoding the file was reopened with.
    #[error("the file is not valid {0}; reopen it with another encoding")]
    Malformed(&'static str),
    /// Saving would lose a character the file's encoding cannot hold.
    #[error("'{character}' cannot be stored in {encoding}; save with UTF-8 instead")]
    Unmappable {
        character: char,
        encoding: &'static str,
    },
    #[error("NUL/binary input is not supported; original file was not modified")]
    Binary,
    #[error("file changed outside GuineaNote; reload, save to a new path, or cancel")]
    Conflict,
    #[error("document or destination is read-only")]
    ReadOnly,
    #[error("symbolic links and non-regular files are refused; open the real file path")]
    SpecialFile,
    #[error(
        "file is {size} bytes; opening may consume substantially more RAM (limit {limit}); explicit confirmation required"
    )]
    LargeFile { size: u64, limit: u64 },
    #[error("destination already exists; open it in a tab before editing instead of overwriting")]
    DestinationExists,
    #[error("file changed while it was being read; retry opening")]
    UnstableRead,
    #[error("hard-linked targets cannot be replaced safely; use Save As")]
    HardLinks,
}

#[derive(Debug, Default)]
pub struct SaveReport {
    /// Replacement succeeded, but a post-commit durability operation failed.
    pub warning: Option<String>,
}

/// Resolve the parent, but not the final component: final symlinks must remain
/// visible to the safety checks. Parent directory must already exist.
pub fn absolute_path(path: &Path) -> Result<PathBuf, FileError> {
    let name = path.file_name().ok_or(FileError::SpecialFile)?;
    #[cfg(windows)]
    if name.to_string_lossy().contains(':') {
        return Err(FileError::SpecialFile);
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(parent.canonicalize()?.join(name))
}

fn metadata(path: &Path) -> Result<Option<Metadata>, FileError> {
    match fs::symlink_metadata(path) {
        Ok(m) if platform::special(&m) || !m.is_file() => Err(FileError::SpecialFile),
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Files up to this size are read whole and built on several threads, which
/// briefly needs the file's size again in memory (released once the document
/// is built); larger ones are streamed so the peak stays near the document's
/// own size. This caps the extra memory while opening at 128 MiB.
const IN_MEMORY_OPEN_BYTES: u64 = 128 * 1024 * 1024;

/// The fingerprint content hash: XXH3-128 of the exact file bytes. It runs at
/// several GB/s on every x86-64/ARM CPU, so open and save no longer depend on
/// SHA extensions (software SHA-256 is about 200 MB/s).
fn content_hash(bytes: &[u8]) -> [u8; 16] {
    xxhash_rust::xxh3::xxh3_128(bytes).to_be_bytes()
}

struct CheckedReader<R> {
    input: R,
    hasher: Xxh3,
    size: u64,
    nul: bool,
    /// UTF-16 bytes contain NULs; the decoded text is checked instead.
    allow_nul: bool,
}
impl<R: Read> Read for CheckedReader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(out)?;
        self.hasher.update(&out[..n]);
        self.size += n as u64;
        self.nul |= !self.allow_nul && out[..n].contains(&0);
        if self.nul {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "NUL input"));
        }
        Ok(n)
    }
}
fn same_metadata(a: &Metadata, b: &Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// The WHATWG codec for an on-disk encoding.
fn codec(encoding: TextEncoding) -> &'static encoding_rs::Encoding {
    use encoding_rs as e;
    match encoding {
        TextEncoding::Utf8 => e::UTF_8,
        TextEncoding::Utf16Le => e::UTF_16LE,
        TextEncoding::Utf16Be => e::UTF_16BE,
        TextEncoding::Windows1252 => e::WINDOWS_1252,
        TextEncoding::Windows1258 => e::WINDOWS_1258,
        TextEncoding::Windows1250 => e::WINDOWS_1250,
        TextEncoding::Windows1251 => e::WINDOWS_1251,
        TextEncoding::ShiftJis => e::SHIFT_JIS,
        TextEncoding::Gb18030 => e::GB18030,
        TextEncoding::Big5 => e::BIG5,
        TextEncoding::EucKr => e::EUC_KR,
    }
}

const UTF16_LE_BOM: &[u8] = b"\xff\xfe";
const UTF16_BE_BOM: &[u8] = b"\xfe\xff";

/// The encoding to decode with and how many leading BOM bytes to skip.
/// Without a choice, a UTF-16 BOM selects UTF-16 and anything else is tried
/// as UTF-8 first.
fn detect(prefix: &[u8], forced: Option<TextEncoding>) -> (TextEncoding, usize) {
    let encoding = forced.unwrap_or(if prefix.starts_with(UTF16_LE_BOM) {
        TextEncoding::Utf16Le
    } else if prefix.starts_with(UTF16_BE_BOM) {
        TextEncoding::Utf16Be
    } else {
        TextEncoding::Utf8
    });
    let skip = match encoding {
        TextEncoding::Utf16Le if prefix.starts_with(UTF16_LE_BOM) => 2,
        TextEncoding::Utf16Be if prefix.starts_with(UTF16_BE_BOM) => 2,
        _ => 0,
    };
    (encoding, skip)
}

/// Decodes `bytes` strictly: malformed input refuses the file and a decoded
/// NUL counts as binary input.
fn decode_all(bytes: &[u8], encoding: TextEncoding) -> Result<Document, FileError> {
    if !encoding.is_utf16() && bytes.contains(&0) {
        return Err(FileError::Binary);
    }
    let mut decoder = codec(encoding).new_decoder_without_bom_handling();
    let capacity = decoder
        .max_utf8_buffer_length_without_replacement(bytes.len())
        .ok_or(FileError::Encoding)?;
    let mut text = String::with_capacity(capacity);
    let (result, _) = decoder.decode_to_string_without_replacement(bytes, &mut text, true);
    if !matches!(result, encoding_rs::DecoderResult::InputEmpty) {
        return Err(FileError::Malformed(encoding.label()));
    }
    if text.contains('\0') {
        return Err(FileError::Binary);
    }
    Ok(Document::from_utf8_text(&text))
}

/// What reading a file produced.
struct Loaded {
    document: Document,
    size: u64,
    hash: [u8; 16],
    bom: bool,
    encoding: TextEncoding,
}

/// Reads the file whole, then checks and builds it: the hash and the NUL and
/// UTF-8 checks run over one buffer and the rope is built on several threads.
/// Invalid UTF-8 without a chosen encoding opens as Windows-1252 (every byte
/// decodes, and saving writes the same bytes back).
fn read_whole(
    file: &File,
    expected: u64,
    limit: u64,
    forced: Option<TextEncoding>,
) -> Result<Loaded, FileError> {
    let capacity = usize::try_from(expected.min(limit).saturating_add(1)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(capacity);
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    let size = bytes.len() as u64;
    if size > limit {
        return Err(FileError::LargeFile { size, limit });
    }
    let hash = content_hash(&bytes);
    let (encoding, skip) = detect(&bytes, forced);
    if encoding != TextEncoding::Utf8 {
        let document = decode_all(&bytes[skip..], encoding)?;
        return Ok(Loaded {
            document,
            size,
            hash,
            bom: false,
            encoding,
        });
    }
    if bytes.contains(&0) {
        return Err(FileError::Binary);
    }
    let bom = bytes.starts_with(BOM);
    match std::str::from_utf8(&bytes[if bom { BOM.len() } else { 0 }..]) {
        Ok(text) => Ok(Loaded {
            document: Document::from_utf8_text(text),
            size,
            hash,
            bom,
            encoding,
        }),
        Err(_) if forced.is_none() => Ok(Loaded {
            document: decode_all(&bytes, TextEncoding::Windows1252)?,
            size,
            hash,
            bom: false,
            encoding: TextEncoding::Windows1252,
        }),
        Err(_) => Err(FileError::Malformed(TextEncoding::Utf8.label())),
    }
}

/// Decodes a byte stream to UTF-8 for the streaming rope builder, strictly
/// (malformed input and decoded NULs are `InvalidData`).
struct DecodingReader<R> {
    input: R,
    decoder: encoding_rs::Decoder,
    buffer: Box<[u8]>,
    start: usize,
    end: usize,
    eof: bool,
    done: bool,
    out: Vec<u8>,
    out_start: usize,
    malformed: bool,
    nul: bool,
}
impl<R: Read> DecodingReader<R> {
    fn new(input: R, encoding: TextEncoding) -> Self {
        Self {
            input,
            decoder: codec(encoding).new_decoder_without_bom_handling(),
            buffer: vec![0; 64 * 1024].into_boxed_slice(),
            start: 0,
            end: 0,
            eof: false,
            done: false,
            out: Vec::new(),
            out_start: 0,
            malformed: false,
            nul: false,
        }
    }
}
impl<R: Read> Read for DecodingReader<R> {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.out_start < self.out.len() {
                let n = target.len().min(self.out.len() - self.out_start);
                target[..n].copy_from_slice(&self.out[self.out_start..self.out_start + n]);
                self.out_start += n;
                return Ok(n);
            }
            if self.done {
                return Ok(0);
            }
            if self.start == self.end && !self.eof {
                self.end = self.input.read(&mut self.buffer)?;
                self.start = 0;
                self.eof = self.end == 0;
            }
            self.out.resize(256 * 1024, 0);
            self.out_start = 0;
            let (result, read, written) = self.decoder.decode_to_utf8_without_replacement(
                &self.buffer[self.start..self.end],
                &mut self.out,
                self.eof,
            );
            self.start += read;
            self.out.truncate(written);
            match result {
                encoding_rs::DecoderResult::Malformed(..) => {
                    self.malformed = true;
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "malformed"));
                }
                encoding_rs::DecoderResult::InputEmpty if self.eof => self.done = true,
                _ => {}
            }
            if self.out.contains(&0) {
                self.nul = true;
                return Err(io::Error::new(io::ErrorKind::InvalidData, "NUL input"));
            }
        }
    }
}

/// Streams a very large file through the rope builder (peak memory stays
/// near the document's size), hashing as it reads.
fn read_streaming(
    file: &File,
    limit: u64,
    forced: Option<TextEncoding>,
) -> Result<Loaded, FileError> {
    let mut input = BufReader::with_capacity(64 * 1024, file.take(limit.saturating_add(1)));
    let prefix = input.fill_buf()?;
    let (encoding, skip) = detect(prefix, forced);
    if encoding != TextEncoding::Utf8 {
        return stream_decoded(input, limit, encoding, skip);
    }
    let bom = prefix.starts_with(BOM);
    let mut reader = CheckedReader {
        input,
        hasher: Xxh3::new(),
        size: 0,
        nul: false,
        allow_nul: false,
    };
    let result = if bom {
        let mut prefix = [0; 3];
        reader
            .read_exact(&mut prefix)
            .and_then(|()| Document::from_utf8_reader(&mut reader))
    } else {
        Document::from_utf8_reader(&mut reader)
    };
    let size = reader.size;
    if size > limit {
        return Err(FileError::LargeFile { size, limit });
    }
    if reader.nul {
        return Err(FileError::Binary);
    }
    let document = match result {
        Ok(document) => document,
        Err(e) if e.kind() == io::ErrorKind::InvalidData && forced.is_none() => {
            // Not UTF-8: read again from the start as Windows-1252.
            let mut file = file;
            io::Seek::seek(&mut file, io::SeekFrom::Start(0))?;
            let input = BufReader::with_capacity(64 * 1024, file.take(limit.saturating_add(1)));
            return stream_decoded(input, limit, TextEncoding::Windows1252, 0);
        }
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            return Err(FileError::Malformed(encoding.label()));
        }
        Err(e) => return Err(e.into()),
    };
    Ok(Loaded {
        document,
        size,
        hash: reader.hasher.digest128().to_be_bytes(),
        bom,
        encoding,
    })
}

/// Streams a file in another encoding through a strict decoder; `skip`
/// leading BOM bytes are hashed but not decoded.
fn stream_decoded(
    input: impl Read,
    limit: u64,
    encoding: TextEncoding,
    skip: usize,
) -> Result<Loaded, FileError> {
    let mut checked = CheckedReader {
        input,
        hasher: Xxh3::new(),
        size: 0,
        nul: false,
        allow_nul: encoding.is_utf16(),
    };
    let mut bom = [0; 2];
    checked.read_exact(&mut bom[..skip])?;
    let mut decoder = DecodingReader::new(checked, encoding);
    let result = Document::from_utf8_reader(&mut decoder);
    let (malformed, decoded_nul) = (decoder.malformed, decoder.nul);
    let checked = decoder.input;
    if checked.size > limit {
        return Err(FileError::LargeFile {
            size: checked.size,
            limit,
        });
    }
    if checked.nul || decoded_nul {
        return Err(FileError::Binary);
    }
    if malformed {
        return Err(FileError::Malformed(encoding.label()));
    }
    let document = result?;
    Ok(Loaded {
        document,
        size: checked.size,
        hash: checked.hasher.digest128().to_be_bytes(),
        bom: false,
        encoding,
    })
}

/// Digests of a file as it is on disk now, for file details (F9).
pub struct DiskDigests {
    pub sha256: [u8; 32],
    /// Whether the bytes still equal the fingerprint of the last open/save.
    pub matches_fingerprint: Option<bool>,
}

/// Reads `path` once and returns its SHA-256 and whether its content still
/// matches `fingerprint`. Runs on a worker; files over `limit` are skipped.
pub fn disk_digests(
    path: &Path,
    fingerprint: Option<&Fingerprint>,
    limit: u64,
) -> io::Result<Option<DiskDigests>> {
    let file = platform::open_file(path)?;
    if !file.metadata()?.is_file() || file.metadata()?.len() > limit {
        return Ok(None);
    }
    let mut input = BufReader::with_capacity(256 * 1024, file);
    let mut sha256 = Sha256::new();
    let mut xxh3 = Xxh3::new();
    let mut size = 0u64;
    loop {
        let chunk = input.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        sha256.update(chunk);
        xxh3.update(chunk);
        size += chunk.len() as u64;
        let n = chunk.len();
        input.consume(n);
    }
    Ok(Some(DiskDigests {
        sha256: sha256.finalize().into(),
        matches_fingerprint: fingerprint
            .map(|f| f.size == size && f.hash == xxh3.digest128().to_be_bytes()),
    }))
}

pub fn open(path: &Path, readonly: bool, limit: u64) -> Result<Document, FileError> {
    open_with(path, readonly, limit, None)
}

/// Opens `path` decoding it with `encoding`, or detecting it when `None`
/// (UTF-16 by its BOM, else UTF-8, else Windows-1252).
pub fn open_with(
    path: &Path,
    readonly: bool,
    limit: u64,
    encoding: Option<TextEncoding>,
) -> Result<Document, FileError> {
    let path = absolute_path(path)?;
    let Some(before) = metadata(&path)? else {
        let mut document = Document::default();
        document.path = Some(path);
        document.readonly = readonly;
        return Ok(document);
    };
    if before.len() > limit {
        return Err(FileError::LargeFile {
            size: before.len(),
            limit,
        });
    }
    let file = platform::open_file(&path)?;
    let opened = file.metadata()?;
    let identity = platform::identity(&file)?;
    if !same_metadata(&before, &opened) {
        return Err(FileError::UnstableRead);
    }
    let Loaded {
        mut document,
        size,
        hash,
        bom,
        encoding,
    } = if opened.len() <= IN_MEMORY_OPEN_BYTES {
        read_whole(&file, opened.len(), limit, encoding)?
    } else {
        read_streaming(&file, limit, encoding)?
    };
    let after = file.metadata()?;
    if !same_metadata(&opened, &after)
        || after.len() != size
        || !platform::same_object(&path, identity).unwrap_or(false)
    {
        return Err(FileError::UnstableRead);
    }
    document.path = Some(path);
    document.bom = bom;
    document.encoding = encoding;
    document.readonly = readonly || after.permissions().readonly();
    document.fingerprint = Some(Fingerprint {
        size,
        modified: after.modified().ok(),
        hash,
        identity: Some(identity),
    });
    document.mark_saved();
    Ok(document)
}

/// An existing destination whose identity, links and metadata match the
/// fingerprint; its content is checked separately ([`verify_content`]).
struct Destination {
    file: File,
    identity: [u64; 2],
    before: Metadata,
    expected: Fingerprint,
}

fn validate_destination(
    path: &Path,
    expected: Option<&Fingerprint>,
) -> Result<Option<File>, FileError> {
    let destination = open_destination(path, expected)?;
    if let Some(destination) = &destination {
        verify_content(path, destination)?;
    }
    Ok(destination.map(|d| d.file))
}

fn open_destination(
    path: &Path,
    expected: Option<&Fingerprint>,
) -> Result<Option<Destination>, FileError> {
    let current = metadata(path)?;
    match (current, expected) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(FileError::Conflict),
        (Some(_), None) => Err(FileError::DestinationExists),
        (Some(meta), Some(expected)) => {
            if meta.permissions().readonly() {
                return Err(FileError::ReadOnly);
            }
            let file = platform::open_file(path)?;
            let identity = platform::identity(&file)?;
            if expected.identity.is_some_and(|id| id != identity) {
                return Err(FileError::Conflict);
            }
            if platform::links(&file)? > 1 {
                return Err(FileError::HardLinks);
            }
            let before = file.metadata()?;
            if before.len() != expected.size || before.modified().ok() != expected.modified {
                return Err(FileError::Conflict);
            }
            Ok(Some(Destination {
                file,
                identity,
                before,
                expected: expected.clone(),
            }))
        }
    }
}

/// Reads the destination through its open handle and compares the bytes with
/// the fingerprint, then checks that nothing changed meanwhile.
fn verify_content(path: &Path, destination: &Destination) -> Result<(), FileError> {
    let Destination {
        file,
        identity,
        before,
        expected,
    } = destination;
    let mut input = file.take(expected.size.saturating_add(1));
    let mut digest = Xxh3::new();
    let mut chunk = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let n = input.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        digest.update(&chunk[..n]);
        size += n as u64;
    }
    let after = file.metadata()?;
    if !same_metadata(before, &after)
        || size != expected.size
        || digest.digest128().to_be_bytes() != expected.hash
        || !platform::same_object(path, *identity).unwrap_or(false)
    {
        return Err(FileError::Conflict);
    }
    Ok(())
}

/// Stream the text in `encoding` without a full String or output Vec, and
/// return the written size and content hash (computed in the same pass).
/// `bom` applies to UTF-8; UTF-16 always starts with its BOM.
pub fn write_content(
    snapshot: &ContentSnapshot,
    bom: bool,
    encoding: TextEncoding,
    out: &mut impl Write,
) -> Result<(u64, [u8; 16]), FileError> {
    let mut digest = Xxh3::new();
    let mut size = 0u64;
    let mut emit = |bytes: &[u8], out: &mut dyn Write| -> io::Result<()> {
        out.write_all(bytes)?;
        digest.update(bytes);
        size += bytes.len() as u64;
        Ok(())
    };
    let mut result: Result<(), FileError> = Ok(());
    match encoding {
        TextEncoding::Utf8 => {
            if bom {
                emit(BOM, out)?;
            }
            snapshot.visit_chunks(&mut |chunk| {
                if chunk.contains('\0') {
                    result = Err(FileError::Binary);
                    return false;
                }
                if let Err(error) = emit(chunk.as_bytes(), out) {
                    result = Err(error.into());
                    return false;
                }
                true
            });
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let little = encoding == TextEncoding::Utf16Le;
            emit(if little { UTF16_LE_BOM } else { UTF16_BE_BOM }, out)?;
            let mut bytes = Vec::with_capacity(16 * 1024);
            snapshot.visit_chunks(&mut |chunk| {
                if chunk.contains('\0') {
                    result = Err(FileError::Binary);
                    return false;
                }
                bytes.clear();
                for unit in chunk.encode_utf16() {
                    bytes.extend_from_slice(&if little {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    });
                }
                if let Err(error) = emit(&bytes, out) {
                    result = Err(error.into());
                    return false;
                }
                true
            });
        }
        legacy => {
            let mut encoder = codec(legacy).new_encoder();
            let mut buffer = vec![0u8; 64 * 1024];
            let mut encode =
                |text: &str, last: bool, out: &mut dyn Write| -> Result<(), FileError> {
                    let mut rest = text;
                    loop {
                        let (outcome, read, written) =
                            encoder.encode_from_utf8_without_replacement(rest, &mut buffer, last);
                        emit(&buffer[..written], out)?;
                        rest = &rest[read..];
                        match outcome {
                            encoding_rs::EncoderResult::InputEmpty => return Ok(()),
                            encoding_rs::EncoderResult::OutputFull => {}
                            encoding_rs::EncoderResult::Unmappable(character) => {
                                return Err(FileError::Unmappable {
                                    character,
                                    encoding: legacy.label(),
                                });
                            }
                        }
                    }
                };
            snapshot.visit_chunks(&mut |chunk| {
                if chunk.contains('\0') {
                    result = Err(FileError::Binary);
                    return false;
                }
                if let Err(error) = encode(chunk, false, out) {
                    result = Err(error);
                    return false;
                }
                true
            });
            if result.is_ok() {
                result = encode("", true, out);
            }
        }
    }
    result.map(|()| (size, digest.digest128().to_be_bytes()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Create,
    Write,
    Flush,
    Sync,
    Replace,
}

/// Creates the temporary file beside `target`, applies the original's
/// metadata before any bytes are copied, and writes the snapshot.
fn write_temporary(
    document: &Document,
    target: &Path,
    parent: &Path,
    original: Option<&File>,
    hook: &mut impl FnMut(Stage) -> io::Result<()>,
) -> Result<(NamedTempFile, u64, [u8; 16]), FileError> {
    hook(Stage::Create)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    // Draft bytes must never inherit a broader ACL than the original file.
    // Newly created files start owner-only; replacement metadata is applied
    // before any original or edited bytes are copied into the temporary file.
    platform::private(temp.path(), false)?;
    if let Some(original) = original {
        platform::preserve(original, target, temp.as_file(), temp.path())?;
    }
    #[cfg(windows)]
    if original.is_some() {
        // std CopyFileEx copies NTFS alternate streams. Only truncate the main
        // stream afterwards; original bytes remain untouched until persist.
        fs::copy(target, temp.path())
            .map_err(|e| io::Error::new(e.kind(), format!("Preserving file streams: {e}")))?;
        temp.as_file().set_len(0).map_err(|e| {
            io::Error::new(e.kind(), format!("Resetting temporary main stream: {e}"))
        })?;
        temp.as_file_mut().rewind()?;
    }
    let snapshot = document.snapshot_buffer();
    let midpoint = (snapshot.len_bytes() + usize::from(document.bom) * 3) / 2;
    let mut called = false;
    let (size, hash) = {
        struct Progress<'a, W, H> {
            out: &'a mut W,
            hook: &'a mut H,
            written: usize,
            midpoint: usize,
            called: &'a mut bool,
        }
        impl<W: Write, H: FnMut(Stage) -> io::Result<()>> Write for Progress<'_, W, H> {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if !*self.called && self.written >= self.midpoint {
                    (self.hook)(Stage::Write)?;
                    *self.called = true;
                }
                let len = if !*self.called {
                    bytes.len().min(self.midpoint - self.written)
                } else {
                    bytes.len()
                };
                let n = self.out.write(&bytes[..len])?;
                self.written += n;
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                self.out.flush()
            }
        }
        let mut out = BufWriter::with_capacity(64 * 1024, temp.as_file_mut());
        let result = write_content(
            &snapshot,
            document.bom,
            document.encoding,
            &mut Progress {
                out: &mut out,
                hook,
                written: 0,
                midpoint,
                called: &mut called,
            },
        )?;
        if !called {
            hook(Stage::Write)?;
        }
        hook(Stage::Flush)?;
        out.flush()?;
        result
    };
    Ok((temp, size, hash))
}

pub fn save(document: &mut Document, target: &Path) -> Result<SaveReport, FileError> {
    save_with_hook(document, target, |_| Ok(()))
}

fn save_with_hook(
    document: &mut Document,
    target: &Path,
    mut hook: impl FnMut(Stage) -> io::Result<()>,
) -> Result<SaveReport, FileError> {
    if document.readonly {
        return Err(FileError::ReadOnly);
    }
    let target = absolute_path(target)?;
    let same_path = document.path.as_ref() == Some(&target);
    let expected = if same_path {
        document.fingerprint.as_ref()
    } else {
        None
    };
    let destination = open_destination(&target, expected)?;
    let parent = target.parent().ok_or(FileError::SpecialFile)?;
    // The destination's bytes are compared with the fingerprint on another
    // thread while the temporary file is written; the result is awaited
    // before anything is synced or replaced, and a conflict discards the
    // temporary file exactly as before.
    let (temp, size, hash) = thread::scope(|scope| {
        let check = destination
            .as_ref()
            .map(|destination| scope.spawn(|| verify_content(&target, destination)));
        let written = write_temporary(
            document,
            &target,
            parent,
            destination.as_ref().map(|d| &d.file),
            &mut hook,
        );
        if let Some(check) = check {
            check.join().expect("verification thread")?;
        }
        written
    })?;
    let original = destination.map(|d| d.file);
    if let Some(original) = &original {
        platform::preserve(original, &target, temp.as_file(), temp.path())
            .map_err(|e| io::Error::new(e.kind(), format!("Preserving security metadata: {e}")))?;
    }
    hook(Stage::Sync)?;
    temp.as_file()
        .sync_all()
        .map_err(|e| io::Error::new(e.kind(), format!("Syncing temporary file: {e}")))?;
    let saved_fingerprint = Fingerprint {
        size,
        hash,
        modified: temp.as_file().metadata()?.modified().ok(),
        identity: Some(platform::identity(temp.as_file())?),
    };
    hook(Stage::Replace)?;
    let verified = validate_destination(&target, expected)?;
    drop(verified);
    drop(original);
    // Never delete the destination as a fallback. New paths use no-clobber.
    if expected.is_some() {
        temp.persist(&target).map_err(|error| {
            FileError::Io(io::Error::new(
                error.error.kind(),
                format!("Committing temporary file: {}", error.error),
            ))
        })?;
    } else {
        temp.persist_noclobber(&target).map_err(|error| {
            FileError::Io(io::Error::new(
                error.error.kind(),
                format!("Committing temporary file: {}", error.error),
            ))
        })?;
    }
    // Commit point: later durability warnings must not be reported as failure.
    #[cfg(unix)]
    let warning = File::open(parent)
        .and_then(|directory| directory.sync_all())
        .err()
        .map(|e| format!("Saved, but directory sync failed: {e}"));
    #[cfg(not(unix))]
    let warning = None;
    document.path = Some(target);
    document.recovery_source = None;
    document.fingerprint = Some(saved_fingerprint);
    document.mark_saved();
    Ok(SaveReport { warning })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn replacement_identity_conflict_and_hardlinks_preserve_all_original_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.txt");
        fs::write(&path, "original").unwrap();
        let mut d = open(&path, false, 100).unwrap();
        d.insert("edit ").unwrap();
        let previous = dir.path().join("previous.txt");
        fs::rename(&path, &previous).unwrap();
        fs::write(&path, "original").unwrap();
        // Simulate a same-content/same-mtime replacement: identity must still fail.
        d.fingerprint.as_mut().unwrap().modified = fs::metadata(&path).unwrap().modified().ok();
        assert!(matches!(save(&mut d, &path), Err(FileError::Conflict)));
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        let mut d = open(&path, false, 100).unwrap();
        d.insert("edit ").unwrap();
        let alias = dir.path().join("alias.txt");
        fs::hard_link(&path, &alias).unwrap();
        assert!(matches!(save(&mut d, &path), Err(FileError::HardLinks)));
        assert_eq!(fs::read(&path).unwrap(), fs::read(&alias).unwrap());
        assert!(d.is_dirty());
        save(&mut d, &dir.path().join("safe-copy.txt")).unwrap();
        assert_eq!(fs::read_to_string(&alias).unwrap(), "original");
    }

    #[cfg(windows)]
    #[test]
    fn windows_save_preserves_alternate_streams_and_protected_acl() {
        use windows_permissions::{
            LocalBox, SecurityDescriptor,
            constants::{SeObjectType, SecurityInformation},
            utilities, wrappers,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("streams.txt");
        fs::write(&path, "original").unwrap();
        let stream = format!("{}:guineanote-test-metadata", path.display());
        fs::write(&stream, b"private metadata\0exact").unwrap();
        let sid = utilities::current_process_sid().unwrap();
        let acl: LocalBox<SecurityDescriptor> = format!("D:P(A;;FA;;;{sid})").parse().unwrap();
        wrappers::SetNamedSecurityInfo(
            path.as_os_str(),
            SeObjectType::SE_FILE_OBJECT,
            SecurityInformation::Dacl | SecurityInformation::ProtectedDacl,
            None,
            None,
            acl.dacl(),
            None,
        )
        .unwrap();
        // The original's owner is the user SID in a normal session and the
        // Administrators group in an elevated one; saving must keep it.
        let original_owner = wrappers::GetNamedSecurityInfo(
            path.as_os_str(),
            SeObjectType::SE_FILE_OBJECT,
            SecurityInformation::Owner,
        )
        .unwrap()
        .owner()
        .map(|owner| owner.to_string());
        let mut document = open(&path, false, 100).unwrap();
        document.insert("Việt 👩‍💻 ").unwrap();
        save(&mut document, &path).unwrap();
        assert_eq!(fs::read(&stream).unwrap(), b"private metadata\0exact");
        let actual = wrappers::GetNamedSecurityInfo(
            path.as_os_str(),
            SeObjectType::SE_FILE_OBJECT,
            SecurityInformation::Owner | SecurityInformation::Dacl,
        )
        .unwrap();
        assert!(original_owner.is_some());
        assert_eq!(
            actual.owner().map(|owner| owner.to_string()),
            original_owner
        );
        let dacl = actual.dacl().unwrap();
        assert_eq!(dacl.len(), 1);
        assert_eq!(dacl.get_ace(0).unwrap().sid(), Some(&*sid));
        assert_eq!(fs::read_to_string(&path).unwrap(), "Việt 👩‍💻 original");
    }

    #[test]
    fn streaming_builder_detects_newlines_across_chunks_without_normalizing_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chunked.txt");
        let original = format!("\u{feff}{}\r\nViệt e\u{301} 👩‍💻\nend\r", "a".repeat(65532));
        fs::write(&path, &original).unwrap();
        let mut d = open(&path, false, 100_000).unwrap();
        assert_eq!(d.line_ending(), guinea_core::LineEnding::Mixed);
        save(&mut d, &path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn valid_utf8_roundtrips_without_normalization(text in ".{0,200}", bom in any::<bool>()) {
            let text = text.replace('\0', "");
            let mut bytes = Vec::new();
            if bom { bytes.extend_from_slice(BOM); }
            bytes.extend_from_slice(text.as_bytes());
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("roundtrip.txt");
            fs::write(&path, &bytes).unwrap();
            let mut d = open(&path, false, u64::MAX).unwrap();
            save(&mut d, &path).unwrap();
            prop_assert_eq!(fs::read(path).unwrap(), bytes);
            prop_assert!(!d.is_dirty());
        }
    }

    #[test]
    fn golden_roundtrips_are_byte_exact() {
        let dir = tempfile::tempdir().unwrap();
        let cases: &[&[u8]] = &[
            b"",
            b"ascii without newline",
            b"a\nb\n",
            b"a\r\nb\r\n",
            b"a\r\nb\nc\r",
            b"\xef\xbb\xbf",
            b"\xef\xbb\xbfa\r\nb\n",
            "Việt e\u{301} 👩‍💻 🇻🇳\t界\n".as_bytes(),
        ];
        for (i, bytes) in cases.iter().enumerate() {
            let path = dir.path().join(format!("Việt {i}.txt"));
            fs::write(&path, bytes).unwrap();
            let mut d = open(&path, false, u64::MAX).unwrap();
            assert!(!d.is_dirty());
            save(&mut d, &path).unwrap();
            assert_eq!(fs::read(&path).unwrap(), *bytes);
            assert!(!d.is_dirty());
        }
    }

    #[test]
    fn invalid_input_never_becomes_lossy_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad");
        // Odd-length UTF-16, NUL bytes and a lone surrogate are refused.
        for bytes in [b"\xff\xfea\0b".as_slice(), b"a\0b", b"\xfe\xff\xd8\x00"] {
            fs::write(&path, bytes).unwrap();
            assert!(open(&path, false, 100).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        // Invalid UTF-8 opens as Windows-1252, which maps every byte, so
        // saving it unchanged writes the same bytes.
        fs::write(&path, b"\xff\xf0").unwrap();
        let mut d = open(&path, false, 100).unwrap();
        assert_eq!(d.encoding, TextEncoding::Windows1252);
        assert_eq!(d.text(), "ÿð");
        d.insert("").unwrap();
        save(&mut d, &path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"\xff\xf0");
    }

    #[test]
    fn conflicts_and_save_as_do_not_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        fs::write(&path, "original").unwrap();
        let mut d = open(&path, false, 100).unwrap();
        d.insert("edit").unwrap();
        fs::write(&path, "external").unwrap();
        assert!(matches!(save(&mut d, &path), Err(FileError::Conflict)));
        assert!(d.is_dirty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        let other = dir.path().join("other");
        fs::write(&other, "keep").unwrap();
        assert!(matches!(
            save(&mut d, &other),
            Err(FileError::DestinationExists)
        ));
        let fresh = dir.path().join("new");
        save(&mut d, &fresh).unwrap();
        assert_eq!(fs::read_to_string(fresh).unwrap(), "editoriginal");
        assert!(!d.is_dirty());
        d.undo().unwrap();
        assert!(d.is_dirty());
    }

    #[test]
    fn missing_paths_are_not_created_until_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new");
        let mut d = open(&path, false, 100).unwrap();
        assert!(!path.exists());
        d.insert("new content").unwrap();
        fs::write(&path, "concurrent creator").unwrap();
        assert!(save(&mut d, &path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "concurrent creator");
        assert!(d.is_dirty());
    }

    #[test]
    fn failures_before_commit_preserve_original_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("safe");
        for stage in [
            Stage::Create,
            Stage::Write,
            Stage::Flush,
            Stage::Sync,
            Stage::Replace,
        ] {
            fs::write(&path, "original").unwrap();
            let mut d = open(&path, false, 100).unwrap();
            d.insert("edit").unwrap();
            let result = save_with_hook(&mut d, &path, |at| {
                if at == stage {
                    Err(io::Error::other("injected disk/permission/replace failure"))
                } else {
                    Ok(())
                }
            });
            assert!(result.is_err());
            assert!(d.is_dirty());
            assert_eq!(fs::read_to_string(&path).unwrap(), "original");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
            d.undo().unwrap();
            assert!(!d.is_dirty());
        }
    }

    // Child-only entry point for abrupt-termination tests. The normal test
    // invocation has no probe environment and returns without file operations.
    #[test]
    fn save_kill_probe() {
        let Some(stage) = std::env::var_os("GUINEANOTE_TEST_KILL_STAGE") else {
            return;
        };
        let path =
            PathBuf::from(std::env::var_os("GUINEANOTE_TEST_KILL_PATH").expect("probe path"));
        let barrier =
            PathBuf::from(std::env::var_os("GUINEANOTE_TEST_KILL_BARRIER").expect("probe barrier"));
        let mut document = open(&path, false, 1024).unwrap();
        document.insert("unsaved edit ").unwrap();
        save_with_hook(&mut document, &path, |at| {
            if format!("{at:?}") == stage.to_string_lossy() {
                fs::write(&barrier, b"ready")?;
                loop {
                    std::thread::park();
                }
            }
            Ok(())
        })
        .unwrap();
        panic!("probe did not reach the requested stage");
    }

    #[test]
    fn killing_save_process_before_commit_preserves_original() {
        use std::{
            process::{Child, Command, Stdio},
            time::{Duration, Instant},
        };
        struct StopChild(Child);
        impl Drop for StopChild {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        for stage in [
            Stage::Create,
            Stage::Write,
            Stage::Flush,
            Stage::Sync,
            Stage::Replace,
        ] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("original.txt");
            let barrier = directory.path().join("ready");
            let original = "\u{feff}Việt 👩‍💻\r\nunchanged\n".as_bytes();
            fs::write(&path, original).unwrap();
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tests::save_kill_probe", "--nocapture"])
                .env("GUINEANOTE_TEST_KILL_STAGE", format!("{stage:?}"))
                .env("GUINEANOTE_TEST_KILL_PATH", &path)
                .env("GUINEANOTE_TEST_KILL_BARRIER", &barrier)
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let mut child = StopChild(child);
            let deadline = Instant::now() + Duration::from_secs(20);
            while !barrier.exists() {
                assert!(
                    child.0.try_wait().unwrap().is_none(),
                    "probe exited before {stage:?}"
                );
                assert!(Instant::now() < deadline, "probe timeout at {stage:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
            child.0.kill().unwrap();
            assert!(!child.0.wait().unwrap().success());
            assert_eq!(
                fs::read(&path).unwrap(),
                original,
                "interruption at {stage:?}"
            );
            // Killed processes may leave temp files; dropping only this owned
            // temp directory cleans up the test, never the user's documents.
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_sharing_violation_at_replace_preserves_original_and_dirty() {
        use std::os::windows::fs::OpenOptionsExt;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("locked.txt");
        fs::write(&path, "original").unwrap();
        let mut document = open(&path, false, 1024).unwrap();
        document.insert("edit ").unwrap();
        // Allow reads/writes so fingerprint checks work, but withhold
        // FILE_SHARE_DELETE: Windows itself must reject the replacement.
        let lock = File::options()
            .read(true)
            .share_mode(0x03)
            .open(&path)
            .unwrap();
        let result = save(&mut document, &path);
        assert!(matches!(result, Err(FileError::Io(_))), "{result:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert!(document.is_dirty());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        drop(lock);
        save(&mut document, &path).unwrap();
        assert!(!document.is_dirty());
        document.undo().unwrap();
        assert_eq!(document.text(), "original");
        assert!(document.is_dirty());
    }

    #[cfg(windows)]
    #[test]
    fn windows_denied_temp_creation_preserves_original_and_dirty() {
        use std::process::Command;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("original.txt");
        fs::write(&path, "original").unwrap();
        let mut document = open(&path, false, 1024).unwrap();
        document.insert("edit ").unwrap();
        let identity = Command::new("whoami.exe")
            .args(["/user", "/fo", "csv", "/nh"])
            .output()
            .unwrap();
        assert!(identity.status.success());
        // Extract the ASCII SID without depending on the console code page or
        // on localized/non-ASCII account names. icacls accepts *SID principals.
        let sid = identity
            .stdout
            .split(|&byte| byte == b'"')
            .find(|field| field.starts_with(b"S-1-"))
            .expect("whoami SID field");
        let identity = format!("*{}", std::str::from_utf8(sid).expect("ASCII SID"));
        struct RestoreAcl<'a> {
            directory: &'a Path,
            identity: &'a str,
        }
        impl Drop for RestoreAcl<'_> {
            fn drop(&mut self) {
                let _ = Command::new("icacls.exe")
                    .arg(self.directory)
                    .args(["/remove:d", self.identity])
                    .output();
            }
        }
        // Only the newly-created, owned temporary directory is affected.
        // No inheritance: existing file reads are still permitted.
        let restore = RestoreAcl {
            directory: directory.path(),
            identity: &identity,
        };
        let denied = Command::new("icacls.exe")
            .arg(directory.path())
            .args(["/deny", &format!("{identity}:(WD)")])
            .output()
            .unwrap();
        assert!(denied.status.success(), "icacls deny failed: {denied:?}");
        let result = save(&mut document, &path);
        let reset = Command::new("icacls.exe")
            .arg(directory.path())
            .args(["/remove:d", &identity])
            .output()
            .unwrap();
        drop(restore);
        assert!(reset.status.success(), "icacls restore failed: {reset:?}");
        assert!(
            matches!(result, Err(FileError::Io(ref e)) if e.kind() == io::ErrorKind::PermissionDenied),
            "{result:?}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert!(document.is_dirty());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        save(&mut document, &path).unwrap();
        assert!(!document.is_dirty());
    }

    #[test]
    fn whole_and_streaming_reads_agree_on_content_hash_and_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("paths.txt");
        let mut bom_text = BOM.to_vec();
        bom_text.extend_from_slice(
            "Việt e\u{301} 👩‍💻\r\nline\nlone cr\r"
                .repeat(4000)
                .as_bytes(),
        );
        let utf16 = |text: &str, little: bool| {
            let mut bytes = if little { UTF16_LE_BOM } else { UTF16_BE_BOM }.to_vec();
            for unit in text.encode_utf16() {
                bytes.extend_from_slice(&if little {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                });
            }
            bytes
        };
        let long = "Việt e\u{301} 👩‍💻\r\nline\n".repeat(9000);
        let cases: Vec<(&str, Vec<u8>, Option<TextEncoding>)> = vec![
            ("bom crlf unicode", bom_text, None),
            ("plain", b"a\nb\n".to_vec(), None),
            ("empty", Vec::new(), None),
            ("nul", b"text\0more".to_vec(), None),
            (
                "invalid utf-8 as 1252",
                b"ok \xff\xfe bad \x80\x9d".to_vec(),
                None,
            ),
            (
                "invalid utf-8 forced",
                b"ok \xff bad".to_vec(),
                Some(TextEncoding::Utf8),
            ),
            ("1252 with nul", b"caf\xe9\0".to_vec(), None),
            ("utf-16 le", utf16(&long, true), None),
            ("utf-16 be", utf16(&long, false), None),
            ("utf-16 nul", b"\xff\xfea\0\0\0".to_vec(), None),
            (
                "utf-16 lone surrogate",
                b"\xff\xfea\0\x00\xd8b\0".to_vec(),
                None,
            ),
            ("utf-16 odd length", b"\xff\xfea\0b".to_vec(), None),
            (
                "forced 1258",
                "Vi\u{1ec7}t".as_bytes().to_vec(),
                Some(TextEncoding::Windows1258),
            ),
            (
                "forced shift_jis",
                b"\x82\xa0\x82\xa2".to_vec(),
                Some(TextEncoding::ShiftJis),
            ),
            (
                "bad shift_jis",
                b"\x82".to_vec(),
                Some(TextEncoding::ShiftJis),
            ),
        ];
        for (name, bytes, forced) in cases {
            fs::write(&path, &bytes).unwrap();
            let file = File::open(&path).unwrap();
            let whole = read_whole(&file, bytes.len() as u64, u64::MAX, forced);
            let file = File::open(&path).unwrap();
            let streamed = read_streaming(&file, u64::MAX, forced);
            match (whole, streamed) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(a.document.text(), b.document.text(), "{name}");
                    assert_eq!(
                        (a.size, a.hash, a.bom, a.encoding),
                        (b.size, b.hash, b.bom, b.encoding),
                        "{name}"
                    );
                    assert_eq!(a.size, bytes.len() as u64, "{name}");
                    assert_eq!(a.hash, content_hash(&bytes), "{name}");
                }
                (Err(a), Err(b)) => {
                    assert_eq!(
                        std::mem::discriminant(&a),
                        std::mem::discriminant(&b),
                        "{name}: {a:?} vs {b:?}"
                    );
                }
                (a, b) => panic!("{name}: paths disagree: {:?} vs {:?}", a.err(), b.err()),
            }
        }
        // A limit below the size is LargeFile on both paths.
        fs::write(&path, b"0123456789").unwrap();
        let file = File::open(&path).unwrap();
        assert!(matches!(
            read_whole(&file, 10, 4, None),
            Err(FileError::LargeFile { size: 5, limit: 4 })
        ));
        let file = File::open(&path).unwrap();
        assert!(matches!(
            read_streaming(&file, 4, None),
            Err(FileError::LargeFile { size: 5, limit: 4 })
        ));
    }

    #[test]
    fn other_encodings_open_edit_and_save_back_in_the_same_encoding() {
        let dir = tempfile::tempdir().unwrap();
        // Every Windows-1252 byte but NUL round-trips exactly (the five
        // undefined ones decode to C1 controls and encode back).
        let legacy = dir.path().join("ansi.txt");
        let all: Vec<u8> = (1..=255u8).collect();
        fs::write(&legacy, &all).unwrap();
        let mut document = open(&legacy, false, u64::MAX).unwrap();
        assert_eq!(document.encoding, TextEncoding::Windows1252);
        assert!(!document.is_dirty());
        assert!(document.text().contains('é') && document.text().contains('€'));
        document.insert("").unwrap();
        save(&mut document, &legacy).unwrap();
        assert_eq!(fs::read(&legacy).unwrap(), all);
        // A character Windows-1252 cannot hold refuses the save untouched.
        document.select(0, 0).unwrap();
        document.insert("ệ").unwrap();
        assert!(matches!(
            save(&mut document, &legacy),
            Err(FileError::Unmappable {
                character: 'ệ',
                encoding: "Windows-1252"
            })
        ));
        assert_eq!(fs::read(&legacy).unwrap(), all);
        // Switching the document to UTF-8 saves it as UTF-8.
        document.encoding = TextEncoding::Utf8;
        save(&mut document, &legacy).unwrap();
        assert!(fs::read_to_string(&legacy).unwrap().starts_with("ệ\u{1}"));
        assert!(!document.is_dirty());

        // UTF-16 LE and BE with CRLF, NFD and an emoji: edits save as UTF-16
        // with the same BOM, and the fingerprint matches the new bytes.
        for little in [true, false] {
            let path = dir.path().join(format!("u16-{little}.txt"));
            let encode = |text: &str| {
                let mut bytes = if little { UTF16_LE_BOM } else { UTF16_BE_BOM }.to_vec();
                for unit in text.encode_utf16() {
                    bytes.extend_from_slice(&if little {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    });
                }
                bytes
            };
            fs::write(&path, encode("Name,Giá\r\nE\u{301},👩‍💻\r\n")).unwrap();
            let mut document = open(&path, false, u64::MAX).unwrap();
            assert_eq!(
                document.encoding,
                if little {
                    TextEncoding::Utf16Le
                } else {
                    TextEncoding::Utf16Be
                }
            );
            assert_eq!(document.text(), "Name,Giá\r\nE\u{301},👩‍💻\r\n");
            document.select(0, 0).unwrap();
            document.insert("Việt ").unwrap();
            save(&mut document, &path).unwrap();
            let bytes = fs::read(&path).unwrap();
            assert_eq!(bytes, encode("Việt Name,Giá\r\nE\u{301},👩‍💻\r\n"));
            assert_eq!(
                document.fingerprint.as_ref().unwrap().hash,
                content_hash(&bytes)
            );
            let again = open(&path, false, u64::MAX).unwrap();
            assert_eq!(again.text(), document.text());
        }

        // Reopening with a chosen encoding decodes differently; a wrong
        // multibyte choice is refused rather than replaced.
        let vietnamese = dir.path().join("1258.txt");
        fs::write(&vietnamese, b"Vi\xd2t Nam").unwrap();
        let guessed = open(&vietnamese, false, u64::MAX).unwrap();
        assert_eq!(guessed.encoding, TextEncoding::Windows1252);
        let chosen = open_with(
            &vietnamese,
            false,
            u64::MAX,
            Some(TextEncoding::Windows1258),
        )
        .unwrap();
        assert_eq!(chosen.text(), "Vi\u{309}t Nam");
        let mut chosen = chosen;
        chosen.insert("").unwrap();
        save(&mut chosen, &vietnamese).unwrap();
        assert_eq!(fs::read(&vietnamese).unwrap(), b"Vi\xd2t Nam");
        assert!(matches!(
            open_with(&vietnamese, false, u64::MAX, Some(TextEncoding::Utf8)),
            Err(FileError::Malformed("UTF-8"))
        ));
    }

    #[test]
    fn fingerprints_hash_the_exact_file_bytes_across_batches() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.txt");
        // BOM, CRLF and multi-byte scalars, over several hashing batches.
        let mut bytes = BOM.to_vec();
        while bytes.len() < 3 * 256 * 1024 + 17 {
            bytes.extend_from_slice("Việt e\u{301} 👩‍💻\r\nline\n".as_bytes());
        }
        fs::write(&path, &bytes).unwrap();
        let mut document = open(&path, false, u64::MAX).unwrap();
        let fingerprint = document.fingerprint.clone().unwrap();
        assert_eq!(fingerprint.size, bytes.len() as u64);
        assert_eq!(fingerprint.hash, content_hash(&bytes));
        document.insert("x").unwrap();
        save(&mut document, &path).unwrap();
        let saved = fs::read(&path).unwrap();
        let fingerprint = document.fingerprint.clone().unwrap();
        assert_eq!(fingerprint.size, saved.len() as u64);
        assert_eq!(fingerprint.hash, content_hash(&saved));
        assert!(saved.starts_with(BOM));
    }

    #[test]
    fn same_size_and_time_content_change_is_still_a_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("safe");
        fs::write(&path, "original text").unwrap();
        let mut d = open(&path, false, 100).unwrap();
        d.insert("edit ").unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        // Rewrite in place (same inode, same size) and restore the time, so
        // only the content comparison can notice.
        let mut file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.write_all(b"external text").unwrap();
        file.set_modified(modified).unwrap();
        drop(file);
        assert!(matches!(save(&mut d, &path), Err(FileError::Conflict)));
        assert_eq!(fs::read_to_string(&path).unwrap(), "external text");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(d.is_dirty());
    }

    #[test]
    fn detect_change_during_save_before_replace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("safe");
        fs::write(&path, "original").unwrap();
        let mut d = open(&path, false, 100).unwrap();
        d.insert("edit").unwrap();
        let result = save_with_hook(&mut d, &path, |at| {
            if at == Stage::Replace {
                fs::write(&path, "external")?;
            }
            Ok(())
        });
        assert!(matches!(result, Err(FileError::Conflict)));
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        assert!(d.is_dirty());
    }

    #[test]
    fn readonly_and_large_file_are_explicit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("read-only");
        fs::write(&path, "content").unwrap();
        assert!(matches!(
            open(&path, false, 2),
            Err(FileError::LargeFile { .. })
        ));
        let mut d = open(&path, true, 100).unwrap();
        assert!(matches!(save(&mut d, &path), Err(FileError::ReadOnly)));
        d.readonly = false;
        let original = fs::metadata(&path).unwrap().permissions();
        let mut permissions = original.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions).unwrap();
        let result = save(&mut d, &path);
        fs::set_permissions(&path, original).unwrap();
        assert!(matches!(result, Err(FileError::ReadOnly)));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("real");
        let link = dir.path().join("link");
        fs::write(&path, "original").unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(matches!(
            open(&link, false, 100),
            Err(FileError::SpecialFile)
        ));
        let mut d = Document::from_text("new");
        assert!(matches!(save(&mut d, &link), Err(FileError::SpecialFile)));
        assert_eq!(fs::read_to_string(path).unwrap(), "original");
    }
}
