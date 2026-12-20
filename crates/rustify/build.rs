fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir");
    let icon = std::path::Path::new(&manifest)
        .join("../../assets/rustify.ico")
        .canonicalize()
        .expect("assets/rustify.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    let mut res = winresource::WindowsResource::new();
    res.set_language(0x0409);
    res.set_icon(icon.to_str().expect("icon path"));
    res.set("ProductName", "Rustify");
    res.set("FileDescription", "Rustify");
    res.set("OriginalFilename", "Rustify.exe");
    res.set("InternalName", "Rustify");
    res.set("CompanyName", "Rustify");
    res.set("LegalCopyright", "Copyright (c) 2026 Rustify");
    res.set("Comments", "Rustify - independent Spotify client");
    res.compile().expect("compile Windows resources");
}
