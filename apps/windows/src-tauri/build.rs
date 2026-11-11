fn main() {
    tauri_build::build();
    // tauri-build links the Windows resource (icon + app manifest) into the
    // app binary only. The manifest enables Common Controls v6, which the
    // tray menu needs; without it the unit-test binary cannot start
    // (STATUS_ENTRYPOINT_NOT_FOUND). Link it into tests too.
    #[cfg(windows)]
    if let Ok(out) = std::env::var("OUT_DIR") {
        let res = std::path::Path::new(&out).join("libresource.a");
        println!("cargo:rustc-link-arg-tests={}", res.display());
    }
}
