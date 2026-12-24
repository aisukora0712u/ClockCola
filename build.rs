fn main() {
    println!("cargo:rerun-if-changed=assets");
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("assets/app.ico", "1")
        .set_manifest_file("assets/app.manifest")
        .set("ProductName", "ClockCola")
        .set("FileDescription", "ClockCola 时钟")
        .set_language(0x0804);
    r.compile().expect("编译资源失败（需要 Windows SDK 的 rc.exe）");
}
