fn main() {
    println!("cargo:rerun-if-changed=assets/quant-visualizer.rc");
    println!("cargo:rerun-if-changed=assets/quant-visualizer.ico");
    println!("cargo:rerun-if-changed=assets/icon_64.rgba");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
        let res_path = std::path::Path::new(&out_dir).join("quant-visualizer.res");
        let status = std::process::Command::new("rc.exe")
            .args([
                "/nologo",
                "/fo",
                res_path.to_str().expect("valid utf-8 out path"),
                "assets/quant-visualizer.rc",
            ])
            .status()
            .expect("failed to invoke Windows resource compiler rc.exe");
        assert!(status.success(), "rc.exe failed with status {status}");
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    }
}
