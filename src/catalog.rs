//! The one-click catalog: well-known Windows gaming apps WinMoth can
//! set up for you. Every installer URL here was verified against the
//! vendor's own download host / Lutris installer scripts on
//! 2026-12-29. If an app has no stable, verifiable direct installer
//! link, it is marked `installer_url: None` ("needs manual
//! installer") rather than guessing a URL.

#[derive(Debug, Clone)]
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub blurb: &'static str,
    /// Official installer download. `None` = no verifiable stable
    /// direct link; the user downloads the installer themselves and
    /// WinMoth runs it into a tuned prefix.
    pub installer_url: Option<&'static str>,
    pub installer_filename: &'static str,
    /// Where the app's main exe lands inside the prefix, relative to
    /// `drive_c`. Used to register the library entry after install.
    pub exe_rel: &'static str,
    pub exe_args: &'static str,
    /// Page to get the installer from when `installer_url` is None,
    /// or extra info otherwise.
    pub homepage: &'static str,
    pub note: &'static str,
}

pub fn catalog() -> Vec<CatalogEntry> {
    vec![
        CatalogEntry {
            id: "steam",
            name: "Steam (Windows)",
            blurb: "The Windows Steam client in its own bottle. Handy for games that only ship a Windows build through Steam, or tools that expect the Windows client.",
            installer_url: Some("https://cdn.akamai.steamstatic.com/client/installer/SteamSetup.exe"),
            installer_filename: "SteamSetup.exe",
            exe_rel: "Program Files (x86)/Steam/Steam.exe",
            exe_args: "",
            homepage: "https://store.steampowered.com/about/",
            note: "For most games the native Linux Steam + Proton is still the best route. This is the Windows client for the cases where you specifically need it.",
        },
        CatalogEntry {
            id: "epic",
            name: "Epic Games Launcher",
            blurb: "Epic's store and library. Your free-game library, running through Proton.",
            installer_url: Some("https://launcher-public-service-prod06.ol.epicgames.com/launcher/api/installer/download/EpicGamesLauncherInstaller.msi"),
            installer_filename: "EpicGamesLauncherInstaller.msi",
            exe_rel: "Program Files (x86)/Epic Games/Launcher/Portal/Binaries/Win64/EpicGamesLauncher.exe",
            exe_args: "",
            homepage: "https://store.epicgames.com/",
            note: "Fortnite and other games whose anti-cheat blocks Wine/Proton will not run — that is the anti-cheat's decision, not a WinMoth limit.",
        },
        CatalogEntry {
            id: "gog",
            name: "GOG Galaxy",
            blurb: "GOG's client for your DRM-free library, cloud saves and achievements.",
            installer_url: None,
            installer_filename: "GOG_Galaxy_2.0.exe",
            exe_rel: "Program Files (x86)/GOG Galaxy/GalaxyClient.exe",
            exe_args: "",
            homepage: "https://www.gog.com/galaxy",
            note: "Needs manual installer: GOG only publishes version-stamped installer links, no stable direct URL we could verify. Download GOG_Galaxy_2.0.exe from gog.com/galaxy, then use \"Run installer file\" on this card. Tip: GOG games are DRM-free — the offline installers also work great added straight to the library.",
        },
        CatalogEntry {
            id: "battlenet",
            name: "Battle.net",
            blurb: "Blizzard's launcher — WoW, Diablo, Overwatch, StarCraft and friends.",
            installer_url: Some("https://www.battle.net/download/getInstallerForGame?os=win&version=LIVE&gameProgram=BATTLENET_APP"),
            installer_filename: "Battle.net-Setup.exe",
            exe_rel: "Program Files (x86)/Battle.net/Battle.net Launcher.exe",
            exe_args: "",
            homepage: "https://download.battle.net/",
            note: "When the installer finishes and shows the login window, close it and launch Battle.net from your WinMoth library instead — first login works better that way.",
        },
        CatalogEntry {
            id: "ea",
            name: "EA App",
            blurb: "EA's launcher for Battlefield, The Sims, Apex Legends and the rest of your EA library.",
            installer_url: Some("https://origin-a.akamaihd.net/EA-Desktop-Client-Download/installer-releases/EAappInstaller.exe"),
            installer_filename: "EAappInstaller.exe",
            exe_rel: "Program Files/Electronic Arts/EA Desktop/EA Desktop/EALauncher.exe",
            exe_args: "",
            homepage: "https://www.ea.com/ea-app",
            note: "Games using EA's kernel-level anti-cheat (Javelin) will not run under Wine/Proton. Older EA titles generally work well.",
        },
        CatalogEntry {
            id: "ubisoft",
            name: "Ubisoft Connect",
            blurb: "Ubisoft's launcher for Assassin's Creed, Far Cry, Rainbow Six and more.",
            installer_url: Some("https://static3.cdn.ubi.com/orbit/launcher_installer/UbisoftConnectInstaller.exe"),
            installer_filename: "UbisoftConnectInstaller.exe",
            exe_rel: "Program Files (x86)/Ubisoft/Ubisoft Game Launcher/UbisoftConnect.exe",
            exe_args: "",
            homepage: "https://www.ubisoft.com/ubisoft-connect",
            note: "Rainbow Six Siege's anti-cheat blocks Wine/Proton. Most single-player Ubisoft games run fine.",
        },
        CatalogEntry {
            id: "discord",
            name: "Discord (Windows)",
            blurb: "The Windows Discord client. Mostly useful if a game's rich-presence or overlay expects the Windows app.",
            installer_url: Some("https://discord.com/api/download?platform=win"),
            installer_filename: "DiscordSetup.exe",
            exe_rel: "users/steamuser/AppData/Local/Discord/Update.exe",
            exe_args: "--processStart Discord.exe",
            homepage: "https://discord.com/download",
            note: "Heads up: Discord has a native Linux app (pacman -S discord) which is the better everyday choice. This bottle is for Windows-side integration. The exe path uses the Proton username; under plain Wine it may differ — edit the library entry if it doesn't launch.",
        },
    ]
}

pub fn find(id: &str) -> Option<CatalogEntry> {
    catalog().into_iter().find(|e| e.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_ids_unique_and_urls_https() {
        let cat = catalog();
        let mut ids: Vec<&str> = cat.iter().map(|e| e.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), cat.len(), "catalog ids must be unique");
        for e in &cat {
            if let Some(url) = e.installer_url {
                assert!(url.starts_with("https://"), "{} installer must be https", e.id);
            }
            assert!(!e.exe_rel.is_empty(), "{} needs an exe path", e.id);
            assert!(!e.name.is_empty());
        }
    }

    #[test]
    fn steam_is_first_and_one_click() {
        let cat = catalog();
        assert_eq!(cat[0].id, "steam");
        assert!(cat[0].installer_url.is_some());
    }
}
