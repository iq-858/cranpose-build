# Dioxus 0.7.10 response-file fix

Dioxus 0.7.10 does not capture workspace `rustc` arguments when Cargo passes
them through an `@argfile`. Cargo uses that form when a Windows command line
exceeds 32,767 characters. The missing capture stops the fat link with
`Missing rustc capture`, so function-body hot patches cannot start.

The fix expands response files before writing the capture, preserves the raw
arguments for the initial compiler invocation, and writes long replay arguments
to new response files. It is based on the upstream fix in
[DioxusLabs/dioxus#6155](https://github.com/DioxusLabs/dioxus/pull/6155), adapted
to the 0.7.10 source layout. The upstream report is
[DioxusLabs/dioxus#5813](https://github.com/DioxusLabs/dioxus/issues/5813).

`dx-0.7.10-argfile.patch` contains the complete change and its regression tests.
The patch is relative to the root of the `dioxus-cli` 0.7.10 crate. The simplest
way to build and install it into the development tool cache is:

```console
cargo run -p cranpose-build-xtask -- dx
```

The runner then prefers that executable automatically. To do the same steps by
hand:

```console
curl -fL https://static.crates.io/crates/dioxus-cli/dioxus-cli-0.7.10.crate -o dioxus-cli-0.7.10.crate
tar -xzf dioxus-cli-0.7.10.crate
cd dioxus-cli-0.7.10
git apply /path/to/dx-0.7.10-argfile.patch
cargo test --release --locked rustcwrapper
cargo build --release --locked --bin dx
```

Install `dx.exe` under
`<CRANPOSE_BUILD_HOME>/dev/tools/dioxus-0.7.10-patched-<target>/`, or point
`CRANPOSE_DX` at the executable. The existing version check still requires
exactly 0.7.10. Non-Windows hosts use the official release because the failing
command-line limit is specific to Windows.

## MSVC CodeView compatibility

The Windows hot-patch link also uses `/DEBUG:FASTLINK`. Current rustc CodeView
can make MSVC `link.exe` fail with `LNK1103`, `LNK1190` or invalid fixups while
it builds a full PDB. `FASTLINK` creates a limited PDB that references the
object files and preserves the public symbols needed by Subsecond. The
Microsoft documentation notes that this PDB supports debugging on the build
machine, which matches hot reload.

Visual Studio 2026's `link.exe` warns that `/DEBUG:FASTLINK` is no longer
supported and falls back to `/DEBUG:FULL`, so on that toolchain the option is
harmless but does not prevent full-PDB link errors. Release builds do not use
this option.

The replacement happens in `LinkAction::run_link_inner`, so the initial link,
the fat link and the thin patch link share the same captured arguments.

## Thin patch builds

The thin patch link replays the captured `rustc` environment. That environment
contains `CARGO_MAKEFLAGS`, which points at the jobserver of the original Cargo
invocation, and that process is long gone when a patch compiles. `rustc` then
warns about the unreadable jobserver and falls back to one codegen job. The
patch removes `CARGO_MAKEFLAGS` and `MAKEFLAGS` from the replayed environment so
`rustc` uses its default parallelism. The regular link path already filters
both variables.

## Fat archive cache

The fat link caches the archive of workspace rlib objects as
`libdeps-<hash>.a` and reuses it when the file exists. When no workspace rlib
contributes objects the archive is empty, but it was still written, and the
next run treated the zero-byte file as a valid cache entry. Passing it to
`rust-lld` fails with `unknown file type`. The patch treats an empty archive as
missing and deletes it instead of writing it, so the cache can only contain
usable archives.
