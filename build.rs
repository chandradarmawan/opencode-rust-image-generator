// Embed the icon and version info in the .exe, so Explorer, shortcuts and the taskbar show them.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "Image Models")
            .set("FileDescription", "Image Models");
        res.compile().expect("embedding the icon needs windres (GNU) or rc.exe (MSVC)");
    }
}
