use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=firmware/slwf-08-universal.bin");
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let dest = Path::new(&out_dir).join("embedded_firmware.bin");
    let src = Path::new("firmware/slwf-08-universal.bin");
    if src.is_file() {
        std::fs::copy(src, &dest).expect("copy embedded firmware");
    } else {
        std::fs::write(&dest, &[]).expect("write empty placeholder firmware");
    }
}
