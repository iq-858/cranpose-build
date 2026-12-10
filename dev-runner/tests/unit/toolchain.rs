use super::*;

#[test]
fn covers_every_bundled_platform_and_rejects_unknown_hosts() {
    for os in ["macos", "linux", "windows"] {
        for arch in ["aarch64", "x86_64"] {
            let (_, digest) = distribution(os, arch).expect("supported host");
            assert_eq!(digest.len(), 64);
            assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
        }
    }
    assert!(distribution("linux", "riscv64").is_err());
}

#[test]
fn prefers_an_installed_patched_compiler() {
    let temp = tempfile::tempdir().expect("temporary directory");
    assert!(patched(temp.path()).is_none());
    let executable = if cfg!(windows) { "dx.exe" } else { "dx" };
    let directory = patched_install_directory(temp.path()).expect("supported host");
    std::fs::create_dir_all(&directory).expect("patch directory");
    std::fs::write(directory.join(executable), b"compiler").expect("patched compiler");
    assert_eq!(patched(temp.path()), Some(directory.join(executable)));
}

#[test]
fn reuses_an_installed_patched_compiler_without_rebuilding() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let tools = temp.path().join("tools");
    let directory = patched_install_directory(&tools).expect("supported host");
    std::fs::create_dir_all(&directory).expect("patch directory");
    let executable = directory.join(if cfg!(windows) { "dx.exe" } else { "dx" });
    std::fs::write(&executable, b"compiler").expect("patched compiler");
    let work = temp.path().join("work");
    let installed = install_patched(
        &PatchedCompiler {
            tools: &tools,
            work: &work,
            target: None,
            force: false,
        },
        &Cancellation::default(),
        &mut |_| {},
    )
    .expect("installed compiler");
    assert_eq!(installed, executable);
    assert!(!work.exists());
}

#[test]
fn refuses_a_modified_download() {
    let bytes = b"verified archive";
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert!(verify_archive(bytes, &digest).is_ok());
    assert!(verify_archive(b"modified archive", &digest).is_err());
}
