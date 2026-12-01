use cranpose_build::{Cancellation, DevRequest, dev};
use std::path::PathBuf;

fn request() -> DevRequest {
    let root = std::env::current_dir().expect("test working directory");
    DevRequest {
        manifest_path: root.join("Cargo.toml"),
        package: Some("cranpose-build".to_owned()),
        bin: Some("cranpose-build".to_owned()),
        example: None,
        features: Vec::new(),
        cache_dir: None,
        preview: false,
        no_hot_reload: true,
        no_watch: true,
        no_auto_rebuild: true,
        json: false,
    }
}

#[test]
fn dev_rejects_a_cache_inside_the_application_workspace() {
    let mut request = request();
    request.cache_dir = Some(PathBuf::from("target").join("dev-cache"));
    let error = dev::run(&request, &Cancellation::default()).expect_err("cache must be outside");
    assert!(
        error
            .to_string()
            .contains("outside the application workspace"),
        "unexpected error: {error:#}"
    );
}

#[test]
fn dev_rejects_a_binary_and_example_together() {
    let mut request = request();
    request.example = Some("cards".to_owned());
    let error = dev::run(&request, &Cancellation::default()).expect_err("conflicting targets");
    assert!(
        error.to_string().contains("either --bin or --example"),
        "unexpected error: {error:#}"
    );
}
