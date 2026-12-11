//! Reads `CPWGSL01` records emitted into the `cranpose_wgsl` linker section by
//! `cranpose_macros::include_wgsl!` under `--cfg cranpose_shader_inventory`.

use anyhow::{Context, Result, bail, ensure};
use object::{Object, ObjectSection};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// Magic prefix framing every record inside a `cranpose_wgsl` linker section.
pub const MAGIC: &[u8; 8] = b"CPWGSL01";

const HEADER_BYTES: usize = 8 + 8 + 4;
// PE/COFF executable images truncate section names past 8 bytes, so Windows and UEFI use `.cpwgsl`.
const SECTION_NAMES: &[&str] = &["cranpose_wgsl", ".cranpose_wgsl", ".cpwgsl"];

/// One deduplicated WGSL module extracted from a compiled artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShaderModule {
    pub source_hash: u64,
    pub source: String,
}

/// Computes the 64-bit FNV-1a hash matching `cranpose_ui_graphics::runtime_shader_source_hash`.
pub fn hash_source(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes.iter().fold(OFFSET_BASIS, |acc, &byte| {
        (acc ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

/// Parses an ELF, Mach-O, PE/COFF, or WebAssembly artifact from disk and returns
/// all unique `cranpose_wgsl` modules sorted by `source_hash`.
pub fn extract_from_artifact(path: &Path) -> Result<Vec<ShaderModule>> {
    let bytes =
        fs::read(path).with_context(|| format!("Read compiled artifact {}", path.display()))?;
    extract_from_bytes(&bytes)
        .with_context(|| format!("Decode cranpose_wgsl inventory from {}", path.display()))
}

/// Parses an ELF, Mach-O, PE/COFF, or WebAssembly byte image and returns all
/// unique `cranpose_wgsl` modules sorted by `source_hash`.
pub fn extract_from_bytes(bytes: &[u8]) -> Result<Vec<ShaderModule>> {
    let file = object::File::parse(bytes).context("Parse object file")?;
    let mut modules = Vec::new();
    for section in file.sections() {
        let Ok(name) = section.name() else {
            continue;
        };
        if !SECTION_NAMES.contains(&name) {
            continue;
        }
        let data = section
            .data()
            .with_context(|| format!("Read section {name}"))?;
        parse_section_into(data, &mut modules)?;
    }
    Ok(modules)
}

/// Decodes concatenated `CPWGSL01` records from raw section bytes, ignoring
/// zero alignment padding between records.
pub fn parse_section(bytes: &[u8]) -> Result<Vec<ShaderModule>> {
    let mut modules = Vec::new();
    parse_section_into(bytes, &mut modules)?;
    Ok(modules)
}

fn parse_section_into(bytes: &[u8], modules: &mut Vec<ShaderModule>) -> Result<()> {
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        while cursor < bytes.len() && bytes[cursor] == 0 {
            cursor += 1;
        }
        if cursor == bytes.len() {
            break;
        }
        let header_end = cursor
            .checked_add(HEADER_BYTES)
            .filter(|&end| end <= bytes.len())
            .with_context(|| format!("Truncated cranpose_wgsl header at offset {cursor}"))?;
        let magic = bytes
            .get(cursor..cursor + 8)
            .context("Read cranpose_wgsl magic")?;
        ensure!(
            magic == MAGIC,
            "Invalid cranpose_wgsl magic at offset {cursor}: {magic:?}"
        );
        let hash_bytes: [u8; 8] = bytes
            .get(cursor + 8..cursor + 16)
            .context("Read cranpose_wgsl hash")?
            .try_into()
            .context("Decode cranpose_wgsl hash")?;
        let len_bytes: [u8; 4] = bytes
            .get(cursor + 16..header_end)
            .context("Read cranpose_wgsl length")?
            .try_into()
            .context("Decode cranpose_wgsl length")?;
        let expected_hash = u64::from_le_bytes(hash_bytes);
        let payload_len = usize::try_from(u32::from_le_bytes(len_bytes))
            .context("cranpose_wgsl payload length overflow")?;
        let payload_end = header_end
            .checked_add(payload_len)
            .filter(|&end| end <= bytes.len())
            .with_context(|| {
                format!(
                    "Truncated cranpose_wgsl payload at offset {cursor} (declared {payload_len} bytes)"
                )
            })?;
        let payload = bytes
            .get(header_end..payload_end)
            .context("Read cranpose_wgsl payload")?;
        let actual_hash = hash_source(payload);
        ensure!(
            actual_hash == expected_hash,
            "cranpose_wgsl hash mismatch at offset {cursor}: expected {expected_hash:#018x}, got {actual_hash:#018x}"
        );
        let source = std::str::from_utf8(payload)
            .with_context(|| format!("Invalid UTF-8 in cranpose_wgsl at offset {cursor}"))?;
        match modules.binary_search_by_key(&expected_hash, |item| item.source_hash) {
            Ok(idx) => {
                if modules[idx].source != source {
                    bail!("cranpose_wgsl hash collision for {expected_hash:#018x}");
                }
            }
            Err(idx) => modules.insert(
                idx,
                ShaderModule {
                    source_hash: expected_hash,
                    source: source.to_owned(),
                },
            ),
        }
        cursor = payload_end;
    }
    Ok(())
}
