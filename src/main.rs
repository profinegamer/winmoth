//! WinMoth — Windows games and apps on Arch Linux, no VM.
//!
//! WinMoth manages Wine/Proton prefixes ("bottles") with gaming
//! defaults: DXVK + VKD3D-Proton, esync/fsync, GameMode, MangoHud.
//! Storage is dynamic — a bottle is a plain folder that grows as
//! you install into it. Performance comes from Proton/Wine itself;
//! WinMoth is the clean setup and library layer on top.
//!
//! Usage:
//!   winmoth                          open the app
//!   winmoth doctor                   check this PC, show fix commands
//!   winmoth catalog                  list one-click apps
//!   winmoth install <id> [--installer <file>]
//!   winmoth new <name>               create a bottle
//!   winmoth list                     bottles + disk usage
//!   winmoth run <bottle> <exe> [-- args...]
//!   winmoth add <bottle> <exe> [name]
//!   winmoth cleanup <bottle>         clear temp + shader caches
//!   winmoth archive <bottle>         back up a bottle to .tar.zst
//!   winmoth remove <bottle>          delete a bottle and its files

mod catalog;
mod core;
mod gui;

use core::*;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = match args.get(1).map(|s| s.as_str()) {
        None => {
            gui::run_gui();
            0
        }
        Some("doctor") => cmd_doctor(),
        Some("catalog") => cmd_catalog(),
        Some("install") => cmd_install(&args[2..]),
        Some("new") => cmd_new(&args[2..]),
        Some("list") => cmd_list(),
        Some("run") => cmd_run(&args[2..]),
        Some("add") => cmd_add(&args[2..]),
        Some("cleanup") => cmd_cleanup(&args[2..]),
        Some("archive") => cmd_archive(&args[2..]),
        Some("remove") => cmd_remove(&args[2..]),
        Some("--version") | Some("-V") => {
            println!("winmoth {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("-h") | Some("--help") | Some("help") => {
            print_help();
            0
        }
        Some(other) => {
            eprintln!("unknown command '{other}' — try: winmoth --help");
            2
        }
    };
    std::process::exit(code);
}

fn print_help() {
    println!(
        "WinMoth — Windows games on Arch, no VM\n\n  winmoth                          open the app\n  winmoth doctor                   check this PC, show fix commands\n  winmoth catalog                  list one-click apps\n  winmoth install <id> [--installer <file>]\n  winmoth new <name>               create a bottle\n  winmoth list                     bottles + disk usage\n  winmoth run <bottle> <exe> [-- args...]\n  winmoth add <bottle> <exe> [name]\n  winmoth cleanup <bottle>         clear temp + shader caches\n  winmoth archive <bottle>         back up a bottle to .tar.zst\n  winmoth remove <bottle>          delete a bottle and its files"
    );
}

fn cmd_doctor() -> i32 {
    let sys = detect_system();
    let paths = Paths::detect();
    println!(
        "WinMoth doctor — {} ({})",
        if sys.distro_name.is_empty() { "unknown distro" } else { &sys.distro_name },
        sys.distro_id
    );
    println!("Bottles live in {}", paths.prefixes_dir().display());
    println!();
    let mut all_ok = true;
    for check in doctor(&sys) {
        println!("{} {}", if check.ok { "✅" } else { "⚠️ " }, check.label);
        println!("   {}", check.detail);
        if let Some(fix) = &check.fix_command {
            all_ok = false;
            for line in fix.lines() {
                println!("   $ {line}");
            }
        }
    }
    println!();
    if all_ok {
        println!("All good — this PC is ready for Windows games through Proton/Wine.");
    } else {
        println!("Run the commands above for anything marked ⚠️, then re-run: winmoth doctor");
    }
    0
}

fn cmd_catalog() -> i32 {
    for e in catalog::catalog() {
        let how = if e.installer_url.is_some() { "one-click" } else { "manual installer" };
        println!("{:<10} {:<24} [{}]", e.id, e.name, how);
        println!("           {}", e.blurb);
    }
    println!("\nInstall with: winmoth install <id>");
    0
}

fn cmd_install(args: &[String]) -> i32 {
    let Some(id) = args.first() else {
        eprintln!("usage: winmoth install <id> [--installer <file>]  (see: winmoth catalog)");
        return 2;
    };
    let Some(entry) = catalog::find(id) else {
        eprintln!("unknown catalog id '{id}' — see: winmoth catalog");
        return 2;
    };
    let mut local: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--installer" {
            local = args.get(i + 1).map(PathBuf::from);
            i += 1;
        }
        i += 1;
    }
    let paths = Paths::detect();
    let sys = detect_system();
    match install_catalog_app(&paths, &sys, &entry, local.as_deref(), &|msg| println!("{msg}")) {
        Ok(prefix) => {
            println!("Bottle: {} ({})", prefix.meta.name, prefix.dir.display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn cmd_new(args: &[String]) -> i32 {
    if args.is_empty() {
        eprintln!("usage: winmoth new <name>");
        return 2;
    }
    let name = args.join(" ");
    let paths = Paths::detect();
    match create_prefix(&paths, &name) {
        Ok(p) => {
            println!("Created bottle \"{}\" at {}", p.meta.name, p.dir.display());
            println!("Gaming defaults on: DXVK, VKD3D, esync, fsync, GameMode.");
            println!("Add a game: winmoth add {} /path/to/game.exe", p.meta.slug);
            0
        }
        Err(e) => {
            eprintln!("couldn't create bottle: {e}");
            1
        }
    }
}

fn cmd_list() -> i32 {
    let paths = Paths::detect();
    let prefixes = list_prefixes(&paths);
    if prefixes.is_empty() {
        println!("No bottles yet. Try: winmoth install steam   or   winmoth new \"My Games\"");
        return 0;
    }
    let mut total = 0u64;
    for p in &prefixes {
        let size = p.size_bytes();
        total += size;
        println!(
            "{:<24} {:>10}  {} app(s)  [{}]",
            p.meta.slug,
            human_bytes(size),
            p.meta.apps.len(),
            p.meta.runner.label()
        );
        for app in &p.meta.apps {
            println!("    ▶ {}", app.name);
        }
    }
    println!("\nTotal: {} across {} bottle(s) — dynamic storage, no fixed-size images.", human_bytes(total), prefixes.len());
    0
}

fn find_bottle(paths: &Paths, slug: &str) -> Option<Prefix> {
    load_prefix(paths, slug).or_else(|| {
        list_prefixes(paths).into_iter().find(|p| p.meta.name.eq_ignore_ascii_case(slug))
    })
}

fn cmd_run(args: &[String]) -> i32 {
    let (Some(slug), Some(exe)) = (args.first(), args.get(1)) else {
        eprintln!("usage: winmoth run <bottle> <exe> [-- args...]");
        return 2;
    };
    let paths = Paths::detect();
    let Some(prefix) = find_bottle(&paths, slug) else {
        eprintln!("no bottle '{slug}' — see: winmoth list");
        return 1;
    };
    // exe may be an app name in the bottle, a drive_c-relative path,
    // or an absolute path.
    let (exe_path, mut extra) = if let Some(app) = prefix
        .meta
        .apps
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(exe) || slugify(&a.name) == slugify(exe))
    {
        (prefix.resolve_exe(&app.exe), split_args(&app.args))
    } else {
        (prefix.resolve_exe(exe), Vec::new())
    };
    let rest = &args[2..];
    let rest: Vec<String> = if rest.first().map(|s| s.as_str()) == Some("--") {
        rest[1..].to_vec()
    } else {
        rest.to_vec()
    };
    extra.extend(rest);

    let sys = detect_system();
    match build_launch(&prefix, &sys, &exe_path, &extra) {
        Ok(cmd) => {
            println!("{} {}", cmd.program, cmd.args.join(" "));
            match run_launch_blocking(&cmd) {
                Ok(true) => 0,
                Ok(false) => 1,
                Err(e) => {
                    eprintln!("launch failed: {e}");
                    1
                }
            }
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn cmd_add(args: &[String]) -> i32 {
    let (Some(slug), Some(exe)) = (args.first(), args.get(1)) else {
        eprintln!("usage: winmoth add <bottle> <exe> [name]");
        return 2;
    };
    let paths = Paths::detect();
    let Some(mut prefix) = find_bottle(&paths, slug) else {
        eprintln!("no bottle '{slug}' — see: winmoth list");
        return 1;
    };
    let name = if args.len() > 2 {
        args[2..].join(" ")
    } else {
        Path::new(exe)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Game".into())
    };
    prefix.meta.apps.push(AppEntry {
        name: name.clone(),
        exe: exe.clone(),
        args: String::new(),
        catalog_id: None,
    });
    match prefix.save() {
        Ok(()) => {
            println!("Added \"{name}\" to bottle \"{}\". Play it from the Library tab or: winmoth run {} \"{}\"", prefix.meta.name, prefix.meta.slug, name);
            0
        }
        Err(e) => {
            eprintln!("couldn't save: {e}");
            1
        }
    }
}

fn cmd_cleanup(args: &[String]) -> i32 {
    let Some(slug) = args.first() else {
        eprintln!("usage: winmoth cleanup <bottle>");
        return 2;
    };
    let paths = Paths::detect();
    let Some(prefix) = find_bottle(&paths, slug) else {
        eprintln!("no bottle '{slug}' — see: winmoth list");
        return 1;
    };
    let freed = cleanup_prefix(&prefix);
    println!("Cleaned {} of temp files and shader caches from \"{}\".", human_bytes(freed), prefix.meta.name);
    0
}

fn cmd_archive(args: &[String]) -> i32 {
    let Some(slug) = args.first() else {
        eprintln!("usage: winmoth archive <bottle>");
        return 2;
    };
    let paths = Paths::detect();
    let Some(prefix) = find_bottle(&paths, slug) else {
        eprintln!("no bottle '{slug}' — see: winmoth list");
        return 1;
    };
    match archive_prefix(&paths, &prefix) {
        Ok(path) => {
            println!("Archived \"{}\" to {}", prefix.meta.name, path.display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn cmd_remove(args: &[String]) -> i32 {
    let Some(slug) = args.first() else {
        eprintln!("usage: winmoth remove <bottle>");
        return 2;
    };
    let paths = Paths::detect();
    let Some(prefix) = find_bottle(&paths, slug) else {
        eprintln!("no bottle '{slug}' — see: winmoth list");
        return 1;
    };
    let size = human_bytes(prefix.size_bytes());
    match delete_prefix(&prefix) {
        Ok(()) => {
            println!("Deleted bottle \"{}\" and freed {size}.", prefix.meta.name);
            0
        }
        Err(e) => {
            eprintln!("delete failed: {e}");
            1
        }
    }
}
