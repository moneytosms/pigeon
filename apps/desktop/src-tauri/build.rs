use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=../dist");
    println!("cargo:rerun-if-changed=icons/carrier.png");
    assert!(
        Path::new("../dist/index.html").is_file(),
        "build @pigeon/desktop before compiling the preview"
    );
    tauri_build::build();
}
