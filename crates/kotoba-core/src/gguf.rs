//! Minimal GGUF header reader for model identification.
//!
//! Only a few early string metadata entries (for example `general.basename`) are
//! needed to choose a prompt adapter. Tensor data and tokenizer arrays are skipped.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

const MAX_STRING: usize = 1024 * 1024;
const MAX_KEYS_SCANNED: usize = 256;

/// Read selected string metadata entries from a GGUF header.
///
/// Returns `None` when the file is missing, too short, not a GGUF file or malformed.
pub(crate) fn metadata_strings(path: &Path, keys: &[&str]) -> Option<BTreeMap<String, String>> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut magic = [0u8; 4];
    reader.read_exact(&mut magic).ok()?;
    if &magic != b"GGUF" {
        return None;
    }
    let _version = read_u32(&mut reader)?;
    let _tensor_count = read_u64(&mut reader)?;
    let kv_count = read_u64(&mut reader)? as usize;
    let mut found = BTreeMap::new();
    let limit = kv_count.min(MAX_KEYS_SCANNED);
    for _ in 0..limit {
        let key = read_string(&mut reader)?;
        let value_type = read_u32(&mut reader)?;
        if keys.iter().any(|k| *k == key) && value_type == 8 {
            let value = read_string(&mut reader)?;
            found.insert(key, value);
            if found.len() == keys.len() {
                break;
            }
        } else {
            skip_value(&mut reader, value_type, 0)?;
        }
    }
    Some(found)
}

fn read_exact<const N: usize>(reader: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    reader.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn read_u32(reader: &mut impl Read) -> Option<u32> {
    Some(u32::from_le_bytes(read_exact::<4>(reader)?))
}

fn read_u64(reader: &mut impl Read) -> Option<u64> {
    Some(u64::from_le_bytes(read_exact::<8>(reader)?))
}

fn read_string(reader: &mut impl Read) -> Option<String> {
    let len = read_u64(reader)? as usize;
    if len > MAX_STRING {
        return None;
    }
    let mut bytes = vec![0u8; len];
    reader.read_exact(&mut bytes).ok()?;
    String::from_utf8(bytes).ok()
}

fn skip<const N: usize>(reader: &mut impl Read) -> Option<()> {
    let mut bytes = [0u8; N];
    reader.read_exact(&mut bytes).ok()
}

fn skip_value(reader: &mut impl Read, value_type: u32, depth: usize) -> Option<()> {
    match value_type {
        0 | 1 | 7 => skip::<1>(reader),
        2 | 3 => skip::<2>(reader),
        4..=6 => skip::<4>(reader),
        8 => {
            let len = read_u64(reader)?;
            if len > MAX_STRING as u64 {
                return None;
            }
            skip_bytes(reader, len)
        }
        9 => {
            if depth > 4 {
                return None;
            }
            let element_type = read_u32(reader)?;
            let len = read_u64(reader)?;
            // Fast path for numeric arrays: seek over the whole payload.
            let element_size = match element_type {
                0 | 1 | 7 => Some(1u64),
                2 | 3 => Some(2),
                4..=6 => Some(4),
                10..=12 => Some(8),
                _ => None,
            };
            if let Some(size) = element_size {
                return skip_bytes(reader, len.checked_mul(size)?);
            }
            for _ in 0..len {
                skip_value(reader, element_type, depth + 1)?;
            }
            Some(())
        }
        10..=12 => skip::<8>(reader),
        _ => None,
    }
}

fn skip_bytes(reader: &mut impl Read, len: u64) -> Option<()> {
    let mut remaining = len;
    let mut buffer = [0u8; 4096];
    while remaining > 0 {
        let take = remaining.min(buffer.len() as u64) as usize;
        reader.read_exact(&mut buffer[..take]).ok()?;
        remaining -= take as u64;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn gguf_bytes(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u64).to_le_bytes());
        for (key, value) in entries {
            out.extend_from_slice(&(key.len() as u64).to_le_bytes());
            out.extend_from_slice(key.as_bytes());
            out.extend_from_slice(&8u32.to_le_bytes());
            out.extend_from_slice(&(value.len() as u64).to_le_bytes());
            out.extend_from_slice(value.as_bytes());
        }
        out
    }

    #[test]
    fn reads_selected_string_metadata_and_skips_arrays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.gguf");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"GGUF");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(&0u64.to_le_bytes());
        bytes.extend_from_slice(&4u64.to_le_bytes());
        // Key 1: string.
        bytes.extend_from_slice(&5u64.to_le_bytes());
        bytes.extend_from_slice(b"first");
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(&5u64.to_le_bytes());
        bytes.extend_from_slice(b"value");
        // Key 2: numeric array (types = u32, length 3).
        bytes.extend_from_slice(&6u64.to_le_bytes());
        bytes.extend_from_slice(b"ignore");
        bytes.extend_from_slice(&9u32.to_le_bytes());
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&3u64.to_le_bytes());
        bytes.extend_from_slice(&[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0]);
        // Key 3/4: target metadata.
        for (key, value) in [
            ("general.basename", "Hy-MT3"),
            ("general.name", "Hy MT3 7B"),
        ] {
            bytes.extend_from_slice(&(key.len() as u64).to_le_bytes());
            bytes.extend_from_slice(key.as_bytes());
            bytes.extend_from_slice(&8u32.to_le_bytes());
            bytes.extend_from_slice(&(value.len() as u64).to_le_bytes());
            bytes.extend_from_slice(value.as_bytes());
        }
        let mut file = File::create(&path).unwrap();
        file.write_all(&bytes).unwrap();
        let meta = metadata_strings(&path, &["general.basename", "general.name"]).unwrap();
        assert_eq!(meta["general.basename"], "Hy-MT3");
        assert_eq!(meta["general.name"], "Hy MT3 7B");
    }

    #[test]
    fn rejects_non_gguf() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.gguf");
        std::fs::write(&path, b"not a model").unwrap();
        assert!(metadata_strings(&path, &["general.basename"]).is_none());
        let good = gguf_bytes(&[("general.basename", "Hy-MT3")]);
        std::fs::write(&path, good).unwrap();
        assert_eq!(
            metadata_strings(&path, &["general.basename"])
                .unwrap()
                .get("general.basename")
                .map(String::as_str),
            Some("Hy-MT3")
        );
    }
}
