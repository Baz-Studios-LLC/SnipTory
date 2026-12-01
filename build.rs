fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=native/macos/CaptureHelper.swift");
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
            "aarch64" => "arm64",
            "x86_64" => "x86_64",
            _ => panic!("Unsupported Mac architecture"),
        };
        let helper = out.join("sniptory-capture");
        let status = std::process::Command::new("xcrun")
            .args([
                "swiftc",
                "-swift-version",
                "5",
                "-O",
                "-target",
                &format!("{arch}-apple-macosx13.0"),
                "-module-cache-path",
            ])
            .arg(out.join("swift-cache"))
            .arg("native/macos/CaptureHelper.swift")
            .arg("-o")
            .arg(&helper)
            .status()
            .expect("Xcode command-line tools are required for the native Mac capture helper");
        assert!(status.success(), "Compile native Mac capture helper");
        std::fs::copy(
            &helper,
            out.ancestors().nth(3).unwrap().join("sniptory-capture"),
        )
        .expect("Stage Mac capture helper");
    }
    slint_build::compile("ui/history.slint").expect("compile Slint UI");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/sniptory.ico")
            .set_manifest_file("app.manifest")
            .set("ProductName", "SnipTory")
            .set("FileDescription", "SnipTory — Capture. Recall. Paste.")
            .compile()
            .expect("compile Windows application resources");
    }
}
