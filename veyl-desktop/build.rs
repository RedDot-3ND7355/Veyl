fn main() {
    println!("cargo:rerun-if-changed=assets/veyl.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/veyl.ico");
    res.set("ProductName", "Veyl");
    res.set("FileDescription", "Veyl password manager");
    // The icon needs a resource compiler. Without one, still build the app.
    if let Err(e) = res.compile() {
        println!("cargo:warning=built without an icon: {e}");
    }
}
