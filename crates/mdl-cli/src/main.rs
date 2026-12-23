//! `mdlctl`, the command line front end for the launcher core.
//!
//! # What this is for
//!
//! A library that only its own tests have ever run is a library nobody has
//! actually checked. This binary runs the same code against the real machine:
//! the real install, the real disc image, the real PenguinScreen2. Every test
//! in `mdl-core` can pass while the seams are still wrong about one machine.
//!
//! The window calls the same entry points, so anything reachable here is
//! reachable there, and a subcommand that behaves sensibly under a terminal is
//! one less thing to debug through a web view.
//!
//! # Rules it follows
//!
//! Nothing here writes unless asked, because what it changes is somebody's
//! data.
//!
//! Exit status is `0` when there is nothing to do about the answer, `1` when
//! there is something the person running it must act on, and `2` for misuse.
//! A refusal is not a crash: a subsystem that cannot do what was asked says
//! which piece is missing and exits `1`, so a script can tell "your files are
//! damaged" from "you typed the flag wrong".
//!
//! Two properties this file keeps deliberately:
//!
//! **Anything that walks a large tree says how large it is first.** The
//! measured install has 35,015 files, including a 27,025 file texture pack, and
//! a scan of it is minutes of silence. Where the core takes a progress observer
//! it is given one; where it does not, the size of the work is printed before
//! the wait starts, so a person can tell a long job from a hung one.
//!
//! **A partial answer says so.** Following `devices`, which reports the
//! backends it could not search, every listing here names what it could not
//! read rather than presenting a shorter list as the whole truth.
//!
//! Several commands ask the core for a data directory, and
//! [`Platform::data_dir`] creates the directory it resolves. So a read-only
//! command can leave behind an empty `stats/queue` or `config`. That is the
//! layout being created, not content being written, and it is the only thing
//! any command here does without `--apply`.

use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};

use mdl_core::onboarding::{Environment, Next, Onboarding};
use mdl_core::runtime::GameBuild;
use mdl_core::session::{LaunchRequest, Launched, Session};
use mdl_core::supervisor::{SessionEnd, Startup, Supervisor};
use mdl_core::{DataDir, Platform};

#[derive(Parser, Debug)]
#[command(
    name = "mdlctl",
    about = "Inspect and operate a Madden Deluxe Launcher install",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum PadsCommand {
    /// Every controller PenguinScreen2 will see, its number there, and
    /// whether controls are saved for it.
    List {
        /// The emulator's user folder (defaults to the launcher's own
        /// PenguinScreen2 folder).
        #[arg(long)]
        user_dir: Option<PathBuf>,
    },
    /// Bind a controller by pressing each PlayStation 2 button on it in turn,
    /// and save the controls for that controller. The next Play writes them,
    /// unless the port keeps controls set in PenguinScreen2 or was cleared
    /// there. Reads the presses through SDL 3.4.12, as PenguinScreen2 does.
    Bind {
        /// The controller, as `list` names it (SDL-0, SDL-1, ...). Needed when
        /// more than one is connected.
        #[arg(long)]
        pad: Option<String>,
        /// Seconds to wait for each press before leaving that button unbound.
        #[arg(long, default_value_t = 10)]
        seconds: u64,
        /// The emulator's user folder (defaults to the launcher's own
        /// PenguinScreen2 folder).
        #[arg(long)]
        user_dir: Option<PathBuf>,
    },
    /// Give a port back to the launcher after clearing it in PenguinScreen2:
    /// the next Play fills it again. A port with controls set in
    /// PenguinScreen2 is left alone.
    Reset {
        /// The port, 1 or 2.
        #[arg(long)]
        port: u8,
        /// The emulator's user folder (defaults to the launcher's own
        /// PenguinScreen2 folder).
        #[arg(long)]
        user_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
enum TexturesCommand {
    /// Remember which JSGME mods are on, where the mods folder is, which
    /// texture pack a version uses, and where the downloader program is.
    Use {
        /// The JSGME MODS/ folder itself, in place of the one beside the pack
        /// in use. The mods there are applied to that pack whatever version
        /// they were made for.
        #[arg(long)]
        mods_dir: Option<PathBuf>,
        /// A JSGME mod to turn on, by its folder name in MODS/. Repeat for more.
        /// Replaces the list; --no-mods clears it.
        #[arg(long = "mod")]
        mods: Vec<String>,
        #[arg(long)]
        no_mods: bool,
        /// VERSION=PACK: the texture pack (base name) a kept version uses,
        /// e.g. 0.6=madden09deluxe-0-6-1. VERSION= alone clears it.
        #[arg(long = "pack")]
        packs: Vec<String>,
        /// The texture downloader program.
        #[arg(long)]
        downloader: Option<PathBuf>,
    },
    /// Your own PenguinScreen2 folder: where the texture pack and the Deluxe
    /// conversion file go, so PenguinScreen2 opened on its own finds them.
    /// Give the folder of a portable copy or the Flatpak (it holds inis/);
    /// --usual goes back to the usual one; neither shows the one in use.
    OwnFolder {
        path: Option<PathBuf>,
        #[arg(long, conflicts_with = "path")]
        usual: bool,
    },
    /// The textures folder the texture pack goes in, in place of your
    /// PenguinScreen2's own (the downloader installs there, Play loads from
    /// there); --theirs goes back to your PenguinScreen2's own; neither shows
    /// the one in use.
    PackFolder {
        path: Option<PathBuf>,
        #[arg(long, conflicts_with = "path")]
        theirs: bool,
    },
    /// List the JSGME mods of a version's pack.
    Mods {
        #[arg(long, default_value = "madden09")]
        game: String,
        #[arg(long)]
        version: String,
    },
    /// Apply the turned-on JSGME mods inside a version's pack folder now (a
    /// session also does this before it starts the emulator).
    Apply {
        #[arg(long, default_value = "madden09")]
        game: String,
        /// The kept version whose pack folder to apply them in.
        #[arg(long)]
        version: String,
        /// Show what would change and change nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Open the texture downloader, as its own program. With --ref it is told
    /// to install that pack release (a tag, or main) straight into the
    /// launcher's PenguinScreen2 folder, for --version's pack. With --version
    /// and no --ref the launcher picks the release the way the window's button
    /// does: main for the newest Deluxe version in the team's update chain,
    /// else the version's own tag (v0.6.1-beta).
    OpenDownloader {
        #[arg(long = "ref")]
        git_ref: Option<String>,
        #[arg(long, default_value = "madden09")]
        game: String,
        #[arg(long)]
        version: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum Ps2Command {
    /// The newest release, the versions kept, and whether an update is offered.
    Check {
        /// The release source (GitHub's API by default, or MDL_PS2_RELEASE_SOURCE).
        #[arg(long)]
        source: Option<String>,
    },
    /// Download, check and keep the newest release beside the others. Does not
    /// change which version plays.
    Install {
        #[arg(long)]
        source: Option<String>,
        /// Also make it the version that plays.
        #[arg(long = "use")]
        use_it: bool,
    },
    /// The kept versions.
    List,
    /// Make a kept version the one that plays (checked again first).
    Use { version: String },
    /// Remove a kept version (never the one that plays, never a running one).
    Remove { version: String },
}

#[derive(Subcommand, Debug)]
enum LauncherUpdateCommand {
    /// This launcher's version, the newest release, and whether it is newer.
    Check {
        /// The release source (GitHub's API by default, or MDL_LAUNCHER_RELEASE_SOURCE).
        #[arg(long)]
        source: Option<String>,
    },
    /// Download and check the newest release, then put it in place: on
    /// Windows the installer is started silently and starts the window when it
    /// is done; on Linux the AppImage is replaced (the old one is kept as
    /// <name>.previous).
    Apply {
        #[arg(long)]
        source: Option<String>,
        /// Linux: the AppImage to replace, in place of $APPIMAGE.
        #[arg(long)]
        appimage: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
enum VersionsCommand {
    /// The kept Deluxe versions, each with its disc and texture pack sizes.
    List {
        #[arg(long, default_value = "madden09")]
        game: String,
    },
    /// Remove old versions: each one's disc image and the texture pack it
    /// names, together. Prints what it would remove and the space it frees,
    /// and removes nothing without --yes.
    Prune {
        #[arg(long, default_value = "madden09")]
        game: String,
        /// The versions to remove.
        #[arg(required = true)]
        versions: Vec<String>,
        /// The stock disc, so it is never removed even if it sits there.
        #[arg(long)]
        stock: Option<PathBuf>,
        /// Yes: remove them.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand, Debug)]
enum VersionFilesCommand {
    /// Download a Deluxe release's pnach files and roster memory card, each
    /// checked against the checksum the release published.
    Fetch {
        #[arg(long, default_value = "madden09")]
        game: String,
        /// The release tag, for example v0.6.1-beta.
        #[arg(long)]
        tag: String,
        /// Where to keep them. Defaults to games/<game>/releases/<tag> under the data root.
        #[arg(long)]
        into: Option<PathBuf>,
    },
    /// Install a version's pnach set and roster card into the launcher's
    /// PenguinScreen2 folder. Never while PenguinScreen2 runs; never over a
    /// card or a cheat file the launcher did not put there.
    Install {
        #[arg(long, default_value = "madden09")]
        game: String,
        /// The version, as the update chain names it (0.6.1).
        #[arg(long)]
        version: String,
        /// The PenguinScreen2 AppImage, so a running one is found first.
        #[arg(long)]
        runtime: PathBuf,
        /// A folder `version-files fetch` filled; its files are checked again.
        #[arg(long)]
        from_release: Option<PathBuf>,
        /// A pnach file of the version's set. Repeat for more.
        #[arg(long)]
        pnach: Vec<PathBuf>,
        /// The roster memory card.
        #[arg(long)]
        card: Option<PathBuf>,
        /// The card's published SHA-256.
        #[arg(long)]
        card_sha256: Option<String>,
        /// The version's CRC, when the launcher has not booted it yet.
        #[arg(long)]
        crc: Option<String>,
        /// The emulator user folder (defaults to the launcher's own).
        #[arg(long)]
        user_dir: Option<PathBuf>,
        /// When no memory card slot is free, put the roster card into a slot
        /// that names no card (one you ejected). Without it the launcher
        /// asks and installs nothing.
        #[arg(long)]
        use_ejected_slot: bool,
    },
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Where everything lives on this machine, and whether a launcher is running.
    Status,


    /// Build a Deluxe version from the player's stock disc: check the disc
    /// against the game's update chain, apply the team's xdelta, check the
    /// result, and keep it in its own file named by version. The stock disc
    /// is only read.
    ImportGame {
        /// The game profile: madden09.
        #[arg(long, default_value = "madden09")]
        game: String,
        /// The player's stock disc image.
        #[arg(long)]
        iso: PathBuf,
        /// The version to build. Defaults to the chain's newest.
        #[arg(long)]
        to: Option<String>,
        /// Read the update chain from this file instead of downloading it.
        #[arg(long)]
        chain: Option<PathBuf>,
        /// A folder that already holds the chain's patch files by name.
        #[arg(long)]
        patch_dir: Option<PathBuf>,
        /// Never download a patch; refuse when one is missing.
        #[arg(long)]
        no_download: bool,
        /// The xdelta3 program. Defaults to xdelta3 on the search path.
        #[arg(long)]
        xdelta: Option<PathBuf>,
        /// The PenguinScreen2 AppImage. The release's roster card is installed
        /// into the emulator folder right after the import, before its first
        /// boot, and this is how a running PenguinScreen2 is found first.
        #[arg(long)]
        runtime: Option<PathBuf>,
        /// A folder `version-files fetch` filled for this version. Without
        /// it, the version's release is found and fetched.
        #[arg(long)]
        release_dir: Option<PathBuf>,
        /// Do not install the release's roster card.
        #[arg(long)]
        no_card: bool,
        /// The emulator user folder (defaults to the launcher's own).
        #[arg(long)]
        user_dir: Option<PathBuf>,
    },

    /// Bring a kept Deluxe version up to a newer one along the update chain:
    /// from the kept version with the fewest steps (or one named with
    /// --from), by the chain's patches, into a NEW file. A kept version is
    /// never changed; each step's result is checked against the chain.
    UpdateGame {
        /// The game profile: madden09.
        #[arg(long, default_value = "madden09")]
        game: String,
        /// The kept version file to start from. Defaults to the kept version
        /// with the fewest steps to the target.
        #[arg(long)]
        from: Option<PathBuf>,
        /// The version to reach. Defaults to the chain's newest.
        #[arg(long)]
        to: Option<String>,
        /// Your stock disc, used only when no kept version leads to the target.
        #[arg(long)]
        stock: Option<PathBuf>,
        /// Read the update chain from this file instead of downloading it.
        #[arg(long)]
        chain: Option<PathBuf>,
        /// Download the update chain from this address instead of the game's own.
        #[arg(long)]
        chain_url: Option<String>,
        /// A folder that already holds the chain's patch files by name.
        #[arg(long)]
        patch_dir: Option<PathBuf>,
        /// Never download a patch; refuse when one is missing.
        #[arg(long)]
        no_download: bool,
        /// The xdelta3 program. Defaults to xdelta3 on the search path.
        #[arg(long)]
        xdelta: Option<PathBuf>,
    },

    /// PenguinScreen2 from its own releases: check for a new one, install it
    /// beside the ones you keep, choose which one plays, remove one.
    Ps2 {
        #[command(subcommand)]
        what: Ps2Command,
    },

    /// The launcher updating itself from its own GitHub releases.
    LauncherUpdate {
        #[command(subcommand)]
        what: LauncherUpdateCommand,
    },

    /// Boot the game, watch it, and record how the session ended.
    Play {
        /// The game image to boot.
        #[arg(long)]
        iso: PathBuf,
        /// The emulator executable: the PenguinScreen2 AppImage.
        #[arg(long)]
        runtime: PathBuf,
        /// The game profile: madden09.
        #[arg(long, default_value = "madden09")]
        game: String,
        /// The folder holding your own PlayStation 2 BIOS (madden09). Needed
        /// on the first launch; remembered in the emulator settings after.
        #[arg(long)]
        bios: Option<PathBuf>,
        /// Start windowed instead of fullscreen.
        #[arg(long)]
        windowed: bool,
        /// The emulator's user folder to boot against. madden09: defaults to
        /// the launcher's own PenguinScreen2 folder, and a folder that holds
        /// your own PenguinScreen2 or PCSX2 settings is refused.
        #[arg(long)]
        user_dir: Option<PathBuf>,
        /// Write the generated configuration and stop, without launching.
        #[arg(long)]
        dry_run: bool,
    },

    /// Recent play sessions, including ones that ended badly.
    Sessions,

    /// A PlayStation 2 game's texture pack: the pack the texture downloader
    /// installed, plus the JSGME mods turned on, composed into the folder
    /// PenguinScreen2 loads.
    Textures {
        #[command(subcommand)]
        what: TexturesCommand,
    },

    /// PlayStation 2 controllers: list them, or bind one by pressing its
    /// buttons and save the controls for it.
    Pads {
        #[command(subcommand)]
        what: PadsCommand,
    },

    /// A Deluxe version's own files: its pnach set, the per-game settings
    /// that turn it on, and the release's roster memory card.
    VersionFiles {
        #[command(subcommand)]
        what: VersionFilesCommand,
    },

    /// The kept Deluxe versions, and pruning old ones (disc and pack together).
    Versions {
        #[command(subcommand)]
        what: VersionsCommand,
    },


    /// Where first run got to, and what it still has to ask.
    Onboarding,


}


fn main() -> std::process::ExitCode {
    // A reader that goes away is not a fault. `mdlctl status | head`
    // closes the pipe after the first lines, and every println! after that
    // fails with a broken pipe, which the standard library turns into a
    // panic with a stack trace on stderr. The player sees a crash message
    // from a command that did exactly what was asked. So a failed print to
    // stdout exits quietly, and every other panic keeps the default report.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| info.payload().downcast_ref::<&str>().copied())
            .unwrap_or("");
        if message.starts_with("failed printing to stdout") {
            std::process::exit(0);
        }
        default_hook(info);
    }));

    // The same log the window writes, from the same place, so a person running
    // a recovery command and a player pressing a button leave their detail in
    // one file rather than in two or in none. It says nothing and it cannot
    // fail a command.
    mdl_core::logging::start(&Platform::detect());

    // NOT `mdl_core::layout::prepare_data_root` here. The window runs it
    // at its start, because the window is the product. This binary is also
    // what every end-to-end script runs on a developer's PC, often against a
    // scratch data root, so it touches the real roots only when told to.

    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> mdl_core::Result<std::process::ExitCode> {
    let platform = Platform::detect();
    match cli.command {
        Command::Status => status(&platform),
        Command::Sessions => sessions(&platform),
        Command::Textures { what } => textures(&platform, what),
        Command::Pads { what } => pads(&platform, what),
        Command::VersionFiles { what } => version_files(&platform, what),
        Command::Versions { what } => versions(&platform, what),
        Command::Ps2 { what } => ps2(&platform, what),
        Command::LauncherUpdate { what } => launcher_update(&platform, what),
        Command::UpdateGame { game, from, to, stock, chain, chain_url, patch_dir, no_download, xdelta } => update_game(
            &platform,
            &game,
            UpdateGameArgs { from, to, stock, chain, chain_url, supply: mdl_core::game_import::PatchSupply { dir: patch_dir, download: !no_download, xdelta } },
        ),
        Command::ImportGame {
            game,
            iso,
            to,
            chain,
            patch_dir,
            no_download,
            xdelta,
            runtime,
            release_dir,
            no_card,
            user_dir,
        } => {
            let card = (!no_card).then_some(ImportCard { runtime, release_dir, user_dir });
            import_game(&platform, &game, &iso, to.as_deref(), chain.as_deref(), patch_dir, !no_download, xdelta, card)
        }
        Command::Play {
            iso,
            runtime,
            game,
            bios,
            windowed,
            dry_run,
            user_dir,
        } => {
            let Some(profile) = mdl_core::game_profile::by_id(&game) else {
                eprintln!("unknown game {game:?}. Use madden09.");
                return Ok(PROBLEM);
            };
            play(
                &platform,
                &iso,
                &runtime,
                !windowed,
                dry_run,
                user_dir.as_deref(),
                profile,
                bios,
            )
        }
        Command::Onboarding => onboarding(&platform),
    }
}

fn version_files(platform: &Platform, what: VersionFilesCommand) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::version_files as vf;
    let profile_for = |game: &str| mdl_core::game_profile::by_id(game).filter(|p| p.emulator == mdl_core::game_profile::Emulator::PenguinScreen2);
    match what {
        VersionFilesCommand::Fetch { game, tag, into } => {
            let Some(profile) = profile_for(&game) else {
                eprintln!("{game:?} is not a PlayStation 2 game profile. Use madden09.");
                return Ok(PROBLEM);
            };
            let Some(api) = vf::release_api(profile) else {
                eprintln!("This game publishes no releases the launcher reads.");
                return Ok(PROBLEM);
            };
            let dir = match into {
                Some(d) => d,
                None => platform.paths.data_root()?.join("games").join(profile.id).join("releases").join(&tag),
            };
            let files = vf::fetch_release_files(api, &tag)?;
            let got = vf::download(&files, &dir)?;
            for (f, p) in files.iter().zip(&got) {
                println!("{:<11} {}  sha256 {}", format!("{:?}", f.kind), p.display(), f.sha256);
            }
            if !files.iter().any(|f| f.kind == vf::ReleaseKind::Pnach) {
                println!("This release ships no pnach file.");
            }
            println!("Kept in {}", dir.display());
            Ok(OK)
        }
        VersionFilesCommand::Install { game, version, runtime, from_release, mut pnach, card, card_sha256, crc, user_dir, use_ejected_slot } => {
            let Some(profile) = profile_for(&game) else {
                eprintln!("{game:?} is not a PlayStation 2 game profile. Use madden09.");
                return Ok(PROBLEM);
            };
            let mut card = card.map(|c| (c, card_sha256.clone()));
            if let Some(dir) = &from_release {
                let (p, c) = vf::fetched(dir)?;
                pnach.extend(p);
                if card.is_none() {
                    card = c;
                }
            }
            let crc = match crc {
                Some(c) => Some(c),
                None => mdl_core::game_profile::known_versions(&platform.paths.data_root()?, profile)?
                    .into_iter()
                    .find(|v| v.version.as_deref() == Some(version.as_str()))
                    .and_then(|v| v.crc),
            };
            let dir = match user_dir {
                Some(d) => std::path::absolute(&d).map_err(|source| mdl_core::Error::Io { path: d.clone(), source })?,
                None => mdl_core::session::managed_penguinscreen2_dir(platform)?,
            };
            let Startup::Owner(_lock) = Supervisor::acquire(platform)? else {
                println!("Another launcher is running and owns this install. Close it and try again; nothing was changed.");
                return Ok(PROBLEM);
            };
            let req = vf::Request {
                emu_root: dir.join("PenguinScreen2"),
                serial: profile.game_id.to_string(),
                crc,
                version,
                pnach,
                card,
                use_ejected_slot,
            };
            match vf::install(&runtime, &req) {
                Ok(report) => {
                    for line in report.explain() {
                        println!("{line}");
                    }
                    if let Some(gs) = &report.game_settings {
                        println!("Game settings  {}", gs.display());
                    }
                    Ok(OK)
                }
                Err(e) if vf::ejected_slot_question(&e).is_some() => {
                    eprintln!("{} Nothing was installed. To put it there, run this again with --use-ejected-slot.", e.player_message());
                    Ok(PROBLEM)
                }
                Err(e) => {
                    eprintln!("{}", e.player_message());
                    Ok(PROBLEM)
                }
            }
        }
    }
}

fn textures(platform: &Platform, what: TexturesCommand) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::mods::penguinscreen2 as pack;
    let settings_path = mdl_core::settings::settings_path(platform)?;
    let mut settings = mdl_core::settings::Settings::load(&settings_path)?;
    let profile_for = |game: &str| mdl_core::game_profile::by_id(game).filter(|p| p.emulator == mdl_core::game_profile::Emulator::PenguinScreen2);
    let emulator_data = || -> mdl_core::Result<PathBuf> { Ok(mdl_core::session::managed_penguinscreen2_dir(platform)?.join("PenguinScreen2")) };
    match what {
        TexturesCommand::Use { mods_dir, mods, no_mods, packs, downloader } => {
            if let Some(d) = mods_dir {
                settings.texture_mods_dir = Some(std::fs::canonicalize(&d).map_err(|source| mdl_core::Error::Io { path: d.clone(), source })?);
            }
            if no_mods {
                settings.texture_mods.clear();
            } else if !mods.is_empty() {
                settings.texture_mods = mods;
            }
            for p in packs {
                let Some((version, base)) = p.split_once('=') else {
                    eprintln!("--pack takes VERSION=PACK, e.g. 0.6=madden09deluxe-0-6-1.");
                    return Ok(PROBLEM);
                };
                if base.is_empty() {
                    settings.texture_packs.remove(version);
                } else if !pack::is_pack_base(base) {
                    eprintln!("{base:?} is not a texture pack name PenguinScreen2 accepts (lowercase letters, digits, single hyphens).");
                    return Ok(PROBLEM);
                } else {
                    settings.texture_packs.insert(version.to_string(), base.to_string());
                }
            }
            if let Some(d) = downloader {
                settings.texture_downloader = Some(d);
            }
            settings.save(&settings_path)?;
            println!("Mods folder     {}", pack::mods_root(&settings, &emulator_data()?, "SLUS-21770", pack::DELUXE_PACK_NAME).display());
            println!("JSGME mods on   {}", if settings.texture_mods.is_empty() { "(none)".to_string() } else { settings.texture_mods.join(", ") });
            for (v, b) in &settings.texture_packs {
                println!("Pack for {v:<7}{b}");
            }
            println!("Downloader      {}", settings.texture_downloader.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "(not set)".into()));
            Ok(OK)
        }
        TexturesCommand::OwnFolder { path, usual } => {
            let emu = emulator_data()?;
            if path.is_some() || usual {
                println!("{}", mdl_core::player_ps2::choose(&emu, path.as_deref(), "SLUS-21770")?);
            }
            let chosen = mdl_core::player_ps2::read_chosen(&emu);
            match mdl_core::player_ps2::own_data_root(&emu) {
                Some(f) => println!("PenguinScreen2 folder  {}{}", f.display(), if chosen.folder.is_some() { " (chosen)" } else { " (the usual folder)" }),
                None => println!("PenguinScreen2 folder  not known"),
            }
            if let Some(prev) = chosen.previous {
                println!("The texture pack is still in {} and moves at the next Play.", prev.display());
            }
            Ok(OK)
        }
        TexturesCommand::PackFolder { path, theirs } => {
            let emu = emulator_data()?;
            if path.is_some() || theirs {
                println!("{}", mdl_core::player_ps2::choose_textures(&emu, path.as_deref(), "SLUS-21770")?);
            }
            let chosen = mdl_core::player_ps2::textures_chosen(&emu);
            match mdl_core::player_ps2::own_textures_root(&emu) {
                Some(f) => println!("Texture pack folder  {}{}", f.display(), if chosen { " (chosen)" } else { " (your PenguinScreen2's own)" }),
                None => println!("Texture pack folder  not known"),
            }
            if let Some((prev, _)) = mdl_core::player_ps2::previous_pack_dir(&emu, "SLUS-21770") {
                println!("The texture pack is still in {} and moves at the next Play.", prev.display());
            }
            Ok(OK)
        }
        TexturesCommand::Mods { game, version } => {
            let Some(profile) = profile_for(&game) else {
                eprintln!("{game:?} is not a PlayStation 2 game profile. Use madden09.");
                return Ok(PROBLEM);
            };
            let root = pack::mods_root(&settings, &emulator_data()?, profile.game_id, &pack::pack_base_for(&settings, &version));
            for name in mdl_core::jsgme::deluxe_mod_names(&root)? {
                let on = if settings.texture_mods.contains(&name) { "on " } else { "   " };
                println!("{on} {name}");
            }
            Ok(OK)
        }
        TexturesCommand::Apply { game, version, dry_run } => {
            let Some(profile) = profile_for(&game) else {
                eprintln!("{game:?} is not a PlayStation 2 game profile. Use madden09.");
                return Ok(PROBLEM);
            };
            let Some(req) = pack::session_request(&settings, &emulator_data()?, profile.game_id, &version)? else {
                eprintln!("Version {version}'s texture pack ({}) is not installed. Install it with the texture downloader first.", pack::pack_base_for(&settings, &version));
                return Ok(PROBLEM);
            };
            let plan = pack::plan_mods(&req)?;
            println!("Pack folder  {}", plan.pack.display());
            println!("Mods         {}", if plan.mods.is_empty() { "none".to_string() } else { plan.mods.join(", ") });
            println!("Place        {} file(s); hide {} pack file(s) a mod's texture replaces", plan.place.len(), plan.hide.len());
            for f in &plan.already_there {
                println!("Already      {f} (not placed by the launcher; left as it is)");
            }
            for (m, f) in &plan.not_textures {
                println!("Not placed   {m}: {f} (not under replacements/)");
            }
            if dry_run {
                println!("Dry run. Nothing was changed.");
                return Ok(OK);
            }
            let Startup::Owner(lock) = Supervisor::acquire(platform)? else {
                println!("Another launcher is running and owns this install. Close it and try again; nothing was changed.");
                return Ok(PROBLEM);
            };
            let report = pack::apply_mods(&lock, &plan)?;
            println!("{}", report.explain());
            for p in &report.left_alone {
                println!("left alone   {}", p.display());
            }
            Ok(OK)
        }
        TexturesCommand::OpenDownloader { git_ref, game, version } => {
            let args = match (&git_ref, profile_for(&game)) {
                (Some(r), Some(profile)) => pack::downloader_args(
                    &pack::textures_root_in_use(&emulator_data()?, profile.game_id),
                    r,
                    version.as_deref().map(|v| pack::pack_base_for(&settings, v)).as_deref(),
                )
                .into_iter()
                .collect::<Vec<_>>(),
                (Some(_), None) => {
                    eprintln!("{game:?} is not a PlayStation 2 game profile. Use madden09.");
                    return Ok(PROBLEM);
                }
                (None, Some(profile)) if version.is_some() => {
                    let v = version.as_deref().unwrap_or_default();
                    let Some(url) = profile.update_chain_url else {
                        eprintln!("{game:?} has no update chain, so the texture release for {v} is not known. Give --ref.");
                        return Ok(PROBLEM);
                    };
                    let (newest, pinned) = match mdl_core::update_chain::fetch(url) {
                        Ok(chain) => {
                            let pinned = chain.min_textures_for(v);
                            (chain.latest_version, pinned)
                        }
                        Err(e) => {
                            eprintln!("The Deluxe update list could not be read, so the texture release for {v} is not known: {e}");
                            return Ok(PROBLEM);
                        }
                    };
                    let textures = pack::textures_root_in_use(&emulator_data()?, profile.game_id);
                    let Some(args) =
                        mdl_core::texture_downloader::request_for(true, &textures, Some(v), &newest, pinned.as_deref(), &settings)
                    else {
                        eprintln!("Deluxe {v} has no texture release to name. Give --ref.");
                        return Ok(PROBLEM);
                    };
                    println!(
                        "Deluxe {v}: the team's {} (the newest version is {newest}).",
                        mdl_core::texture_downloader::release_words(
                            &mdl_core::texture_downloader::pack_ref_for(v, &newest, pinned.as_deref()).unwrap_or_default()
                        )
                    );
                    args
                }
                (None, _) => Vec::new(),
            };
            let pid = pack::start_downloader_with(settings.texture_downloader.as_deref(), &args)?;
            println!("Started the texture downloader (process {pid}). The launcher applies the mods the next time a game starts.");
            Ok(OK)
        }
    }
}

fn launcher_update(platform: &Platform, what: LauncherUpdateCommand) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::launcher_update as lu;
    let Some(os) = mdl_core::ps2_release::Os::this() else {
        eprintln!("Launcher releases are for Linux and Windows.");
        return Ok(PROBLEM);
    };
    let current = mdl_core::build_version();
    let http = mdl_core::net::UreqHttp::new(&format!("Madden Deluxe Launcher/{current}"));
    match what {
        LauncherUpdateCommand::Check { source } => {
            let c = lu::check(&http, &lu::source(source.as_deref()), os, current);
            println!("This     {current}");
            match &c.latest {
                Some(r) => println!("Newest   {} ({})", r.version, r.program.name),
                None => println!("Newest   unknown: {}", c.note.as_deref().unwrap_or("")),
            }
            println!("{}", if c.offer { "A newer launcher is available. Update with: launcher-update apply" } else { "No update to offer." });
            Ok(std::process::ExitCode::SUCCESS)
        }
        LauncherUpdateCommand::Apply { source, appimage } => {
            let exe = std::env::current_exe().map_err(|source| mdl_core::Error::Io { path: PathBuf::from("current_exe"), source })?;
            let appimage_env = appimage.map(|p| p.display().to_string()).or_else(|| std::env::var("APPIMAGE").ok());
            if let Some(why) = lu::cannot_replace_itself(os, &exe, appimage_env.as_deref()) {
                eprintln!("{why}");
                return Ok(PROBLEM);
            }
            let release = match lu::latest(&http, &lu::source(source.as_deref()), os) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(PROBLEM);
                }
            };
            if !lu::newer(&release.version, current) {
                println!("No update to offer: the newest release is {} and this is {current}.", release.version);
                return Ok(std::process::ExitCode::SUCCESS);
            }
            match os {
                mdl_core::ps2_release::Os::Windows => {
                    let installer = lu::update_windows(&http, &release, &platform.paths.data_root()?)?;
                    println!("Checked  {}", installer.display());
                    println!("The installer is updating the launcher to {} and will start it when it is done.", release.version);
                }
                mdl_core::ps2_release::Os::Linux => {
                    let Some(current_file) = lu::running_appimage(appimage_env.as_deref()) else {
                        eprintln!("No AppImage to replace.");
                        return Ok(PROBLEM);
                    };
                    let ran = lu::update_appimage(&http, &release, &current_file)?;
                    println!("Updated  {} to {} (the old one is kept as .previous).", ran.display(), release.version);
                }
            }
            Ok(std::process::ExitCode::SUCCESS)
        }
    }
}

fn ps2(platform: &Platform, what: Ps2Command) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::ps2_release as pr;
    let Some(os) = pr::Os::this() else {
        eprintln!("PenguinScreen2 releases are for Linux and Windows.");
        return Ok(PROBLEM);
    };
    let data = platform.paths.data_root()?;
    let root = pr::root(&data);
    let settings_path = mdl_core::settings::settings_path(platform)?;
    let mut settings = mdl_core::settings::Settings::load(&settings_path)?;
    let in_use = settings.runtime_exe.clone();
    let http = mdl_core::net::UreqHttp::new(&format!("Madden Deluxe Launcher/{}", env!("CARGO_PKG_VERSION")));
    let print_kept = |kept: &[pr::Kept]| {
        if kept.is_empty() {
            println!("Kept     none");
        }
        for k in kept {
            let mark = if in_use.as_deref().is_some_and(|p| p == k.program) { "  (plays)" } else { "" };
            println!("Kept     {}  {}{mark}", k.version, k.program.display());
        }
    };
    match what {
        Ps2Command::Check { source } => {
            let src = pr::source(source.as_deref());
            let c = pr::check(&http, &src, &root, in_use.as_deref(), os);
            match &c.latest {
                Some(r) => println!("Newest   {} ({})", r.version, r.program.name),
                None => println!("Newest   unknown: {}", c.note.as_deref().unwrap_or("")),
            }
            print_kept(&c.kept);
            if c.offer {
                println!("A newer PenguinScreen2 is available. Install it with: ps2 install");
            } else {
                println!("No update to offer.");
            }
            Ok(std::process::ExitCode::SUCCESS)
        }
        Ps2Command::Install { source, use_it } => {
            let src = pr::source(source.as_deref());
            let release = match pr::latest(&http, &src, os) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(PROBLEM);
                }
            };
            match pr::install(&http, &root, &release) {
                Ok(k) => {
                    println!("Kept     PenguinScreen2 {} at {}", k.version, k.program.display());
                    println!("sha256   {} ({} line checked)", k.asset_sha256, pr::SUMS_ASSET);
                    if use_it {
                        settings.runtime_exe = Some(k.program.clone());
                        settings.save(&settings_path)?;
                        println!("It now plays.");
                    } else {
                        println!("The version that plays is unchanged. Choose it with: ps2 use {}", k.version);
                    }
                    Ok(std::process::ExitCode::SUCCESS)
                }
                Err(e) => {
                    eprintln!("{e}");
                    Ok(PROBLEM)
                }
            }
        }
        Ps2Command::List => {
            print_kept(&pr::kept(&root));
            Ok(std::process::ExitCode::SUCCESS)
        }
        Ps2Command::Use { version } => match pr::select(&root, &version) {
            Ok(k) => {
                settings.runtime_exe = Some(k.program.clone());
                settings.save(&settings_path)?;
                println!("PenguinScreen2 {} now plays: {}", k.version, k.program.display());
                Ok(std::process::ExitCode::SUCCESS)
            }
            Err(e) => {
                eprintln!("{e}");
                Ok(PROBLEM)
            }
        },
        Ps2Command::Remove { version } => match pr::remove(&root, &version, in_use.as_deref()) {
            Ok(()) => {
                println!("Removed PenguinScreen2 {version}.");
                Ok(std::process::ExitCode::SUCCESS)
            }
            Err(e) => {
                eprintln!("{e}");
                Ok(PROBLEM)
            }
        },
    }
}

struct UpdateGameArgs {
    from: Option<PathBuf>,
    to: Option<String>,
    stock: Option<PathBuf>,
    chain: Option<PathBuf>,
    chain_url: Option<String>,
    supply: mdl_core::game_import::PatchSupply,
}

fn update_game(platform: &Platform, game: &str, a: UpdateGameArgs) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::game_import as gi;
    use mdl_core::update_chain::UpdateChain;
    let Some(profile) = mdl_core::game_profile::by_id(game) else {
        eprintln!("unknown game {game:?}. Use madden09.");
        return Ok(PROBLEM);
    };
    let chain = match (&a.chain, a.chain_url.as_deref().or(profile.update_chain_url)) {
        (Some(file), _) => UpdateChain::parse(&std::fs::read(file)?),
        (None, Some(url)) => mdl_core::update_chain::fetch(url),
        (None, None) => {
            eprintln!("{} is not updated through an update chain.", profile.title);
            return Ok(PROBLEM);
        }
    };
    let chain = match chain {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return Ok(PROBLEM);
        }
    };
    let data = platform.paths.data_root()?;
    println!("Game     {} ({})", profile.title, profile.game_id);
    println!("Target   {}", a.to.as_deref().unwrap_or(&chain.latest_version));
    for (path, version) in gi::kept_versions(&data, profile, &chain) {
        println!("Kept     {version}  {}", path.display());
    }
    let result = match &a.from {
        Some(kept) => gi::update_from_kept(profile, &chain, kept, a.to.as_deref(), &a.supply, &data, |s| println!("  {s}")),
        None => gi::update_to(profile, &chain, &data, a.stock.as_deref(), a.to.as_deref(), &a.supply, |s| println!("  {s}")),
    };
    let done = match result {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            eprintln!("Every version you keep is as it was.");
            return Ok(PROBLEM);
        }
    };
    // The disc's CRC, from the image: checked against the chain's when it
    // lists one, recorded either way; a refused new file is removed.
    match mdl_core::game_profile::finish_import(&data, profile, &chain, &done)? {
        Ok(c) => println!("CRC      {} ({} boots it)", c.crc, c.elf),
        Err(e) => {
            eprintln!("{e}");
            return Ok(PROBLEM);
        }
    }
    if done.reused {
        println!("Version {} is already kept and still matches.", done.version);
    } else {
        println!("Built version {} with {}.", done.version, done.applied.join(", then "));
    }
    println!("Image    {}", done.path.display());
    println!("sha256   {}", done.sha256);
    Ok(std::process::ExitCode::SUCCESS)
}

fn versions(platform: &Platform, what: VersionsCommand) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::kept_versions as kept;
    let settings = mdl_core::settings::Settings::load(&mdl_core::settings::settings_path(platform)?)?;
    let data = platform.paths.data_root()?;
    let emulator_data = mdl_core::session::managed_penguinscreen2_dir(platform)?.join("PenguinScreen2");
    let gb = |b: u64| format!("{:.1} GB", b as f64 / 1_000_000_000.0);
    let (VersionsCommand::List { game } | VersionsCommand::Prune { game, .. }) = &what;
    let Some(profile) = mdl_core::game_profile::by_id(game) else {
        eprintln!("unknown game {game:?}. Use madden09.");
        return Ok(PROBLEM);
    };
    let list = kept::kept_versions(&data, profile, &settings, &emulator_data)?;
    match what {
        VersionsCommand::List { .. } => {
            for v in &list {
                let pack = match (&v.pack, &v.pack_problem) {
                    (Some(p), _) => format!("{} ({})", p.display(), gb(v.pack_bytes)),
                    (None, Some(why)) => format!("{}: {why}", v.pack_base),
                    (None, None) => format!("{} (not installed)", v.pack_base),
                };
                println!("{:<14} disc {} ({})  pack {pack}", v.version, v.disc.display(), gb(v.disc_bytes));
            }
            if list.is_empty() {
                println!("No Deluxe versions are kept.");
            }
            Ok(OK)
        }
        VersionsCommand::Prune { versions, stock, yes, .. } => {
            let plan = kept::plan_prune(&list, &versions, settings.game_path.as_deref(), stock.as_deref())?;
            println!("{}", plan.question());
            // Each version's cheat files go with its disc:
            // the launcher's own, by its record and the version's CRC.
            let serial = profile.game_id.to_string();
            let known = mdl_core::game_profile::known_versions(&data, profile)?;
            let crc_of = |version: &str| known.iter().find(|k| k.version.as_deref() == Some(version)).and_then(|k| k.crc.clone());
            let pruned: Vec<String> = plan.versions.iter().map(|v| v.version.clone()).collect();
            let kept: Vec<(String, Option<String>)> =
                list.iter().filter(|v| !pruned.contains(&v.version)).map(|v| (v.version.clone(), crc_of(&v.version))).collect();
            let mut cheats: Vec<(PathBuf, String)> = Vec::new();
            for v in &plan.versions {
                let Some(crc) = crc_of(&v.version) else { continue };
                // Two versions can share a CRC (0.6 and 0.6.1): the cheat
                // files are the kept one's too, and stay.
                if let Some(other) = shares_crc(&kept, &crc) {
                    println!("{}: its cheat files stay, because {other} is kept and uses the same game code.", v.version);
                    continue;
                }
                let removal = mdl_core::version_files::plan_removal(&emulator_data, &serial, &crc)?;
                for line in removal.preview(&v.version) {
                    println!("{line}");
                }
                if !removal.is_empty() {
                    cheats.push((v.disc.clone(), crc));
                }
            }
            if !yes {
                println!("Nothing was removed. Run again with --yes to remove them.");
                return Ok(OK);
            }
            let Startup::Owner(lock) = Supervisor::acquire(platform)? else {
                println!("Another launcher is running and owns this install. Close it and try again; nothing was removed.");
                return Ok(PROBLEM);
            };
            // Before anything is removed: cheat files are not touched while
            // the emulator runs, so a running one stops the whole prune.
            if let (false, Some(exe)) = (cheats.is_empty(), settings.runtime_exe.as_deref()) {
                if let Err(e) = mdl_core::runtime::ensure_emulator_idle(exe, mdl_core::game_profile::Emulator::PenguinScreen2) {
                    eprintln!("{} Nothing was removed.", e.player_message());
                    return Ok(PROBLEM);
                }
            }
            let remove_cheats = |discs: &[PathBuf]| -> mdl_core::Result<()> {
                for (_, crc) in cheats.iter().filter(|(d, _)| discs.contains(d)) {
                    for line in mdl_core::version_files::remove_version_in(&emulator_data, &serial, crc)?.explain() {
                        println!("{line}");
                    }
                }
                Ok(())
            };
            // The launcher's conversion files of the versions whose discs went.
            let remove_profiles = |discs: &[PathBuf]| {
                for v in plan.versions.iter().filter(|v| discs.contains(&v.disc)) {
                    for line in mdl_core::session::remove_version_conversions(&emulator_data, &serial, &v.version) {
                        println!("{line}");
                    }
                }
            };
            let report = match kept::apply_prune(&lock, &plan) {
                Ok(report) => report,
                Err(stopped) => {
                    // A prune that stopped part-way still tells the player
                    // what it removed and kept, then the error, as before.
                    let done = &stopped.done;
                    if !done.discs.is_empty() || !done.packs.is_empty() {
                        println!(
                            "Before it stopped, the prune removed {} disc(s) and {} pack(s), {}.",
                            done.discs.len(),
                            done.packs.len(),
                            gb(done.bytes)
                        );
                    }
                    for note in &done.notes {
                        println!("{note}");
                    }
                    // The discs it did remove take their cheat and conversion files with them.
                    remove_profiles(&done.discs);
                    if let Err(e) = remove_cheats(&done.discs) {
                        eprintln!("{}", e.player_message());
                    }
                    return Err(stopped.into());
                }
            };
            println!("Removed {} disc(s) and {} pack(s), {}.", report.discs.len(), report.packs.len(), gb(report.bytes));
            // What the prune kept where it was, or under a new name (Windows
            // only; empty elsewhere): the player is told, one line each.
            for note in &report.notes {
                println!("{note}");
            }
            remove_profiles(&report.discs);
            remove_cheats(&report.discs)?;
            Ok(OK)
        }
    }
}

const OK: std::process::ExitCode = std::process::ExitCode::SUCCESS;
const PROBLEM: std::process::ExitCode = std::process::ExitCode::FAILURE;


fn status(platform: &Platform) -> mdl_core::Result<std::process::ExitCode> {
    println!("Platform      {}", mdl_core::CURRENT_PLATFORM);
    // Named before the roots, because it is what decides them. A tester
    // pasting this output is telling us which launcher they mean.
    println!("Channel       {}", mdl_core::Channel::detect().explain());

    let install = platform.paths.install_root()?;
    let data = platform.paths.data_root()?;
    println!("Install root  {}", install.display());
    println!("Data root     {}", data.display());

    // The single most important property of the layout, checked on the real
    // machine rather than only in a test. An uninstaller deletes the install
    // root, and the data root holds the memory cards.
    if data.starts_with(&install) {
        println!();
        println!("PROBLEM: the data root is inside the install root.");
        println!("Uninstalling would delete the player's memory cards.");
        return Ok(PROBLEM);
    }
    println!(
        "              (data root is outside the install root, so uninstall cannot eat saves)"
    );

    println!();
    println!("Data directories");
    for dir in DataDir::ALL {
        let path = data.join(dir.relative());
        let mark = if path.exists() { "present" } else { "-" };
        println!("  {:<24} {}", dir.relative(), mark);
    }

    println!();
    match Supervisor::acquire(platform)? {
        Startup::Owner(s) => {
            println!("Launcher      not running (this process took the lock)");
            if let Some(lost) = s.recover_unfinished()? {
                println!();
                println!("Recovered an unfinished session from {}.", lost.started_ms);
                println!("The launcher stopped while the game was running.");
            }
        }
        Startup::AlreadyRunning { lock_path } => {
            println!(
                "Launcher      RUNNING, lock held at {}",
                lock_path.display()
            );
        }
    }

    Ok(OK)
}

fn pads(platform: &Platform, what: PadsCommand) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::controller::bind;
    use mdl_core::sdl_input;
    if let PadsCommand::Reset { port, user_dir } = &what {
        return pads_reset(platform, *port, user_dir.clone());
    }
    let user_dir = match &what {
        PadsCommand::List { user_dir } | PadsCommand::Bind { user_dir, .. } => user_dir.clone(),
        PadsCommand::Reset { .. } => None,
    };
    let setup = sdl_input::setup_for(platform, user_dir)?;
    let inis = setup.inis.clone().unwrap_or_default();
    let saved = bind::Saved::load(&inis.join(bind::SAVED_FILE));
    // SDL itself, started as PenguinScreen2 starts it.
    let mut session = match sdl_input::Session::start(&setup) {
        Ok(s) => s,
        Err(why) => {
            eprintln!("The launcher could not start SDL ({why}).");
            if matches!(what, PadsCommand::Bind { .. }) {
                eprintln!("Binding by pressing buttons needs it. Nothing was saved.");
                return Ok(PROBLEM);
            }
            eprintln!("These are the launcher's own reading of the system; PenguinScreen2 may number them differently.");
            let view = mdl_core::devices::sdl::view_with_settings(&setup.player_hints);
            for p in &view.pads {
                println!("{}  {}{}", p.device(), p.name, if p.recognised { "" } else { ", no layout" });
            }
            return Ok(OK);
        }
    };
    match what {
        PadsCommand::Reset { .. } => Ok(OK),
        PadsCommand::List { .. } => {
            println!("SDL {} ({:?} controller database, {} mappings)", session.library.display(), session.db, session.mappings);
            if session.devices.is_empty() {
                println!("No controller was found.");
            }
            for d in &session.devices {
                let p = d.pad();
                println!(
                    "{}  {} ({:04x}:{:04x}{}){}{}",
                    p.device(),
                    d.name,
                    p.vendor,
                    p.product,
                    if p.uniq.is_empty() { String::new() } else { format!(", {}", p.uniq) },
                    if p.recognised { ", gamepad" } else { ", joystick" },
                    if saved.for_pad(&p).is_some() { ", controls saved" } else { "" },
                );
            }
            for line in sdl_input::describe(&session).values() {
                println!("  {line}");
            }
            Ok(OK)
        }
        PadsCommand::Bind { pad, seconds, .. } => {
            let chosen = match &pad {
                Some(name) => session.devices.iter().find(|d| d.pad().device().eq_ignore_ascii_case(name)),
                None if session.devices.len() == 1 => session.devices.first(),
                None => {
                    eprintln!("Name the controller with --pad (see `mdlctl pads list`).");
                    return Ok(PROBLEM);
                }
            };
            let Some(chosen) = chosen.map(|d| (d.number, d.gamepad, d.pad(), d.name.clone())) else {
                eprintln!("That controller is not connected (see `mdlctl pads list`).");
                return Ok(PROBLEM);
            };
            let (number, gamepad, pad, name) = chosen;
            println!("Binding {name} ({}). Press each button when asked; wait to leave one unbound.", pad.device());
            let mut reader = session.reader(number);
            let table = match bind::run(&mut reader, gamepad, std::time::Duration::from_secs(seconds), &mut |s| {
                println!("{s}")
            }) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("Reading the controller stopped ({e}). Nothing was saved.");
                    return Ok(PROBLEM);
                }
            };
            drop(session);
            let path = inis.join(bind::SAVED_FILE);
            let mut saved = bind::Saved::load(&path);
            saved.remember(&pad, table);
            std::fs::create_dir_all(&inis)
                .and_then(|()| saved.save(&path))
                .map_err(|source| mdl_core::Error::Io { path: path.clone(), source })?;
            println!(
                "Saved. The next Play uses these controls for this controller, unless its port keeps controls set \
                 in PenguinScreen2 or was cleared there."
            );
            Ok(OK)
        }
    }
}

fn pads_reset(platform: &Platform, port: u8, user_dir: Option<PathBuf>) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::controller::ps2::{reset_in, Reset};
    let dir = match user_dir {
        Some(d) => std::path::absolute(&d).map_err(|source| mdl_core::Error::Io { path: d.clone(), source })?,
        None => mdl_core::session::managed_penguinscreen2_dir(platform)?,
    };
    let Startup::Owner(_lock) = Supervisor::acquire(platform)? else {
        println!("A launcher or the game is running. Close it and try again; nothing was changed.");
        return Ok(PROBLEM);
    };
    match reset_in(&dir.join("PenguinScreen2").join("inis"), port) {
        Ok(Reset::Forgotten) => println!("Port {port} is the launcher's again: the next Play fills it."),
        Ok(Reset::AlreadyLauncher) => println!("Port {port} already belongs to the launcher; nothing to reset."),
        Ok(Reset::NothingToReset) => println!("Port {port} is empty and not recorded as cleared; nothing to reset."),
        Err(why) => {
            eprintln!("{why}");
            return Ok(PROBLEM);
        }
    }
    Ok(OK)
}

fn sessions(platform: &Platform) -> mdl_core::Result<std::process::ExitCode> {
    match Supervisor::acquire(platform)? {
        Startup::AlreadyRunning { .. } => {
            println!("A launcher is running. Session history is owned by that process.");
            Ok(OK)
        }
        Startup::Owner(s) => {
            if let Some(lost) = s.recover_unfinished()? {
                println!("Recovered an unfinished session (id {}).", lost.id);
                println!();
            }
            let history = s.history()?;
            if history.is_empty() {
                println!("No sessions recorded yet.");
                return Ok(OK);
            }
            println!("{} session(s), oldest first:", history.len());
            for r in &history {
                let dur = r
                    .duration_ms()
                    .map(|ms| format!("{:.1} min", ms as f64 / 60_000.0))
                    .unwrap_or_else(|| "unknown".to_string());
                println!(
                    "  {:<20} {:<8} {:<10} {:?}",
                    r.id,
                    format!("{:?}", r.build).to_lowercase(),
                    dur,
                    r.end.as_ref().map(|e| format!("{e:?}")).unwrap_or_default()
                );
            }
            Ok(OK)
        }
    }
}

/// How the import installs the release's roster card.
struct ImportCard {
    runtime: Option<PathBuf>,
    release_dir: Option<PathBuf>,
    user_dir: Option<PathBuf>,
}

/// The release's roster card into the emulator folder, right after the
/// import and before that folder's first boot
/// (`mdl_core::game_import::install_release_card`). Says what happened;
/// false when the card should have been installed and was not.
fn import_card(
    platform: &Platform,
    profile: &mdl_core::game_profile::GameProfile,
    version: &str,
    card: ImportCard,
    download: bool,
) -> mdl_core::Result<bool> {
    use mdl_core::version_files as vf;
    if vf::release_api(profile).is_none() {
        return Ok(true);
    }
    let Some(runtime) = card.runtime else {
        println!("The roster card was not installed: name the PenguinScreen2 AppImage with --runtime, so the launcher can check it is closed, and import again (the version you built is reused).");
        return Ok(false);
    };
    let dir = match card.release_dir {
        Some(d) => d,
        None if !download => {
            println!("The roster card was not installed: --no-download was given and no --release-dir.");
            return Ok(false);
        }
        None => {
            let Some(dir) = mdl_core::game_import::fetch_release_dir(&platform.paths.data_root()?, profile, version)? else {
                println!("No release of the team names version {version}, so there is no roster card to install.");
                return Ok(true);
            };
            dir
        }
    };
    let emu = match card.user_dir {
        Some(d) => std::path::absolute(&d).map_err(|source| mdl_core::Error::Io { path: d.clone(), source })?,
        None => mdl_core::session::managed_penguinscreen2_dir(platform)?,
    };
    let Startup::Owner(_lock) = Supervisor::acquire(platform)? else {
        println!("The roster card was not installed: another launcher is running and owns this install. Close it and import again.");
        return Ok(false);
    };
    match mdl_core::game_import::install_release_card(&runtime, &emu.join("PenguinScreen2"), profile, version, &dir, false) {
        Ok(Some(report)) => {
            for line in report.explain() {
                println!("{line}");
            }
            Ok(true)
        }
        Ok(None) => {
            println!("This version's release has no roster card.");
            Ok(true)
        }
        Err(e) if vf::ejected_slot_question(&e).is_some() => {
            println!(
                "The roster card was not installed. {} To put it there, run mdlctl version-files install with --use-ejected-slot.",
                e.player_message()
            );
            Ok(false)
        }
        Err(e) => {
            println!("The roster card was not installed: {}", e.player_message());
            Ok(false)
        }
    }
}

/// Build a Deluxe version from the player's stock disc. See
/// `mdl_core::game_import::import_from_stock` for the rules. Then the
/// release's roster card goes into the emulator folder, before its first boot.
#[allow(clippy::too_many_arguments)]
fn import_game(
    platform: &Platform,
    game: &str,
    iso: &Path,
    to: Option<&str>,
    chain_file: Option<&Path>,
    patch_dir: Option<PathBuf>,
    download: bool,
    xdelta: Option<PathBuf>,
    card: Option<ImportCard>,
) -> mdl_core::Result<std::process::ExitCode> {
    use mdl_core::game_profile::by_id;
    use mdl_core::update_chain::UpdateChain;
    let Some(profile) = by_id(game) else {
        eprintln!("unknown game {game:?}. Use madden09.");
        return Ok(PROBLEM);
    };
    let chain = match chain_file {
        Some(file) => UpdateChain::parse(&std::fs::read(file)?),
        None => match profile.update_chain_url {
            Some(url) => mdl_core::update_chain::fetch(url),
            None => {
                eprintln!("{} is not imported through an update chain.", profile.title);
                return Ok(PROBLEM);
            }
        },
    };
    let chain = match chain {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return Ok(PROBLEM);
        }
    };
    let data = platform.paths.data_root()?;
    let supply = mdl_core::game_import::PatchSupply { dir: patch_dir, download, xdelta };
    println!("Game     {} ({})", profile.title, profile.game_id);
    println!("Stock    {}", iso.display());
    println!("Target   {}", to.unwrap_or(&chain.latest_version));
    match mdl_core::game_import::import_from_stock(profile, &chain, iso, to, &supply, &data, |stage| println!("  {stage}")) {
        Ok(done) => {
            // The disc's CRC, from the image, before it is ever booted: checked
            // against the chain's when the chain lists one, recorded either way.
            // A refused disc is never recorded, and a file this import built
            // is removed, so no launch starts it.
            let crc = match mdl_core::game_profile::finish_import(&data, profile, &chain, &done)? {
                Ok(c) => Some(c),
                Err(e) => {
                    eprintln!("{e}");
                    if done.reused {
                        eprintln!("{} was there before this import and is left as it is; the launcher will not start it.", done.path.display());
                    } else {
                        eprintln!("The image this import built, {}, was removed.", done.path.display());
                    }
                    return Ok(PROBLEM);
                }
            };
            if let Some(c) = &crc {
                let from = if c.source == mdl_core::game_profile::CrcSource::Chain { "matches the update list" } else { "recorded" };
                println!("CRC      {} ({} boots it; {from})", c.crc, c.elf);
            }
            println!();
            if done.reused {
                println!("Version {} was already built and still matches; it was reused.", done.version);
            } else {
                println!("Built version {} with {}.", done.version, done.applied.join(", then "));
            }
            println!("Image    {}", done.path.display());
            println!("sha256   {}", done.sha256);
            println!("Your stock disc was only read.");
            if let Some(card) = card {
                println!();
                if !import_card(platform, profile, &done.version, card, download)? {
                    return Ok(PROBLEM);
                }
            }
            Ok(OK)
        }
        Err(e) => {
            eprintln!("{e}");
            Ok(PROBLEM)
        }
    }
}

/// Boot the game and stay with it until it exits.
///
/// This is Play Now with no UI in front of it. It does the same three things
/// the eventual front end will do, in the same order: take the single-instance
/// lock, write configuration the runtime will actually read, and hold the
/// session open until the game is gone.
#[allow(clippy::too_many_arguments)]
fn play(
    platform: &Platform,
    iso: &std::path::Path,
    runtime: &std::path::Path,
    fullscreen: bool,
    dry_run: bool,
    user_dir: Option<&std::path::Path>,
    profile: &'static mdl_core::game_profile::GameProfile,
    bios: Option<PathBuf>,
) -> mdl_core::Result<std::process::ExitCode> {
    let req = LaunchRequest {
        runtime_exe: runtime.to_path_buf(),
        game_path: iso.to_path_buf(),
        fullscreen,
        build: GameBuild::Offline,
        mods_disabled: false,
        user_dir: user_dir.map(|p| p.to_path_buf()),
        profile,
        bios_dir: bios,
    };

    // A dry run writes the configuration and starts nothing, which is the same
    // sequence up to the spawn. Sharing it is the point: a dry run that
    // exercised different code would prove nothing about a real launch.
    if dry_run {
        let written = Session::prepare(platform, &req)?;
        println!("Game     {} ({})", profile.title, profile.game_id);
        println!("{}", written.user_dir.explain());
        for f in &written.files {
            println!("updated {}", f.display());
        }
        for f in &written.unchanged {
            println!("already correct {}", f.display());
        }
        println!("{} key(s) set", written.keys_set);
        if let Some((path, text)) = &written.emulator_settings {
            println!();
            println!("--- {} ---", path.display());
            print!("{text}");
            if !text.ends_with('\n') {
                println!();
            }
            println!("--- end ---");
        }
        println!();
        println!("Command  {}", runtime.display());
        for a in &written.args {
            println!("  argv   {}", a.to_string_lossy());
        }
        println!();
        print_ps2_pads(&written.pads, &written.pad_notes);
        println!("Dry run. Nothing was launched.");
        return Ok(OK);
    }

    println!("Starting. This process stays until the game exits.");

    match Session::run(platform, &req)? {
        Launched::Refused(r) => {
            eprintln!("{}", r.message());
            Ok(PROBLEM)
        }
        Launched::Finished {
            end,
            minutes,
            pads,
            pads_authoritative,
            user_dir,
            mods,
            booted,
            ..
        } => {
            let _ = (pads_authoritative, mods);
            println!("{}", user_dir.explain());
            print_ps2_pads(&pads, &[]);
            if let Some(b) = &booted {
                println!("Emulator log  {}", b.log_file.display());
                println!(
                    "Booted        serial {}, CRC {}",
                    b.facts.serial.as_deref().unwrap_or("(not in the log)"),
                    b.facts.crc.as_deref().unwrap_or("(not in the log)")
                );
                if let Some(v) = &b.recorded {
                    println!(
                        "Recorded      CRC {} for version {} (sha256 {})",
                        v.crc.as_deref().unwrap_or("?"),
                        v.version.as_deref().unwrap_or("(not imported by the launcher)"),
                        v.sha256
                    );
                }
            }
            println!();
            println!("Session ended after {minutes:.1} minutes.");
            match &end {
                SessionEnd::Exited { code: Some(0) } => {
                    println!("The game closed normally.");
                    Ok(OK)
                }
                other => {
                    println!("The game ended: {other:?}");
                    Ok(PROBLEM)
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Onboarding
// ---------------------------------------------------------------------------

/// Where first run got to.
///
/// Read only, and it stays that way. Recording a stage from a command line would
/// latch a decision the player never made, and preparation cannot be
/// re-entered once it has run.
fn onboarding(platform: &Platform) -> mdl_core::Result<std::process::ExitCode> {
    let journal_dir = platform.data_dir(DataDir::Config)?;
    println!("Journal       {}", journal_dir.display());

    let flow = Onboarding::open(platform, Environment::penguinscreen2())?;
    let mut problem = false;

    println!();
    if flow.progress().is_truncated() {
        problem = true;
        println!("PROBLEM: the journal stops at a line that will not parse, so what it");
        println!("does not say proves nothing. Every stage that writes files will ask to");
        println!("be reconciled rather than run again.");
        println!();
    }

    // Not a problem, and deliberately not silent. These answers were real when
    // they were given and no longer apply to anything, so saying nothing would
    // be pretending the flow never changed.
    let superseded = flow.progress().superseded();
    if !superseded.is_empty() {
        println!(
            "First run has changed since this machine last ran it. {} answer(s) no",
            superseded.len()
        );
        println!("longer apply and were carried past, not counted:");
        for stage in superseded {
            println!("  {stage}");
        }
        println!();
    }

    match flow.next() {
        Next::AlreadyComplete { flow_version } => {
            println!("First run is finished (flow version {flow_version}) and is not shown");
            println!("again. Settings is where these change now.");
        }
        Next::Show {
            stage,
            position,
            total,
            resumed,
        } => {
            println!(
                "Next: {} , step {position} of {total}{}",
                stage.slug(),
                if resumed {
                    ", already seen once, so this is Continue rather than Get started"
                } else {
                    ""
                }
            );
        }
        Next::Reconcile {
            stage,
            position,
            total,
            what_to_do,
        } => {
            problem = true;
            println!(
                "Next: {} , step {position} of {total}, and it needs reconciling.",
                stage.slug()
            );
            println!("{what_to_do}");
        }
    }

    println!();
    println!("Stages that apply to this machine:");
    for planned in flow.plan() {
        let stage = planned.stage;
        let answered = flow.progress().satisfaction(stage).is_some();
        let mut notes = Vec::new();
        if stage.is_irreversible() {
            notes.push("writes files outside the journal".to_string());
        }
        if stage.skip_rule().is_declinable() {
            notes.push("can be declined".to_string());
        }
        if flow.progress().was_reached(stage) && !answered {
            notes.push("was reached and never answered".to_string());
        }
        println!(
            "  {}/{}  {:<20} {:<10} {}",
            planned.position,
            planned.total,
            stage.slug(),
            if answered { "answered" } else { "open" },
            notes.join("; ")
        );
    }

    let remaining = flow.preparation_remaining();
    if !remaining.is_empty() {
        println!();
        println!("Preparation tasks not recorded as done:");
        for task in remaining {
            println!("  {:<24} {}", task.slug(), task.label());
        }
    }

    let summary = flow.summary();
    println!();
    println!("What first run has decided so far:");
    println!(
        "  controller   {}",
        summary
            .controller
            .clone()
            .unwrap_or_else(|| "not recorded".to_string())
    );
    if let Some(family) = summary.controller_family {
        println!("               {}", family.label());
    }
    if let Some(port) = summary.controller_port {
        println!("               port {port}");
    }
    if let Some(because) = &summary.no_controller_because {
        println!("               declined: {because}");
    }
    if !summary.tasks_done.is_empty() {
        println!(
            "  tasks done   {}",
            summary
                .tasks_done
                .iter()
                .map(|t| t.slug())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    let absent = summary.absent();
    if !absent.is_empty() {
        println!();
        println!(
            "Nothing measured these, so they must be shown as absent rather than \
             filled in: {}",
            absent.join(", ")
        );
    }

    println!();
    println!("Nothing here writes to the journal. A stage recorded from a terminal");
    println!("would latch a decision the player never made, and preparation cannot");
    println!("be re-entered once it has run.");

    Ok(if problem { PROBLEM } else { OK })
}

/// The first kept version whose CRC is `crc`, if any.
fn shares_crc<'a>(kept: &'a [(String, Option<String>)], crc: &str) -> Option<&'a str> {
    kept.iter().find(|(_, c)| c.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(crc))).map(|(v, _)| v.as_str())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pruned_versions_cheats_stay_while_a_kept_version_has_its_crc() {
        let kept = vec![("0.6.1".to_string(), Some("3293EB6A".to_string())), ("0.5".to_string(), None)];
        assert_eq!(super::shares_crc(&kept, "3293eb6a"), Some("0.6.1"));
        assert_eq!(super::shares_crc(&kept, "0647B0F8"), None);
        assert_eq!(super::shares_crc(&[], "3293EB6A"), None);
    }

    use super::*;
    use clap::CommandFactory;

    fn find<'a>(root: &'a clap::Command, path: &[&str]) -> &'a clap::Command {
        let mut current = root;
        for name in path {
            current = current
                .find_subcommand(name)
                .unwrap_or_else(|| panic!("no subcommand {}", path.join(" ")));
        }
        current
    }

    /// clap's own consistency check. A duplicate long flag or a malformed
    /// definition panics at parse time, which means it panics for whoever runs
    /// the tool rather than here.
    #[test]
    fn the_command_tree_is_well_formed() {
        Cli::command().debug_assert();
    }

    /// The command line tool writes to the same log the window does.
    ///
    /// Every failure this tool decides not to print in full goes to
    /// `tracing::warn!` in the core, and until fix wave 4 nothing in the
    /// workspace subscribed, so those events were dropped. A person running a
    /// recovery command is exactly the person who needs them.
    ///
    /// # How this is bounded so it cannot find itself
    ///
    /// `fn main`'s text is cut at the `fn run(` that follows it, which is
    /// thousands of lines before this test, so the name written below is never
    /// inside what is searched.
    #[test]
    fn every_run_of_the_command_line_tool_writes_to_the_launchers_log() {
        let src = include_str!("main.rs");
        let body = {
            let from = src
                .find("\nfn main() -> std::process::ExitCode {")
                .expect("main is not in this file any more");
            let rest = &src[from..];
            &rest[..rest.find("\nfn run(").expect("run is not in this file any more")]
        };
        assert!(
            body.contains("logging::start"),
            "mdlctl never starts a log, so every warning the core raises while it runs \
             is dropped and the detail is gone"
        );
    }

    /// Read-only subcommands must not grow an `--apply`, because a flag that
    /// does nothing teaches people to pass it everywhere.
    #[test]
    fn read_only_subcommands_have_no_apply() {
        let root = Cli::command();
        for path in [
            vec!["status"],
            vec!["sessions"],
            vec!["onboarding"],
        ] {
            let cmd = find(&root, &path);
            assert!(
                !cmd.get_arguments().any(|a| a.get_id() == "apply"),
                "`{}` reads only and offers --apply",
                path.join(" ")
            );
        }
    }


}

/// The PenguinScreen2 ports, and what the launcher has to say about them.
fn print_ps2_pads(pads: &[(u8, String)], notes: &[String]) {
    for port in 1..=mdl_core::controller::ps2::PORTS {
        match pads.iter().find(|(p, _)| *p == port) {
            Some((_, what)) => println!("Port {port}   {what}"),
            None => println!("Port {port}   unbound"),
        }
    }
    for note in notes {
        println!("Note     {note}");
    }
}
