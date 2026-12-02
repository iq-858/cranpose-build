# Editor-independent hot-reload roadmap

Scope: development tooling only. The core `Cranpose` crate keeps one framework
contract: `cranpose/hot-reload` changes composition keys to source-structure keys
and disables constant-modifier caching. File watching, patch transports, compiler
downloads and rebuild decisions live in `cranpose-build` and the shared SDK crates.

## Current state

- `cranpose-dev-runner` and `cranpose-dev-macros` are workspace members of
  `cranpose-build`. `cranpose-idea` can import them as Cargo dependencies.
- `cranpose-build dev` starts a desktop application in a normal window with no
  IDE, JVM or `CRANPOSE_EMBED_*` variables.
- The runner copies the application into a private workspace, instruments
  composables, applies live literal values through an authenticated loopback
  bridge, patches function bodies with Dioxus `dx` and Subsecond, classifies
  structural edits, recovers from syntax errors and rebuilds on demand.
- Both Studio and the CLI consume the same `cranposeDev` JSON event stream.

## Phase 1: extraction parity

Owner: build tooling.

- Keep all existing `dev-runner/tests` fixtures moving with the crates.
- Replace `reqwest` with `ureq`; keep one HTTP client in the workspace.
- Keep SHA-256 verification of every `dx` distribution.
- Align `sha2` to one workspace version and inherit `unsafe_code = "forbid"`
  and `clippy::unwrap_used = "deny"` from the workspace lints.
- Acceptance: `cargo test --workspace` and `cargo clippy --workspace --all-targets
  -- -D warnings` pass on Windows, macOS and Linux.

Evidence: test log and `cargo clippy` output in the pull request.

## Phase 2: standalone supervisor

Owner: build tooling.

- `cranpose-build dev` resolves package, binary or example from Cargo metadata.
- `--preview` is off by default for terminal runs and on for Studio JSON runs.
- `run_with_cancel` takes a caller-owned cancellation token; the CLI owns the
  single Ctrl+C handler.
- On `rebuildRequired`, stop the child process tree, release the workspace lease,
  keep the dependency cache and start a fresh session. `--no-auto-rebuild`
  reports the reason without restarting.
- Acceptance: structural edit restarts once; syntax error keeps the last valid
  process alive; Ctrl+C terminates the whole process tree; the application
  workspace and `Cargo.lock` remain byte-identical.

Evidence: integration test under `tests/` with a temporary application.

## Phase 3: measured hot-patch latency

Owner: performance.

- Emit `valuesApplied`, `patching`, `startupPhase` and `rebuildRequired` with
  monotonic timestamps, not wall-clock strings.
- Record four numbers per edit: save to event, event to bridge delivery, bridge
  delivery to recomposition, recomposition to next presented frame.
- Keep every second of a launch in the report. No data is dropped.
- Measure on the slowest shipped desktop device against the previous release.
  Desktop CI numbers do not stand in for device numbers.
- Budget: one literal edit must reach the next frame inside one frame interval
  on the target device. A missed budget is a tracked issue, not a silent pass.
- Acceptance: evidence file with A/B runs, temperatures where available and a
  named owner for each regression.

Evidence: `docs/evidence/hot_patch_latency.md` and nightly dashboard entries.

## Phase 4: expand what a live edit can change

Owner: runner and macros.

Current support: string, number, bool, char, color literals written directly in
composable bodies. Next:

- `format!` text without recompiling: instrument the format string and keep the
  argument expressions as state reads.
- Stable literal identity independent of line and column. Key by composable
  definition, literal kind and ordinal among same-kind siblings. The migration
  keeps old line keys for one release and then drops them.
- Literals in nested local functions and composable closures.
- Modifier chains of constants and `TextStyle` fields as one value slot.
- Report unsupported edits through `restartRequired` with a human reason.

Acceptance: each new edit class gets an integration test that patches the public
surface and a rejection test that proves the old path is gone.

## Phase 5: function-body patches

Owner: runner.

- Pin one `dx` version per runner release; verify SHA-256 before execution.
- On Windows, expand Cargo `@argfile` input before captures and use response
  files for long replay commands. Keep the patch and regression tests in
  `docs/dx-0.7.10-argfile.patch` until the upstream fix ships.
- Retry a dropped patch once with a bounded delay, then mark `restartRequired`.
- Keep `remember` state across a patch by matching scopes through the structural
  keys from the core feature.
- Add a patch failure taxonomy with one number per cause in the tracking issue.
- Acceptance: 100 consecutive body patches on the slowest device with no state
  loss and no stale frame.

Evidence: nightly robot suite on desktop, not a host-only smoke test.

## Phase 6: editor protocol

Owner: tooling.

- Freeze the `cranposeDev` JSON schema with a version field.
- Document every event, its payload and the state transition it requests.
- Add a conformance test that plays a recorded event stream against the CLI.
- Keep `--json` byte-compatible with Studio until editors opt into the new
  version.

Acceptance: one recorded stream passes on both `cranpose-build dev --json` and
the Studio runner.

## Phase 7: platform expansion

Owner: platform.

- Desktop targets supported by `dx` stay in scope first.
- Web: reload a Wasm module without dropping composition state; measure against
  the existing WebGL2 and WebGPU baselines.
- Android and iOS: evaluate whether an on-device patch transport pays for its
  synchronization cost. Do not add cost to release builds.
- Acceptance: each platform gets its own measured decision recorded in the
  tracking issue. Unsupported platforms remain explicitly out of scope.

## Phase 8: CI and release

Owner: build tooling.

- PR lane: workspace format, clippy and unit tests on Linux.
- Main lane: standalone CLI integration test and native hot-reload smoke test on
  all three desktops.
- Nightly: full `native_rust` hot-reload test, latency dashboard and mutant run
  over the runner's edit classifier.
- No release tag until every accepted lane is green.

## Out of scope

- No file watcher, patch server or compiler download in core `Cranpose`.
- No new `hot-reload` behavior in the core feature beyond structural keys.
- No duplicate runner in `cranpose-idea`; it imports `cranpose-dev-runner`.

## Tracking

- Implementation issue: https://github.com/samoylenkodmitry/cranpose-build/issues/37
- Core tracking issue: https://github.com/samoylenkodmitry/Cranpose/issues/2634
