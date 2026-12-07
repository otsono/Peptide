// the Windows .exe carries Peptide's icon: the resource tools/make-icons.sh compiled from
// assets/icon, linked in as it is (a .res for MSVC, a COFF object for GNU), so a build needs no
// resource compiler. every other platform gets its icon from its package (make-app.sh,
// make-linux.sh) and the window icon the app sets at runtime.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    plugins();
    println!("cargo:rerun-if-changed=assets/icon/peptide.res");
    println!("cargo:rerun-if-changed=assets/icon/peptide-res.o");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/icon");
    let res = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") { "peptide.res" } else { "peptide-res.o" };
    println!("cargo:rustc-link-arg-bin=peptide={}", dir.join(res).display());
}

// the plugins Peptide ships with (`plugins/`), every file built in by its path under that folder
fn plugins() {
    let root = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("plugins");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            println!("cargo:rerun-if-changed={}", p.display());
            if p.is_dir() { walk(&p, out) } else { out.push(p) }
        }
    }
    walk(&root, &mut files);
    files.sort();
    let mut code = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    for f in &files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if rel.split('/').any(|p| p.starts_with('.')) { continue }
        code.push_str(&format!("    ({rel:?}, include_bytes!({:?})),\n", f.display().to_string()));
    }
    code.push_str("];\n");
    std::fs::write(std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("plugins.rs"), code).unwrap();
}
