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
Apply it to the `v0.7.10` tag and build `dx`:

```console
git clone --depth 1 --branch v0.7.10 https://github.com/DioxusLabs/dioxus.git
cd dioxus
git apply /path/to/dx-0.7.10-argfile.patch
cargo test --release -p dioxus-cli rustcwrapper
cargo build --release -p dioxus-cli --bin dx
```

Point `CRANPOSE_DX` at the resulting executable to use it with
`cranpose-build dev`. The existing version check still requires exactly 0.7.10.
Non-Windows hosts use the official release because the failing command-line
limit is specific to Windows.

## MSVC CodeView compatibility

The Windows hot-patch link also uses `/DEBUG:FASTLINK`. Current rustc CodeView
can make MSVC `link.exe` fail with `LNK1103`, `LNK1190` or invalid fixups while
it builds a full PDB. `FASTLINK` creates a limited PDB that references the
object files and preserves the public symbols needed by Subsecond. The
Microsoft documentation notes that this PDB supports debugging on the build
machine, which matches hot reload. The option exists in Visual Studio 2017
through 2022 and was removed in Visual Studio 2026. A toolchain that rejects
`FASTLINK` needs its own compatibility path. Release builds do not use this
option.

The replacement happens in `LinkAction::run_link_inner`, so the initial link,
the fat link and the thin patch link share the same captured arguments.
