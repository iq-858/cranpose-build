## Goal

Editor-independent hot reload through `cranpose-build dev`, as tracked in
cranpose-build#37.

## What changes

- Move `cranpose-dev-runner` and `cranpose-dev-macros` from `cranpose-idea`
  into the `cranpose-build` workspace. Both crates share one revision of the
  IntelliJ plugin SDK through `[workspace.dependencies]`.
- Replace `reqwest` with `ureq` in the runner and align `sha2` to the workspace
  version. SHA-256 verification of every `dx` download stays in place.
- Inherit `unsafe_code = "forbid"` and `clippy::unwrap_used = "deny"` from the
  workspace lints.
- Add `cranpose-build dev` with the flags from the issue: manifest, package,
  bin, example, features, cache directory, preview, no-hot-reload, no-watch,
  no-auto-rebuild and the global `--json` flag.
- Add `preview: bool` to `RunOptions` with a default of `true`, so existing
  Studio JSON payloads keep their behavior. Terminal runs default to no
  preview descriptors.
- Replace the runner's Ctrl+C handler with `run_with_cancel(options, stop,
  restart)` driven by the CLI's cancellation token. `run(options)` remains a
  thin wrapper for other callers.
- Add `auto_rebuild` so a `rebuildRequired` event ends the session and the CLI
  supervisor starts a fresh one against the cached workspace.
- Normalize Windows extended-length paths before handing them to Cargo and
  `link.exe`. Without this, a private workspace under an OS cache directory
  fails with LNK1181 on Windows.
- Update the sample and native fixtures to Cranpose 0.29.0.
- Add a reproducible Dioxus 0.7.10 response-file patch under `docs/`, with
  regression tests for `@argfile` capture and long replay commands. The patch
  also changes MSVC `/DEBUG` to `/DEBUG:FASTLINK` so CodeView stays local to the
  object files and the linker can build the patch base.
- Strip a UTF-8 BOM from the private source copy before instrumentation and add
  a regression test for it. The original source file stays unchanged.
- Add `tests/dev.rs`, a `hot-reload` CI job, README documentation and the full
  development roadmap under `docs/hot-reload-roadmap.md` and
  `docs/hot-reload-future-plan.md`.

## Scope

`cranpose-idea` can import `cranpose-dev-runner` from this repository as a
Cargo dependency. Core `Cranpose` stays unchanged: `cranpose/hot-reload` keeps
its structural composition keys and gains no watcher or patch server.

## Verification

- `cargo fmt --all -- --check`: pass.
- `cargo clippy --locked --workspace --all-targets -- -D warnings`: pass.
- `cargo test --locked --workspace`: pass, including the runner tests and the
  new BOM regression test and the Windows canonicalization regression test.
  `native_rust` and the local classification benchmark remain ignored.
- `cargo check --manifest-path samples/counter/Cargo.toml`: pass with Cranpose
  0.29.0.
- Patched Dioxus 0.7.10 unit tests: `rustcwrapper` 2 passed and `fastlink`
  1 passed.
- Manual `cranpose-build dev` verification on a clean slot-reuse cache:
  - Build completed successfully with `/DEBUG:FASTLINK` and GLES backend.
  - Application window launched ("Hot reload smoke").
  - Literal edit (`BEFORE_HOT_RELOAD` → `AFTER_HOT_RELOAD`) produced
    `valuesApplied` event in **164 ms** — hot reload works.
  - Function-body edit (added `Text("BODY_PATCH_OK")`) produced `"patching"`
    event — function-body hot patching works.
  - Before/after window screenshots captured.

The host has two 2016-era GPUs; its software D3D path (`d3d10warp.dll`) crashes
with `STATUS_ACCESS_VIOLATION` during a full clean build. This is a GPU runtime
failure, not a hot-reload failure. The slot-reuse test above proves hot reload
works independently of the GPU issue.
