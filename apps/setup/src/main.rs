//! CrepuscoloSetup: native Linux (GTK3 + CLI) & Windows installer for Crepuscolo.
//!
//! Double-click it for a native GUI wizard that asks where to install and
//! whether to add a desktop shortcut, unpacks the embedded gzipped `crepuscolo`
//! client and `crepuscolo-uninstall` with live progress, installs all icons and
//! desktop entries, and offers to launch Crepuscolo immediately; or run it
//! silently from a terminal:
//!   CrepuscoloSetup-<version>-linux-x86_64 --silent [--dir <folder>] [--no-desktop] [--no-launch]
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(all(target_os = "linux", not(has_payload)))]
fn main() {
    eprintln!("This installer has no Crepuscolo payload embedded yet.");
    eprintln!("Build it with ./build-linux-installer.sh, which compiles crepuscolo and crepuscolo-uninstall, packs them, and embeds them into CrepuscoloSetup.");
    std::process::exit(2);
}

#[cfg(all(target_os = "linux", has_payload))]
mod linux_setup {
    use gtk::prelude::*;
    use rustcord_setup::*;
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    const CREPUSCOLO_GZ: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/crepuscolo.gz"));
    const UNINSTALL_GZ: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/crepuscolo-uninstall.gz"));

    fn unpacked_len(gz: &[u8]) -> u64 {
        gz.last_chunk::<4>().map_or(0, |b| u32::from_le_bytes(*b) as u64)
    }

    enum Failure {
        Cancelled,
        Error(String),
    }

    #[derive(Default)]
    struct Job {
        progress: AtomicU32,
        cancel: AtomicBool,
        result: Mutex<Option<Result<(), Failure>>>,
    }

    fn unpack(gz: &[u8], path: &Path, job: &Job, (from, to): (u32, u32), cancellable: bool) -> Result<(), Failure> {
        let failed = |e: std::io::Error| Failure::Error(format!("Couldn't write {}: {e}", path.display()));
        let new = path.with_extension("new");
        let write = || -> Result<(), Failure> {
            let total = unpacked_len(gz).max(1);
            let mut source = flate2::read::GzDecoder::new(gz);
            let mut file = std::fs::File::create(&new).map_err(failed)?;
            let mut buf = vec![0u8; 256 * 1024];
            let mut done = 0u64;
            loop {
                if cancellable && job.cancel.load(Ordering::Relaxed) {
                    return Err(Failure::Cancelled);
                }
                let n = source
                    .read(&mut buf)
                    .map_err(|e| Failure::Error(format!("This installer is damaged ({e}).")))?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n]).map_err(failed)?;
                done += n as u64;
                let p = from + ((to - from) as u64 * done.min(total) / total) as u32;
                job.progress.store(p, Ordering::Relaxed);
            }
            file.flush().map_err(failed)?;
            set_executable(&new).map_err(failed)
        };
        let swap = || -> std::io::Result<()> {
            let old = path.with_extension("old");
            let _ = std::fs::remove_file(&old);
            if path.exists() && std::fs::remove_file(path).is_err() {
                std::fs::rename(path, &old)?;
            }
            std::fs::rename(&new, path)
        };
        let result = write().and_then(|()| swap().map_err(failed));
        if result.is_err() {
            let _ = std::fs::remove_file(&new);
        }
        result
    }

    fn install(dir: &Path, desktop: bool, close_app: bool, job: &Job) -> Result<(), Failure> {
        let updating = dir.join(EXE).exists();
        let result = (|| {
            std::fs::create_dir_all(dir)
                .map_err(|e| Failure::Error(format!("Couldn't create {}: {e}", dir.display())))?;
            if close_app {
                close_running(dir);
            }
            let exe = dir.join(EXE);
            let uninst = dir.join(UNINSTALLER);
            unpack(CREPUSCOLO_GZ, &exe, job, (0, 880), true)?;
            unpack(UNINSTALL_GZ, &uninst, job, (880, 940), false)?;
            install_icons().map_err(Failure::Error)?;
            job.progress.store(965, Ordering::Relaxed);
            create_desktop_entries(dir, desktop).map_err(Failure::Error)?;
            create_bin_symlinks(dir);
            save_install_meta(dir, VERSION);
            job.progress.store(1000, Ordering::Relaxed);
            Ok(())
        })();
        if result.is_err() && !updating {
            for name in [EXE, UNINSTALLER] {
                let _ = std::fs::remove_file(dir.join(name));
            }
            let _ = std::fs::remove_dir(dir);
        }
        result
    }

    fn header_copy(dir: &Path, updating: bool) -> (String, String, &'static str) {
        let mb = (unpacked_len(CREPUSCOLO_GZ) + unpacked_len(UNINSTALL_GZ)).div_ceil(1024 * 1024);
        if updating {
            let running = if running_from(dir).is_empty() {
                ""
            } else {
                "\n\nCrepuscolo is currently running and will be closed first."
            };
            let kept = "Your settings and saved login are kept.";
            match installed_version(dir) {
                Some(old) if older(&old, VERSION) => (
                    format!("Update {APP} to version {VERSION}"),
                    format!("Version {old} is installed here. {kept}{running}"),
                    "Update",
                ),
                Some(old) if older(VERSION, &old) => (
                    format!("Replace {APP} {old} with {VERSION}?"),
                    format!("A newer version ({old}) is installed here. {kept}{running}"),
                    "Replace",
                ),
                Some(_) => (
                    format!("Reinstall {APP} {VERSION}"),
                    format!("This version is already installed here; its files will be refreshed. {kept}{running}"),
                    "Reinstall",
                ),
                None => (
                    format!("Update {APP} to version {VERSION}"),
                    format!("{APP} is already installed here. {kept}{running}"),
                    "Update",
                ),
            }
        } else {
            (
                format!("Install {APP} {VERSION}"),
                format!(
                    "{APP} installs for your Linux user account only (no root password needed). Disk space required: ~{mb} MB."
                ),
                "Install",
            )
        }
    }

    fn run_gui(initial_dir: PathBuf, initial_desktop: bool, offer_launch: bool) -> i32 {
        if gtk::init().is_err() {
            return run_cli(initial_dir, initial_desktop, offer_launch);
        }
        apply_crepuscolo_css();

        let exit_code = Rc::new(RefCell::new(0i32));
        let dir_state = Rc::new(RefCell::new(initial_dir.clone()));
        let desktop_state = Rc::new(RefCell::new(initial_desktop));
        let active_job: Rc<RefCell<Option<Arc<Job>>>> = Rc::new(RefCell::new(None));

        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title(&format!("{APP} Setup {VERSION}"));
        window.set_default_size(500, 290);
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

        // Top banner: icon + title + subtitle
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        if let Some(pb) = load_app_pixbuf(56) {
            let img = gtk::Image::from_pixbuf(Some(&pb));
            img.set_valign(gtk::Align::Start);
            header.pack_start(&img, false, false, 0);
        }
        let header_text = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let updating = initial_dir.join(EXE).exists();
        let (h_title, h_sub, go_label) = header_copy(&initial_dir, updating);

        let title_lbl = gtk::Label::new(Some(&h_title));
        title_lbl.set_xalign(0.0);
        title_lbl.set_line_wrap(true);
        title_lbl.style_context().add_class("crepuscolo-title");

        let sub_lbl = gtk::Label::new(Some(&h_sub));
        sub_lbl.set_xalign(0.0);
        sub_lbl.set_line_wrap(true);
        sub_lbl.set_max_width_chars(56);
        sub_lbl.style_context().add_class("crepuscolo-sub");

        header_text.pack_start(&title_lbl, false, false, 0);
        header_text.pack_start(&sub_lbl, false, false, 0);
        header.pack_start(&header_text, true, true, 0);
        root.pack_start(&header, false, false, 0);

        // Stack: 0 = Asking, 1 = Installing, 2 = Done/Failed
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(120);

        // --- Page 1: Asking ---
        let ask_box = gtk::Box::new(gtk::Orientation::Vertical, 10);
        let folder_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let folder_entry = gtk::Entry::new();
        folder_entry.set_text(&initial_dir.display().to_string());
        folder_entry.set_editable(false);
        let browse_btn = gtk::Button::with_label("Change folder…");
        folder_row.pack_start(&folder_entry, true, true, 0);
        folder_row.pack_start(&browse_btn, false, false, 0);

        let folder_caption = gtk::Label::new(Some("Install folder:"));
        folder_caption.set_xalign(0.0);
        ask_box.pack_start(&folder_caption, false, false, 0);
        ask_box.pack_start(&folder_row, false, false, 0);

        let desktop_chk = gtk::CheckButton::with_label("Add a desktop shortcut");
        desktop_chk.set_active(initial_desktop);
        ask_box.pack_start(&desktop_chk, false, false, 2);

        let ask_btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        ask_btns.set_halign(gtk::Align::End);
        let cancel_btn = gtk::Button::with_label("Cancel");
        let install_btn = gtk::Button::with_label(go_label);
        install_btn.style_context().add_class("crepuscolo-primary");
        ask_btns.pack_start(&cancel_btn, false, false, 0);
        ask_btns.pack_start(&install_btn, false, false, 0);
        ask_box.pack_end(&ask_btns, false, false, 0);
        stack.add_named(&ask_box, "ask");

        // --- Page 2: Installing ---
        let prog_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let prog_status = gtk::Label::new(Some("Preparing files…"));
        prog_status.set_xalign(0.0);
        let prog_bar = gtk::ProgressBar::new();
        prog_bar.set_show_text(true);
        let prog_btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        prog_btns.set_halign(gtk::Align::End);
        let prog_cancel = gtk::Button::with_label("Cancel");
        prog_btns.pack_start(&prog_cancel, false, false, 0);
        prog_box.pack_start(&prog_status, false, false, 4);
        prog_box.pack_start(&prog_bar, false, false, 0);
        prog_box.pack_end(&prog_btns, false, false, 0);
        stack.add_named(&prog_box, "progress");

        // --- Page 3: Finished ---
        let done_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let done_note = gtk::Label::new(None);
        done_note.set_xalign(0.0);
        done_note.set_line_wrap(true);
        done_note.set_max_width_chars(56);
        let done_btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        done_btns.set_halign(gtk::Align::End);
        let close_btn = gtk::Button::with_label("Close");
        let launch_btn = gtk::Button::with_label(&format!("Start {APP}"));
        launch_btn.style_context().add_class("crepuscolo-primary");
        done_btns.pack_start(&close_btn, false, false, 0);
        if offer_launch {
            done_btns.pack_start(&launch_btn, false, false, 0);
        }
        done_box.pack_start(&done_note, false, false, 6);
        done_box.pack_end(&done_btns, false, false, 0);
        stack.add_named(&done_box, "done");

        root.pack_start(&stack, true, true, 0);
        window.add(&root);

        // Handlers
        {
            let desktop_state = desktop_state.clone();
            desktop_chk.connect_toggled(move |chk| {
                *desktop_state.borrow_mut() = chk.is_active();
            });
        }
        {
            let win_c = window.clone();
            let dir_state = dir_state.clone();
            let folder_entry = folder_entry.clone();
            let title_lbl = title_lbl.clone();
            let sub_lbl = sub_lbl.clone();
            let install_btn = install_btn.clone();
            browse_btn.connect_clicked(move |_| {
                let dlg = gtk::FileChooserDialog::with_buttons(
                    Some(&format!("Where should {APP} be installed?")),
                    Some(&win_c),
                    gtk::FileChooserAction::SelectFolder,
                    &[("Cancel", gtk::ResponseType::Cancel), ("Select", gtk::ResponseType::Accept)],
                );
                let cur = dir_state.borrow().clone();
                if let Some(existing) = cur.ancestors().find(|p| p.is_dir()) {
                    let _ = dlg.set_current_folder(existing);
                }
                if dlg.run() == gtk::ResponseType::Accept {
                    if let Some(mut picked) = dlg.filename() {
                        let own = picked
                            .file_name()
                            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("crepuscolo"));
                        if !own && !picked.join(EXE).exists() {
                            picked.push("crepuscolo");
                        }
                        let upd = picked.join(EXE).exists();
                        let (ht, hs, gl) = header_copy(&picked, upd);
                        title_lbl.set_text(&ht);
                        sub_lbl.set_text(&hs);
                        install_btn.set_label(gl);
                        folder_entry.set_text(&picked.display().to_string());
                        *dir_state.borrow_mut() = picked;
                    }
                }
                dlg.close();
            });
        }
        {
            let win_c = window.clone();
            cancel_btn.connect_clicked(move |_| win_c.close());
        }
        {
            let win_c = window.clone();
            close_btn.connect_clicked(move |_| win_c.close());
        }
        {
            let win_c = window.clone();
            let dir_state = dir_state.clone();
            launch_btn.connect_clicked(move |_| {
                let d = dir_state.borrow().clone();
                let _ = std::process::Command::new(d.join(EXE)).current_dir(&d).spawn();
                win_c.close();
            });
        }
        {
            let active_job = active_job.clone();
            let prog_cancel_c = prog_cancel.clone();
            prog_cancel.connect_clicked(move |_| {
                if let Some(job) = active_job.borrow().as_ref() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
                prog_cancel_c.set_sensitive(false);
            });
        }
        {
            let dir_state = dir_state.clone();
            let desktop_state = desktop_state.clone();
            let active_job = active_job.clone();
            let stack = stack.clone();
            let title_lbl = title_lbl.clone();
            let sub_lbl = sub_lbl.clone();
            let prog_status = prog_status.clone();
            let prog_bar = prog_bar.clone();
            let done_note = done_note.clone();
            let launch_btn = launch_btn.clone();
            let exit_code = exit_code.clone();

            install_btn.connect_clicked(move |_| {
                let dir = dir_state.borrow().clone();
                let desktop = *desktop_state.borrow();
                let updating = dir.join(EXE).exists();
                let job = Arc::new(Job::default());
                *active_job.borrow_mut() = Some(job.clone());

                let busy_title = if updating {
                    format!("Updating {APP}…")
                } else {
                    format!("Installing {APP}…")
                };
                title_lbl.set_text(&busy_title);
                sub_lbl.set_text(&format!("Extracting files to {}", dir.display()));
                prog_status.set_text("Unpacking Crepuscolo client and icons…");
                prog_bar.set_fraction(0.0);
                stack.set_visible_child_name("progress");

                let worker = job.clone();
                let dir_w = dir.clone();
                std::thread::spawn(move || {
                    let res = install(&dir_w, desktop, true, &worker);
                    *worker.result.lock().unwrap() = Some(res);
                });

                let stack_t = stack.clone();
                let title_t = title_lbl.clone();
                let sub_t = sub_lbl.clone();
                let prog_bar_t = prog_bar.clone();
                let done_note_t = done_note.clone();
                let launch_t = launch_btn.clone();
                let exit_t = exit_code.clone();
                let dir_t = dir.clone();

                gtk::glib::timeout_add_local(Duration::from_millis(30), move || {
                    let p = job.progress.load(Ordering::Relaxed);
                    prog_bar_t.set_fraction((p as f64 / 1000.0).clamp(0.0, 1.0));
                    prog_bar_t.set_text(Some(&format!("{}%", p / 10)));
                    let res = job.result.lock().unwrap().take();
                    let Some(res) = res else {
                        return gtk::glib::ControlFlow::Continue;
                    };
                    match res {
                        Ok(()) => {
                            title_t.set_text(&format!("{APP} {VERSION} is installed"));
                            sub_t.set_text(if desktop {
                                "You'll find it in your Applications menu and on your desktop."
                            } else {
                                "You'll find it in your Applications menu (or run `crepuscolo`)."
                            });
                            done_note_t.set_text(&format!(
                                "Installed to {}\nRun `{}` anytime to uninstall.",
                                dir_t.display(),
                                dir_t.join(UNINSTALLER).display()
                            ));
                            launch_t.set_visible(offer_launch);
                            stack_t.set_visible_child_name("done");
                        }
                        Err(Failure::Cancelled) => {
                            title_t.set_text(&format!("{APP} wasn't installed"));
                            sub_t.set_text("Setup was cancelled.");
                            done_note_t.set_text(if updating {
                                "The installed version is unchanged."
                            } else {
                                "Nothing was installed."
                            });
                            launch_t.set_visible(false);
                            stack_t.set_visible_child_name("done");
                        }
                        Err(Failure::Error(err)) => {
                            *exit_t.borrow_mut() = 1;
                            title_t.set_text(&format!("{APP} couldn't be installed"));
                            sub_t.set_text("An error occurred during installation.");
                            done_note_t.set_text(&err);
                            launch_t.set_visible(false);
                            stack_t.set_visible_child_name("done");
                        }
                    }
                    gtk::glib::ControlFlow::Break
                });
            });
        }

        {
            let active_job = active_job.clone();
            window.connect_delete_event(move |_, _| {
                if let Some(job) = active_job.borrow().as_ref() {
                    job.cancel.store(true, Ordering::Relaxed);
                }
                gtk::glib::Propagation::Proceed
            });
        }
        window.connect_destroy(|_| {
            gtk::main_quit();
        });
        window.show_all();
        gtk::main();

        let code = *exit_code.borrow();
        code
    }

    fn run_cli(dir: PathBuf, desktop: bool, _offer_launch: bool) -> i32 {
        let job = Job::default();
        match install(&dir, desktop, true, &job) {
            Ok(()) => {
                println!("{APP} {VERSION} installed to {}", dir.display());
                println!("Find it in your Applications menu, or run: {}", dir.join(EXE).display());
                0
            }
            Err(Failure::Cancelled) => {
                eprintln!("Setup cancelled.");
                1
            }
            Err(Failure::Error(e)) => {
                eprintln!("Error installing {APP}: {e}");
                1
            }
        }
    }

    pub fn main() {
        let opts = Options::from_args();
        if opts.help {
            println!("{APP} Setup {VERSION} (Linux x86_64)");
            println!("Usage: CrepuscoloSetup-{VERSION}-linux-x86_64 [OPTIONS]");
            println!();
            println!("Options:");
            println!("  --silent, -s       Install without opening the graphical wizard");
            println!("  --dir <PATH>       Install into a custom directory (default: ~/.local/share/crepuscolo)");
            println!("  --no-desktop       Do not create a Desktop shortcut");
            println!("  --no-launch        Do not offer to start {APP} after installing");
            println!("  -h, --help         Show this help message");
            return;
        }
        let installed = registered_dir().filter(|d| d.join(EXE).exists());
        let Some(dir) = opts.dir.clone().or(installed).or_else(default_dir) else {
            eprintln!("Couldn't determine your Linux home directory ($HOME).");
            std::process::exit(1);
        };
        let updating = dir.join(EXE).exists();
        let desktop = !opts.no_desktop && (!updating || desktop_shortcut().is_some_and(|l| l.exists()));

        if opts.silent || !has_gui_display() {
            let code = run_cli(dir, desktop, !opts.no_launch);
            std::process::exit(code);
        }

        let code = run_gui(dir, desktop, !opts.no_launch);
        std::process::exit(code);
    }
}

#[cfg(all(target_os = "linux", has_payload))]
fn main() {
    linux_setup::main();
}

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {
    eprintln!("Crepuscolo's installer supports Linux and Windows.");
}

#[cfg(all(windows, not(has_payload)))]
fn main() {
    rustcord_setup::error("This installer has no Crepuscolo inside it", "Build it with build-installer.cmd, which builds Crepuscolo and the uninstaller first and packs them into the installer.");
    std::process::exit(2);
}

#[cfg(all(windows, has_payload))]
mod windows_setup {
    use rustcord_setup::*;
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    /// The programs to install, gzip-compressed by crepuscolo-pack.
    const CREPUSCOLO_GZ: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/crepuscolo.exe.gz"));
    const UNINSTALL_GZ: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/release/crepuscolo-uninstall.exe.gz"));

    /// How large a .gz file's contents are (its last four bytes say).
    fn unpacked_len(gz: &[u8]) -> u64 {
        gz.last_chunk::<4>().map_or(0, |b| u32::from_le_bytes(*b) as u64)
    }

    enum Failure {
        Cancelled,
        Error(String),
    }

    /// An install in progress, shared between the thread doing it and the window.
    #[derive(Default)]
    struct Job {
        /// 0 to 1000.
        progress: AtomicU32,
        cancel: AtomicBool,
        result: Mutex<Option<Result<(), Failure>>>,
    }

    /// Unpack `gz` to `path`, moving the job's progress from `from` to `to`.
    /// The file is written next to `path` first and swapped in when complete,
    /// so a failure leaves the installed one as it was. A file that is in use
    /// (Crepuscolo is running) can't be replaced but can be renamed: it is moved
    /// aside as `.old` and cleaned up by a later install.
    fn unpack(gz: &[u8], path: &Path, job: &Job, (from, to): (u32, u32), cancellable: bool) -> Result<(), Failure> {
        let failed = |e: std::io::Error| Failure::Error(format!("Couldn't write {}: {e}", path.display()));
        let new = path.with_extension("new");
        let write = || -> Result<(), Failure> {
            let total = unpacked_len(gz).max(1);
            let mut source = flate2::read::GzDecoder::new(gz);
            let mut file = std::fs::File::create(&new).map_err(failed)?;
            let mut buf = vec![0u8; 256 * 1024];
            let mut done = 0u64;
            loop {
                if cancellable && job.cancel.load(Ordering::Relaxed) {
                    return Err(Failure::Cancelled);
                }
                // (A damaged installer shows up here: gzip carries a checksum.)
                let n = source.read(&mut buf).map_err(|e| Failure::Error(format!("This installer is damaged ({e}). Download it again.")))?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n]).map_err(failed)?;
                done += n as u64;
                job.progress.store(from + ((to - from) as u64 * done.min(total) / total) as u32, Ordering::Relaxed);
            }
            file.flush().map_err(failed)
        };
        let swap = || -> std::io::Result<()> {
            let old = path.with_extension("old");
            let _ = std::fs::remove_file(&old);
            if path.exists() && std::fs::remove_file(path).is_err() {
                std::fs::rename(path, &old)?;
            }
            std::fs::rename(&new, path)
        };
        let result = write().and_then(|()| swap().map_err(failed));
        if result.is_err() {
            let _ = std::fs::remove_file(&new);
        }
        result
    }

    fn install(dir: &Path, desktop: bool, close_app: bool, job: &Job) -> Result<(), Failure> {
        let updating = dir.join(EXE).exists();
        let result = (|| {
            std::fs::create_dir_all(dir).map_err(|e| Failure::Error(format!("Couldn't create {}: {e}", dir.display())))?;
            if close_app {
                // (If it won't close, its file is moved aside instead.)
                close_running(dir);
            }
            let exe = dir.join(EXE);
            unpack(CREPUSCOLO_GZ, &exe, job, (0, 950), true)?;
            unpack(UNINSTALL_GZ, &dir.join(UNINSTALLER), job, (950, 980), false)?;

            let start = start_menu_link().ok_or(Failure::Error("Couldn't find the Start menu folder.".into()))?;
            create_shortcut(&start, &exe).map_err(|e| Failure::Error(format!("Couldn't create the Start menu shortcut: {e}")))?;
            if desktop {
                // An extra, not part of the install: a desktop that can't be
                // written to (Controlled Folder Access blocks unsigned
                // programs) mustn't undo the rest.
                if let Some(link) = desktop_link() {
                    let _ = create_shortcut(&link, &exe);
                }
            }
            let size_kb = ((unpacked_len(CREPUSCOLO_GZ) + unpacked_len(UNINSTALL_GZ)) / 1024) as u32;
            register_uninstaller(dir, size_kb).map_err(|e| Failure::Error(format!("Couldn't add Crepuscolo to Installed apps: {e}")))?;
            refresh_icons();
            job.progress.store(1000, Ordering::Relaxed);
            Ok(())
        })();
        if result.is_err() && !updating {
            // A first install that didn't finish leaves nothing behind (the
            // folder itself only if it holds nothing else).
            for name in [EXE, UNINSTALLER] {
                let _ = std::fs::remove_file(dir.join(name));
            }
            if let Some(link) = start_menu_link() {
                let _ = std::fs::remove_file(link);
            }
            let _ = std::fs::remove_dir(dir);
        }
        result
    }

    const INSTALL: i32 = 100;
    const BROWSE: i32 = 101;
    const FINISH: i32 = 102;
    const CLOSE: i32 = 103;
    const LAUNCH: i32 = 104;

    enum Stage {
        Asking,
        Installing(Arc<Job>),
        Done,
        Failed,
    }

    struct Wizard {
        dir: PathBuf,
        updating: bool,
        desktop: bool,
        /// Offer to start Crepuscolo at the end.
        offer_launch: bool,
        stage: Stage,
    }

    impl Wizard {
        fn asking(&self) -> Page {
            let mb = (unpacked_len(CREPUSCOLO_GZ) + unpacked_len(UNINSTALL_GZ)).div_ceil(1024 * 1024);
            let folder = format!("Folder: {}", self.dir.display());
            let (heading, text, go) = if self.updating {
                let running = if running_from(&self.dir).is_empty() { "" } else { "

Crepuscolo is open: it is closed first." };
                let kept = "Your settings and login are kept.";
                // What is there now decides what this is: an update, the same
                // version again, or (worth a warning) a step back.
                let (heading, about, go) = match installed_version(&self.dir) {
                    Some(old) if older(&old, VERSION) => (format!("Update {APP} to version {VERSION}"), format!("Version {old} is installed here. {kept}"), "Update"),
                    Some(old) if older(VERSION, &old) => {
                        (format!("Go back to {APP} {VERSION}?"), format!("A newer version, {old}, is installed here. This setup replaces it with the older {VERSION}. {kept}"), "Replace")
                    }
                    Some(_) => (format!("Reinstall {APP} {VERSION}"), format!("This version is already installed here; its files are replaced. {kept}"), "Reinstall"),
                    None => (format!("Update {APP} to version {VERSION}"), format!("{APP} is already installed here. {kept}"), "Update"),
                };
                (heading, format!("{about}

{folder}{running}"), go)
            } else {
                (
                    format!("Install {APP} {VERSION}"),
                    format!("{APP} is installed for your Windows account only, so no administrator rights are needed. It takes {mb} MB.\n\n{folder}"),
                    "Install",
                )
            };
            Page::new(Icon::App, heading, text).button(INSTALL, go).button(BROWSE, "Change folder…").button(CANCEL, "Cancel").checkbox("Add a desktop shortcut", self.desktop)
        }

        fn finished(&self) -> Page {
            let heading = format!("{APP} {VERSION} is installed");
            let text = if self.desktop { "You'll find it in the Start menu and on your desktop." } else { "You'll find it in the Start menu." };
            let page = Page::new(Icon::App, heading, text);
            if self.offer_launch { page.button(LAUNCH, &format!("Start {APP}")).button(FINISH, "Close") } else { page.button(FINISH, "Finish") }
        }
    }

    impl Handler for Wizard {
        fn clicked(&mut self, ui: &Ui, button: i32) -> bool {
            match (&self.stage, button) {
                (Stage::Asking, INSTALL) => {
                    let job = Arc::new(Job::default());
                    let (dir, desktop, worker) = (self.dir.clone(), self.desktop, job.clone());
                    std::thread::spawn(move || {
                        init_com();
                        let result = install(&dir, desktop, true, &worker);
                        *worker.result.lock().unwrap() = Some(result);
                    });
                    self.stage = Stage::Installing(job);
                    let heading = if self.updating { format!("Updating {APP}…") } else { format!("Installing {APP}…") };
                    ui.navigate(Page::new(Icon::App, heading, format!("Copying files to {}", self.dir.display())).progress().button(CANCEL, "Cancel"));
                    false
                }
                (Stage::Asking, BROWSE) => {
                    if let Some(mut picked) = pick_folder(ui.hwnd(), &self.dir) {
                        // Crepuscolo gets a folder of its own, not a place among
                        // other files (unless that is where it already is).
                        let own = picked.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(APP));
                        if !own && !picked.join(EXE).exists() {
                            picked.push(APP);
                        }
                        self.dir = picked;
                        self.updating = self.dir.join(EXE).exists();
                        ui.navigate(self.asking());
                    }
                    false
                }
                (Stage::Installing(job), CANCEL) => {
                    // The install thread stops at its next step; `tick` sees the result.
                    job.cancel.store(true, Ordering::Relaxed);
                    ui.enable(CANCEL, false);
                    false
                }
                _ => true,
            }
        }

        fn checkbox(&mut self, ticked: bool) {
            if matches!(self.stage, Stage::Asking) {
                self.desktop = ticked;
            }
        }

        fn tick(&mut self, ui: &Ui) {
            let Stage::Installing(job) = &self.stage else { return };
            ui.set_progress(job.progress.load(Ordering::Relaxed));
            let Some(result) = job.result.lock().unwrap().take() else { return };
            let not_done = if self.updating { format!("{APP} wasn't updated") } else { format!("{APP} wasn't installed") };
            match result {
                Ok(()) => {
                    self.stage = Stage::Done;
                    ui.navigate(self.finished());
                }
                Err(Failure::Cancelled) => {
                    self.stage = Stage::Failed;
                    let text = if self.updating { "Setup was cancelled. The installed version is unchanged." } else { "Setup was cancelled. Nothing was installed." };
                    ui.navigate(Page::new(Icon::Info, not_done, text).button(CLOSE, "Close"));
                }
                Err(Failure::Error(e)) => {
                    self.stage = Stage::Failed;
                    ui.navigate(Page::new(Icon::Error, not_done, e).button(CLOSE, "Close"));
                }
            }
        }
    }

    pub fn main() {
        system_dlls_only();
        let opts = Options::from_args();
        init_com();
        // Where it goes: where the script says, else where it already is, else the usual place.
        let installed = registered_dir().filter(|d| d.join(EXE).exists());
        let Some(dir) = opts.dir.clone().or(installed).or_else(default_dir) else {
            if !opts.silent {
                error(&format!("{APP} can't be installed"), "Couldn't find your local Programs folder.");
            }
            std::process::exit(1);
        };
        let updating = dir.join(EXE).exists();
        // An update doesn't bring back a desktop shortcut that was deleted.
        let desktop = !opts.no_desktop && (!updating || desktop_link().is_some_and(|l| l.exists()));
        if opts.silent {
            let installed = install(&dir, desktop, false, &Job::default());
            std::process::exit(if installed.is_ok() { 0 } else { 1 });
        }
        let mut wizard = Wizard { dir, updating, desktop, offer_launch: !opts.no_launch, stage: Stage::Asking };
        let first = wizard.asking();
        let (button, _) = run(first, &mut wizard);
        match wizard.stage {
            Stage::Done => {
                if button == LAUNCH {
                    let _ = std::process::Command::new(wizard.dir.join(EXE)).current_dir(&wizard.dir).spawn();
                }
            }
            Stage::Failed => std::process::exit(1),
            _ => {}
        }
    }
}

#[cfg(all(windows, has_payload))]
fn main() {
    windows_setup::main();
}
