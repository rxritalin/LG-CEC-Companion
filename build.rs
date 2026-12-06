use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=firmware/slwf-08-universal.bin");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    let out_dir = std::env::var("OUT_DIR").unwrap();
    let dest = Path::new(&out_dir).join("embedded_firmware.bin");
    let src = Path::new("firmware/slwf-08-universal.bin");
    if src.is_file() {
        std::fs::copy(src, &dest).expect("copy embedded firmware");
    } else {
        std::fs::write(&dest, &[]).expect("write empty placeholder firmware");
    }

    #[cfg(target_os = "windows")]
    {
        if Path::new("assets/icon.ico").is_file() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            let _ = res.compile();
        }
    }
}
