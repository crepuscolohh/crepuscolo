use std::path::Path;

fn resources(out: &Path, manifest_dir: &Path, bin: &str, description: &str) {
    let path = |p: &Path| p.display().to_string().replace('\\', "/");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let part = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u16>().ok()).unwrap_or(0);
    let numbers = format!("{},{},{},0", part("CARGO_PKG_VERSION_MAJOR"), part("CARGO_PKG_VERSION_MINOR"), part("CARGO_PKG_VERSION_PATCH"));
    let rc = format!(
        r#"1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Crepuscolo"
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "Crepuscolo"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = path(&manifest_dir.join("../rustcord/assets/crepuscolo.ico")),
        manifest = path(&manifest_dir.join("setup.manifest")),
    );
    let file = out.join(format!("{bin}.rc"));
    std::fs::write(&file, rc).expect("writing the resource script");
    embed_resource::compile_for(&file, [bin], embed_resource::NONE);
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=setup.manifest");
    let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    if target_os == "windows" {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
        resources(&out, &manifest_dir, "crepuscolo-setup", "Crepuscolo Setup");
        resources(&out, &manifest_dir, "crepuscolo-uninstall", "Crepuscolo Uninstaller");
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        }
    }

    println!("cargo::rustc-check-cfg=cfg(has_payload)");
    let release = manifest_dir.join("..").join("..").join("target").join("release");
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let names: [&str; 2] = if target_os == "windows" {
        ["crepuscolo.exe", "crepuscolo-uninstall.exe"]
    } else {
        ["crepuscolo", "crepuscolo-uninstall"]
    };
    let mut complete = true;
    for name in names {
        let (program, packed) = (release.join(name), release.join(format!("{name}.gz")));
        println!("cargo:rerun-if-changed={}", program.display());
        println!("cargo:rerun-if-changed={}", packed.display());
        complete &= matches!((modified(&program), modified(&packed)), (Some(program), Some(packed)) if packed >= program);
    }
    if complete {
        println!("cargo:rustc-cfg=has_payload");
    }
}
