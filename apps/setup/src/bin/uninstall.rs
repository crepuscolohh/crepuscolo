//! crepuscolo-uninstall: native Linux (GTK3 + CLI) & Windows uninstaller.
//!
//! Removes the Crepuscolo binaries, symlinks, icons, desktop menu entry and
//! desktop shortcut, closing any running Crepuscolo first. Optionally logs out
//! and removes `~/.config/crepuscolo` and `~/.cache/crepuscolo`.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod linux_uninstall {
    use gtk::prelude::*;
    use rustcord_setup::*;
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    fn perform_uninstall(dir: &Path, delete_data: bool) -> Result<(), String> {
        if delete_data {
            log_out_everywhere(dir);
        }
        close_running(dir);
        for name in [EXE, UNINSTALLER] {
            for suffix in ["", ".old", ".new"] {
                let p = dir.join(format!("{name}{suffix}"));
                if p.exists() {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        remove_bin_symlinks(dir);
        let _ = std::fs::remove_dir(dir);
        if registered_dir().is_none_or(|reg| same_path(&reg, dir)) {
            remove_desktop_entries();
            remove_icons();
            remove_install_meta();
        }
        if delete_data {
            delete_user_data();
        }
        Ok(())
    }

    fn resolve_dir(opts: &Options) -> PathBuf {
        if let Some(d) = &opts.dir {
            return d.clone();
        }
        if let Ok(me) = std::env::current_exe() {
            if let Some(parent) = me.parent() {
                if parent.join(EXE).exists() || parent.file_name().is_some_and(|n| n == "crepuscolo") {
                    return parent.to_path_buf();
                }
            }
        }
        registered_dir().or_else(default_dir).unwrap_or_else(|| PathBuf::from("."))
    }

    fn run_gui(dir: PathBuf, initial_delete_data: bool) -> i32 {
        if gtk::init().is_err() {
            let _ = perform_uninstall(&dir, initial_delete_data);
            return 0;
        }
        apply_crepuscolo_css();

        let confirmed: Rc<RefCell<Option<bool>>> = Rc::new(RefCell::new(None));

        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title(&format!("Uninstall {APP}"));
        window.set_default_size(460, 210);
        window.set_resizable(false);
        window.set_position(gtk::WindowPosition::Center);
        if let Some(pb) = load_app_pixbuf(64) {
            window.set_icon(Some(&pb));
        }

        let root = gtk::Box::new(gtk::Orientation::Vertical, 14);
        root.set_margin_top(22);
        root.set_margin_bottom(18);
        root.set_margin_start(24);
        root.set_margin_end(24);

        let header = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        if let Some(pb) = load_app_pixbuf(52) {
            let img = gtk::Image::from_pixbuf(Some(&pb));
            img.set_valign(gtk::Align::Start);
            header.pack_start(&img, false, false, 0);
        }
        let text_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let title = gtk::Label::new(Some(&format!("Remove {APP}?")));
        title.set_xalign(0.0);
        title.style_context().add_class("crepuscolo-title");

        let running = if running_from(&dir).is_empty() {
            ""
        } else {
            "\nCrepuscolo is currently open and will be closed first."
        };
        let sub = gtk::Label::new(Some(&format!(
            "This removes {APP}, its icons and shortcuts from {}.{}",
            dir.display(),
            running
        )));
        sub.set_xalign(0.0);
        sub.set_line_wrap(true);
        sub.set_max_width_chars(50);
        sub.style_context().add_class("crepuscolo-sub");

        text_box.pack_start(&title, false, false, 0);
        text_box.pack_start(&sub, false, false, 0);
        header.pack_start(&text_box, true, true, 0);
        root.pack_start(&header, false, false, 0);

        let del_chk = gtk::CheckButton::with_label("Also delete my settings, cache and saved login");
        del_chk.set_active(initial_delete_data);
        root.pack_start(&del_chk, false, false, 2);

        let btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        btns.set_halign(gtk::Align::End);
        let cancel_btn = gtk::Button::with_label("Cancel");
        let remove_btn = gtk::Button::with_label("Remove");
        remove_btn.style_context().add_class("crepuscolo-danger");
        btns.pack_start(&cancel_btn, false, false, 0);
        btns.pack_start(&remove_btn, false, false, 0);
        root.pack_end(&btns, false, false, 0);

        window.add(&root);

        {
            let win_c = window.clone();
            cancel_btn.connect_clicked(move |_| win_c.close());
        }
        {
            let win_c = window.clone();
            let confirmed = confirmed.clone();
            let del_chk = del_chk.clone();
            remove_btn.connect_clicked(move |_| {
                *confirmed.borrow_mut() = Some(del_chk.is_active());
                win_c.close();
            });
        }
        window.connect_destroy(|_| {
            gtk::main_quit();
        });

        window.show_all();
        gtk::main();

        let Some(delete_data) = *confirmed.borrow() else {
            return 0;
        };
        match perform_uninstall(&dir, delete_data) {
            Ok(()) => {
                let msg = if delete_data {
                    "Crepuscolo was removed. Your settings, cache and saved login were deleted too."
                } else {
                    "Crepuscolo was removed. Your settings and login were kept in ~/.config/crepuscolo."
                };
                let dlg = gtk::MessageDialog::new(
                    gtk::Window::NONE,
                    gtk::DialogFlags::MODAL,
                    gtk::MessageType::Info,
                    gtk::ButtonsType::Ok,
                    msg,
                );
                dlg.set_title(&format!("{APP} Removed"));
                dlg.run();
                dlg.close();
                0
            }
            Err(e) => {
                let dlg = gtk::MessageDialog::new(
                    gtk::Window::NONE,
                    gtk::DialogFlags::MODAL,
                    gtk::MessageType::Error,
                    gtk::ButtonsType::Ok,
                    &format!("Couldn't completely remove {APP}: {e}"),
                );
                dlg.run();
                dlg.close();
                1
            }
        }
    }

    pub fn main() {
        let opts = Options::from_args();
        if opts.help {
            println!("{APP} Uninstaller {VERSION} (Linux x86_64)");
            println!("Usage: crepuscolo-uninstall [OPTIONS]");
            println!();
            println!("Options:");
            println!("  --silent, -s       Uninstall without opening the graphical dialog");
            println!("  --dir <PATH>       Specify the {APP} installation directory");
            println!("  --delete-data      Also log out and delete ~/.config/crepuscolo and ~/.cache/crepuscolo");
            println!("  -h, --help         Show this help message");
            return;
        }
        let dir = resolve_dir(&opts);
        if opts.silent || !has_gui_display() {
            match perform_uninstall(&dir, opts.delete_data) {
                Ok(()) => {
                    println!("{APP} was removed from {}.", dir.display());
                    std::process::exit(0);
                }
                Err(e) => {
                    eprintln!("Error removing {APP}: {e}");
                    std::process::exit(1);
                }
            }
        }
        std::process::exit(run_gui(dir, opts.delete_data));
    }
}

#[cfg(target_os = "linux")]
fn main() {
    linux_uninstall::main();
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {}

/// `crepuscolo-uninstall.exe [/S] [--delete-data]`. A program can't delete
/// the folder it runs from, so the copy in the install folder hands over to a
/// copy of itself in %TEMP%, which does the removing.
#[cfg(windows)]
fn main() {
    use rustcord_setup::*;
    const REMOVE: i32 = 100;
    system_dlls_only();
    let opts = Options::from_args();
    init_com();
    let Ok(me) = std::env::current_exe() else { std::process::exit(1) };

    let Some(dir) = opts.remove.clone() else {
        // First stage, in the install folder.
        let Some(dir) = me.parent().map(|p| p.to_path_buf()) else { std::process::exit(1) };
        let mut delete_data = opts.delete_data;
        if !opts.silent {
            let running = if running_from(&dir).is_empty() { "" } else { "\n\nCrepuscolo is open: it is closed first." };
            let page = Page::new(Icon::App, format!("Remove {APP}?"), format!("This removes {APP} and its shortcuts from this computer.{running}"))
                .button(REMOVE, "Remove")
                .button(CANCEL, "Cancel")
                .checkbox("Also delete my settings, cache and saved login", delete_data);
            let (button, ticked) = show(page);
            if button != REMOVE {
                return;
            }
            delete_data = ticked;
        }
        // Deleting the saved login also ends those sessions at Discord, while
        // Crepuscolo is still here to do it: a token left anywhere stops working.
        if delete_data {
            log_out_everywhere(&dir);
        }
        let temp = std::env::temp_dir().join(format!("crepuscolo-uninstall-{}.exe", std::process::id()));
        if let Err(e) = std::fs::copy(&me, &temp) {
            if !opts.silent {
                error(&format!("{APP} wasn't removed"), &format!("Couldn't start removing it: {e}"));
            }
            std::process::exit(1);
        }
        let mut cmd = std::process::Command::new(&temp);
        // (Not started in the install folder, which it could then not remove.)
        cmd.arg("--remove").arg(&dir).current_dir(std::env::temp_dir());
        if opts.silent {
            cmd.arg("/S");
        }
        if delete_data {
            cmd.arg("--delete-data");
        }
        // This copy has to exit before its file can go, so it can't wait
        // for the result: the removal finishes a moment after it returns.
        std::process::exit(if cmd.spawn().is_ok() { 0 } else { 1 });
    };

    // Second stage, from %TEMP%: only ever touch a folder that is a Crepuscolo
    // install (it holds this uninstaller), and in it only the files the
    // installer wrote: anything else that was put there stays.
    if !dir.join(UNINSTALLER).is_file() {
        std::process::exit(1);
    }
    close_running(&dir);
    let files: Vec<_> = [EXE, UNINSTALLER].iter().flat_map(|name| ["exe", "old", "new"].map(|ext| dir.join(name).with_extension(ext))).collect();
    let mut removed = false;
    for attempt in 0..40 {
        // (The first stage needs a moment to exit and let go of its file.)
        if files.iter().filter(|f| f.exists()).all(|f| std::fs::remove_file(f).is_ok()) {
            removed = true;
            break;
        }
        if attempt < 20 || opts.silent {
            std::thread::sleep(std::time::Duration::from_millis(250));
        } else if !retry(&format!("{APP} is still running"), "Close it (also from the tray icon), then choose Retry.") {
            break;
        }
    }
    if removed {
        // (Fails, as it should, when the folder holds something else.)
        let _ = std::fs::remove_dir(&dir);
        // The shortcuts and the Installed apps entry belong to the install
        // they point at, which may be another one than this.
        if registered_dir().is_none_or(|registered| same_path(&registered, &dir)) {
            for link in [start_menu_link(), desktop_link()].into_iter().flatten() {
                let _ = std::fs::remove_file(link);
            }
            unregister_uninstaller();
        }
        if opts.delete_data {
            delete_user_data();
        }
        if !opts.silent {
            let kept = if opts.delete_data { "Your settings, cache and saved login were deleted too." } else { "Your settings and login are kept, in case you install it again." };
            let folder = if dir.exists() { format!("\n\nThe folder {} holds other files and was left in place.", dir.display()) } else { String::new() };
            info(&format!("{APP} was removed"), &format!("{kept}{folder}"));
        }
    } else if !opts.silent {
        error(&format!("{APP} wasn't removed"), &format!("Files in {} are still in use.", dir.display()));
    }
    delete_after_exit(&me);
    std::process::exit(if removed { 0 } else { 1 });
}
