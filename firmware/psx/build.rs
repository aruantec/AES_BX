// Relink when the memory layout changes (cargo doesn't track -T scripts).
// The intro's data (logo and tagline meshes, ADPCM instruments, jingle) is
// generated into OUT_DIR by src/intro/gen.rs.
#[path = "src/intro/gen.rs"]
mod intro_gen;

fn main() {
    println!("cargo:rerun-if-changed=link.ld");
    intro_gen::generate();
}
