//! Icon and version of the exe file.
fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("icon.ico");
    res.set("ProductName", "PoE2 Loot Helper").set("FileDescription", "PoE2 Loot Helper");
    res.compile().expect("resources of the exe");
}
