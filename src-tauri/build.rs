fn main() {
    // The built-in themes are embedded from the repository's firmware folder.
    println!("cargo:rerun-if-changed=../firmware/themes");
    println!("cargo:rerun-if-changed=../firmware/builds.json");
    tauri_build::build()
}
