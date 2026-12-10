// Each test program is linked at its own address (see the .ld files).
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    for (bin, script) in [("kernel", "main.ld"), ("child", "child.ld"), ("probe", "main.ld")] {
        println!("cargo:rustc-link-arg-bin={bin}=-T{dir}/{script}");
        println!("cargo:rerun-if-changed={script}");
    }
}
