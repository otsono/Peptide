// the Windows .exe carries Peptide's icon: the resource tools/make-icons.sh compiled from
// assets/icon, linked in as it is (a .res for MSVC, a COFF object for GNU), so a build needs no
// resource compiler. every other platform gets its icon from its package (make-app.sh,
// make-linux.sh) and the window icon the app sets at runtime.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon/peptide.res");
    println!("cargo:rerun-if-changed=assets/icon/peptide-res.o");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/icon");
    let res = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") { "peptide.res" } else { "peptide-res.o" };
    println!("cargo:rustc-link-arg-bin=peptide={}", dir.join(res).display());
}
