//! Minimal ZIP support for the `compat` toolset (STORE method only).
//!
//! Writing and reading stored entries is implemented in-crate so the binary
//! stays dependency-light. Archives containing DEFLATE entries are detected;
//! extraction falls back to the system `unzip` executable in that case
//! (see `fs_compat::unzip_file`).

use std::path::{Component, Path};

const SIG_LOCAL: u32 = 0x0403_4b50;
const SIG_CENTRAL: u32 = 0x0201_4b50;
const SIG_EOCD: u32 = 0x0605_4b50;
const DOS_DATE_1980: u16 = 0x0021;
const DOS_TIME_ZERO: u16 = 0x0000;

/// One entry parsed from the central directory.
#[derive(Debug, Clone)]
pub struct ZipEntryInfo {
    pub name: String,
    pub method: u16,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    pub local_header_offset: u32,
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = if crc & 1 != 0 { 0xEDB8_8320 } else { 0 };
            crc = (crc >> 1) ^ mask;
        }
    }
    !crc
}

/// Build a STORE-method ZIP archive from `(entry_name, bytes)` pairs.
pub fn build_stored_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = data.len() as u32;
        let offset = out.len() as u32;

        // Local file header
        out.extend_from_slice(&SIG_LOCAL.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
        out.extend_from_slice(&0u16.to_le_bytes()); // method: store
        out.extend_from_slice(&DOS_TIME_ZERO.to_le_bytes());
        out.extend_from_slice(&DOS_DATE_1980.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory record
        central.extend_from_slice(&SIG_CENTRAL.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // method: store
        central.extend_from_slice(&DOS_TIME_ZERO.to_le_bytes());
        central.extend_from_slice(&DOS_DATE_1980.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    out.extend_from_slice(&SIG_EOCD.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

fn read_u16(data: &[u8], off: usize) -> Option<u16> {
    data.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    data.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Parse the central directory and return metadata for every entry.
pub fn list_entries(data: &[u8]) -> Result<Vec<ZipEntryInfo>, String> {
    if data.len() < 22 {
        return Err("Not a zip archive (too small)".to_string());
    }
    let min_eocd = data.len().saturating_sub(65_557);
    let mut eocd = None;
    for pos in (min_eocd..=data.len() - 22).rev() {
        if read_u32(data, pos) == Some(SIG_EOCD) {
            eocd = Some(pos);
            break;
        }
    }
    let eocd = eocd.ok_or_else(|| "Not a zip archive (EOCD not found)".to_string())?;
    let total = read_u16(data, eocd + 10).ok_or_else(|| "Malformed EOCD".to_string())? as usize;
    let cd_offset = read_u32(data, eocd + 16).ok_or_else(|| "Malformed EOCD".to_string())? as usize;

    let mut entries = Vec::with_capacity(total);
    let mut pos = cd_offset;
    for _ in 0..total {
        if read_u32(data, pos) != Some(SIG_CENTRAL) {
            return Err("Malformed central directory".to_string());
        }
        let method = read_u16(data, pos + 10).ok_or_else(|| "Malformed entry".to_string())?;
        let compressed_size =
            read_u32(data, pos + 20).ok_or_else(|| "Malformed entry".to_string())?;
        let uncompressed_size =
            read_u32(data, pos + 24).ok_or_else(|| "Malformed entry".to_string())?;
        let name_len =
            read_u16(data, pos + 28).ok_or_else(|| "Malformed entry".to_string())? as usize;
        let extra_len =
            read_u16(data, pos + 30).ok_or_else(|| "Malformed entry".to_string())? as usize;
        let comment_len =
            read_u16(data, pos + 32).ok_or_else(|| "Malformed entry".to_string())? as usize;
        let local_header_offset =
            read_u32(data, pos + 42).ok_or_else(|| "Malformed entry".to_string())?;
        let name_start = pos + 46;
        let name_bytes = data
            .get(name_start..name_start + name_len)
            .ok_or_else(|| "Truncated zip entry name".to_string())?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        entries.push(ZipEntryInfo {
            name,
            method,
            compressed_size,
            uncompressed_size,
            local_header_offset,
        });
        pos = name_start + name_len + extra_len + comment_len;
    }
    Ok(entries)
}

/// Reject archive member names that would escape the extraction directory.
pub fn validate_entry_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 4096 {
        return Err(format!("Invalid zip entry name: {name:?}"));
    }
    if name.starts_with('/') || name.contains('\\') {
        return Err(format!("Unsafe zip entry name: {name}"));
    }
    for component in Path::new(name).components() {
        match component {
            Component::ParentDir => return Err(format!("Unsafe zip entry name: {name}")),
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe zip entry name: {name}"))
            }
            _ => {}
        }
    }
    Ok(())
}

/// Extract STORE-method entries into `out_dir`; returns number of files written.
/// Fails with a marker error if any entry uses a compression method other than 0.
pub fn extract_stored_zip(data: &[u8], out_dir: &Path) -> Result<usize, String> {
    let entries = list_entries(data)?;
    for entry in &entries {
        validate_entry_name(&entry.name)?;
        if entry.method != 0 {
            return Err(format!("ENTRY_NOT_STORED:{}", entry.name));
        }
    }
    let mut written = 0usize;
    for entry in &entries {
        if entry.name.ends_with('/') {
            continue;
        }
        let off = entry.local_header_offset as usize;
        if read_u32(data, off) != Some(SIG_LOCAL) {
            return Err(format!("Malformed local header for {}", entry.name));
        }
        let name_len =
            read_u16(data, off + 26).ok_or_else(|| "Malformed local header".to_string())? as usize;
        let extra_len =
            read_u16(data, off + 28).ok_or_else(|| "Malformed local header".to_string())? as usize;
        let data_start = off + 30 + name_len + extra_len;
        let data_end = data_start + entry.compressed_size as usize;
        let content = data
            .get(data_start..data_end)
            .ok_or_else(|| format!("Truncated data for {}", entry.name))?;
        if content.len() != entry.uncompressed_size as usize {
            return Err(format!("Size mismatch for {}", entry.name));
        }
        if crc32(content) != read_u32(data, off + 14).unwrap_or(0) {
            return Err(format!("CRC mismatch for {}", entry.name));
        }
        let target = out_dir.join(&entry.name);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&target, content).map_err(|e| e.to_string())?;
        written += 1;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_stored_zip() {
        let entries = vec![
            ("a.txt".to_string(), b"hello".to_vec()),
            ("dir/b.bin".to_string(), vec![0u8, 1, 2, 3]),
        ];
        let zip = build_stored_zip(&entries);
        let infos = list_entries(&zip).unwrap();
        assert_eq!(infos.len(), 2);
        assert_eq!(infos[0].name, "a.txt");
        assert_eq!(infos[0].method, 0);
        assert_eq!(infos[1].compressed_size, 4);

        let dir = std::env::temp_dir().join(format!("zip-min-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let written = extract_stored_zip(&zip, &dir).unwrap();
        assert_eq!(written, 2);
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"hello");
        assert_eq!(
            std::fs::read(dir.join("dir/b.bin")).unwrap(),
            vec![0u8, 1, 2, 3]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_traversal_and_garbage() {
        assert!(validate_entry_name("../escape").is_err());
        assert!(validate_entry_name("/abs").is_err());
        assert!(validate_entry_name("a\\b").is_err());
        assert!(validate_entry_name("ok/file.txt").is_ok());
        assert!(list_entries(b"not a zip").is_err());
    }

    #[test]
    fn crc32_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
