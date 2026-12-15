fn main() {
    println!("cargo:rustc-check-cfg=cfg(grove_server)");
    println!("cargo:rustc-cfg=grove_server");
}
