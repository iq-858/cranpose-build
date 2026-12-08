use anyhow::{Context, Result, bail, ensure};
use std::{fs, path::PathBuf, process::Command};

const DX_VERSION: &str = "0.7.10";
const DX_PATCH: &str = include_str!("../../docs/dx-0.7.10-argfile.patch");

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("package") => package(&args[1..]),
        Some("dx") => dx(&args[1..]),
        _ => bail!(
            "Usage: cargo run -p cranpose-build-xtask -- package <target-triple> <output-directory> | dx [--install-dir <directory>] [--work-dir <directory>] [--target-dir <directory>] [--force]"
        ),
    }
}

fn package(args: &[String]) -> Result<()> {
    ensure!(
        args.len() == 2,
        "Usage: cargo run -p cranpose-build-xtask -- package <target-triple> <output-directory>"
    );
    let triple = &args[0];
    ensure!(
        cranpose_build::Platform::ALL
            .iter()
            .any(|p| p.triple() == triple),
        "Unknown target triple"
    );
    let filename = if triple.contains("windows") {
        "cranpose-build.exe"
    } else {
        "cranpose-build"
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("Workspace directory")?
        .to_owned();
    let source = root
        .join("target")
        .join(triple)
        .join("release")
        .join(filename);
    ensure!(source.is_file(), "Build {} first", source.display());
    let output = PathBuf::from(&args[1]);
    fs::create_dir_all(&output)?;
    let zip = output.join(format!("cranpose-build-{triple}.zip"));
    cranpose_build::engine::archive_path(&source, &zip)?;
    fs::write(
        zip.with_extension("zip.sha256"),
        format!(
            "{}  {}\n",
            cranpose_build::engine::hash(&zip)?,
            zip.file_name()
                .context("Archive filename")?
                .to_string_lossy()
        ),
    )?;
    println!("{}", zip.display());
    Ok(())
}

/// Builds and installs the Dioxus CLI with the Cargo response-file fix.
fn dx(args: &[String]) -> Result<()> {
    let mut install_dir = None;
    let mut work_dir = None;
    let mut target_dir = None;
    let mut force = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--install-dir" => {
                install_dir = Some(PathBuf::from(
                    args.get(index + 1).context("--install-dir needs a path")?,
                ));
                index += 2;
            }
            "--work-dir" => {
                work_dir = Some(PathBuf::from(
                    args.get(index + 1).context("--work-dir needs a path")?,
                ));
                index += 2;
            }
            "--target-dir" => {
                target_dir = Some(PathBuf::from(
                    args.get(index + 1).context("--target-dir needs a path")?,
                ));
                index += 2;
            }
            "--force" => {
                force = true;
                index += 1;
            }
            option => bail!("Unknown dx option {option}"),
        }
    }
    let tools = install_dir.unwrap_or_else(|| {
        cranpose_build::tools::managed_root()
            .join("dev")
            .join("tools")
    });
    let destination = cranpose_dev_runner::toolchain::patched_install_directory(&tools)?;
    let executable = destination.join(if cfg!(windows) { "dx.exe" } else { "dx" });
    if executable.is_file() && !force {
        println!("{}", executable.display());
        return Ok(());
    }
    let work = work_dir.unwrap_or_else(|| cranpose_build::tools::managed_root().join("dx-build"));
    fs::create_dir_all(&work)?;
    let source = work.join(format!("dioxus-cli-{DX_VERSION}"));
    if !source.join("Cargo.toml").is_file() {
        let archive = work.join(format!("dioxus-cli-{DX_VERSION}.crate"));
        if !archive.is_file() {
            cranpose_build::download::fetch(
                &format!(
                    "https://static.crates.io/crates/dioxus-cli/dioxus-cli-{DX_VERSION}.crate"
                ),
                &archive,
            )?;
        }
        run(Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&work))?;
    }
    let marker = source.join(".cranpose-argfile-patch");
    if !marker.is_file() {
        let patch = work.join("dx-argfile.patch");
        fs::write(&patch, DX_PATCH)?;
        run(Command::new("git")
            .arg("-C")
            .arg(&source)
            .arg("apply")
            .arg(&patch))?;
        fs::write(&marker, b"")?;
    }
    let target = target_dir.unwrap_or_else(|| work.join("target"));
    run(Command::new("cargo")
        .args(["build", "--release", "--locked", "--bin", "dx"])
        .current_dir(&source)
        .env("CARGO_TARGET_DIR", &target))?;
    let built = target
        .join("release")
        .join(executable.file_name().context("Compiler filename")?);
    ensure!(built.is_file(), "dx was not built at {}", built.display());
    fs::create_dir_all(&destination)?;
    fs::copy(&built, &executable)?;
    println!("{}", executable.display());
    Ok(())
}

fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("Run {command:?}"))?;
    ensure!(status.success(), "{command:?} failed");
    Ok(())
}
