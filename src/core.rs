//! WinMoth core: prefixes ("bottles"), runners (Proton / umu / Wine),
//! system detection, storage accounting and launch-command building.
//!
//! Honest framing: WinMoth is NOT a virtual machine and does not
//! emulate Windows. It manages Wine/Proton prefixes — the same
//! compatibility layer Steam uses — and configures the things that
//! make games run at near-native speed: DXVK (DirectX 9/10/11 →
//! Vulkan), VKD3D-Proton (DirectX 12 → Vulkan), esync/fsync, and
//! optionally GameMode/MangoHud. Performance ultimately comes from
//! Proton/Wine itself; WinMoth's job is clean setup and sane defaults.
//!
//! Storage is dynamic: a prefix is a plain directory that grows as
//! games install into it. There is no fixed-size disk image, nothing
//! to pre-allocate, and deleting a bottle frees exactly what it used.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------- paths

#[derive(Debug, Clone)]
pub struct Paths {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
}

impl Paths {
    pub fn detect() -> Paths {
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/root".into()));
        let data = std::env::var("WINMOTH_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                std::env::var("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| home.join(".local/share"))
                    .join("winmoth")
            });
        let config = std::env::var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home.join(".config"))
            .join("winmoth");
        let cache = std::env::var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home.join(".cache"))
            .join("winmoth");
        Paths { data_dir: data, config_dir: config, cache_dir: cache }
    }

    pub fn prefixes_dir(&self) -> PathBuf {
        self.data_dir.join("prefixes")
    }
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }
    pub fn ensure(&self) -> std::io::Result<()> {
        fs::create_dir_all(self.prefixes_dir())?;
        fs::create_dir_all(&self.config_dir)?;
        fs::create_dir_all(&self.cache_dir)?;
        Ok(())
    }
}

// ---------------------------------------------------------------- config

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub setup_done: bool,
    /// Slug of the bottle to preselect in the GUI.
    #[serde(default)]
    pub last_bottle: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config { setup_done: false, last_bottle: None }
    }
}

impl Config {
    pub fn load(paths: &Paths) -> Config {
        fs::read_to_string(paths.config_file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        fs::create_dir_all(&paths.config_dir)?;
        fs::write(paths.config_file(), serde_json::to_string_pretty(self).unwrap())
    }
}

// ---------------------------------------------------------------- runners

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Runner {
    /// Pick the best available at launch time: newest Proton, else
    /// umu, else system Wine.
    Auto,
    /// A specific Proton build (directory containing `proton`).
    Proton { path: String },
    /// umu-launcher, optionally with a specific Proton build.
    Umu { proton_path: Option<String> },
    /// System Wine (wine64/wine from PATH).
    Wine,
}

impl Default for Runner {
    fn default() -> Self {
        Runner::Auto
    }
}

impl Runner {
    pub fn label(&self) -> String {
        match self {
            Runner::Auto => "Auto (best available)".into(),
            Runner::Proton { path } => format!(
                "Proton: {}",
                Path::new(path).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone())
            ),
            Runner::Umu { .. } => "umu-launcher".into(),
            Runner::Wine => "System Wine".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProtonInstall {
    pub name: String,
    pub path: PathBuf,
    pub steam_root: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct SystemInfo {
    pub distro_id: String,
    pub distro_name: String,
    pub wine: Option<PathBuf>,
    pub umu: Option<PathBuf>,
    pub gamemoderun: Option<PathBuf>,
    pub mangohud: Option<PathBuf>,
    pub curl: Option<PathBuf>,
    pub protons: Vec<ProtonInstall>,
    pub steam_roots: Vec<PathBuf>,
    pub vulkan_icds: Vec<String>,
    pub gpu_names: Vec<String>,
    pub yay: Option<PathBuf>,
    pub pacman: Option<PathBuf>,
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var("PATH").unwrap_or_default();
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let cand = Path::new(dir).join(name);
        if is_executable(&cand) {
            return Some(cand);
        }
    }
    None
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

fn steam_root_candidates(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".steam/root"),
        // Flatpak Steam (what Shy moth runs).
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.steam/steam"),
    ]
}

/// Scan Steam installs for Proton builds: `steamapps/common/Proton*`
/// and `compatibilitytools.d/*` (GE-Proton etc.).
pub fn scan_protons(home: &Path) -> (Vec<PathBuf>, Vec<ProtonInstall>) {
    let mut roots = Vec::new();
    let mut protons = Vec::new();
    for root in steam_root_candidates(home) {
        if !root.is_dir() || roots.contains(&root) {
            continue;
        }
        roots.push(root.clone());
        for sub in ["steamapps/common", "compatibilitytools.d"] {
            let dir = root.join(sub);
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.join("proton").is_file() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if sub == "steamapps/common" && !name.to_lowercase().contains("proton") {
                        continue;
                    }
                    if !protons.iter().any(|x: &ProtonInstall| x.path == p) {
                        protons.push(ProtonInstall { name, path: p, steam_root: root.clone() });
                    }
                }
            }
        }
    }
    // Newest-looking first: GE-Proton and higher version numbers sort
    // well enough lexicographically for a default pick; the user can
    // always choose explicitly.
    protons.sort_by(|a, b| b.name.cmp(&a.name));
    (roots, protons)
}

fn read_os_release() -> (String, String) {
    let text = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let mut id = String::new();
    let mut name = String::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("ID=") {
            id = v.trim_matches('"').to_string();
        }
        if let Some(v) = line.strip_prefix("NAME=") {
            name = v.trim_matches('"').to_string();
        }
    }
    (id, name)
}

fn vulkan_icds() -> Vec<String> {
    let mut out = Vec::new();
    for dir in ["/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d", "/usr/local/share/vulkan/icd.d"] {
        if let Ok(entries) = fs::read_dir(dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.ends_with(".json") && !out.contains(&name) {
                    out.push(name);
                }
            }
        }
    }
    out.sort();
    out
}

fn gpu_names() -> Vec<String> {
    // Cheap, dependency-free: DRM card vendor/device via sysfs names
    // are numeric, so prefer vulkaninfo when present.
    if let Some(vk) = which("vulkaninfo") {
        if let Ok(out) = Command::new(vk).arg("--summary").output() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut names = Vec::new();
            for line in text.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("deviceName") {
                    if let Some((_, v)) = rest.split_once('=') {
                        let v = v.trim().to_string();
                        if !v.is_empty() && !names.contains(&v) {
                            names.push(v);
                        }
                    }
                }
            }
            if !names.is_empty() {
                return names;
            }
        }
    }
    Vec::new()
}

pub fn detect_system() -> SystemInfo {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/root".into()));
    let (distro_id, distro_name) = read_os_release();
    let (steam_roots, protons) = scan_protons(&home);
    SystemInfo {
        distro_id,
        distro_name,
        wine: which("wine64").or_else(|| which("wine")),
        umu: which("umu-run"),
        gamemoderun: which("gamemoderun"),
        mangohud: which("mangohud"),
        curl: which("curl").or_else(|| which("wget")),
        protons,
        steam_roots,
        vulkan_icds: vulkan_icds(),
        gpu_names: gpu_names(),
        yay: which("yay"),
        pacman: which("pacman"),
    }
}

impl SystemInfo {
    pub fn is_arch(&self) -> bool {
        self.distro_id == "arch" || self.distro_id.contains("arch") || self.pacman.is_some()
    }
    /// The runner Auto resolves to right now.
    pub fn auto_runner(&self) -> Option<Runner> {
        if let Some(p) = self.protons.first() {
            Some(Runner::Proton { path: p.path.to_string_lossy().into_owned() })
        } else if self.umu.is_some() {
            Some(Runner::Umu { proton_path: None })
        } else if self.wine.is_some() {
            Some(Runner::Wine)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------- doctor

#[derive(Debug, Clone)]
pub struct Check {
    pub label: String,
    pub ok: bool,
    pub detail: String,
    /// Exact command the user can run to fix it. WinMoth never runs
    /// sudo silently; it shows the command.
    pub fix_command: Option<String>,
}

pub fn doctor(sys: &SystemInfo) -> Vec<Check> {
    let mut checks = Vec::new();
    let arch = sys.is_arch();
    // Package-install command prefix for this distro family.
    let pkg = if arch {
        "sudo pacman -S"
    } else if sys.distro_id == "fedora" {
        "sudo dnf install"
    } else {
        "sudo apt install"
    };

    checks.push(Check {
        label: "Proton (best gaming performance)".into(),
        ok: !sys.protons.is_empty(),
        detail: if sys.protons.is_empty() {
            "No Proton builds found in Steam. Proton bundles DXVK + VKD3D + esync/fsync — it is what makes games run near-native.".into()
        } else {
            format!(
                "{} build(s) found: {}",
                sys.protons.len(),
                sys.protons.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")
            )
        },
        fix_command: if sys.protons.is_empty() {
            Some("Install Steam, then in Steam: Settings → Compatibility → enable Steam Play. Proton downloads automatically with the first Windows game, or install \"Proton Experimental\" from your library's Tools section.".into())
        } else {
            None
        },
    });

    checks.push(Check {
        label: "Wine (fallback runner)".into(),
        ok: sys.wine.is_some(),
        detail: match &sys.wine {
            Some(p) => format!("Found at {}", p.display()),
            None => "Not installed. Proton covers gaming; Wine is a useful fallback for odd apps.".into(),
        },
        fix_command: if sys.wine.is_none() {
            Some(if arch {
                "sudo pacman -S wine wine-mono wine-gecko".into()
            } else {
                format!("{pkg} wine")
            })
        } else {
            None
        },
    });

    checks.push(Check {
        label: "umu-launcher (Proton outside Steam)".into(),
        ok: sys.umu.is_some(),
        detail: match &sys.umu {
            Some(p) => format!("Found at {}", p.display()),
            None => "Not installed. Optional — lets WinMoth run Proton builds without Steam's client plumbing.".into(),
        },
        fix_command: if sys.umu.is_none() && arch {
            Some(if sys.yay.is_some() {
                "yay -S umu-launcher".into()
            } else {
                "sudo pacman -S umu-launcher".into()
            })
        } else {
            None
        },
    });

    checks.push(Check {
        label: "Vulkan GPU driver".into(),
        ok: !sys.vulkan_icds.is_empty(),
        detail: if sys.vulkan_icds.is_empty() {
            "No Vulkan ICD found. DXVK/VKD3D translate DirectX to Vulkan — without a Vulkan driver, games fall back to slow OpenGL or won't start.".into()
        } else if sys.gpu_names.is_empty() {
            format!("ICDs: {}", sys.vulkan_icds.join(", "))
        } else {
            format!("{} (ICDs: {})", sys.gpu_names.join(", "), sys.vulkan_icds.join(", "))
        },
        fix_command: if sys.vulkan_icds.is_empty() {
            Some(if arch {
                "AMD: sudo pacman -S vulkan-radeon lib32-vulkan-radeon\nNVIDIA: sudo pacman -S nvidia-utils lib32-nvidia-utils\nIntel: sudo pacman -S vulkan-intel lib32-vulkan-intel".into()
            } else {
                "Install your GPU's Vulkan driver package.".into()
            })
        } else {
            None
        },
    });

    checks.push(Check {
        label: "GameMode (CPU governor boost while gaming)".into(),
        ok: sys.gamemoderun.is_some(),
        detail: if sys.gamemoderun.is_some() {
            "gamemoderun found — bottles can use it automatically.".into()
        } else {
            "Not installed. Optional, small but real win on some systems.".into()
        },
        fix_command: if sys.gamemoderun.is_none() {
            Some(if arch { "sudo pacman -S gamemode lib32-gamemode".into() } else { format!("{pkg} gamemode") })
        } else {
            None
        },
    });

    checks.push(Check {
        label: "MangoHud (FPS overlay)".into(),
        ok: sys.mangohud.is_some(),
        detail: if sys.mangohud.is_some() {
            "mangohud found — toggle it per bottle to see FPS/frametime.".into()
        } else {
            "Not installed. Optional overlay for checking performance.".into()
        },
        fix_command: if sys.mangohud.is_none() {
            Some(if arch { "sudo pacman -S mangohud lib32-mangohud".into() } else { format!("{pkg} mangohud") })
        } else {
            None
        },
    });

    checks.push(Check {
        label: "Downloader (curl/wget for catalog installers)".into(),
        ok: sys.curl.is_some(),
        detail: match &sys.curl {
            Some(p) => format!("Found at {}", p.display()),
            None => "Not installed — one-click catalog installs need it.".into(),
        },
        fix_command: if sys.curl.is_none() {
            Some(format!("{pkg} curl"))
        } else {
            None
        },
    });

    checks
}

// ---------------------------------------------------------------- prefixes

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    pub name: String,
    /// Exe path relative to the prefix's drive_c, or absolute.
    pub exe: String,
    #[serde(default)]
    pub args: String,
    #[serde(default)]
    pub catalog_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrefixMeta {
    pub name: String,
    pub slug: String,
    pub created_unix: u64,
    #[serde(default)]
    pub runner: Runner,
    /// DXVK for DirectX 9/10/11 (Proton: on unless PROTON_USE_WINED3D).
    #[serde(default = "default_true")]
    pub dxvk: bool,
    /// VKD3D-Proton for DirectX 12.
    #[serde(default = "default_true")]
    pub vkd3d: bool,
    #[serde(default = "default_true")]
    pub esync: bool,
    #[serde(default = "default_true")]
    pub fsync: bool,
    #[serde(default)]
    pub gamemode: bool,
    #[serde(default)]
    pub mangohud: bool,
    /// Extra launch options, Steam-style. `%command%` is supported:
    /// everything before it is a wrapper, after it extra args.
    #[serde(default)]
    pub launch_options: String,
    #[serde(default)]
    pub extra_env: BTreeMap<String, String>,
    #[serde(default)]
    pub apps: Vec<AppEntry>,
}

fn default_true() -> bool {
    true
}

impl PrefixMeta {
    pub fn gaming_defaults(name: &str) -> PrefixMeta {
        PrefixMeta {
            name: name.to_string(),
            slug: slugify(name),
            created_unix: now_unix(),
            runner: Runner::Auto,
            dxvk: true,
            vkd3d: true,
            esync: true,
            fsync: true,
            gamemode: true,
            mangohud: false,
            launch_options: String::new(),
            extra_env: BTreeMap::new(),
            apps: Vec::new(),
        }
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() {
        "bottle".into()
    } else {
        slug
    }
}

#[derive(Debug, Clone)]
pub struct Prefix {
    pub dir: PathBuf,
    pub meta: PrefixMeta,
}

impl Prefix {
    /// compatdata root handed to Proton (STEAM_COMPAT_DATA_PATH).
    pub fn compatdata(&self) -> PathBuf {
        self.dir.join("compatdata")
    }
    /// The actual WINEPREFIX. Lives at compatdata/pfx so Proton,
    /// umu and plain Wine all share one prefix layout.
    pub fn wineprefix(&self) -> PathBuf {
        self.compatdata().join("pfx")
    }
    pub fn drive_c(&self) -> PathBuf {
        self.wineprefix().join("drive_c")
    }
    pub fn meta_file(&self) -> PathBuf {
        self.dir.join("winmoth.json")
    }
    pub fn save(&self) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        fs::write(self.meta_file(), serde_json::to_string_pretty(&self.meta).unwrap())
    }
    pub fn size_bytes(&self) -> u64 {
        dir_size(&self.dir).1
    }
    pub fn resolve_exe(&self, exe: &str) -> PathBuf {
        let p = Path::new(exe);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.drive_c().join(p)
        }
    }
}

pub fn create_prefix(paths: &Paths, name: &str) -> std::io::Result<Prefix> {
    paths.ensure()?;
    let mut meta = PrefixMeta::gaming_defaults(name);
    // Avoid clobbering an existing bottle with the same slug.
    let base = meta.slug.clone();
    let mut n = 2;
    while paths.prefixes_dir().join(&meta.slug).exists() {
        meta.slug = format!("{base}-{n}");
        n += 1;
    }
    let dir = paths.prefixes_dir().join(&meta.slug);
    let prefix = Prefix { dir, meta };
    fs::create_dir_all(prefix.compatdata())?;
    prefix.save()?;
    Ok(prefix)
}

pub fn list_prefixes(paths: &Paths) -> Vec<Prefix> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(paths.prefixes_dir()) {
        for entry in entries.flatten() {
            let dir = entry.path();
            let meta_file = dir.join("winmoth.json");
            if let Ok(text) = fs::read_to_string(&meta_file) {
                if let Ok(meta) = serde_json::from_str::<PrefixMeta>(&text) {
                    out.push(Prefix { dir, meta });
                }
            }
        }
    }
    out.sort_by(|a, b| a.meta.name.to_lowercase().cmp(&b.meta.name.to_lowercase()));
    out
}

pub fn load_prefix(paths: &Paths, slug: &str) -> Option<Prefix> {
    list_prefixes(paths).into_iter().find(|p| p.meta.slug == slug)
}

pub fn delete_prefix(prefix: &Prefix) -> std::io::Result<()> {
    fs::remove_dir_all(&prefix.dir)
}

// ---------------------------------------------------------------- storage

/// (apparent bytes, on-disk bytes). On-disk uses st_blocks so sparse
/// files report what they actually cost. Symlinks are not followed.
pub fn dir_size(dir: &Path) -> (u64, u64) {
    let mut apparent = 0u64;
    let mut on_disk = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else { continue };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                if let Ok(md) = entry.metadata() {
                    apparent += md.len();
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::MetadataExt;
                        on_disk += md.blocks() * 512;
                    }
                    #[cfg(not(unix))]
                    {
                        on_disk += md.len();
                    }
                }
            }
        }
    }
    (apparent, on_disk)
}

pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Reclaimable junk inside a prefix: Windows temp folders and shader
/// caches. Returns bytes freed. Never touches game files or saves.
pub fn cleanup_prefix(prefix: &Prefix) -> u64 {
    let mut freed = 0u64;
    let mut targets: Vec<PathBuf> = vec![
        prefix.drive_c().join("windows/temp"),
        prefix.compatdata().join("shadercache"),
    ];
    // drive_c/users/*/AppData/Local/Temp
    if let Ok(users) = fs::read_dir(prefix.drive_c().join("users")) {
        for u in users.flatten() {
            targets.push(u.path().join("AppData/Local/Temp"));
        }
    }
    for t in targets {
        if t.is_dir() {
            freed += dir_size(&t).1;
            let _ = fs::remove_dir_all(&t);
            let _ = fs::create_dir_all(&t);
        }
    }
    freed
}

/// Archive a bottle to a .tar.zst next to the prefixes dir (backup /
/// move to another drive). Uses system tar+zstd; honest error if
/// they're missing. Returns the archive path.
pub fn archive_prefix(paths: &Paths, prefix: &Prefix) -> Result<PathBuf, String> {
    if which("tar").is_none() || which("zstd").is_none() {
        return Err("tar and zstd are needed to archive a bottle (sudo pacman -S tar zstd)".into());
    }
    let out = paths.data_dir.join(format!("{}-backup.tar.zst", prefix.meta.slug));
    let status = Command::new("tar")
        .arg("--warning=no-file-changed")
        .arg("--zstd")
        .arg("-cf")
        .arg(&out)
        .arg("-C")
        .arg(paths.prefixes_dir())
        .arg(&prefix.meta.slug)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(out)
    } else {
        Err(format!("tar exited with {status}"))
    }
}

// ---------------------------------------------------------------- launching

#[derive(Debug, Clone, PartialEq)]
pub struct LaunchCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Split a launch-options / args string on whitespace, honouring
/// double quotes. Good enough for Steam-style options.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut has = false;
    for c in s.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                has = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// Build the exact command + environment to run `exe` in `prefix`.
/// Pure function of (prefix meta, system, exe, extra args) so it can
/// be unit-tested without launching anything.
pub fn build_launch(
    prefix: &Prefix,
    sys: &SystemInfo,
    exe: &Path,
    extra_args: &[String],
) -> Result<LaunchCommand, String> {
    let runner = match &prefix.meta.runner {
        Runner::Auto => sys
            .auto_runner()
            .ok_or("No runner found: install Steam (for Proton) or Wine first — see the Doctor tab.")?,
        other => other.clone(),
    };

    let mut env: Vec<(String, String)> = Vec::new();
    let mut push_env = |k: &str, v: String| env.push((k.to_string(), v));

    push_env("WINEPREFIX", prefix.wineprefix().to_string_lossy().into_owned());
    push_env("WINEDEBUG", "-all".into());
    // DXVK / VKD3D toggles. Proton reads PROTON_USE_WINED3D to fall
    // back to OpenGL translation; plain Wine gets DLL overrides only
    // meaningful when DXVK dlls are installed in the prefix, which
    // Proton/umu provide. We set the env either way — harmless.
    if !prefix.meta.dxvk {
        push_env("PROTON_USE_WINED3D", "1".into());
    }
    if !prefix.meta.vkd3d {
        push_env("VKD3D_DISABLE", "1".into());
        push_env("PROTON_NO_VKD3D", "1".into());
    }
    if prefix.meta.esync {
        push_env("WINEESYNC", "1".into());
    } else {
        push_env("PROTON_NO_ESYNC", "1".into());
    }
    if prefix.meta.fsync {
        push_env("WINEFSYNC", "1".into());
    } else {
        push_env("PROTON_NO_FSYNC", "1".into());
    }
    if prefix.meta.mangohud {
        push_env("MANGOHUD", "1".into());
    }
    for (k, v) in &prefix.meta.extra_env {
        push_env(k, v.clone());
    }

    let is_msi = exe.extension().map(|e| e.eq_ignore_ascii_case("msi")).unwrap_or(false);
    let exe_str = exe.to_string_lossy().into_owned();

    let (program, mut args): (String, Vec<String>) = match &runner {
        Runner::Proton { path } => {
            push_env("STEAM_COMPAT_DATA_PATH", prefix.compatdata().to_string_lossy().into_owned());
            let steam_root = sys
                .protons
                .iter()
                .find(|p| p.path == Path::new(path))
                .map(|p| p.steam_root.clone())
                .or_else(|| sys.steam_roots.first().cloned())
                .unwrap_or_default();
            push_env("STEAM_COMPAT_CLIENT_INSTALL_PATH", steam_root.to_string_lossy().into_owned());
            let proton_bin = Path::new(path).join("proton");
            let mut a = vec!["run".to_string()];
            if is_msi {
                a.push("msiexec".into());
                a.push("/i".into());
            }
            a.push(exe_str.clone());
            (proton_bin.to_string_lossy().into_owned(), a)
        }
        Runner::Umu { proton_path } => {
            let umu = sys.umu.clone().ok_or("umu-run not found — install umu-launcher or pick another runner.")?;
            push_env("GAMEID", "umu-default".into());
            push_env("STORE", "none".into());
            if let Some(pp) = proton_path {
                push_env("PROTONPATH", pp.clone());
            }
            let mut a = Vec::new();
            if is_msi {
                a.push("msiexec".into());
                a.push("/i".into());
            }
            a.push(exe_str.clone());
            (umu.to_string_lossy().into_owned(), a)
        }
        Runner::Wine => {
            let wine = sys.wine.clone().ok_or("Wine not found — install wine or pick another runner.")?;
            let mut a = Vec::new();
            if is_msi {
                a.push("msiexec".into());
                a.push("/i".into());
            }
            a.push(exe_str.clone());
            (wine.to_string_lossy().into_owned(), a)
        }
        Runner::Auto => unreachable!("auto resolved above"),
    };

    args.extend(extra_args.iter().cloned());

    // Wrappers: gamemode / mangohud binaries when present and enabled.
    let mut wrappers: Vec<String> = Vec::new();
    if prefix.meta.gamemode {
        if let Some(g) = &sys.gamemoderun {
            wrappers.push(g.to_string_lossy().into_owned());
        }
    }
    if prefix.meta.mangohud {
        if let Some(m) = &sys.mangohud {
            wrappers.push(m.to_string_lossy().into_owned());
        }
    }

    // Launch options with optional %command%.
    let opts = split_args(&prefix.meta.launch_options);
    let (mut program, mut args) = if let Some(pos) = opts.iter().position(|o| o == "%command%") {
        let (before, after) = opts.split_at(pos);
        let after = &after[1..];
        if before.is_empty() {
            let mut a = args;
            a.extend(after.iter().cloned());
            (program, a)
        } else {
            let mut a: Vec<String> = before[1..].to_vec();
            a.push(program);
            a.extend(args);
            a.extend(after.iter().cloned());
            (before[0].clone(), a)
        }
    } else if opts.is_empty() {
        (program, args)
    } else {
        // No %command%: options are extra args for the game.
        args.extend(opts);
        (program, args)
    };

    // Apply wrappers outermost-last so gamemoderun wraps mangohud
    // wraps the runner.
    for w in wrappers.into_iter().rev() {
        let mut a = vec![program];
        a.append(&mut args);
        program = w;
        args = a;
    }

    Ok(LaunchCommand { program, args, env })
}

pub fn spawn_launch(cmd: &LaunchCommand, log_file: Option<&Path>) -> std::io::Result<Child> {
    let mut c = Command::new(&cmd.program);
    c.args(&cmd.args);
    for (k, v) in &cmd.env {
        c.env(k, v);
    }
    c.stdin(Stdio::null());
    if let Some(log) = log_file {
        if let Some(parent) = log.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(f) = fs::File::create(log) {
            if let Ok(f2) = f.try_clone() {
                c.stdout(f).stderr(f2);
            }
        }
    }
    c.spawn()
}

/// Run a command to completion (installers). Returns exit success.
pub fn run_launch_blocking(cmd: &LaunchCommand) -> std::io::Result<bool> {
    let mut c = Command::new(&cmd.program);
    c.args(&cmd.args);
    for (k, v) in &cmd.env {
        c.env(k, v);
    }
    let status = c.status()?;
    Ok(status.success())
}

// ---------------------------------------------------------------- downloads

pub fn download(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("part");
    let status = if which("curl").is_some() {
        Command::new("curl")
            .args(["-L", "--fail", "--progress-bar", "-o"])
            .arg(&tmp)
            .arg(url)
            .status()
    } else if which("wget").is_some() {
        Command::new("wget").arg("-O").arg(&tmp).arg(url).status()
    } else {
        return Err("curl or wget is needed to download installers (sudo pacman -S curl)".into());
    }
    .map_err(|e| e.to_string())?;
    if !status.success() {
        let _ = fs::remove_file(&tmp);
        return Err(format!("download failed ({status}) — check your connection and try again"));
    }
    fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

/// Full one-click catalog install: create a tuned bottle, download
/// the official installer, run it, register the library entry.
/// `progress` receives human-readable status lines.
pub fn install_catalog_app(
    paths: &Paths,
    sys: &SystemInfo,
    entry: &crate::catalog::CatalogEntry,
    local_installer: Option<&Path>,
    progress: &dyn Fn(&str),
) -> Result<Prefix, String> {
    let mut prefix = create_prefix(paths, entry.name).map_err(|e| e.to_string())?;
    prefix.meta.gamemode = sys.gamemoderun.is_some();
    prefix.save().map_err(|e| e.to_string())?;

    let installer = match (entry.installer_url, local_installer) {
        (_, Some(local)) => local.to_path_buf(),
        (Some(url), None) => {
            let dest = paths.cache_dir.join("installers").join(entry.installer_filename);
            progress(&format!("Downloading {} installer…", entry.name));
            download(url, &dest)?;
            dest
        }
        (None, None) => {
            return Err(format!(
                "{} needs a manual installer — download it from {} and run it from the catalog card.",
                entry.name, entry.homepage
            ));
        }
    };

    progress(&format!("Running the {} installer — follow its window, then close it when done…", entry.name));
    let cmd = build_launch(&prefix, sys, &installer, &[])?;
    let ok = run_launch_blocking(&cmd).map_err(|e| e.to_string())?;
    if !ok {
        progress("Installer exited with an error code (some installers do this even on success — checking for the app anyway).");
    }

    prefix.meta.apps.push(AppEntry {
        name: entry.name.to_string(),
        exe: entry.exe_rel.to_string(),
        args: entry.exe_args.to_string(),
        catalog_id: Some(entry.id.to_string()),
    });
    prefix.save().map_err(|e| e.to_string())?;

    let exe_path = prefix.resolve_exe(entry.exe_rel);
    if exe_path.exists() {
        progress(&format!("{} is installed and in your library.", entry.name));
    } else {
        progress(&format!(
            "{} installer finished, but WinMoth couldn't find {} yet. If you changed the install folder, edit the library entry's exe path in the Bottles tab.",
            entry.name, entry.exe_rel
        ));
    }
    Ok(prefix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths(tag: &str) -> Paths {
        let base = std::env::temp_dir().join(format!("winmoth-test-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&base);
        Paths {
            data_dir: base.join("data"),
            config_dir: base.join("config"),
            cache_dir: base.join("cache"),
        }
    }

    fn fake_system() -> SystemInfo {
        SystemInfo {
            distro_id: "arch".into(),
            distro_name: "Arch Linux".into(),
            wine: Some(PathBuf::from("/usr/bin/wine64")),
            umu: Some(PathBuf::from("/usr/bin/umu-run")),
            gamemoderun: Some(PathBuf::from("/usr/bin/gamemoderun")),
            mangohud: Some(PathBuf::from("/usr/bin/mangohud")),
            curl: Some(PathBuf::from("/usr/bin/curl")),
            protons: vec![ProtonInstall {
                name: "GE-Proton11-7".into(),
                path: PathBuf::from("/home/u/.local/share/Steam/compatibilitytools.d/GE-Proton11-7"),
                steam_root: PathBuf::from("/home/u/.local/share/Steam"),
            }],
            steam_roots: vec![PathBuf::from("/home/u/.local/share/Steam")],
            vulkan_icds: vec!["radeon_icd.x86_64.json".into()],
            gpu_names: vec!["AMD Radeon RX 7600 XT".into()],
            yay: Some(PathBuf::from("/usr/bin/yay")),
            pacman: Some(PathBuf::from("/usr/bin/pacman")),
        }
    }

    #[test]
    fn slugify_works() {
        assert_eq!(slugify("Steam (Windows)"), "steam-windows");
        assert_eq!(slugify("Battle.net"), "battle-net");
        assert_eq!(slugify("  EA App!! "), "ea-app");
        assert_eq!(slugify(""), "bottle");
        assert_eq!(slugify("Ünïcode Game"), "n-code-game");
    }

    #[test]
    fn prefix_creation_and_listing() {
        let paths = temp_paths("create");
        let p = create_prefix(&paths, "My Games").unwrap();
        assert_eq!(p.meta.slug, "my-games");
        assert!(p.compatdata().is_dir());
        assert!(p.meta_file().is_file());
        // Gaming defaults on.
        assert!(p.meta.dxvk && p.meta.vkd3d && p.meta.esync && p.meta.fsync);
        // Duplicate name gets a fresh slug, never clobbers.
        let p2 = create_prefix(&paths, "My Games").unwrap();
        assert_eq!(p2.meta.slug, "my-games-2");
        let listed = list_prefixes(&paths);
        assert_eq!(listed.len(), 2);
        let loaded = load_prefix(&paths, "my-games").unwrap();
        assert_eq!(loaded.meta.name, "My Games");
    }

    #[test]
    fn config_roundtrip() {
        let paths = temp_paths("config");
        let mut cfg = Config::default();
        assert!(!cfg.setup_done);
        cfg.setup_done = true;
        cfg.save(&paths).unwrap();
        assert!(Config::load(&paths).setup_done);
    }

    #[test]
    fn storage_accounting_and_cleanup() {
        let paths = temp_paths("storage");
        let p = create_prefix(&paths, "Storage Test").unwrap();
        let game = p.drive_c().join("Games/big.bin");
        fs::create_dir_all(game.parent().unwrap()).unwrap();
        fs::write(&game, vec![7u8; 100_000]).unwrap();
        let temp = p.drive_c().join("windows/temp/junk.bin");
        fs::create_dir_all(temp.parent().unwrap()).unwrap();
        fs::write(&temp, vec![1u8; 50_000]).unwrap();

        let (apparent, on_disk) = dir_size(&p.dir);
        assert!(apparent >= 150_000, "apparent {apparent}");
        assert!(on_disk >= 150_000, "on_disk {on_disk}");

        let freed = cleanup_prefix(&p);
        assert!(freed >= 50_000, "freed {freed}");
        assert!(game.exists(), "cleanup must never touch game files");
        assert!(!temp.exists());
    }

    #[test]
    fn human_bytes_formats() {
        assert_eq!(human_bytes(0), "0 B");
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1536), "1.5 KiB");
        assert_eq!(human_bytes(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }

    #[test]
    fn split_args_quotes() {
        assert_eq!(split_args("-novid -windowed"), vec!["-novid", "-windowed"]);
        assert_eq!(split_args("--name \"hello world\" x"), vec!["--name", "hello world", "x"]);
        assert!(split_args("").is_empty());
    }

    #[test]
    fn launch_proton_env_and_wrappers() {
        let paths = temp_paths("launch-proton");
        let mut p = create_prefix(&paths, "Proton Bottle").unwrap();
        p.meta.gamemode = true;
        p.meta.mangohud = true;
        let sys = fake_system();
        let exe = p.drive_c().join("Games/game.exe");
        let cmd = build_launch(&p, &sys, &exe, &["-novid".into()]).unwrap();
        // gamemoderun wraps mangohud wraps proton.
        assert_eq!(cmd.program, "/usr/bin/gamemoderun");
        assert_eq!(cmd.args[0], "/usr/bin/mangohud");
        assert!(cmd.args[1].ends_with("GE-Proton11-7/proton"));
        assert_eq!(cmd.args[2], "run");
        assert!(cmd.args[3].ends_with("game.exe"));
        assert_eq!(cmd.args[4], "-novid");
        let env: BTreeMap<_, _> = cmd.env.iter().cloned().collect();
        assert_eq!(env["STEAM_COMPAT_DATA_PATH"], p.compatdata().to_string_lossy());
        assert_eq!(env["WINEPREFIX"], p.wineprefix().to_string_lossy());
        assert_eq!(env["WINEESYNC"], "1");
        assert_eq!(env["WINEFSYNC"], "1");
        assert_eq!(env["MANGOHUD"], "1");
        assert!(!env.contains_key("PROTON_USE_WINED3D"), "dxvk on = no wined3d fallback");
    }

    #[test]
    fn launch_wine_msi_and_toggles_off() {
        let paths = temp_paths("launch-wine");
        let mut p = create_prefix(&paths, "Wine Bottle").unwrap();
        p.meta.runner = Runner::Wine;
        p.meta.dxvk = false;
        p.meta.esync = false;
        p.meta.gamemode = false;
        let sys = fake_system();
        let cmd = build_launch(&p, &sys, Path::new("/tmp/setup.msi"), &[]).unwrap();
        assert_eq!(cmd.program, "/usr/bin/wine64");
        assert_eq!(cmd.args, vec!["msiexec", "/i", "/tmp/setup.msi"]);
        let env: BTreeMap<_, _> = cmd.env.iter().cloned().collect();
        assert_eq!(env["PROTON_USE_WINED3D"], "1");
        assert_eq!(env["PROTON_NO_ESYNC"], "1");
    }

    #[test]
    fn launch_umu_and_launch_options() {
        let paths = temp_paths("launch-umu");
        let mut p = create_prefix(&paths, "Umu Bottle").unwrap();
        p.meta.runner = Runner::Umu { proton_path: Some("/opt/GE-Proton".into()) };
        p.meta.gamemode = false;
        p.meta.launch_options = "PROTON_LOG=1 %command% -windowed".into();
        let sys = fake_system();
        let exe = p.drive_c().join("game.exe");
        let cmd = build_launch(&p, &sys, &exe, &[]).unwrap();
        assert_eq!(cmd.program, "PROTON_LOG=1");
        assert_eq!(cmd.args[0], "/usr/bin/umu-run");
        assert_eq!(cmd.args.last().unwrap(), "-windowed");
        let env: BTreeMap<_, _> = cmd.env.iter().cloned().collect();
        assert_eq!(env["GAMEID"], "umu-default");
        assert_eq!(env["PROTONPATH"], "/opt/GE-Proton");
    }

    #[test]
    fn launch_no_runner_errors_honestly() {
        let paths = temp_paths("launch-none");
        let p = create_prefix(&paths, "Empty Bottle").unwrap();
        let sys = SystemInfo::default();
        let err = build_launch(&p, &sys, Path::new("/tmp/x.exe"), &[]).unwrap_err();
        assert!(err.contains("No runner found"), "{err}");
    }

    #[test]
    fn doctor_reports_missing_pieces_with_commands() {
        let sys = SystemInfo { distro_id: "arch".into(), pacman: Some(PathBuf::from("/usr/bin/pacman")), ..Default::default() };
        let checks = doctor(&sys);
        let wine = checks.iter().find(|c| c.label.starts_with("Wine")).unwrap();
        assert!(!wine.ok);
        assert!(wine.fix_command.as_ref().unwrap().contains("pacman -S wine"));
        let vulkan = checks.iter().find(|c| c.label.starts_with("Vulkan")).unwrap();
        assert!(!vulkan.ok);
        assert!(vulkan.fix_command.as_ref().unwrap().contains("vulkan-radeon"));

        let good = doctor(&fake_system());
        assert!(good.iter().all(|c| c.ok), "full system should pass: {:?}", good.iter().filter(|c| !c.ok).collect::<Vec<_>>());
    }

    #[test]
    fn meta_json_roundtrip_with_defaults() {
        // Old/partial meta files must still load (serde defaults).
        let json = r#"{"name":"Old","slug":"old","created_unix":1}"#;
        let meta: PrefixMeta = serde_json::from_str(json).unwrap();
        assert!(meta.dxvk && meta.fsync);
        assert_eq!(meta.runner, Runner::Auto);
        let back = serde_json::to_string(&meta).unwrap();
        let meta2: PrefixMeta = serde_json::from_str(&back).unwrap();
        assert_eq!(meta2.slug, "old");
    }
}
