use anyhow::{Context, Result, bail};
use cranpose_plugin_process::Cancellation;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::Command,
};

/// The compiler and runtime protocol version tested together by the plugin.
pub const VERSION: &str = "0.7.10";

/// The dx source archive, fetched from crates.io before patching.
const DX_CRATE: &str = "https://static.crates.io/crates/dioxus-cli";

/// The Cargo response-file fix applied to the dx source.
const DX_PATCH: &str = include_str!("../../docs/dx-0.7.10-argfile.patch");

/// The largest dx source archive accepted, in bytes.
const MAX_CRATE: u64 = 64 * 1024 * 1024;

fn download_agent() -> ureq::Agent {
    use std::time::Duration;
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(180)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(10)))
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .build()
        .into()
}

/// The largest compiler archive the runner downloads, in bytes.
const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;

/// Reads a download in chunks so Ctrl+C stops it before the body timeout.
struct Download<'a, R> {
    reader: R,
    cancel: &'a Cancellation,
}
impl<R: Read> Read for Download<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "hot-patch compiler download cancelled",
            ));
        }
        self.reader.read(buffer)
    }
}

/// The directory name of a locally built compiler that captures Cargo
/// response files before hot patching.
fn patched_directory(target: &str) -> String {
    format!("dioxus-{VERSION}-patched-{target}")
}

/// Returns the locally built compiler with the response-file fix when installed.
pub fn patched(cache: &Path) -> Option<PathBuf> {
    let (target, _) = distribution(std::env::consts::OS, std::env::consts::ARCH).ok()?;
    let executable = if cfg!(windows) { "dx.exe" } else { "dx" };
    let path = cache.join(patched_directory(target)).join(executable);
    path.is_file().then_some(path)
}

/// Whether function-body hot patches can capture Cargo's `@argfile` arguments.
///
/// The stock 0.7.10 release cannot do this on Windows, so the caller uses the
/// watch-and-restart fallback unless a patched compiler or an explicit
/// `CRANPOSE_DX` override is available.
pub fn hot_patch_ready(cache: &Path) -> bool {
    std::env::var_os("CRANPOSE_DX").is_some() || patched(cache).is_some()
}

/// The target triple of the running host.
pub fn host_target() -> Result<&'static str> {
    Ok(distribution(std::env::consts::OS, std::env::consts::ARCH)?.0)
}

/// Where [`patched`] expects the compiler inside a tools cache.
pub fn patched_install_directory(tools: &Path) -> Result<PathBuf> {
    Ok(tools.join(patched_directory(host_target()?)))
}

/// Where and how to build the response-file patched compiler.
pub struct PatchedCompiler<'a> {
    /// Directory that receives the `dioxus-<version>-patched-<target>` tool folder.
    pub tools: &'a Path,
    /// Working directory for the dx source, its archive and the default target.
    pub work: &'a Path,
    /// Cargo target directory; defaults to `<work>/target`.
    pub target: Option<&'a Path>,
    /// Rebuild even when the patched compiler is already installed.
    pub force: bool,
}

/// Builds the pinned dx source with [`DX_PATCH`] and installs it into
/// [`PatchedCompiler::tools`], returning the executable path.
///
/// Every host builds the same source, so the fix is not machine-specific: a
/// fresh machine only repeats this one-time setup. Downloads are checksum-free
/// because the crate archive comes over HTTPS from crates.io and the build is
/// pinned by its `Cargo.lock`.
pub fn install_patched(
    build: &PatchedCompiler<'_>,
    cancel: &Cancellation,
    progress: &mut dyn FnMut(&str),
) -> Result<PathBuf> {
    let destination = patched_install_directory(build.tools)?;
    let executable = destination.join(if cfg!(windows) { "dx.exe" } else { "dx" });
    if executable.is_file() && !build.force {
        return Ok(executable);
    }
    if cancel.is_cancelled() {
        bail!("hot-patch compiler build cancelled");
    }
    fs::create_dir_all(build.work).with_context(|| format!("create {}", build.work.display()))?;
    let source = build.work.join(format!("dioxus-cli-{VERSION}"));
    if !source.join("Cargo.toml").is_file() {
        let archive = build.work.join(format!("dioxus-cli-{VERSION}.crate"));
        if !archive.is_file() {
            progress("Downloading the Dioxus CLI source");
            let url = format!("{DX_CRATE}/dioxus-cli-{VERSION}.crate");
            let mut response = download_agent()
                .get(&url)
                .call()
                .context("download the Dioxus CLI source")?;
            let mut bytes = Vec::new();
            Download {
                reader: response.body_mut().as_reader().take(MAX_CRATE + 1),
                cancel,
            }
            .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_CRATE {
                bail!("Dioxus CLI source archive is larger than 64 MiB");
            }
            fs::write(&archive, bytes).with_context(|| format!("write {}", archive.display()))?;
        }
        if cancel.is_cancelled() {
            bail!("hot-patch compiler build cancelled");
        }
        progress("Extracting the Dioxus CLI source");
        run(Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(build.work))?;
    }
    let marker = source.join(".cranpose-argfile-patch");
    if !marker.is_file() {
        progress("Applying the Windows hot-patch fix");
        let patch = build.work.join("dx-argfile.patch");
        fs::write(&patch, DX_PATCH).with_context(|| format!("write {}", patch.display()))?;
        run(Command::new("git")
            .arg("-C")
            .arg(&source)
            .arg("apply")
            .arg(&patch))?;
        fs::write(&marker, b"").with_context(|| format!("write {}", marker.display()))?;
    }
    if cancel.is_cancelled() {
        bail!("hot-patch compiler build cancelled");
    }
    let target = build
        .target
        .map_or_else(|| build.work.join("target"), Path::to_path_buf);
    progress("Building dx (one-time setup, several minutes on the first run)");
    run(Command::new("cargo")
        .args(["build", "--release", "--locked", "--bin", "dx"])
        .current_dir(&source)
        .env("CARGO_TARGET_DIR", &target))?;
    let built = target
        .join("release")
        .join(executable.file_name().context("compiler filename")?);
    if !built.is_file() {
        bail!("dx was not built at {}", built.display());
    }
    fs::create_dir_all(&destination)
        .with_context(|| format!("create {}", destination.display()))?;
    fs::copy(&built, &executable)
        .with_context(|| format!("install {} to {}", built.display(), executable.display()))?;
    progress("Hot-patch compiler ready");
    Ok(executable)
}

fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .with_context(|| format!("run {command:?}"))?;
    if !status.success() {
        bail!("{command:?} failed");
    }
    Ok(())
}

/// Resolves a verified compiler from the plugin cache, downloading it on first use.
pub fn ensure(cache: &Path, cancel: &Cancellation) -> Result<PathBuf> {
    if cancel.is_cancelled() {
        bail!("hot-patch compiler download cancelled");
    }
    if let Some(path) = std::env::var_os("CRANPOSE_DX") {
        let path = PathBuf::from(path);
        check_version(&path)?;
        return Ok(path);
    }
    if let Some(path) = patched(cache) {
        check_version(&path)?;
        return Ok(path);
    }
    let (target, expected) = distribution(std::env::consts::OS, std::env::consts::ARCH)?;
    let executable = if cfg!(windows) { "dx.exe" } else { "dx" };
    let directory = cache.join(format!("dioxus-{VERSION}-{target}"));
    let path = directory.join(executable);
    if path.is_file() {
        check_version(&path)?;
        return Ok(path);
    }
    fs::create_dir_all(&directory)?;
    let url = format!(
        "https://github.com/DioxusLabs/dioxus/releases/download/v{VERSION}/dx-{target}.zip"
    );
    let mut response = download_agent().get(&url).call()?;
    if cancel.is_cancelled() {
        bail!("hot-patch compiler download cancelled");
    }
    let mut bytes = Vec::new();
    Download {
        reader: response.body_mut().as_reader().take(MAX_ARCHIVE + 1),
        cancel,
    }
    .read_to_end(&mut bytes)?;
    if cancel.is_cancelled() {
        bail!("hot-patch compiler download cancelled");
    }
    if bytes.len() as u64 > MAX_ARCHIVE {
        bail!("hot-patch compiler archive is larger than 256 MiB");
    }
    verify_archive(&bytes, expected)?;
    if cancel.is_cancelled() {
        bail!("hot-patch compiler extraction cancelled");
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let index = (0..archive.len())
        .find(|index| {
            archive.by_index(*index).is_ok_and(|entry| {
                entry
                    .enclosed_name()
                    .is_some_and(|name| name.file_name().is_some_and(|name| name == executable))
            })
        })
        .context("compiler executable missing from release archive")?;
    if cancel.is_cancelled() {
        bail!("hot-patch compiler extraction cancelled");
    }
    cranpose_plugin_cache::publish_executable(&path, archive.by_index(index)?, check_version)?;
    Ok(path)
}

fn check_version(path: &Path) -> Result<()> {
    let output = Command::new(path)
        .arg("--version")
        .output()
        .context("start the hot-patch compiler")?;
    let version = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || version.split_whitespace().nth(1) != Some(VERSION) {
        bail!("expected Dioxus CLI {VERSION}, received {}", version.trim());
    }
    Ok(())
}

fn verify_archive(bytes: &[u8], expected: &str) -> Result<()> {
    let actual: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != expected {
        bail!("hot-patch compiler archive checksum mismatch");
    }
    Ok(())
}

fn distribution(os: &str, arch: &str) -> Result<(&'static str, &'static str)> {
    Ok(match (os, arch) {
        ("macos", "aarch64") => (
            "aarch64-apple-darwin",
            "4aff37aea6b8fbce7bee3f8bbbea1bd71f60e0fa09537f35759f6494da861e37",
        ),
        ("macos", "x86_64") => (
            "x86_64-apple-darwin",
            "b2751a700b8b02f85fcdd8fe6e63c20876b4af9f0921c5be4c703e6f872b67ee",
        ),
        ("linux", "aarch64") => (
            "aarch64-unknown-linux-gnu",
            "16985f1e1f88fbcf48f3a3cbdbb0c10c9673d0846d88cbc43783b92fd60c8c95",
        ),
        ("linux", "x86_64") => (
            "x86_64-unknown-linux-gnu",
            "61d2132eaf3cd70ca1ac89a7ecc891fcd770e917a5869e29d465459371b26c83",
        ),
        ("windows", "aarch64") => (
            "aarch64-pc-windows-msvc",
            "77e807cc7e5e036b3283186efd13fc2c2501f085ef93aaf817fd1728392f29a3",
        ),
        ("windows", "x86_64") => (
            "x86_64-pc-windows-msvc",
            "45eb4f87b7f86fdba8508ee7e0ef1f9e13cf8f2ffcc6a2d5858d0e8ea7dd1531",
        ),
        _ => bail!("hot reload is not available on {os}/{arch}"),
    })
}

#[cfg(test)]
#[path = "../tests/unit/toolchain.rs"]
mod tests;
