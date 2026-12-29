//! Shared Linux installer & uninstaller backend for Crepuscolo.
//! Everything installs cleanly per-user (no root required):
//! - Binaries in `~/.local/share/crepuscolo/` (or custom folder)
//! - Symlinks in `~/.local/bin/crepuscolo` & `~/.local/bin/crepuscolo-uninstall`
//! - Icons (16..256 px) in `~/.local/share/icons/hicolor/<size>x<size>/apps/crepuscolo.png`
//! - App launcher in `~/.local/share/applications/crepuscolo.desktop`
//! - Optional Desktop shortcut in `~/Scrivania/Crepuscolo.desktop` (localized via `xdg-user-dir DESKTOP`)
//! - Install metadata in `~/.local/share/crepuscolo-install.json`

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const APP: &str = "Crepuscolo";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const EXE: &str = "crepuscolo";
pub const UNINSTALLER: &str = "crepuscolo-uninstall";

pub const ICON_16: &[u8] = include_bytes!("../../rustcord/assets/icons/icon-16.png");
pub const ICON_24: &[u8] = include_bytes!("../../rustcord/assets/icons/icon-24.png");
pub const ICON_32: &[u8] = include_bytes!("../../rustcord/assets/icons/icon-32.png");
pub const ICON_48: &[u8] = include_bytes!("../../rustcord/assets/icons/icon-48.png");
pub const ICON_64: &[u8] = include_bytes!("../../rustcord/assets/icons/icon-64.png");
pub const ICON_128: &[u8] = include_bytes!("../../rustcord/assets/icons/icon-128.png");
pub const ICON_256: &[u8] = include_bytes!("../../rustcord/assets/icons/icon-256.png");

pub struct Options {
    pub silent: bool,
    pub help: bool,
    pub dir: Option<PathBuf>,
    pub no_desktop: bool,
    pub no_launch: bool,
    pub delete_data: bool,
}

impl Options {
    pub fn from_args() -> Self {
        let mut o = Self {
            silent: false,
            help: false,
            dir: None,
            no_desktop: false,
            no_launch: false,
            delete_data: false,
        };
        let mut args = std::env::args().skip(1);
        while let Some(a) = args.next() {
            if let Some(val) = a.strip_prefix("--dir=") {
                o.dir = Some(absolute(Path::new(val)));
                continue;
            }
            match a.to_ascii_lowercase().as_str() {
                "-h" | "--help" => o.help = true,
                "/s" | "-s" | "--silent" | "--cli" => o.silent = true,
                "--dir" => o.dir = args.next().map(|d| absolute(Path::new(&d))),
                "--no-desktop" => o.no_desktop = true,
                "--no-launch" => o.no_launch = true,
                "--delete-data" => o.delete_data = true,
                _ => {}
            }
        }
        o
    }
}

pub fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        std::fs::canonicalize(p)
            .unwrap_or_else(|_| absolute(p))
            .to_string_lossy()
            .trim_end_matches('/')
            .to_string()
    };
    norm(a) == norm(b)
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute())
}

pub fn xdg_data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home_dir().map(|h| h.join(".local").join("share")))
}

pub fn xdg_config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home_dir().map(|h| h.join(".config")))
}

pub fn xdg_cache_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home_dir().map(|h| h.join(".cache")))
}

pub fn bin_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_BIN_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home_dir().map(|h| h.join(".local").join("bin")))
}

/// Default install folder: `~/.local/share/crepuscolo`.
pub fn default_dir() -> Option<PathBuf> {
    xdg_data_home().map(|d| d.join("crepuscolo"))
}

pub fn app_menu_entry() -> Option<PathBuf> {
    xdg_data_home().map(|d| d.join("applications").join("crepuscolo.desktop"))
}

/// Localized desktop directory (`~/Scrivania` on Italian desktops, `~/Desktop` on English).
pub fn desktop_dir() -> Option<PathBuf> {
    let home = home_dir();
    if let Ok(out) = Command::new("xdg-user-dir").arg("DESKTOP").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                let p = PathBuf::from(s);
                if p.is_dir() && home.as_ref().is_none_or(|h| !same_path(&p, h)) {
                    return Some(p);
                }
            }
        }
    }
    let home = home?;
    for cand in ["Desktop", "Scrivania"] {
        let p = home.join(cand);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

pub fn desktop_shortcut() -> Option<PathBuf> {
    desktop_dir().map(|d| d.join("Crepuscolo.desktop"))
}

fn meta_path() -> Option<PathBuf> {
    xdg_data_home().map(|d| d.join("crepuscolo-install.json"))
}

pub fn save_install_meta(dir: &Path, version: &str) {
    let Some(p) = meta_path() else { return };
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let dir_escaped = dir.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
    let json = format!("{{\n  \"install_dir\": \"{dir_escaped}\",\n  \"version\": \"{version}\"\n}}\n");
    let _ = std::fs::write(p, json);
}

fn read_meta_field(key: &str) -> Option<String> {
    let txt = std::fs::read_to_string(meta_path()?).ok()?;
    let needle = format!("\"{key}\": \"");
    let start = txt.find(&needle)? + needle.len();
    let rest = &txt[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

pub fn registered_dir() -> Option<PathBuf> {
    read_meta_field("install_dir").map(PathBuf::from)
}

pub fn installed_version(dir: &Path) -> Option<String> {
    registered_dir().filter(|d| same_path(d, dir)).and_then(|_| read_meta_field("version"))
}

pub fn remove_install_meta() {
    if let Some(p) = meta_path() {
        let _ = std::fs::remove_file(p);
    }
}

pub fn older(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.trim().parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (mut a, mut b) = (parts(a), parts(b));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a < b
}

/// PIDs of `crepuscolo` running from `dir`.
pub fn running_from(dir: &Path) -> Vec<u32> {
    let targets = [dir.join(EXE), dir.join(format!("{EXE}.old"))];
    let mut pids = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc") else { return pids };
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else { continue };
        if pid == std::process::id() {
            continue;
        }
        if let Ok(exe) = std::fs::read_link(entry.path().join("exe")) {
            let cleaned = PathBuf::from(exe.to_string_lossy().trim_end_matches(" (deleted)"));
            if targets.iter().any(|t| same_path(&cleaned, t)) {
                pids.push(pid);
            }
        }
    }
    pids
}

/// Politely terminate running Crepuscolo instances from `dir` (SIGTERM, then SIGKILL).
pub fn close_running(dir: &Path) -> bool {
    for (sig, wait_steps) in [(libc::SIGTERM, 25), (libc::SIGKILL, 15)] {
        let pids = running_from(dir);
        if pids.is_empty() {
            return true;
        }
        for pid in pids {
            unsafe {
                libc::kill(pid as libc::pid_t, sig);
            }
        }
        for _ in 0..wait_steps {
            if running_from(dir).is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(120));
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    }
    running_from(dir).is_empty()
}

pub fn set_executable(path: &Path) -> std::io::Result<()> {
    let mut perms = std::fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms)
}

pub fn install_icons() -> Result<(), String> {
    let Some(data) = xdg_data_home() else { return Ok(()) };
    let sizes: [(&str, &[u8]); 7] = [
        ("16x16", ICON_16),
        ("24x24", ICON_24),
        ("32x32", ICON_32),
        ("48x48", ICON_48),
        ("64x64", ICON_64),
        ("128x128", ICON_128),
        ("256x256", ICON_256),
    ];
    for (sz, bytes) in sizes {
        let icon_dir = data.join("icons").join("hicolor").join(sz).join("apps");
        std::fs::create_dir_all(&icon_dir).map_err(|e| format!("Couldn't create {}: {e}", icon_dir.display()))?;
        let p = icon_dir.join("crepuscolo.png");
        std::fs::write(&p, bytes).map_err(|e| format!("Couldn't write {}: {e}", p.display()))?;
    }
    let hicolor = data.join("icons").join("hicolor");
    let _ = Command::new("gtk-update-icon-cache").arg("-q").arg("-t").arg(&hicolor).status();
    Ok(())
}

pub fn remove_icons() {
    let Some(data) = xdg_data_home() else { return };
    for sz in ["16x16", "24x24", "32x32", "48x48", "64x64", "128x128", "256x256"] {
        let p = data.join("icons").join("hicolor").join(sz).join("apps").join("crepuscolo.png");
        let _ = std::fs::remove_file(p);
    }
    let hicolor = data.join("icons").join("hicolor");
    let _ = Command::new("gtk-update-icon-cache").arg("-q").arg("-t").arg(&hicolor).status();
}

fn desktop_file_contents(dir: &Path) -> String {
    let exe = dir.join(EXE);
    let uninst = dir.join(UNINSTALLER);
    format!(
        "[Desktop Entry]\n\
         Version=1.0\n\
         Type=Application\n\
         Name=Crepuscolo\n\
         GenericName=Discord Client\n\
         Comment=Crepuscolo: a lightweight native Discord client\n\
         Exec=\"{}\" %U\n\
         TryExec={}\n\
         Icon=crepuscolo\n\
         Terminal=false\n\
         Categories=Network;InstantMessaging;Chat;\n\
         StartupWMClass=crepuscolo\n\
         StartupNotify=true\n\
         Actions=Uninstall;\n\
         \n\
         [Desktop Action Uninstall]\n\
         Name=Uninstall Crepuscolo\n\
         Exec=\"{}\"\n",
        exe.display(),
        exe.display(),
        uninst.display(),
    )
}

pub fn create_desktop_entries(dir: &Path, desktop: bool) -> Result<(), String> {
    let content = desktop_file_contents(dir);
    if let Some(entry) = app_menu_entry() {
        if let Some(parent) = entry.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Couldn't create {}: {e}", parent.display()))?;
        }
        std::fs::write(&entry, &content).map_err(|e| format!("Couldn't write {}: {e}", entry.display()))?;
        let _ = std::fs::set_permissions(&entry, std::fs::Permissions::from_mode(0o644));
        if let Some(parent) = entry.parent() {
            let _ = Command::new("update-desktop-database").arg("-q").arg(parent).status();
        }
    }
    if desktop {
        if let Some(link) = desktop_shortcut() {
            if std::fs::write(&link, &content).is_ok() {
                let _ = set_executable(&link);
                // Mark as trusted on GNOME / Zorin OS desktops so double-click launches immediately.
                let _ = Command::new("gio").args(["set", &link.to_string_lossy(), "metadata::trusted", "true"]).status();
            }
        }
    }
    Ok(())
}

pub fn create_bin_symlinks(dir: &Path) {
    let Some(bin) = bin_dir() else { return };
    if std::fs::create_dir_all(&bin).is_err() {
        return;
    }
    for name in [EXE, UNINSTALLER] {
        let link = bin.join(name);
        let _ = std::fs::remove_file(&link);
        let _ = std::os::unix::fs::symlink(dir.join(name), &link);
    }
}

pub fn remove_bin_symlinks(dir: &Path) {
    let Some(bin) = bin_dir() else { return };
    for name in [EXE, UNINSTALLER] {
        let link = bin.join(name);
        if let Ok(target) = std::fs::read_link(&link) {
            if same_path(&target, &dir.join(name)) {
                let _ = std::fs::remove_file(&link);
            }
        }
    }
}

pub fn remove_desktop_entries() {
    if let Some(entry) = app_menu_entry() {
        let _ = std::fs::remove_file(&entry);
        if let Some(parent) = entry.parent() {
            let _ = Command::new("update-desktop-database").arg("-q").arg(parent).status();
        }
    }
    if let Some(link) = desktop_shortcut() {
        let _ = std::fs::remove_file(link);
    }
}

pub fn log_out_everywhere(dir: &Path) {
    let exe = dir.join(EXE);
    if exe.is_file() {
        let _ = Command::new(exe).arg("--logout-all").status();
    }
}

pub fn delete_user_data() {
    if let Some(cfg) = xdg_config_home() {
        let _ = std::fs::remove_dir_all(cfg.join("crepuscolo"));
    }
    if let Some(cache) = xdg_cache_home() {
        let _ = std::fs::remove_dir_all(cache.join("crepuscolo"));
    }
}

/// Load the embedded Crepuscolo 256x256 icon as a GTK Pixbuf at `size x size`.
pub fn load_app_pixbuf(size: i32) -> Option<gdk_pixbuf::Pixbuf> {
    use gdk_pixbuf::prelude::*;
    let loader = gdk_pixbuf::PixbufLoader::new();
    loader.write(ICON_256).ok()?;
    loader.close().ok()?;
    let pb = loader.pixbuf()?;
    pb.scale_simple(size, size, gdk_pixbuf::InterpType::Bilinear)
}

/// Apply Crepuscolo's crimson accent styling to GTK3 setup/uninstaller dialogs.
pub fn apply_crepuscolo_css() {
    use gtk::prelude::*;
    let provider = gtk::CssProvider::new();
    let css = r#"
        .crepuscolo-title { font-size: 18px; font-weight: 700; }
        .crepuscolo-sub { opacity: 0.78; font-size: 12.5px; }
        .crepuscolo-primary {
            background-image: none;
            background-color: #a61c24;
            color: #ffffff;
            border-color: #8a151c;
            font-weight: 600;
            padding: 6px 18px;
        }
        .crepuscolo-primary:hover {
            background-color: #be222b;
        }
        .crepuscolo-danger {
            background-image: none;
            background-color: #d83c3e;
            color: #ffffff;
            border-color: #b42c2e;
            font-weight: 600;
            padding: 6px 18px;
        }
    "#;
    let _ = provider.load_from_data(css.as_bytes());
    if let Some(screen) = gtk::gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(&screen, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

pub fn has_gui_display() -> bool {
    std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
}
