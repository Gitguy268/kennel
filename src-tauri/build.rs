fn main() {
    // The helper for macOS machines, which ends up in the resources of the app.
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=../helper");
        std::fs::create_dir_all("bin").unwrap();
        let done = std::process::Command::new("swiftc")
            .args(["-O", "-target", "arm64-apple-macos15.0", "-o", "bin/kennel-macos", "../helper/main.swift"])
            .status()
            .expect("swiftc comes with the Xcode Command Line Tools");
        assert!(done.success(), "helper/main.swift does not compile");
    }
}
