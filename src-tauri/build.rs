fn main() {
    // Re-embed the Windows icon when the icon set changes.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build()
}
