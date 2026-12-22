//! Build all art and PCM locally. No font files, samples or runtime assets.
#[path = "assets/scene.rs"]
mod scene;
#[path = "assets/score.rs"]
mod score;
fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    println!("cargo:rerun-if-changed=assets");
    let dst = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(dst.join("score.pcm"), score::render()).unwrap();
    scene::render(&dst);
}
