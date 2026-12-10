use anyhow::{Context, Result, bail, ensure};
use cranpose_plugin_process::Cancellation;
use std::{fs, path::PathBuf};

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
    let work = work_dir.unwrap_or_else(|| cranpose_build::tools::managed_root().join("dx-build"));
    let executable = cranpose_dev_runner::toolchain::install_patched(
        &cranpose_dev_runner::toolchain::PatchedCompiler {
            tools: &tools,
            work: &work,
            target: target_dir.as_deref(),
            force,
        },
        &Cancellation::default(),
        &mut |message| eprintln!("{message}"),
    )?;
    println!("{}", executable.display());
    Ok(())
}
