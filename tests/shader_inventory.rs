use anyhow::{Context, Result};
use cranpose_build::{Cancellation, Platform, shader_inventory, tools};
#[cfg(target_os = "macos")]
use cranpose_build::{Host, Request, engine};
use std::{fs, process::Command};

fn encode_record(source: &str) -> Result<Vec<u8>> {
    let hash = shader_inventory::hash_source(source.as_bytes());
    let len = u32::try_from(source.len()).context("shader exceeds u32")?;
    let mut out = Vec::with_capacity(20 + source.len());
    out.extend_from_slice(shader_inventory::MAGIC);
    out.extend_from_slice(&hash.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(source.as_bytes());
    Ok(out)
}

#[test]
fn extracts_inventory_records_from_compiled_native_binary() -> Result<()> {
    let first = "\nfn first() -> f32 { return 1.0; }\n";
    let second = "\nfn second() -> f32 { return 2.0; }\n";
    let rec_a = encode_record(first)?;
    let rec_b = encode_record(second)?;

    let root = tempfile::Builder::new()
        .prefix("cranpose inv spaces ")
        .tempdir()?;
    fs::write(
        root.path().join("main.rs"),
        format!(
            "#[cfg_attr(any(target_os = \"macos\", target_os = \"ios\"), unsafe(link_section = \"__DATA,cranpose_wgsl\"))]\n\
             #[cfg_attr(not(any(target_os = \"macos\", target_os = \"ios\")), unsafe(link_section = \".cranpose_wgsl\"))]\n\
             #[used]\n\
             static REC_A: [u8; {}] = {:?};\n\
             #[cfg_attr(any(target_os = \"macos\", target_os = \"ios\"), unsafe(link_section = \"__DATA,cranpose_wgsl\"))]\n\
             #[cfg_attr(not(any(target_os = \"macos\", target_os = \"ios\")), unsafe(link_section = \".cranpose_wgsl\"))]\n\
             #[used]\n\
             static REC_B: [u8; {}] = {:?};\n\
             #[cfg_attr(any(target_os = \"macos\", target_os = \"ios\"), unsafe(link_section = \"__DATA,cranpose_wgsl\"))]\n\
             #[cfg_attr(not(any(target_os = \"macos\", target_os = \"ios\")), unsafe(link_section = \".cranpose_wgsl\"))]\n\
             #[used]\n\
             static REC_DUP: [u8; {}] = {:?};\n\
             fn main() {{}}\n",
            rec_a.len(),
            rec_a,
            rec_b.len(),
            rec_b,
            rec_a.len(),
            rec_a,
        ),
    )?;
    let out_bin = root
        .path()
        .join(if cfg!(windows) { "app.exe" } else { "app" });
    let status = Command::new("rustc")
        .args(["--edition=2024", "-o"])
        .arg(&out_bin)
        .arg(root.path().join("main.rs"))
        .status()?;
    assert!(status.success(), "rustc failed on inventory fixture");

    let modules = shader_inventory::extract_from_artifact(&out_bin)?;
    let mut expected = vec![
        shader_inventory::ShaderModule {
            source_hash: shader_inventory::hash_source(first.as_bytes()),
            source: first.to_owned(),
        },
        shader_inventory::ShaderModule {
            source_hash: shader_inventory::hash_source(second.as_bytes()),
            source: second.to_owned(),
        },
    ];
    expected.sort_by_key(|item| item.source_hash);
    assert_eq!(modules, expected);

    fs::write(root.path().join("plain.rs"), "fn main() {}\n")?;
    let plain_bin = root
        .path()
        .join(if cfg!(windows) { "plain.exe" } else { "plain" });
    let plain_status = Command::new("rustc")
        .args(["--edition=2024", "-o"])
        .arg(&plain_bin)
        .arg(root.path().join("plain.rs"))
        .status()?;
    assert!(plain_status.success());
    assert!(shader_inventory::extract_from_artifact(&plain_bin)?.is_empty());
    Ok(())
}

#[test]
fn rejects_corrupted_inventory_section_bytes() -> Result<()> {
    let valid = encode_record("fn x() {}\n")?;

    let mut bad_magic = valid.clone();
    bad_magic[0] = b'X';
    assert!(shader_inventory::parse_section(&bad_magic).is_err());

    let mut bad_hash = valid.clone();
    bad_hash[10] ^= 0x55;
    assert!(shader_inventory::parse_section(&bad_hash).is_err());

    let truncated = valid.get(..valid.len() - 2).context("slice truncated")?;
    assert!(shader_inventory::parse_section(truncated).is_err());
    Ok(())
}

#[test]
fn android_doctor_reports_optional_spirv_opt() {
    let report = tools::doctor(Platform::Android, &Cancellation::default());
    assert!(
        report
            .checks
            .iter()
            .any(|check| check.name == "spirv-opt (optional)")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_package_copies_staged_metal_binary_archives() -> Result<()> {
    let root = tempfile::Builder::new()
        .prefix("cranpose metallib spaces ")
        .tempdir()?;
    fs::create_dir(root.path().join("src"))?;
    fs::write(
        root.path().join("Cargo.toml"),
        "[package]\nname='archive-fixture'\nversion='0.1.0'\nedition='2024'\n",
    )?;
    fs::write(root.path().join("src/main.rs"), "fn main() {}\n")?;
    let status = Command::new(tools::tool("cargo")?)
        .args(["generate-lockfile", "--offline"])
        .current_dir(root.path())
        .status()?;
    assert!(status.success());

    let target_dir = root.path().join("custom target");
    let shader_dir = target_dir.join("cranpose-shaders");
    fs::create_dir_all(&shader_dir)?;
    fs::write(shader_dir.join("framework.binary.metallib"), b"MTLB-STUB")?;
    fs::write(shader_dir.join("ignored.tmp"), b"skip")?;

    let mut request = Request::new(root.path().join("Cargo.toml"), Host::default().native());
    request.target_dir = Some(target_dir);
    let artifact = engine::build(&request, &Cancellation::default(), |_| {})?;
    let resources = artifact.path.join("Contents/Resources");
    assert_eq!(
        fs::read(resources.join("framework.binary.metallib"))?,
        b"MTLB-STUB"
    );
    assert!(!resources.join("ignored.tmp").exists());
    Ok(())
}
