fn main() {
    println!("cargo:rerun-if-changed=assets/komugi.ico");
    println!("cargo:rerun-if-changed=scripts/windres-gnu.sh");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/komugi.ico")
            .set("FileDescription", "komugi agent workspace")
            .set("ProductName", "komugi agent workspace")
            .set("OriginalFilename", "komugi-agent-workspace.exe");
        resource.compile().expect("Compile Windows icon resources");
    }
}
