//! What a program file is, read from its bytes rather than its name.
//!
//! An AppImage is an ELF program (the AppImage runtime) with a squashfs file
//! system appended after its last section header; the runtime mounts that
//! file system and runs the program inside it. Whether an AppImage holds
//! `usr/bin/pscreen2-qt` is therefore a fact about the file that no renaming
//! changes. This module reads just enough of squashfs 4.0 to walk a path in
//! it: the superblock, the inode table and the directory table, and (for
//! [`files_under`]) the data blocks and fragments of small files. Nothing is
//! mounted or run.
//!
//! This file was first written on another branch of the launcher (the first-run
//! window's program check) and copied here with [`files_under`] added, so the
//! texture side can read the vr-mods files a PenguinScreen2 AppImage bundles.
//! The two branches have merged: this copy is the one kept (a superset), with
//! the first branch's check through `runtime::penguinscreen2_by_contents`
//! restored in the real-AppImage test.
//!
//! Blocks may be stored uncompressed or compressed with gzip (zlib) or zstd.
//! PenguinScreen2's AppImages were gzip until 1.0rc4, which is zstd
//! (2026-12-15: compressor id 6 in its superblock), so both are read, zstd
//! through `ruzstd` (pure Rust, no system library). Another compressor (xz,
//! lz4, lzo) is reported as [`Kind::Unknown`]: the caller then falls back to
//! the file name.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// What a program file was found to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// An AppImage whose file system was read; `holds` says whether the asked
    /// path is in it.
    AppImage { holds: bool },
    /// A file that could be a program but whose contents cannot settle the
    /// question: a plain ELF program (not an AppImage), a script (`#!`), or
    /// an AppImage packed with a compressor this module does not read.
    Unknown,
    /// Not a program at all: neither an ELF file nor a script (a disc image,
    /// a text file, an empty file).
    NotAProgram,
}

const SQUASHFS_MAGIC: u32 = 0x7371_7368; // "hsqs"
const GZIP: u16 = 1;
const ZSTD: u16 = 6;
const METADATA_MAX: usize = 8192;
/// An upper bound on one directory listing, so a damaged file cannot make
/// the launcher read without end.
const LISTING_MAX: usize = 4 << 20;

/// Read `program` and say whether it is an AppImage holding `inner`
/// (a relative path such as `usr/bin/pscreen2-qt`).
pub fn inspect(program: &Path, inner: &str) -> Kind {
    let Ok(mut f) = std::fs::File::open(program) else { return Kind::Unknown };
    let mut head = [0u8; 64];
    let n = read_up_to(&mut f, &mut head);
    if n >= 2 && &head[..2] == b"#!" {
        return Kind::Unknown;
    }
    // A Windows program (PenguinScreen2's `pscreen2-qt.exe`) is a program on
    // Windows only: its bytes cannot say which program it is, so the name
    // decides there. On another system it cannot run, so it is not one.
    if PE_IS_A_PROGRAM && is_pe_program(program) {
        return Kind::Unknown;
    }
    if n < 64 || &head[..4] != b"\x7fELF" {
        return Kind::NotAProgram;
    }
    // AppImage type 2: "AI" and the type byte at offset 8 of the ELF header.
    if &head[8..11] != b"AI\x02" {
        return Kind::Unknown;
    }
    match appimage_holds(&mut f, &head, inner) {
        Some(holds) => Kind::AppImage { holds },
        None => Kind::Unknown,
    }
}

/// Whether `path` is a type 2 AppImage by its first bytes (an ELF file with
/// the AppImage mark), whatever its file system is packed with.
pub fn is_appimage(path: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut head = [0u8; 64];
    read_up_to(&mut f, &mut head) == 64 && &head[..4] == b"\x7fELF" && &head[8..11] == b"AI\x02"
}

/// Whether a Windows program (a PE file) counts as a program on this system:
/// on Windows only.
pub const PE_IS_A_PROGRAM: bool = cfg!(windows);

/// Whether `path` is a Windows PE program by its headers: `MZ` at the start,
/// and at the offset the DOS header gives (`e_lfanew`, at 0x3C) the
/// signature `PE\0\0`. A file that only starts with `MZ` is not one.
pub fn is_pe_program(path: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut dos = [0u8; 64];
    if read_up_to(&mut f, &mut dos) < 64 || &dos[..2] != b"MZ" {
        return false;
    }
    let at = u32::from_le_bytes([dos[0x3C], dos[0x3D], dos[0x3E], dos[0x3F]]) as u64;
    // The PE header sits after the DOS header and, in any real program, in
    // the first few kilobytes; a larger offset is a damaged or other file.
    if !(64..=1 << 16).contains(&at) || f.seek(SeekFrom::Start(at)).is_err() {
        return false;
    }
    let mut sig = [0u8; 4];
    read_up_to(&mut f, &mut sig) == 4 && &sig == b"PE\0\0"
}

fn read_up_to(f: &mut std::fs::File, buf: &mut [u8]) -> usize {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    n
}

/// Where the squashfs starts: the end of the ELF section header table, as
/// the AppImage runtime itself computes it.
fn squashfs_offset(head: &[u8]) -> Option<u64> {
    match head[4] {
        2 => {
            // ELF64, little endian only (x86_64 and aarch64 AppImages).
            if head[5] != 1 {
                return None;
            }
            let shoff = u64::from_le_bytes(head[0x28..0x30].try_into().ok()?);
            let shentsize = u16::from_le_bytes(head[0x3A..0x3C].try_into().ok()?) as u64;
            let shnum = u16::from_le_bytes(head[0x3C..0x3E].try_into().ok()?) as u64;
            shoff.checked_add(shentsize.checked_mul(shnum)?)
        }
        1 => {
            if head[5] != 1 {
                return None;
            }
            let shoff = u32::from_le_bytes(head[0x20..0x24].try_into().ok()?) as u64;
            let shentsize = u16::from_le_bytes(head[0x2E..0x30].try_into().ok()?) as u64;
            let shnum = u16::from_le_bytes(head[0x30..0x32].try_into().ok()?) as u64;
            shoff.checked_add(shentsize.checked_mul(shnum)?)
        }
        _ => None,
    }
}

struct Fs<'a> {
    f: &'a mut std::fs::File,
    base: u64,
    block_size: u64,
    frag_count: u32,
    frag_table: u64,
    /// The superblock's compressor id. Compressed blocks are read for gzip
    /// and zstd; another compressor fails at its first compressed block (an
    /// uncompressed block reads the same under every compressor).
    compressor: u16,
    inode_table: u64,
    dir_table: u64,
}

fn le16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn le32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn le64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

impl Fs<'_> {
    /// One metadata block at `pos` (relative to the squashfs start): its
    /// bytes, uncompressed, and the position of the block after it.
    fn block(&mut self, pos: u64) -> Option<(Vec<u8>, u64)> {
        self.f.seek(SeekFrom::Start(self.base.checked_add(pos)?)).ok()?;
        let mut h = [0u8; 2];
        self.f.read_exact(&mut h).ok()?;
        let h = u16::from_le_bytes(h);
        let size = (h & 0x7FFF) as usize;
        if size == 0 || size > METADATA_MAX {
            return None;
        }
        let mut raw = vec![0u8; size];
        self.f.read_exact(&mut raw).ok()?;
        let data = if h & 0x8000 != 0 { raw } else { unpack(self.compressor, &raw, METADATA_MAX)? };
        Some((data, pos + 2 + size as u64))
    }

    /// `len` bytes of a metadata stream that starts in the block at `pos`,
    /// `offset` bytes in.
    fn read(&mut self, mut pos: u64, offset: usize, len: usize) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(len);
        let mut skip = offset;
        while out.len() < len {
            let (data, next) = self.block(pos)?;
            if skip > data.len() {
                return None;
            }
            let take = (len - out.len()).min(data.len() - skip);
            out.extend_from_slice(&data[skip..skip + take]);
            skip = 0;
            pos = next;
        }
        Some(out)
    }

    /// The directory listing location of the inode at `iref`
    /// (`block << 16 | offset`), or `None` if it is not a directory.
    fn directory(&mut self, block: u64, offset: usize) -> Option<(u64, usize, usize)> {
        let common = self.read(self.inode_table + block, offset, 16)?;
        let kind = le16(&common, 0)?;
        match kind {
            1 => {
                let b = self.read(self.inode_table + block, offset, 32)?;
                let start = le32(&b, 16)? as u64;
                let size = le16(&b, 24)? as usize;
                let off = le16(&b, 26)? as usize;
                Some((start, off, size.saturating_sub(3)))
            }
            8 => {
                let b = self.read(self.inode_table + block, offset, 40)?;
                let size = le32(&b, 20)? as usize;
                let start = le32(&b, 24)? as u64;
                let off = le16(&b, 34)? as usize;
                Some((start, off, size.saturating_sub(3)))
            }
            _ => None,
        }
    }

    /// Every entry of the directory at (`block`, `offset`): its name, its
    /// inode reference and its type.
    fn entries(&mut self, block: u64, offset: usize) -> Option<Vec<(Vec<u8>, u64, usize, u16)>> {
        let (start, off, size) = self.directory(block, offset)?;
        if size == 0 {
            return Some(Vec::new());
        }
        if size > LISTING_MAX {
            return None;
        }
        let b = self.read(self.dir_table + start, off, size)?;
        let mut out = Vec::new();
        let mut at = 0;
        while at + 12 <= b.len() {
            let count = le32(&b, at)? as usize + 1;
            let inode_block = le32(&b, at + 4)? as u64;
            at += 12;
            for _ in 0..count {
                let entry_offset = le16(&b, at)? as usize;
                let kind = le16(&b, at + 4)?;
                let name_len = le16(&b, at + 6)? as usize + 1;
                let entry_name = b.get(at + 8..at + 8 + name_len)?;
                at += 8 + name_len;
                out.push((entry_name.to_vec(), inode_block, entry_offset, kind));
            }
        }
        Some(out)
    }

    /// The entry `name` in the directory at (`block`, `offset`): its inode
    /// reference and its type.
    fn lookup(&mut self, block: u64, offset: usize, name: &str) -> Option<Option<(u64, usize, u16)>> {
        Some(self.entries(block, offset)?.into_iter().find(|e| e.0 == name.as_bytes()).map(|(_, b, o, k)| (b, o, k)))
    }

    /// One data block at `pos` (relative to the squashfs start) whose size
    /// word is `word`, `expect` bytes when uncompressed.
    fn data_block(&mut self, pos: u64, word: u32, expect: usize) -> Option<Vec<u8>> {
        let size = (word & 0x00FF_FFFF) as usize;
        if size == 0 {
            return Some(vec![0u8; expect]); // a sparse block
        }
        if size as u64 > self.block_size + 64 {
            return None;
        }
        self.f.seek(SeekFrom::Start(self.base.checked_add(pos)?)).ok()?;
        let mut raw = vec![0u8; size];
        self.f.read_exact(&mut raw).ok()?;
        if word & 0x0100_0000 != 0 {
            return Some(raw);
        }
        unpack(self.compressor, &raw, self.block_size as usize)
    }

    /// The bytes of the regular file whose inode is at (`block`, `offset`),
    /// `None` when it is not one, is larger than `max`, or cannot be read.
    fn file(&mut self, block: u64, offset: usize, max: u64) -> Option<Vec<u8>> {
        let common = self.read(self.inode_table + block, offset, 16)?;
        let (head, start, size, fragment, frag_offset) = match le16(&common, 0)? {
            2 => {
                let b = self.read(self.inode_table + block, offset, 32)?;
                (32, le32(&b, 16)? as u64, le32(&b, 28)? as u64, le32(&b, 20)?, le32(&b, 24)? as usize)
            }
            9 => {
                let b = self.read(self.inode_table + block, offset, 56)?;
                (56, le64(&b, 16)?, le64(&b, 24)?, le32(&b, 44)?, le32(&b, 48)? as usize)
            }
            _ => return None,
        };
        if size > max {
            return None;
        }
        let has_fragment = fragment != u32::MAX;
        let blocks = (if has_fragment { size / self.block_size } else { size.div_ceil(self.block_size) }) as usize;
        let words = self.read(self.inode_table + block, offset, head + 4 * blocks)?;
        let mut out = Vec::with_capacity(size as usize);
        let mut pos = start;
        for i in 0..blocks {
            let word = le32(&words, head + 4 * i)?;
            let want = (size - out.len() as u64).min(self.block_size) as usize;
            let data = self.data_block(pos, word, want)?;
            out.extend_from_slice(data.get(..want)?);
            pos += (word & 0x00FF_FFFF) as u64;
        }
        if has_fragment {
            if fragment >= self.frag_count {
                return None;
            }
            // The fragment table: u64 pointers to metadata blocks of 16-byte entries.
            let index = fragment as u64 * 16;
            let mut ptr = [0u8; 8];
            self.f.seek(SeekFrom::Start(self.base.checked_add(self.frag_table)?.checked_add(index / METADATA_MAX as u64 * 8)?)).ok()?;
            self.f.read_exact(&mut ptr).ok()?;
            let entry = self.read(u64::from_le_bytes(ptr), (index % METADATA_MAX as u64) as usize, 16)?;
            let (frag_start, frag_word) = (le64(&entry, 0)?, le32(&entry, 8)?);
            let data = self.data_block(frag_start, frag_word, self.block_size as usize)?;
            let tail = (size - out.len() as u64) as usize;
            out.extend_from_slice(data.get(frag_offset..frag_offset.checked_add(tail)?)?);
        }
        (out.len() as u64 == size).then_some(out)
    }
}

/// A compressed block's bytes, at most `max` of them: gzip (zlib) and zstd
/// are read. Another compressor, a damaged block, or one that unpacks to more
/// than `max` bytes is `None`.
fn unpack(compressor: u16, raw: &[u8], max: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let limit = max as u64 + 1;
    match compressor {
        GZIP => flate2::read::ZlibDecoder::new(raw).take(limit).read_to_end(&mut out).ok()?,
        ZSTD => ruzstd::decoding::StreamingDecoder::new(raw).ok()?.take(limit).read_to_end(&mut out).ok()?,
        _ => return None,
    };
    (out.len() <= max).then_some(out)
}

/// The file system of a type 2 AppImage, read from `f` (whose first 64 bytes
/// are `head`).
fn open_fs<'a>(f: &'a mut std::fs::File, head: &[u8]) -> Option<Fs<'a>> {
    let base = squashfs_offset(head)?;
    f.seek(SeekFrom::Start(base)).ok()?;
    let mut sb = [0u8; 96];
    f.read_exact(&mut sb).ok()?;
    if le32(&sb, 0)? != SQUASHFS_MAGIC || le16(&sb, 28)? != 4 {
        return None;
    }
    let block_size = le32(&sb, 12)? as u64;
    if !(4096..=1 << 20).contains(&block_size) {
        return None;
    }
    Some(Fs {
        f,
        base,
        block_size,
        frag_count: le32(&sb, 16)?,
        frag_table: le64(&sb, 80)?,
        compressor: le16(&sb, 20)?,
        inode_table: le64(&sb, 64)?,
        dir_table: le64(&sb, 72)?,
    })
}

/// The root folder's inode reference.
fn root_of(f: &mut std::fs::File, head: &[u8]) -> Option<(u64, usize)> {
    let base = squashfs_offset(head)?;
    f.seek(SeekFrom::Start(base + 32)).ok()?;
    let mut r = [0u8; 8];
    f.read_exact(&mut r).ok()?;
    let root = u64::from_le_bytes(r);
    Some((root >> 16, (root & 0xFFFF) as usize))
}

/// An upper bound on the files [`files_under`] returns, and on each one.
const FILES_MAX: usize = 4096;
const FILE_BYTES_MAX: u64 = 1 << 20;

/// Every regular file under `folder` (a relative path such as
/// `usr/bin/resources/vr-mods`) inside the AppImage `program` that `keep`
/// accepts (it is given the path relative to `folder`), with its bytes.
/// `None` when `program` is not an AppImage this module can read (not one,
/// damaged, another compressor, or a file larger than 1 MB that `keep`
/// wanted): the caller cannot know what it bundles. `Some` of an empty list
/// when the folder is not in it.
pub fn files_under(program: &Path, folder: &str, keep: impl Fn(&str) -> bool) -> Option<Vec<(String, Vec<u8>)>> {
    let mut f = std::fs::File::open(program).ok()?;
    let mut head = [0u8; 64];
    if read_up_to(&mut f, &mut head) < 64 || &head[..4] != b"\x7fELF" || &head[8..11] != b"AI\x02" {
        return None;
    }
    let (mut block, mut offset) = root_of(&mut f, &head)?;
    let mut fs = open_fs(&mut f, &head)?;
    for part in folder.split('/').filter(|p| !p.is_empty()) {
        match fs.lookup(block, offset, part)? {
            Some((b, o, 1 | 8)) => (block, offset) = (b, o),
            _ => return Some(Vec::new()),
        }
    }
    let mut out = Vec::new();
    let mut stack = vec![(block, offset, String::new(), 0usize)];
    while let Some((b, o, prefix, depth)) = stack.pop() {
        if depth > 16 {
            return None;
        }
        for (name, eb, eo, kind) in fs.entries(b, o)? {
            let name = String::from_utf8(name).ok()?;
            let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            match kind {
                1 | 8 => stack.push((eb, eo, rel, depth + 1)),
                2 | 9 if keep(&rel) => {
                    if out.len() >= FILES_MAX {
                        return None;
                    }
                    let bytes = fs.file(eb, eo, FILE_BYTES_MAX)?;
                    out.push((rel, bytes));
                }
                _ => {}
            }
        }
    }
    out.sort();
    Some(out)
}

fn appimage_holds(f: &mut std::fs::File, head: &[u8], inner: &str) -> Option<bool> {
    let (mut block, mut offset) = root_of(f, head)?;
    let mut fs = open_fs(f, head)?;
    let parts: Vec<&str> = inner.split('/').filter(|p| !p.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        // Unreadable (damaged, or compressed with another compressor): no answer.
        let found = fs.lookup(block, offset, part)?;
        let Some((b, o, kind)) = found else { return Some(false) };
        let last = i + 1 == parts.len();
        if last {
            // A file or a link to one; a folder of that name is not the program.
            return Some(!matches!(kind, 1 | 8));
        }
        if !matches!(kind, 1 | 8) {
            return Some(false);
        }
        block = b;
        offset = o;
    }
    Some(false)
}

/// Test support: a minimal AppImage-shaped file (an ELF64 header carrying the
/// AppImage type 2 mark, then a squashfs 4.0 file system with uncompressed
/// metadata) holding the given files, empty. Not a program: it carries no code.
#[doc(hidden)]
pub fn stand_in_appimage(files: &[&str], script: &[u8]) -> Vec<u8> {
    let with: Vec<(&str, &[u8])> = files.iter().map(|f| (*f, &b""[..])).collect();
    stand_in_appimage_with(&with, script, false)
}

/// Test support: [`stand_in_appimage`] with each file's bytes: each file one
/// uncompressed data block, or (`fragments`) all of them packed into one
/// zlib-compressed fragment block, the way mksquashfs stores small files.
#[doc(hidden)]
pub fn stand_in_appimage_with(files: &[(&str, &[u8])], script: &[u8], fragments: bool) -> Vec<u8> {
    stand_in(files, script, fragments, None)
}

/// Test support: [`stand_in_appimage_with`] packed the way mksquashfs packs
/// PenguinScreen2 1.0rc4: zstd, with the metadata blocks, each file's data
/// block and the fragment block all compressed.
#[doc(hidden)]
pub fn stand_in_appimage_zstd(files: &[(&str, &[u8])], fragments: bool) -> Vec<u8> {
    stand_in(files, b"", fragments, Some(ZSTD))
}

/// `bytes` compressed by `compressor` (zstd, else gzip), for the stand-ins.
fn pack_with(compressor: u16, bytes: &[u8]) -> Vec<u8> {
    use std::io::Write;
    if compressor == ZSTD {
        return ruzstd::encoding::compress_to_vec(bytes, ruzstd::encoding::CompressionLevel::Fastest);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(bytes).unwrap();
    z.finish().unwrap()
}

/// The stand-in AppImage. `pack`: `None` keeps the metadata and the data
/// blocks uncompressed (a gzip file system whose one compressed block is the
/// fragment); `Some(compressor)` compresses every block with it, and marks
/// the superblock with it.
fn stand_in(files: &[(&str, &[u8])], script: &[u8], fragments: bool, pack: Option<u16>) -> Vec<u8> {
    const BLOCK: u32 = 131072;
    // The data area, right after the 96-byte superblock: where each file is.
    struct Placed {
        start: u32,
        fragment: u32,
        frag_offset: u32,
        size: u32,
        word: Option<u32>,
    }
    let mut data = Vec::new();
    let mut placed = Vec::new();
    let mut packed = Vec::new();
    for (_, bytes) in files {
        assert!(bytes.len() < BLOCK as usize, "a stand-in file fits one block");
        if bytes.is_empty() {
            placed.push(Placed { start: 0, fragment: u32::MAX, frag_offset: 0, size: 0, word: None });
        } else if fragments {
            placed.push(Placed { start: 0, fragment: 0, frag_offset: packed.len() as u32, size: bytes.len() as u32, word: None });
            packed.extend_from_slice(bytes);
        } else {
            let stored = match pack {
                Some(c) => pack_with(c, bytes),
                None => bytes.to_vec(),
            };
            let word = if pack.is_some() { stored.len() as u32 } else { stored.len() as u32 | 0x0100_0000 };
            placed.push(Placed { start: 96 + data.len() as u32, fragment: u32::MAX, frag_offset: 0, size: bytes.len() as u32, word: Some(word) });
            data.extend_from_slice(&stored);
        }
    }
    let mut fragment_block = None;
    if !packed.is_empty() {
        let z = pack_with(pack.unwrap_or(GZIP), &packed);
        fragment_block = Some((96 + data.len() as u64, z.len() as u32));
        data.extend_from_slice(&z);
    }

    #[derive(Default)]
    struct Dir {
        dirs: std::collections::BTreeMap<String, Dir>,
        files: Vec<(String, usize)>,
    }
    let mut root = Dir::default();
    for (i, (path, _)) in files.iter().enumerate() {
        let parts: Vec<&str> = path.split('/').collect();
        let mut d = &mut root;
        for p in &parts[..parts.len() - 1] {
            d = d.dirs.entry(p.to_string()).or_default();
        }
        d.files.push((parts[parts.len() - 1].to_string(), i));
    }
    // One inode table block and one directory table block, both
    // uncompressed. Inodes are laid out depth first, children before their
    // folder, so a folder's listing can name its children's offsets.
    struct Out<'p> {
        inodes: Vec<u8>,
        dirs: Vec<u8>,
        next: u32,
        placed: &'p [Placed],
    }
    fn emit(d: &Dir, out: &mut Out) -> usize {
        let mut entries: Vec<(String, usize, u16, u32)> = Vec::new();
        for (name, sub) in &d.dirs {
            let at = emit(sub, out);
            entries.push((name.clone(), at, 1, out.next));
        }
        for (name, i) in &d.files {
            let p = &out.placed[*i];
            let at = out.inodes.len();
            out.next += 1;
            // Basic file inode: common header, then blocks_start, fragment,
            // fragment offset, file size, and one size word per full block.
            out.inodes.extend_from_slice(&2u16.to_le_bytes());
            out.inodes.extend_from_slice(&[0o755u16.to_le_bytes(), 0u16.to_le_bytes(), 0u16.to_le_bytes()].concat());
            out.inodes.extend_from_slice(&0u32.to_le_bytes());
            out.inodes.extend_from_slice(&out.next.to_le_bytes());
            out.inodes.extend_from_slice(&[p.start.to_le_bytes(), p.fragment.to_le_bytes(), p.frag_offset.to_le_bytes(), p.size.to_le_bytes()].concat());
            if let Some(w) = p.word {
                out.inodes.extend_from_slice(&w.to_le_bytes());
            }
            entries.push((name.clone(), at, 2, out.next));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let listing_at = out.dirs.len();
        if !entries.is_empty() {
            out.dirs.extend_from_slice(&((entries.len() - 1) as u32).to_le_bytes());
            out.dirs.extend_from_slice(&0u32.to_le_bytes());
            out.dirs.extend_from_slice(&entries[0].3.to_le_bytes());
            for (name, at, kind, inode) in &entries {
                out.dirs.extend_from_slice(&(*at as u16).to_le_bytes());
                out.dirs.extend_from_slice(&((*inode as i64 - entries[0].3 as i64) as i16).to_le_bytes());
                out.dirs.extend_from_slice(&kind.to_le_bytes());
                out.dirs.extend_from_slice(&((name.len() - 1) as u16).to_le_bytes());
                out.dirs.extend_from_slice(name.as_bytes());
            }
        }
        let size = out.dirs.len() - listing_at;
        let at = out.inodes.len();
        out.next += 1;
        out.inodes.extend_from_slice(&1u16.to_le_bytes());
        out.inodes.extend_from_slice(&[0o755u16.to_le_bytes(), 0u16.to_le_bytes(), 0u16.to_le_bytes()].concat());
        out.inodes.extend_from_slice(&0u32.to_le_bytes());
        out.inodes.extend_from_slice(&out.next.to_le_bytes());
        out.inodes.extend_from_slice(&0u32.to_le_bytes()); // block_idx
        out.inodes.extend_from_slice(&2u32.to_le_bytes()); // link count
        out.inodes.extend_from_slice(&((size + 3) as u16).to_le_bytes());
        out.inodes.extend_from_slice(&(listing_at as u16).to_le_bytes());
        out.inodes.extend_from_slice(&0u32.to_le_bytes()); // parent
        at
    }
    let mut out = Out { inodes: Vec::new(), dirs: Vec::new(), next: 0, placed: &placed };
    let root_at = emit(&root, &mut out);
    assert!(out.inodes.len() < METADATA_MAX && out.dirs.len() < METADATA_MAX, "a stand-in holds only a few files");

    // The ELF header: 64 bytes, section headers ending at 64 + script.len().
    let mut elf = vec![0u8; 64];
    elf[..4].copy_from_slice(b"\x7fELF");
    elf[4] = 2;
    elf[5] = 1;
    elf[6] = 1;
    elf[8..11].copy_from_slice(b"AI\x02");
    elf.extend_from_slice(script);
    let shoff = elf.len() as u64;
    elf[0x28..0x30].copy_from_slice(&shoff.to_le_bytes());
    elf[0x3A..0x3C].copy_from_slice(&64u16.to_le_bytes());
    elf[0x3C..0x3E].copy_from_slice(&1u16.to_le_bytes());
    elf.extend_from_slice(&[0u8; 64]);

    // One metadata block: its 2-byte header (the uncompressed bit, or the
    // compressed size), then its bytes.
    let meta = |bytes: &[u8]| -> Vec<u8> {
        let (head, body) = match pack {
            Some(c) => {
                let z = pack_with(c, bytes);
                assert!(z.len() < 0x8000, "a stand-in metadata block fits");
                (z.len() as u16, z)
            }
            None => (0x8000u16 | bytes.len() as u16, bytes.to_vec()),
        };
        [&head.to_le_bytes()[..], &body[..]].concat()
    };
    let inode_block = meta(&out.inodes);
    let dirs = if out.dirs.is_empty() { vec![0u8] } else { out.dirs.clone() };
    let inode_table = 96 + data.len() as u64;
    let dir_table = inode_table + inode_block.len() as u64;
    let mut fs = vec![0u8; 96];
    fs.extend_from_slice(&data);
    fs.extend_from_slice(&inode_block);
    fs.extend_from_slice(&meta(&dirs));
    let (mut frag_count, mut frag_table) = (0u32, 0u64);
    if let Some((start, len)) = fragment_block {
        // One metadata block holding the one fragment entry, then the table
        // of pointers to such blocks.
        let entries_at = fs.len() as u64;
        let entry = [&start.to_le_bytes()[..], &len.to_le_bytes()[..], &0u32.to_le_bytes()[..]].concat();
        fs.extend_from_slice(&meta(&entry));
        frag_table = fs.len() as u64;
        fs.extend_from_slice(&entries_at.to_le_bytes());
        frag_count = 1;
    }
    fs[0..4].copy_from_slice(&SQUASHFS_MAGIC.to_le_bytes());
    fs[4..8].copy_from_slice(&out.next.to_le_bytes());
    fs[12..16].copy_from_slice(&BLOCK.to_le_bytes());
    fs[16..20].copy_from_slice(&frag_count.to_le_bytes());
    fs[20..22].copy_from_slice(&pack.unwrap_or(GZIP).to_le_bytes());
    fs[22..24].copy_from_slice(&17u16.to_le_bytes());
    fs[28..30].copy_from_slice(&4u16.to_le_bytes());
    fs[32..40].copy_from_slice(&(root_at as u64).to_le_bytes());
    fs[64..72].copy_from_slice(&inode_table.to_le_bytes());
    fs[72..80].copy_from_slice(&dir_table.to_le_bytes());
    fs[80..88].copy_from_slice(&frag_table.to_le_bytes());
    elf.extend_from_slice(&fs);
    elf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_appimage_is_read_by_its_contents() {
        let dir = tempfile::tempdir().unwrap();
        let ps2 = dir.path().join("Madden09.AppImage");
        std::fs::write(&ps2, stand_in_appimage(&["AppRun", "usr/bin/pscreen2-qt", "usr/lib/libx.so"], b"")).unwrap();
        assert_eq!(inspect(&ps2, "usr/bin/pscreen2-qt"), Kind::AppImage { holds: true });
        assert_eq!(inspect(&ps2, "usr/bin/dolphin-emu"), Kind::AppImage { holds: false });
        assert_eq!(inspect(&ps2, "usr/lib"), Kind::AppImage { holds: false }, "a folder is not the program");
        let other = dir.path().join("pscreen2-qt.AppImage");
        std::fs::write(&other, stand_in_appimage(&["AppRun", "usr/bin/dolphin-emu"], b"")).unwrap();
        assert_eq!(inspect(&other, "usr/bin/pscreen2-qt"), Kind::AppImage { holds: false });
        let script = dir.path().join("s");
        std::fs::write(&script, b"#!/bin/sh\n").unwrap();
        assert_eq!(inspect(&script, "usr/bin/pscreen2-qt"), Kind::Unknown);
        let iso = dir.path().join("g.iso");
        std::fs::write(&iso, vec![0u8; 4096]).unwrap();
        assert_eq!(inspect(&iso, "usr/bin/pscreen2-qt"), Kind::NotAProgram);
        // A damaged file system is Unknown, never a yes.
        let mut cut = stand_in_appimage(&["usr/bin/pscreen2-qt"], b"");
        cut.truncate(cut.len() - 20);
        let damaged = dir.path().join("cut.AppImage");
        std::fs::write(&damaged, cut).unwrap();
        assert_eq!(inspect(&damaged, "usr/bin/pscreen2-qt"), Kind::Unknown);
    }

    /// The files under a folder, with their bytes, whether stored as data
    /// blocks or packed in a compressed fragment; a damaged file system
    /// answers `None`, never a partial list.
    #[test]
    fn a_stand_in_appimages_files_are_read_with_their_bytes() {
        let dir = tempfile::tempdir().unwrap();
        for fragments in [false, true] {
            let path = dir.path().join(format!("p{fragments}.AppImage"));
            let files: [(&str, &[u8]); 4] = [
                ("usr/bin/pscreen2-qt", b"\x7fELF"),
                ("usr/bin/resources/vr-mods/public/SLUS-21770/madden09-deluxe--v1.yaml", b"SLUS-21770:\n  crcs: [0x3293EB6A]\n"),
                ("usr/bin/resources/vr-mods/public/SLUS-21770/notes.txt", b"not yaml"),
                ("usr/bin/resources/vr-mods/private/slus-21770/deep/x--v2.yaml", b"x: 1\n"),
            ];
            std::fs::write(&path, stand_in_appimage_with(&files, b"", fragments)).unwrap();
            let got = files_under(&path, "usr/bin/resources/vr-mods", |p| p.ends_with(".yaml")).unwrap();
            assert_eq!(
                got,
                vec![
                    ("private/slus-21770/deep/x--v2.yaml".to_string(), b"x: 1\n".to_vec()),
                    ("public/SLUS-21770/madden09-deluxe--v1.yaml".to_string(), b"SLUS-21770:\n  crcs: [0x3293EB6A]\n".to_vec()),
                ],
                "fragments {fragments}"
            );
            assert_eq!(files_under(&path, "usr/share/none", |_| true), Some(Vec::new()));
            assert_eq!(inspect(&path, "usr/bin/pscreen2-qt"), Kind::AppImage { holds: true });
            let mut cut = std::fs::read(&path).unwrap();
            cut.truncate(cut.len() - 12);
            let damaged = dir.path().join(format!("cut{fragments}.AppImage"));
            std::fs::write(&damaged, cut).unwrap();
            assert_eq!(files_under(&damaged, "usr/bin/resources/vr-mods", |p| p.ends_with(".yaml")), None);
        }
        let plain = dir.path().join("plain");
        std::fs::write(&plain, b"#!/bin/sh\n").unwrap();
        assert_eq!(files_under(&plain, "usr", |_| true), None);
    }

    /// A minimal Windows program's headers: `MZ`, `e_lfanew` = 0x80, and
    /// `PE\0\0` there with an x86_64 COFF machine. Nothing that could run.
    fn pe_bytes() -> Vec<u8> {
        let mut b = vec![0u8; 0x80 + 24];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        b
    }

    /// W2: PenguinScreen2 for Windows is `pscreen2-qt.exe`. On Windows a PE
    /// program is a program whose bytes cannot say which one it is, so the
    /// name decides (`pscreen2-qt.exe` is taken, `game.exe` refused). On any
    /// other system it cannot run, so it stays "not a program". A file that
    /// only starts with `MZ` is not a program anywhere.
    #[test]
    fn a_windows_program_is_a_program_on_windows_only() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("pscreen2-qt.exe");
        std::fs::write(&exe, pe_bytes()).unwrap();
        let other = dir.path().join("game.exe");
        std::fs::write(&other, pe_bytes()).unwrap();
        let mut mz = vec![0u8; 4096];
        mz[..2].copy_from_slice(b"MZ");
        let mz_only = dir.path().join("pscreen2-qt-mz.exe");
        std::fs::write(&mz_only, &mz).unwrap();
        assert_eq!(inspect(&mz_only, "usr/bin/pscreen2-qt"), Kind::NotAProgram, "MZ alone is not a PE program");
        assert!(crate::runtime::refuse_unless_penguinscreen2(&mz_only).is_err());
        if cfg!(windows) {
            assert_eq!(inspect(&exe, "usr/bin/pscreen2-qt"), Kind::Unknown);
            assert_eq!(crate::runtime::penguinscreen2_by_contents(&exe), None);
            crate::runtime::refuse_unless_penguinscreen2(&exe).expect("pscreen2-qt.exe is taken on Windows");
            assert!(crate::runtime::refuse_unless_penguinscreen2(&other).is_err(), "a PE not named PenguinScreen2 is refused");
        } else {
            assert_eq!(inspect(&exe, "usr/bin/pscreen2-qt"), Kind::NotAProgram);
            assert!(crate::runtime::refuse_unless_penguinscreen2(&exe).is_err(), "a Windows program cannot run here");
        }
    }

    /// The real thing, when one is at hand: `M3_REAL_APPIMAGE=<a PenguinScreen2 AppImage>`
    /// (gzip or zstd squashfs, compressed metadata). With
    /// `M3_REAL_TAKES_TEXTUREPACK=1` its version must also be 1.0 or later.
    #[test]
    #[ignore]
    fn a_real_penguinscreen2_appimage_holds_its_program() {
        let path = std::env::var_os("M3_REAL_APPIMAGE").expect("M3_REAL_APPIMAGE");
        let path = Path::new(&path);
        assert_eq!(inspect(path, "AppRun"), Kind::AppImage { holds: true });
        assert_eq!(inspect(path, "usr/bin/qt.conf"), Kind::AppImage { holds: true });
        assert_eq!(inspect(path, "usr/bin/dolphin-emu"), Kind::AppImage { holds: false });
        assert_eq!(crate::runtime::penguinscreen2_by_contents(path), Some(true));
        let names: Vec<_> = ["usr/bin/pscreen2-qt", "usr/bin/pcsx2-qt"].iter().map(|p| (p, inspect(path, p))).collect();
        println!("REAL {names:?}");
        let vrmods = files_under(path, "usr/bin/resources/vr-mods", |p| p.ends_with(".yaml")).expect("the bundled vr-mods read");
        println!("REAL vr-mods {} files, first {:?}", vrmods.len(), vrmods.first().map(|f| (&f.0, f.1.len())));
        println!("REAL version {:?}", crate::ps2_version::runtime_version(path));
        if std::env::var_os("M3_REAL_TAKES_TEXTUREPACK").is_some() {
            assert!(crate::mods::penguinscreen2::accepts_texture_pack_option(path), "the real AppImage takes -texturepack");
        }
    }

    /// PenguinScreen2 1.0rc4's AppImage is zstd (2026-12-15). A file system
    /// with every block compressed, by zstd or gzip, reads like the stand-in
    /// with plain metadata: the program, the vr-mods files with their bytes,
    /// and a 1.0rc4 metainfo, so it takes `-texturepack`. The same bytes
    /// marked with a compressor this module does not read (xz), or cut
    /// short, are Unknown and unread, never a yes.
    #[test]
    fn a_zstd_or_gzip_packed_appimage_is_read() {
        let dir = tempfile::tempdir().unwrap();
        // PenguinScreen2's metainfo, trimmed to its release line (the version
        // check's own tests build on Unix only, so not their helper).
        let meta = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<component type=\"desktop\">\n  <id>net.pcsx2.PCSX2</id>\n  \
                    <releases>\n    <release version=\"1.0rc4\" date=\"2026-12-14\" />\n  </releases>\n</component>\n";
        let yaml: &[u8] = b"SLUS-21770:\n  crcs: [0x3293EB6A]\n";
        let files: [(&str, &[u8]); 4] = [
            ("AppRun", b"#!/bin/sh\n"),
            ("usr/bin/pscreen2-qt", b"\x7fELF"),
            ("usr/bin/resources/vr-mods/public/SLUS-21770/madden09-deluxe--v1.yaml", yaml),
            ("usr/share/metainfo/net.pcsx2.PCSX2.appdata.xml", meta.as_bytes()),
        ];
        for compressor in [ZSTD, GZIP] {
            for fragments in [false, true] {
                let what = format!("compressor {compressor}, fragments {fragments}");
                let bytes = stand_in(&files, b"", fragments, Some(compressor));
                let path = dir.path().join(format!("c{compressor}-{fragments}.AppImage"));
                std::fs::write(&path, &bytes).unwrap();
                assert_eq!(inspect(&path, "usr/bin/pscreen2-qt"), Kind::AppImage { holds: true }, "{what}");
                assert_eq!(inspect(&path, "usr/bin/dolphin-emu"), Kind::AppImage { holds: false }, "{what}");
                assert_eq!(crate::runtime::penguinscreen2_by_contents(&path), Some(true), "{what}");
                assert_eq!(
                    files_under(&path, "usr/bin/resources/vr-mods", |p| p.ends_with(".yaml")),
                    Some(vec![("public/SLUS-21770/madden09-deluxe--v1.yaml".to_string(), yaml.to_vec())]),
                    "{what}"
                );
                assert!(crate::mods::penguinscreen2::accepts_texture_pack_option(&path), "{what}: a 1.0rc4 AppImage");

                let mut xz = bytes.clone();
                let at = squashfs_offset(&xz[..64]).unwrap() as usize + 20;
                xz[at..at + 2].copy_from_slice(&4u16.to_le_bytes());
                let other = dir.path().join(format!("xz{compressor}-{fragments}.AppImage"));
                std::fs::write(&other, &xz).unwrap();
                assert_eq!(inspect(&other, "usr/bin/pscreen2-qt"), Kind::Unknown, "{what}: marked xz");
                assert_eq!(files_under(&other, "usr/bin/resources/vr-mods", |_| true), None, "{what}: marked xz");
                assert!(!crate::mods::penguinscreen2::accepts_texture_pack_option(&other), "{what}: marked xz");

                let mut cut = bytes.clone();
                cut.truncate(cut.len() - 12);
                let damaged = dir.path().join(format!("cut{compressor}-{fragments}.AppImage"));
                std::fs::write(&damaged, cut).unwrap();
                if !fragments {
                    // Cut into the directory table (with fragments, the cut
                    // falls in the fragment table, which only files need).
                    assert_eq!(inspect(&damaged, "usr/bin/pscreen2-qt"), Kind::Unknown, "{what}: cut short");
                }
                assert_eq!(files_under(&damaged, "usr/bin/resources/vr-mods", |_| true), None, "{what}: cut short");
            }
        }
        // The public zstd stand-in is the same file system.
        assert_eq!(stand_in_appimage_zstd(&files, true), stand_in(&files, b"", true, Some(ZSTD)));
    }
}
