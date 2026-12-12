use std::{fs, io::Write, path::Path};

// Tauri's Unix code generator expects an RGBA PNG even without bundling.
// Render a small envelope locally rather than downloading an asset.
fn icon() -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0_i32..32 {
        for x in 0_i32..32 {
            let inside = (4..28).contains(&x) && (8..24).contains(&y);
            let fold = (2 * (y - 18) + (x - 16).abs() * 2).abs() < 3;
            rgba.extend(if inside && !fold {
                [245, 247, 255, 255]
            } else {
                [70_u8, 88, 185, 255]
            });
        }
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 32, 32);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgba)
        .unwrap();
    bytes
}

fn main() {
    println!("cargo:rerun-if-changed=../dist");
    println!("cargo:rerun-if-changed=icons/icon.png");
    assert!(
        Path::new("../dist/index.html").is_file(),
        "build @pigeon/desktop before compiling the preview"
    );
    fs::create_dir_all("icons").unwrap();
    let path = "icons/icon.png";
    let bytes = icon();
    if !Path::new(path).exists() {
        fs::File::create_new(path)
            .unwrap()
            .write_all(&bytes)
            .unwrap();
    }
    assert_eq!(
        fs::read(path).unwrap(),
        bytes,
        "stale generated preview icon; clean icons/icon.png"
    );
    tauri_build::build();
}
