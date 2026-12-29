//! crepuscolo-pack: compresses the release `crepuscolo` and
//! `crepuscolo-uninstall` binaries (next to itself, in target/release) into
//! `.gz` payloads embedded inside `crepuscolo-setup`.

use std::io::Write;

fn main() {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .expect("can't find the packer's folder");
    let names: [&str; 2] = if cfg!(windows) {
        ["crepuscolo.exe", "crepuscolo-uninstall.exe"]
    } else {
        ["crepuscolo", "crepuscolo-uninstall"]
    };
    for name in names {
        let source = dir.join(name);
        let bytes = std::fs::read(&source).unwrap_or_else(|e| panic!("can't read {}: {e}", source.display()));
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(&bytes).expect("compressing");
        let packed = gz.finish().expect("compressing");
        let target = dir.join(format!("{name}.gz"));
        std::fs::write(&target, &packed).unwrap_or_else(|e| panic!("can't write {}: {e}", target.display()));
        println!("{name}: {:.1} MB -> {:.1} MB", bytes.len() as f64 / 1_048_576.0, packed.len() as f64 / 1_048_576.0);
    }
}
