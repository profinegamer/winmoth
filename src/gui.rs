//! WinMoth GUI: first-run setup wizard, library, bottles, catalog
//! and doctor. Plain language, few steps, no silent sudo — fix
//! commands are shown for the user to run themselves.

use crate::catalog::{catalog, CatalogEntry};
use crate::core::*;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

const ACCENT: egui::Color32 = egui::Color32::from_rgb(232, 176, 75); // moth amber
const BG: egui::Color32 = egui::Color32::from_rgb(24, 22, 30);
const CARD: egui::Color32 = egui::Color32::from_rgb(36, 33, 46);
const MUTED: egui::Color32 = egui::Color32::from_rgb(165, 160, 180);

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Library,
    Bottles,
    Catalog,
    Doctor,
}

pub struct WinMothApp {
    paths: Paths,
    config: Config,
    sys: SystemInfo,
    prefixes: Vec<Prefix>,
    tab: Tab,
    wizard_step: usize,
    selected_bottle: Option<String>,
    status: String,
    job_rx: Option<Receiver<String>>,
    job_running: bool,
    new_bottle_name: String,
    add_exe_path: String,
    add_exe_name: String,
    confirm_delete: Option<String>,
    sizes: std::collections::HashMap<String, u64>,
}

impl WinMothApp {
    fn new() -> Self {
        let paths = Paths::detect();
        let _ = paths.ensure();
        let config = Config::load(&paths);
        let sys = detect_system();
        let prefixes = list_prefixes(&paths);
        let selected_bottle = config
            .last_bottle
            .clone()
            .filter(|s| prefixes.iter().any(|p| &p.meta.slug == s))
            .or_else(|| prefixes.first().map(|p| p.meta.slug.clone()));
        let mut app = WinMothApp {
            paths,
            config,
            sys,
            prefixes,
            tab: Tab::Library,
            wizard_step: 0,
            selected_bottle,
            status: String::new(),
            job_rx: None,
            job_running: false,
            new_bottle_name: String::new(),
            add_exe_path: String::new(),
            add_exe_name: String::new(),
            confirm_delete: None,
            sizes: Default::default(),
        };
        app.refresh_sizes();
        app
    }

    fn refresh(&mut self) {
        self.prefixes = list_prefixes(&self.paths);
        self.refresh_sizes();
    }

    fn refresh_sizes(&mut self) {
        self.sizes = self.prefixes.iter().map(|p| (p.meta.slug.clone(), p.size_bytes())).collect();
    }

    fn total_size(&self) -> u64 {
        self.sizes.values().sum()
    }

    fn launch_app(&mut self, prefix: &Prefix, app: &AppEntry) {
        let exe = prefix.resolve_exe(&app.exe);
        if !exe.exists() {
            self.status = format!(
                "Can't find {} — if the app installed somewhere else, fix its exe path in the Bottles tab.",
                exe.display()
            );
            return;
        }
        let args = split_args(&app.args);
        match build_launch(prefix, &self.sys, &exe, &args) {
            Ok(cmd) => {
                let log = self.paths.cache_dir.join("logs").join(format!("{}-{}.log", prefix.meta.slug, slugify(&app.name)));
                match spawn_launch(&cmd, Some(&log)) {
                    Ok(_) => self.status = format!("Launching {}… (log: {})", app.name, log.display()),
                    Err(e) => self.status = format!("Launch failed: {e}"),
                }
            }
            Err(e) => self.status = e,
        }
    }

    fn start_catalog_install(&mut self, entry: CatalogEntry, local: Option<PathBuf>) {
        if self.job_running {
            self.status = "Another install is already running — let it finish first.".into();
            return;
        }
        let (tx, rx) = channel::<String>();
        self.job_rx = Some(rx);
        self.job_running = true;
        self.status = format!("Setting up {}…", entry.name);
        let paths = self.paths.clone();
        let sys = self.sys.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let progress = move |msg: &str| {
                let _ = tx2.send(msg.to_string());
            };
            match install_catalog_app(&paths, &sys, &entry, local.as_deref(), &progress) {
                Ok(_) => {
                    let _ = tx.send("__DONE__".into());
                }
                Err(e) => {
                    let _ = tx.send(format!("Install failed: {e}"));
                    let _ = tx.send("__DONE__".into());
                }
            }
        });
    }

    fn poll_job(&mut self, ctx: &egui::Context) {
        let mut done = false;
        if let Some(rx) = &self.job_rx {
            while let Ok(msg) = rx.try_recv() {
                if msg == "__DONE__" {
                    done = true;
                } else {
                    self.status = msg;
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        if done {
            self.job_running = false;
            self.job_rx = None;
            self.refresh();
        }
    }
}

pub fn run_gui() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WinMoth — Windows games on Arch")
            .with_inner_size([1060.0, 720.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "WinMoth",
        options,
        Box::new(|cc| {
            let mut style = (*cc.egui_ctx.style()).clone();
            style.visuals = egui::Visuals::dark();
            style.visuals.panel_fill = BG;
            style.visuals.window_fill = BG;
            style.visuals.extreme_bg_color = CARD;
            style.visuals.selection.bg_fill = ACCENT;
            style.visuals.hyperlink_color = ACCENT;
            cc.egui_ctx.set_style(style);
            Ok(Box::new(WinMothApp::new()))
        }),
    );
}

impl eframe::App for WinMothApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_job(ctx);

        // Drag & drop an .exe anywhere: add it to the selected bottle.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect()
        });
        for path in dropped {
            if path.extension().map(|e| e.eq_ignore_ascii_case("exe")).unwrap_or(false) {
                self.add_exe_path = path.to_string_lossy().into_owned();
                if self.add_exe_name.is_empty() {
                    self.add_exe_name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                }
                self.tab = Tab::Bottles;
                self.status = "Dropped .exe ready — pick a bottle and click \"Add to library\".".into();
            }
        }

        if !self.config.setup_done {
            self.wizard(ctx);
            return;
        }

        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("WinMoth").color(ACCENT));
                ui.separator();
                for (tab, label) in [
                    (Tab::Library, "Library"),
                    (Tab::Bottles, "Bottles"),
                    (Tab::Catalog, "Catalog"),
                    (Tab::Doctor, "Doctor"),
                ] {
                    if ui.selectable_label(self.tab == tab, label).clicked() {
                        self.tab = tab;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} bottle(s) · {} total",
                            self.prefixes.len(),
                            human_bytes(self.total_size())
                        ))
                        .color(MUTED),
                    );
                });
            });
        });

        if !self.status.is_empty() {
            egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.job_running {
                        ui.spinner();
                    }
                    ui.label(&self.status);
                });
            });
        }

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Library => self.library_tab(ui),
            Tab::Bottles => self.bottles_tab(ui),
            Tab::Catalog => self.catalog_tab(ui),
            Tab::Doctor => self.doctor_tab(ui),
        });
    }
}

impl WinMothApp {
    // ------------------------------------------------------------ wizard
    fn wizard(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                ui.heading(egui::RichText::new("Welcome to WinMoth").size(30.0).color(ACCENT));
                ui.label(
                    egui::RichText::new("Windows games and apps on Arch — no virtual machine, near-native speed.")
                        .color(MUTED),
                );
                ui.add_space(18.0);
            });

            let steps = ["How it works", "System check", "Ready"];
            ui.horizontal(|ui| {
                for (i, s) in steps.iter().enumerate() {
                    let label = format!("{}. {}", i + 1, s);
                    if i == self.wizard_step {
                        ui.label(egui::RichText::new(label).color(ACCENT).strong());
                    } else {
                        ui.label(egui::RichText::new(label).color(MUTED));
                    }
                    if i + 1 < steps.len() {
                        ui.label(egui::RichText::new("->").color(MUTED));
                    }
                }
            });
            ui.separator();
            ui.add_space(10.0);

            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| match self.wizard_step {
                0 => {
                    ui.label("WinMoth is not a VM. There's no fake Windows computer eating your RAM and GPU.");
                    ui.add_space(6.0);
                    ui.label("Instead it uses Proton/Wine — the same compatibility layer Steam uses — so games talk almost directly to your real hardware. DirectX is translated to Vulkan by DXVK and VKD3D, which is how you get near-native performance.");
                    ui.add_space(6.0);
                    ui.label("Each app or game lives in its own \"bottle\" (a folder). Bottles grow as games install — no fixed-size disk images, no wasted space. Delete a bottle and you get all its space back.");
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Honest limit: games whose anti-cheat blocks Wine/Proton (some kernel-level anti-cheats) won't run. That's the anti-cheat's choice — no app like this can change it.")
                            .color(MUTED),
                    );
                }
                1 => {
                    ui.label("Here's what WinMoth found on this PC. Anything missing shows the exact command to install it — WinMoth never runs sudo behind your back.");
                    ui.add_space(8.0);
                    for check in doctor(&self.sys) {
                        ui.horizontal(|ui| {
                            ui.label(if check.ok { "[OK]" } else { "[!]" });
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new(&check.label).strong());
                                ui.label(egui::RichText::new(&check.detail).color(MUTED));
                                if let Some(fix) = &check.fix_command {
                                    ui.horizontal(|ui| {
                                        ui.code(fix);
                                        if ui.button("Copy").clicked() {
                                            ui.ctx().copy_text(fix.clone());
                                        }
                                    });
                                }
                            });
                        });
                        ui.add_space(6.0);
                    }
                    if ui.button("Re-check").clicked() {
                        self.sys = detect_system();
                    }
                }
                _ => {
                    ui.label("You're set. WinMoth keeps everything here:");
                    ui.code(self.paths.data_dir.display().to_string());
                    ui.add_space(6.0);
                    ui.label("Good first moves:");
                    ui.label("• Catalog tab -> install Steam (Windows), Epic, Battle.net and friends in one click.");
                    ui.label("• Bottles tab -> make a bottle for a game you already have, then drag its .exe in.");
                    ui.label("• Library tab -> everything you've installed, click to play.");
                    if self.sys.auto_runner().is_none() {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("[!] No runner found yet — install Steam (for Proton) or Wine from the previous step before launching anything.")
                                .color(ACCENT),
                        );
                    }
                }
            });

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if self.wizard_step > 0 && ui.button("Back").clicked() {
                    self.wizard_step -= 1;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.wizard_step < 2 {
                        if ui.button(egui::RichText::new("Next ->").strong()).clicked() {
                            self.wizard_step += 1;
                        }
                    } else if ui.button(egui::RichText::new("Start using WinMoth").strong()).clicked() {
                        self.config.setup_done = true;
                        let _ = self.config.save(&self.paths);
                        let _ = self.paths.ensure();
                        self.tab = Tab::Catalog;
                    }
                });
            });
        });
    }

    // ------------------------------------------------------------ library
    fn library_tab(&mut self, ui: &mut egui::Ui) {
        let mut launch: Option<(Prefix, AppEntry)> = None;
        let any_apps = self.prefixes.iter().any(|p| !p.meta.apps.is_empty());
        if !any_apps {
            ui.vertical_centered(|ui| {
                ui.add_space(60.0);
                ui.heading("Nothing here yet");
                ui.label(egui::RichText::new("Install Steam, Epic, Battle.net and more from the Catalog — or add a game's .exe in the Bottles tab.").color(MUTED));
                ui.add_space(12.0);
                if ui.button(egui::RichText::new("Browse the catalog ->").strong()).clicked() {
                    self.tab = Tab::Catalog;
                }
            });
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for prefix in &self.prefixes {
                    for app in &prefix.meta.apps {
                        let frame = egui::Frame::none()
                            .fill(CARD)
                            .rounding(10.0)
                            .inner_margin(14.0);
                        frame.show(ui, |ui| {
                            ui.set_width(220.0);
                            ui.vertical(|ui| {
                                // Letter tile (exe icon extraction is
                                // not reliable enough to fake).
                                let letter = app.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                                ui.label(egui::RichText::new(letter).size(40.0).color(ACCENT).strong());
                                ui.label(egui::RichText::new(&app.name).strong().size(16.0));
                                ui.label(egui::RichText::new(format!("Bottle: {}", prefix.meta.name)).color(MUTED).small());
                                ui.add_space(6.0);
                                if ui.button(egui::RichText::new("Play").strong()).clicked() {
                                    launch = Some((prefix.clone(), app.clone()));
                                }
                            });
                        });
                    }
                }
            });
        });
        if let Some((prefix, app)) = launch {
            self.launch_app(&prefix, &app);
        }
    }

    // ------------------------------------------------------------ bottles
    fn bottles_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("New bottle:");
            ui.text_edit_singleline(&mut self.new_bottle_name);
            if ui.button("Create").clicked() && !self.new_bottle_name.trim().is_empty() {
                match create_prefix(&self.paths, self.new_bottle_name.trim()) {
                    Ok(p) => {
                        self.selected_bottle = Some(p.meta.slug.clone());
                        self.status = format!("Bottle \"{}\" created with gaming defaults.", p.meta.name);
                        self.new_bottle_name.clear();
                        self.refresh();
                    }
                    Err(e) => self.status = format!("Couldn't create bottle: {e}"),
                }
            }
            ui.label(egui::RichText::new("Bottles grow as you install into them — no fixed size.").color(MUTED).small());
        });
        ui.separator();

        if self.prefixes.is_empty() {
            ui.label("No bottles yet. Create one above, or install something from the Catalog.");
            return;
        }

        let total = self.total_size().max(1);
        let mut select: Option<String> = None;
        egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
            for prefix in &self.prefixes {
                let size = self.sizes.get(&prefix.meta.slug).copied().unwrap_or(0);
                let selected = self.selected_bottle.as_deref() == Some(prefix.meta.slug.as_str());
                ui.horizontal(|ui| {
                    if ui.selectable_label(selected, format!("Bottle: {}", prefix.meta.name)).clicked() {
                        select = Some(prefix.meta.slug.clone());
                    }
                    ui.label(egui::RichText::new(prefix.meta.runner.label()).color(MUTED).small());
                    ui.add(egui::ProgressBar::new(size as f32 / total as f32).desired_width(140.0));
                    ui.label(human_bytes(size));
                });
            }
        });
        if let Some(slug) = select {
            self.selected_bottle = Some(slug.clone());
            self.config.last_bottle = Some(slug);
            let _ = self.config.save(&self.paths);
        }
        ui.separator();

        let Some(idx) = self.prefixes.iter().position(|p| Some(&p.meta.slug) == self.selected_bottle.as_ref()) else {
            ui.label("Pick a bottle above.");
            return;
        };

        // Edit a clone, save on change.
        let mut prefix = self.prefixes[idx].clone();
        let mut changed = false;
        let mut action: Option<&'static str> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(&prefix.meta.name);
            ui.label(egui::RichText::new(prefix.dir.display().to_string()).color(MUTED).small());
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label("Runner:");
                let current = prefix.meta.runner.label();
                egui::ComboBox::from_id_salt("runner")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(prefix.meta.runner == Runner::Auto, "Auto (best available)").clicked() {
                            prefix.meta.runner = Runner::Auto;
                            changed = true;
                        }
                        for p in &self.sys.protons {
                            let r = Runner::Proton { path: p.path.to_string_lossy().into_owned() };
                            if ui.selectable_label(prefix.meta.runner == r, format!("Proton: {}", p.name)).clicked() {
                                prefix.meta.runner = r;
                                changed = true;
                            }
                        }
                        if self.sys.umu.is_some() {
                            let r = Runner::Umu { proton_path: None };
                            if ui.selectable_label(matches!(prefix.meta.runner, Runner::Umu { .. }), "umu-launcher").clicked() {
                                prefix.meta.runner = r;
                                changed = true;
                            }
                        }
                        if self.sys.wine.is_some() && ui.selectable_label(prefix.meta.runner == Runner::Wine, "System Wine").clicked() {
                            prefix.meta.runner = Runner::Wine;
                            changed = true;
                        }
                    });
            });

            ui.add_space(4.0);
            ui.label(egui::RichText::new("Performance").strong());
            ui.horizontal_wrapped(|ui| {
                changed |= ui.checkbox(&mut prefix.meta.dxvk, "DXVK (DX9/10/11 -> Vulkan)").changed();
                changed |= ui.checkbox(&mut prefix.meta.vkd3d, "VKD3D (DX12 -> Vulkan)").changed();
                changed |= ui.checkbox(&mut prefix.meta.esync, "esync").changed();
                changed |= ui.checkbox(&mut prefix.meta.fsync, "fsync").changed();
                changed |= ui.checkbox(&mut prefix.meta.gamemode, "GameMode").changed();
                changed |= ui.checkbox(&mut prefix.meta.mangohud, "MangoHud FPS overlay").changed();
            });

            ui.horizontal(|ui| {
                ui.label("Launch options:");
                if ui.text_edit_singleline(&mut prefix.meta.launch_options).changed() {
                    changed = true;
                }
                ui.label(egui::RichText::new("Steam-style, %command% supported").color(MUTED).small());
            });

            ui.add_space(8.0);
            ui.label(egui::RichText::new("Apps in this bottle").strong());
            let mut remove_app: Option<usize> = None;
            let mut launch: Option<AppEntry> = None;
            for (i, app) in prefix.meta.apps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if ui.button("Play").clicked() {
                        launch = Some(app.clone());
                    }
                    if ui.text_edit_singleline(&mut app.name).changed() {
                        changed = true;
                    }
                    if ui.text_edit_singleline(&mut app.exe).changed() {
                        changed = true;
                    }
                    if ui.button("✕").clicked() {
                        remove_app = Some(i);
                    }
                });
            }
            if let Some(i) = remove_app {
                prefix.meta.apps.remove(i);
                changed = true;
            }
            if let Some(app) = launch {
                // Save first so launch uses current settings.
                let _ = prefix.save();
                self.launch_app(&prefix, &app);
            }

            ui.add_space(6.0);
            ui.label(egui::RichText::new("Add a game/app .exe (or drag & drop it anywhere on this window)").color(MUTED).small());
            ui.horizontal(|ui| {
                ui.label("Name:");
                ui.text_edit_singleline(&mut self.add_exe_name);
                ui.label("Path:");
                ui.text_edit_singleline(&mut self.add_exe_path);
                if ui.button("Add to library").clicked() {
                    if self.add_exe_path.trim().is_empty() {
                        self.status = "Paste the full path to the .exe first.".into();
                    } else {
                        let name = if self.add_exe_name.trim().is_empty() {
                            PathBuf::from(self.add_exe_path.trim())
                                .file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "Game".into())
                        } else {
                            self.add_exe_name.trim().to_string()
                        };
                        prefix.meta.apps.push(AppEntry {
                            name,
                            exe: self.add_exe_path.trim().to_string(),
                            args: String::new(),
                            catalog_id: None,
                        });
                        changed = true;
                        self.add_exe_path.clear();
                        self.add_exe_name.clear();
                        self.status = "Added — find it in the Library tab.".into();
                    }
                }
            });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Clean temp + shader caches").clicked() {
                    action = Some("cleanup");
                }
                if ui.button("Archive bottle (.tar.zst)").clicked() {
                    action = Some("archive");
                }
                if ui.button("Open folder").clicked() {
                    let _ = std::process::Command::new("xdg-open").arg(&prefix.dir).spawn();
                }
                if self.confirm_delete.as_deref() == Some(prefix.meta.slug.as_str()) {
                    if ui.button(egui::RichText::new("[!] Really delete? This frees its disk space.").color(egui::Color32::LIGHT_RED)).clicked() {
                        action = Some("delete");
                    }
                    if ui.button("Keep it").clicked() {
                        self.confirm_delete = None;
                    }
                } else if ui.button("Delete bottle").clicked() {
                    self.confirm_delete = Some(prefix.meta.slug.clone());
                }
            });
        });

        if changed {
            let _ = prefix.save();
            self.prefixes[idx] = prefix.clone();
        }
        match action {
            Some("cleanup") => {
                let freed = cleanup_prefix(&prefix);
                self.status = format!("Cleaned {} of temp files and shader caches.", human_bytes(freed));
                self.refresh_sizes();
            }
            Some("archive") => match archive_prefix(&self.paths, &prefix) {
                Ok(path) => self.status = format!("Archived to {}", path.display()),
                Err(e) => self.status = e,
            },
            Some("delete") => {
                let name = prefix.meta.name.clone();
                match delete_prefix(&prefix) {
                    Ok(()) => {
                        self.status = format!("Bottle \"{name}\" deleted.");
                        self.selected_bottle = None;
                        self.confirm_delete = None;
                        self.refresh();
                    }
                    Err(e) => self.status = format!("Delete failed: {e}"),
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ catalog
    fn catalog_tab(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new("One click: WinMoth makes a tuned bottle, downloads the official installer, and runs it. You just log in when it opens.")
                .color(MUTED),
        );
        ui.add_space(8.0);
        let mut install: Option<CatalogEntry> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in catalog() {
                let installed = self.prefixes.iter().any(|p| {
                    p.meta.apps.iter().any(|a| a.catalog_id.as_deref() == Some(entry.id))
                });
                egui::Frame::none().fill(CARD).rounding(10.0).inner_margin(14.0).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(entry.name).strong().size(17.0));
                            ui.label(entry.blurb);
                            ui.label(egui::RichText::new(entry.note).color(MUTED).small());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if installed {
                                ui.label(egui::RichText::new("[OK] Installed").color(ACCENT));
                            } else if entry.installer_url.is_some() {
                                if ui
                                    .add_enabled(!self.job_running, egui::Button::new(egui::RichText::new("Install").strong()))
                                    .clicked()
                                {
                                    install = Some(entry.clone());
                                }
                            } else {
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new("Needs manual installer").color(ACCENT).small());
                                    ui.hyperlink_to("Get it from the official site", entry.homepage);
                                    ui.label(egui::RichText::new("Then: Bottles -> new bottle -> drag the installer .exe in, or run:").color(MUTED).small());
                                    ui.code(format!("winmoth install {} --installer ~/Downloads/{}", entry.id, entry.installer_filename));
                                });
                            }
                        });
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some(entry) = install {
            self.start_catalog_install(entry, None);
        }
    }

    // ------------------------------------------------------------ doctor
    fn doctor_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("System check");
            if ui.button("Re-check").clicked() {
                self.sys = detect_system();
                self.refresh();
            }
            if ui.button("Run setup wizard again").clicked() {
                self.config.setup_done = false;
                self.wizard_step = 0;
                let _ = self.config.save(&self.paths);
            }
        });
        ui.label(
            egui::RichText::new(format!(
                "{} · {} bottle(s) · {} on disk (dynamic — bottles only use what they've installed)",
                if self.sys.distro_name.is_empty() { "Unknown distro".into() } else { self.sys.distro_name.clone() },
                self.prefixes.len(),
                human_bytes(self.total_size())
            ))
            .color(MUTED),
        );
        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for check in doctor(&self.sys) {
                ui.horizontal(|ui| {
                    ui.label(if check.ok { "[OK]" } else { "[!]" });
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&check.label).strong());
                        ui.label(egui::RichText::new(&check.detail).color(MUTED));
                        if let Some(fix) = &check.fix_command {
                            ui.horizontal(|ui| {
                                ui.code(fix);
                                if ui.button("Copy").clicked() {
                                    ui.ctx().copy_text(fix.clone());
                                }
                            });
                        }
                    });
                });
                ui.add_space(8.0);
            }
            ui.separator();
            ui.label(egui::RichText::new("Where things live").strong());
            ui.label(format!("Bottles: {}", self.paths.prefixes_dir().display()));
            ui.label(format!("Installers cache: {}", self.paths.cache_dir.display()));
            ui.label(format!("Config: {}", self.paths.config_file().display()));
        });
    }
}
