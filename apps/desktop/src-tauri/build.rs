use std::{
    env,
    fs::File,
    io::Cursor,
    path::{Path, PathBuf},
};

// WebView2 builds require an executable resource, not just a PNG in the
// bundle list. Generate from the same carrier on every host so Linux and
// macOS checks exercise this path too. Never mutate the source tree.
fn carrier_resource() -> PathBuf {
    let png = ico::IconImage::read_png(Cursor::new(include_bytes!("icons/carrier.png"))).unwrap();
    assert_eq!((png.width(), png.height()), (256, 256));
    let mut icons = ico::IconDir::new(ico::ResourceType::Icon);
    icons.add_entry(ico::IconDirEntry::encode_as_png(&png).unwrap());
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("carrier.ico");
    icons.write(File::create(&path).unwrap()).unwrap();
    path
}

fn main() {
    println!("cargo:rerun-if-changed=../dist");
    println!("cargo:rerun-if-changed=icons/carrier.png");
    assert!(
        Path::new("../dist/index.html").is_file(),
        "build @pigeon/desktop before compiling the preview"
    );
    let windows = tauri_build::WindowsAttributes::new().window_icon_path(carrier_resource());
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("could not prepare desktop resources");
}
