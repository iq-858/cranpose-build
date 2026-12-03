//! Standalone development runner shared with Cranpose Studio.

use anyhow::{Context, Result, bail};
use cranpose_dev_runner::runner;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use crate::{Cancellation, Host, Request, project};

/// Options for `cranpose-build dev`.
#[derive(Clone, Debug)]
pub struct DevRequest {
    /// Path to the application's `Cargo.toml`.
    pub manifest_path: PathBuf,
    /// Package to run, resolved from the workspace when omitted.
    pub package: Option<String>,
    /// Binary target, resolved from the package when omitted.
    pub bin: Option<String>,
    /// Example target. Pass this instead of `bin`.
    pub example: Option<String>,
    /// Comma-separated Cargo features.
    pub features: Vec<String>,
    /// Directory for the private workspace and downloaded tools.
    pub cache_dir: Option<PathBuf>,
    /// Enable preview descriptors and recomposition counters.
    pub preview: bool,
    /// Disable live patching and use Cargo watch-and-restart.
    pub no_hot_reload: bool,
    /// Disable file watching.
    pub no_watch: bool,
    /// Report structural edits without restarting the process.
    pub no_auto_rebuild: bool,
    /// Emit the Studio JSON event stream instead of terminal progress.
    pub json: bool,
}

/// Runs a desktop Cranpose application with editor-independent hot reload.
pub fn run(request: &DevRequest, cancel: &Cancellation) -> Result<()> {
    if request.bin.is_some() && request.example.is_some() {
        bail!("pass either --bin or --example, not both");
    }
    let manifest = request
        .manifest_path
        .canonicalize()
        .context("find Cargo.toml")?;
    let root = manifest
        .parent()
        .context("Cargo.toml has no parent directory")?
        .to_owned();
    let metadata_request = Request {
        manifest: manifest.clone(),
        package: request.package.clone(),
        binary: request.bin.clone(),
        platform: Host::default().native(),
        release: false,
        offline: false,
        target_dir: None,
        output_dir: None,
        device: None,
    };
    let project = project::Project::load(&metadata_request, cancel)?;
    let (target, kind) = if let Some(example) = &request.example {
        (example.clone(), "example")
    } else {
        let bin = request
            .bin
            .clone()
            .map(Ok)
            .unwrap_or_else(|| project.binary(&metadata_request))?;
        (bin, "bin")
    };
    // `original` is the Cargo workspace root, not `manifest.parent()`, so
    // workspace-member manifests are handled correctly. `plain_path` strips
    // Windows extended-length prefixes so containment checks compare reliably.
    let original = cranpose_dev_runner::workspace::plain_path(
        root.canonicalize().unwrap_or_else(|_| root.clone()),
    );
    let cache = request
        .cache_dir
        .clone()
        .unwrap_or_else(|| crate::tools::managed_root().join("dev"));
    let cache = cranpose_dev_runner::workspace::plain_path(cache);
    // Check containment BEFORE creating any directory; reject instead of
    // mutating the workspace, and never panic on I/O errors.
    let cache_absolute = if cache.is_absolute() {
        cache.clone()
    } else {
        std::env::current_dir()
            .context("resolve current directory")?
            .join(&cache)
    };
    if cache_absolute.starts_with(&original) {
        bail!("development cache must be outside the application workspace");
    }
    std::fs::create_dir_all(&cache_absolute).context("create development cache")?;
    let cache = cranpose_dev_runner::workspace::plain_path(
        cache_absolute
            .canonicalize()
            .context("canonicalize development cache")?,
    );
    if cache.starts_with(&original) {
        bail!("development cache resolves inside the application workspace");
    }

    let stop = Arc::new(AtomicBool::new(false));
    let restart = Arc::new(AtomicBool::new(false));
    let token = Arc::clone(&stop);
    let watcher = cancel.clone();
    thread::spawn(move || {
        while !watcher.is_cancelled() && !token.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(100));
        }
        token.store(true, Ordering::Release);
    });

    loop {
        stop.store(false, Ordering::Release);
        restart.store(false, Ordering::Release);
        let options = runner::RunOptions {
            root: original.clone(),
            package: project.package.name.to_string(),
            target: target.clone(),
            kind: kind.to_string(),
            cache: cache.clone(),
            features: request.features.clone(),
            hot_reload: !request.no_hot_reload,
            watch: !request.no_watch,
            preview: request.preview,
            json: request.json,
            auto_rebuild: !request.no_auto_rebuild,
        };
        runner::run_with_cancel(options, Arc::clone(&stop), Arc::clone(&restart))?;
        if !restart.load(Ordering::Acquire) || cancel.is_cancelled() {
            break;
        }
    }
    Ok(())
}
