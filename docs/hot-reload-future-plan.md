# Cranpose hot-reload development plan

## 1. Purpose

This plan defines the future work for editor-independent hot reload in
`cranpose-build`. The feature must let a developer save Rust source and see the
result in the running application with the smallest safe amount of compilation.
The application must preserve valid UI state whenever the edit can preserve it.

The plan covers desktop first. Web and mobile work starts only after the desktop
implementation meets its correctness and latency gates on real devices.

## 2. Design rules

- The application needs no IDE, editor plugin or JVM to use hot reload.
- Development instrumentation stays out of release builds.
- Core Cranpose owns composition identity and state behavior. `cranpose-build`
  owns watching, compilation, patching, transport and restart decisions.
- Every edit has one explicit outcome: live values, binary patch or rebuild.
- A failed patch leaves the last valid process available whenever that process
  can still represent its compiled sources.
- Every measurement ends at a presented frame. A compiler success message alone
  does not prove that the user saw the edit.
- Every platform claim needs a native runtime test on that platform.
- The runner reports unsupported edits and asks for a rebuild. It never pretends
  that an unsupported edit was applied.

## 3. Target architecture

The development pipeline has these stages:

1. A file watcher receives a saved path and normalizes editor save behavior.
2. A source classifier compares the saved file with the compiled source.
3. The literal engine updates registered values without compilation when the
   compiled schema still matches.
4. The binary patch engine recompiles the changed workspace crates and links a
   patch when function bodies changed without a forbidden declaration change.
5. The rebuild supervisor replaces sessions whose declarations or dependency
   graph no longer match the running process.
6. The preview protocol reports the applied generation and the first presented
   frame that contains it.
7. The evidence recorder saves timings, diagnostics, process events and resource
   use for every edit.

All stages use a monotonic clock and a generation identifier. One generation
connects the saved file, compiler request, patch artifact, runtime
acknowledgement and presented frame.

## 4. Performance budgets

Measure cold launch and warm edits separately. Report median, p95 and p99. Keep
every sample in the evidence file.

| Operation | Initial target |
|---|---|
| Literal save to presented frame | p95 at or below one display frame on the reference device |
| Function-body save to presented frame after a warm build | p95 at or below 2 seconds for the small fixture |
| Change classification | p95 below 20 milliseconds for a 1 MiB source file |
| Watch event to classification start | p95 below 100 milliseconds |
| Failed patch to visible diagnostic | p95 below 500 milliseconds after compiler output ends |
| Development-only memory growth after 1,000 edits | No sustained growth above 5 percent after garbage collection and idle time |
| Release binary size with hot reload disabled | No increase beyond measurement noise |
| Release runtime with hot reload disabled | No watcher, patch server or patch transport thread |

The project must name its reference devices and record their OS, CPU, memory,
Rust compiler, Cranpose version and `dx` version. A result from another machine
does not satisfy a device gate.

## 5. Technology additions

### 5.1 Compiler argument capture and replay

**Status: first priority.**

Use the response-file support adapted from Dioxus PR 6155 for `dx` 0.7.10.
Capture expanded `@argfile` arguments before Cargo deletes the response file.
Preserve raw arguments for the initial compiler invocation. Write long replay
arguments to bounded response files.

Required behavior:

- Read bounded UTF-8 response files with an optional BOM.
- Preserve arguments that contain spaces without adding shell quoting.
- Leave unsupported response encodings intact and emit a useful diagnostic.
- Put replay response files in the session cache so concurrent sessions cannot
  overwrite them.
- Test capture for lib and bin targets.
- Test long paths, paths with spaces and dependency graphs that cross the
  Windows command-line limit.
- Track the upstream fix and remove the local distribution patch after an
  official `dx` release contains it.

Technology: Dioxus `dx`, Cargo response files, Rust `std::fs` bounded reads and
SHA-256-verified tool downloads.

### 5.2 Workspace dependency graph and incremental replay

Build a persistent development graph from Cargo metadata, captured rustc
arguments and rustc dep-info files. The graph must connect packages, targets,
source files, generated files and output artifacts.

For each edit, compute the smallest crate set that reaches the application tip.
Replay those crates in topological order. Reuse unchanged dependency artifacts.
Do not run a full Cargo rebuild for a function-body edit.

Add these caches:

- A dependency lockfile cache keyed by normalized manifests and the original
  lockfile.
- A fat archive cache keyed by compiler identity, dependency artifact content
  and link mode.
- An object cache keyed by crate source hash, compiler flags and dependency
  interface hashes.
- A source-map cache keyed by private workspace identity.

Every cache needs an invalidation rule, a size bound and a corruption test. A
cache miss must produce a correct build without manual cleanup.

Technology: `cargo_metadata`, `depinfo`, content hashes, topological sorting and
bounded file-backed caches.

### 5.3 Stable syntax identity for live values

Replace source line and column identity with stable semantic identity. Assign a
literal an identifier from its composable path, literal kind and ordinal among
compatible siblings. Keep a versioned migration from old identifiers for one
release.

Extend the value schema to cover:

- String, character, boolean and numeric literals.
- `format!` strings while argument expressions remain executable state reads.
- Color constructors and numeric alpha values.
- `TextStyle` fields with a stable field-level schema.
- Constant modifier arguments and constant modifier chains.
- Literals inside local closures when their captured environment is unchanged.
- Arrays and static lists of supported values.

The instrumentation must write a schema sidecar during compilation. The runner
uses that sidecar to decide whether a saved literal can update the running
process. A changed value type requests a binary patch or rebuild according to
its effect on the compiled interface.

Technology: `syn`, token-preserving source spans, procedural macro schema output
and versioned `serde` messages.

### 5.4 Compiler-assisted edit classification

Syntax comparison alone cannot prove semantic compatibility. Add a second
classification stage for edits that change declarations used by other scopes.

The classifier should distinguish:

- Function-body-only edits.
- New private functions with no existing symbol references.
- Signature and return-type changes.
- Generic parameter and const-generic changes.
- Trait implementation and trait method changes.
- Struct layout and enum variant changes.
- Static and global constructor changes.
- Macro invocation changes whose expansion may alter declarations.

Use syntax analysis for the first decision. Use compiler diagnostics and macro
instrumentation when syntax cannot establish safety. Keep the decision
conservative. Unknown cases request a rebuild.

Technology: `syn`, procedural macro metadata, rustc JSON diagnostics and Cargo
unit metadata. An optional semantic experiment may evaluate `ra_ap_*` crates as
libraries. That experiment must preserve IDE independence and must prove its
memory cost before adoption.

### 5.5 Function-body binary patches

Keep Subsecond as the patch mechanism. Extend support through explicit feature
gates and rejection tests.

Work items:

- Preserve jump-table generation for normal composable functions.
- Support nested closures when their capture layout is unchanged.
- Support new private helper functions through stub symbol generation.
- Handle async bodies through generation-aware task replacement.
- Record generic instantiations used by the running image. Monomorphization of a
  new instantiation requests a rebuild unless the patch linker can prove that
  the required code exists.
- Detect inline functions whose callers require recompilation.
- Handle removed functions by rejecting stale symbol references before patch
  load.
- Verify the patch build identifier and base image before loading any patch.
- Unload or supersede failed patch candidates without changing valid state.

Technology: Subsecond jump tables, `object` for symbol inspection, LLVM `lld`
for linking, PDB reading on Windows and DWARF inspection where the platform
requires it.

### 5.6 Runtime state preservation

State preservation needs explicit rules for each edit class.

- Preserve `remember` storage when composition identity and value layout match.
- Keep effect state tied to the same structural scope.
- Cancel obsolete tasks when their owning scope disappears.
- Retain scroll position, focus and text selection when the corresponding nodes
  remain compatible.
- Increment a runtime generation only after the process accepts the patch.
- Reject a patch built for an older base image.
- Keep input events ordered against patch application.

Add an opt-in state migration hook for application authors. The hook runs when
a developer changes a state schema in a development build and supplies a
migration function. Arbitrary automatic serialization of Rust state is out of
scope.

Technology: structural composition keys, generation counters, task ownership
and scoped migration hooks.

### 5.7 Async and effect hot reload

An async body can outlive the source generation that created it. Add an async
owner record with scope identity, task identifier and generation.

When a patch arrives:

1. Mark obsolete generations as superseded.
2. Stop obsolete tasks at a defined cancellation point.
3. Start tasks required by the new generation.
4. Preserve shared state that still has a compatible owner.
5. Report task replacement in the runtime acknowledgement.

Test pending timers, blocked channels, streams, loops and tasks that send UI
updates during patch application. A task from an old generation must not update
a new composition after cancellation.

Technology: the application's async runtime, cancellation tokens, generation
IDs and structured task ownership.

### 5.8 Versioned preview protocol

Define a versioned protocol between runner, compiler and running application.
Every request carries a generation, patch identifier, base build identifier and
payload checksum. Every acknowledgement repeats those identifiers.

The protocol needs:

- Authentication for the loopback connection.
- Bounded message sizes and bounded response times.
- Idempotent application of repeated messages.
- Backpressure when the UI thread is busy.
- Explicit cancellation when the process stops.
- Ordered events for build start, build success, patch load, recomposition and
  presented frame.
- A conformance corpus of recorded streams.

Keep JSON for diagnostics and editor integration. Evaluate a compact binary
encoding only after measurements show that serialization is a material cost.

Technology: `serde`, loopback TCP, monotonic generations, protocol schema files
and recorded conformance fixtures.

### 5.9 Frame-level confirmation

Add a runtime event after the renderer presents a frame. Connect that event to
the latest fully composed generation. The test harness waits for this event
before it declares an edit visible.

Record four intervals:

- Save to classification completion.
- Classification completion to patch or value delivery.
- Delivery to composition completion.
- Composition completion to presented frame.

The preview harness should also expose node bounds and text for assertions.
Use screenshots for rendering-specific tests where node metadata cannot prove
the result.

Technology: renderer frame callbacks, recomposition counters, preview node
snapshots and platform screenshot tools.

### 5.10 File watching at repository scale

Improve watcher behavior for real repositories:

- Coalesce atomic-save sequences without losing the final path.
- Handle case-insensitive paths and Unicode normalization by platform rules.
- Respect symlinks with an explicit recursion policy.
- Ignore build output, VCS metadata, editor state and generated dependency
  directories.
- Bound the pending queue and request a full rescan after overflow.
- Test network drives and cloud-synchronized directories when available.
- Avoid repeated canonicalization of unchanged directories.

Technology: `notify`, lexical path filtering, platform path rules and bounded
batch queues.

### 5.11 Linker and artifact optimization

Profile the full link pipeline before changing it. Expected work includes:

- Reuse the fat dependency archive until its content key changes.
- Reuse dependency object files across patches.
- Keep temporary tip objects in a session-owned directory.
- Remove stale patch DLLs and PDBs after process exit.
- Bound total patch artifact storage and expose a cleanup command.
- Measure link time with the platform linker and `lld` where supported.
- Keep `/HIGHENTROPYVA:NO` and the required Windows exports consistent between
  the base image and patch image.

Technology: content-addressed archives, `lld`, object caches and session-scoped
artifact storage.

### 5.12 Diagnostics and recovery

Create a stable failure taxonomy with machine-readable codes. Cover capture
failure, replay failure, link failure, symbol failure, stale base image,
unconnected preview, source conflict and runtime rejection.

Map private workspace spans back to original source paths. Preserve compiler
rendered text for the user and structured fields for tools. Keep the original
diagnostic payload in the session log.

Recovery rules:

- A syntax error keeps the last valid process.
- A compile error does not mark a patch as applied.
- A dropped unconnected patch uses bounded resend behavior.
- A stale base image requests a fresh base build.
- A source change during patch compilation joins the next generation.
- Repeated identical failures use backoff and keep their diagnostics visible.

Technology: structured error codes, source maps, session logs and bounded retry
state machines.

### 5.13 Security and supply chain

Keep all downloads pinned by version and SHA-256. Publish the patched compiler
source diff with its upstream references. Record the exact source revision used
for each distributed binary.

Additional requirements:

- Authenticate every local runtime connection.
- Bind development servers to loopback by default.
- Reject response files that exceed size or argument-count limits.
- Prevent private workspace writes outside the approved cache root.
- Test symlink and junction behavior on each platform.
- Keep secrets out of logs and captured environment reports.
- Support offline reuse of an already verified tool cache.

Technology: SHA-256 verification, signed release metadata where the release
system supports it, restricted loopback listeners and bounded file handling.

## 6. Platform work

### 6.1 Windows

Required coverage:

- MSVC linker response files.
- Long command lines and long absolute paths.
- Paths with spaces and non-ASCII text.
- PDB generation and symbol lookup, including `/DEBUG:FASTLINK` on toolchains
  whose full CodeView pass fails. Verify that Subsecond can read every required
  function symbol from the limited PDB.
- ASLR settings for base and patch images.
- Process-tree termination and DLL file locking.
- Concurrent preview sessions with separate target directories.

### 6.2 macOS

Required coverage:

- Native link and patch loading.
- Code signing and entitlements for development builds.
- ASLR reference discovery.
- ARM64 and x86_64 test runs.
- Framework and dylib search paths.
- Application bundle asset refresh.

### 6.3 Linux

Required coverage:

- ELF symbol inspection and shared-object loading.
- `dlopen` search paths and stale library behavior.
- Process cleanup across desktop environments.
- x86_64 and aarch64 test runs.
- Distribution-specific linker selection.

### 6.4 Web

Start with a feasibility prototype after desktop gates pass.

- Reload a Wasm module while preserving compatible composition state.
- Keep `wasm-bindgen` exports synchronized with the loaded module.
- Measure the PIC and relocation overhead.
- Reuse downloaded dependency artifacts.
- Test WebGL2 and WebGPU render paths separately.

## 7. PR review follow-ups (cranpose-build#39)

The developer review on `cranpose-build#39` lists the following work. Each item
is tracked here. "Done" items were implemented and have regression tests; "Open"
items remain future work. This plan section is authoritative for scope; it
overrides the conflicting "drop docs/hot-reload-future-plan.md" note in that
review because the user asked to record reviewed work here.

### 7.1 Correctness and concurrency

1. **Cancellation race and dead Ctrl+C after auto-rebuild (`src/dev.rs`).**
   Pass `&cranpose_plugin_process::Cancellation` directly to `run_with_cancel`;
   return `Result<SessionOutcome>` (`Stopped` | `RebuildRequired { reason }`)
   instead of mutating shared `stop`/`restart` atomics through a polling
   thread. The restart must not store `stop=true` after `stop=false`. **Open.**
2. **`auto_rebuild` bypasses `REBUILD_DELAY` and hides `rebuildRequired`.**
   Trigger restart only when `rebuild.due(Instant::now())` fires, after emitting
   `rebuildRequired`. Removed immediate `restart.store(true)`/`stop.store(true)`
   at every `rebuild.request(...)` site. **Done.**
3. **Raw JSON on non-`--json` terminal output and process-global `EMIT_JSON`.**
   Replace `EMIT_JSON` and direct `println!` with a caller-supplied event
   callback (matching `cranpose_build::engine::build(..., cancel, emit)`).
   `--json`/Studio emits exact `{"cranposeDev": ...}` JSON to stdout; terminal
   mode writes concise progress and rendered diagnostics to stderr. **Open.**
4. **Windows `external_paths` regression and incomplete `plain_path`.**
   `external_paths`/`external_inline_paths` now wrap `canonicalize()` with
   `plain_path`. `plain_path` strips `\\?\UNC\` -> `\\` before `\\?\`.
   `src/dev.rs` `original` uses `plain_path`. **Done.** `write_support`,
   `WorkspaceLease::path()`/`stage_executable`, and `manifest`/`cache` passed
   as `\\?\` still need verification. **Open.**
5. **Cache validation mutates workspace, panics on I/O, defaults to `/tmp`.**
   Check containment against Cargo `workspace_root` BEFORE `create_dir_all`;
   never `expect`, return `Result`. Default cache moved to
   `managed_root().join("dev")`. **Done.**
6. **`ureq` download regression.** Restore bounded timeouts (global/connect/
   recv) and `https_only(true)`. Removed dead `>= 400` and `> 256 MiB` checks
   (ureq rejects them). Dropped unused `json` feature. **Done.** Check
   `Cancellation` during download. **Open.**
7. **Minor CLI/runner issues.** Omit `--features` when empty. **Done.** In
   `--no-hot-reload`, do not leak `session-<pid>-<ts>` directories. **Open.**
   Verify `--example <name>` exists in `project.package.targets`. **Open.**

### 7.2 Dependencies and workspace boundaries

1. **Avoid pulling `cranpose 0.22.4` + `wgpu` + `jni` (+4,088 lines / +436
   packages).** `dev-runner` `[dev-dependencies]` currently pulls
   `cranpose-plugin-host` -> `cranpose-plugin-gpu`, `cranpose-plugin-decorations`,
   `cranpose-plugin-authoring-ui`, `cranpose`, `jni`. Keep `cranpose-build`
   lean; test standalone `cranpose-build dev` here without
   `cranpose-plugin-host`. **Open.**
2. **Unify `sha2` on `0.11`.** Both `cranpose-build` and `dev-runner` use
   `sha2 = "0.11"`. Hex digest emission updated. **Done.**
3. **Optional `dev` feature on `cranpose-build`, default on.** Gate
   `cranpose-dev-runner` behind `dev` so library consumers can opt out of
   `syn`, `notify`, `dev-runner`. **Open.**

### 7.3 CI, tests, and PR scope

- **`hot-reload` CI job.** Add missing `mesa-vulkan-drivers`, `libxkbcommon-dev`,
  `libwayland-dev` on Ubuntu. Keep matrix `[ubuntu-latest, macos-latest]` until
  an upstream `dx` release fixes `@argfile` capture (`DioxusLabs/dioxus#6155`).
  Set `timeout-minutes`. Keep `native_rust.rs` timeouts reasonable. **Open.**
- **Integration test coverage (`tests/dev.rs`).** Add standalone
  `cranpose-build dev` integration tests for launch without
  `preview`/`CRANPOSE_EMBED_*`, live literal updates, function-body patches,
  auto-rebuild, error recovery, cancellation. **Open.**
- **Scope.** `pr_body.md`, `samples/counter/`, `docs/hot-reload-roadmap.md`,
  `docs/dx-0.7.10-argfile.patch`, `docs/dx-0.7.10-argfile.md` are out of scope
  for `#37`; track Windows `dx` `@argfile`/CodeView in a separate issue.
  `/DEBUG:FASTLINK` is removed in Visual Studio 2026. **Open.**

### 7.4 Good pieces to keep (already present)

- UTF-8 BOM stripping before instrumentation + regression test.
- Windows canonicalization regression test for `relevant_path`
  (`plain_path` after `canonicalize()`). **Done.**
- `preview: bool` defaulting to `true` in `RunOptions` serde.

### 6.5 Android and iOS

Treat on-device binary patching as a separate research track.

- Measure transport latency to the device.
- Verify platform rules for dynamic code loading.
- Keep signing and debugger requirements explicit.
- Provide rebuild-and-reinstall as the correctness baseline.
- Reject the feature on a platform whose runtime rules make patch loading
  unreliable.

## 7. Test strategy

### 7.1 Every pull request

Run format, Clippy, unit tests and protocol conformance tests on all desktop
hosts. Include response-file regression tests and source classification tests.
Run process failure, cancellation and path-with-spaces suites.

### 7.2 Main branch

Run the native desktop fixture. Apply literal edits and function-body edits.
Assert text, layout, retained counters and unchanged process identity. Assert
that structural edits rebuild and that syntax errors recover.

### 7.3 Nightly

Run:

- One hundred consecutive function-body patches.
- One thousand literal edits with memory sampling.
- Concurrent sessions against different applications.
- Low-disk and read-only-source failure cases.
- Long-path and Unicode-path cases.
- Cache corruption and interrupted download cases.
- Mutation testing of the edit classifier.
- Fuzzing of response-file parsing and protocol decoding.
- Cold launch and warm edit latency reports.

### 7.4 Release candidate

Run the full matrix on named physical devices. Compare results with the prior
release. Verify that release artifacts contain no development watcher or patch
transport. Verify source and lockfile preservation by hash.

## 8. Delivery phases

### Phase 0: unblock the current compiler

Deliver the `dx` 0.7.10 response-file fix. Build it from the documented source
revision. Pass its regression tests. Run the native fixture with Cranpose
0.29.0. Publish a verified Windows binary so other machines do not compile the
compiler themselves.

Exit gate: a native function-body edit reaches the running application without
`Missing rustc capture`, and the fixture retains state.

### Phase 1: evidence pipeline

Add generation IDs and frame confirmation. Produce a machine-readable evidence
file for every native test. Include all intervals and environment metadata.

Exit gate: the report identifies the presented frame for each edit and contains
no unlabelled timing gap.

### Phase 2: reliable daily editing

Harden recovery, concurrent sessions, cache invalidation and process cleanup.
Complete the long-running edit suites.

Exit gate: nightly tests finish with no stale patch, orphan process or lost
source edit.

### Phase 3: broader live values

Add stable literal identity, `format!`, style fields and constant modifier
chains. Add migration tests from the previous schema.

Exit gate: each new value type reaches a presented frame without compilation,
and every unsupported form requests the correct fallback.

### Phase 4: broader function-body patches

Add closures, new private helpers and async generation replacement. Add generic
and inline-function rejection rules.

Exit gate: the supported edit matrix passes native tests, and the rejection
matrix never produces a stale runtime.

### Phase 5: repository-scale performance

Add content-addressed artifact caches and bounded storage. Measure large
workspaces and improve the dominant recorded costs.

Exit gate: the same reference workloads meet their documented budgets after a
cold start and after cache reuse.

### Phase 6: protocol and editor compatibility

Freeze the versioned schema and publish the conformance corpus. Keep Studio and
CLI behavior aligned.

Exit gate: the same recorded stream passes both consumers with identical state
transitions.

### Phase 7: additional platforms

Evaluate web and mobile against their own correctness rules and budgets. Record
the decision for each platform.

Exit gate: a platform ships only after its native runtime evidence passes.

## 9. Priority order

| Priority | Work | Reason |
|---|---|---|
| P0 | `dx` response-file capture and replay | The current Windows patch path cannot start without it |
| P0 | Native end-to-end proof with Cranpose 0.29.0 | It establishes the correctness baseline |
| P0 | Frame-level evidence | It proves that an applied edit became visible |
| P1 | Recovery and cache correctness | These failures determine whether daily use is trustworthy |
| P1 | Stable literal identity | Line-based identity breaks during ordinary editing |
| P1 | Long-running and concurrent-session tests | They expose resource leaks and stale state |
| P2 | Async generation replacement | Async work needs explicit ownership before broader patch support |
| P2 | Large-workspace caches | They reduce repeated dependency work |
| P2 | Web and mobile prototypes | Their runtime constraints need separate evidence |

## 10. Release checklist

- The pinned Cranpose, `dx`, Rust and SDK versions are recorded.
- Every distributed compiler archive matches its published SHA-256.
- The source diff for a patched compiler is available.
- Native evidence covers literal edits and function-body edits.
- Structural edits rebuild once and preserve source files.
- Failed compilation produces no applied-generation event.
- Cancellation leaves no compiler or application child process.
- Hot reload disabled produces no development runtime threads.
- Documentation lists supported edits and their fallbacks.
- The release report links to raw test logs and performance evidence.
