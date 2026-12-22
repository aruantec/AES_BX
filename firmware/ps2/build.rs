#[path = "assets/scene.rs"]
mod scene;
#[path = "assets/score.rs"]
mod score;
fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=link.ld");
    let dst = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(dst.join("scene.bin"), scene::render()).unwrap();
    std::fs::write(dst.join("score.bin"), score::render()).unwrap();
}
