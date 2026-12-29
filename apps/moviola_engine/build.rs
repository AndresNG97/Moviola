fn main() {
    println!("cargo:rerun-if-changed=../../assets/moviola.ico");
    winresource::WindowsResource::new()
        .set_icon_with_id("../../assets/moviola.ico", "1")
        .set("ProductName", "Moviola")
        .set("FileDescription", "Moviola engine")
        .compile()
        .expect("resources");
}
