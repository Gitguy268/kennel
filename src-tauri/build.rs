fn main() {
    // The helper for macOS machines has to be there before Tauri looks for it.
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=../helper");
        let target = std::env::var("TARGET").unwrap();
        std::fs::create_dir_all("bin").unwrap();
        let done = std::process::Command::new("swiftc")
            .args(["-O", "-target", "arm64-apple-macos15.0", "-o", &format!("bin/kennel-macos-{target}"), "../helper/main.swift"])
            .status()
            .expect("swiftc comes with the Xcode Command Line Tools");
        assert!(done.success(), "helper/main.swift does not compile");
    }
    tauri_build::build()
}
