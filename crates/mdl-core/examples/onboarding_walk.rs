//! Walk first run end to end for Madden 09 Deluxe (PenguinScreen2), on a
//! clean data root, and print what the Ready screen would print.
//!
//! The tests prove each stage on its own. This walks the whole flow once, in
//! order, through the same functions the window calls, because a flow that
//! passes stage by stage can still be impossible to complete in sequence.
//!
//! It refuses a data root that already holds a first run, so it never writes
//! into a real one. Point the data root at a new folder first (on Linux,
//! `XDG_DATA_HOME=<new folder>`).
//!
//!     cargo run -p mdl-core --example onboarding_walk
//!         synthetic inputs made in the data root; no network, nothing booted
//!     cargo run -p mdl-core --example onboarding_walk -- \
//!         --emulator <PenguinScreen2 AppImage> --stock <stock ISO> --bios <folder> [--cards <folder>]
//!         the real thing: the update chain and patch are downloaded, the
//!         Deluxe version is built from the stock disc, the settings file is
//!         written; the launcher's Play then starts the game.

use mdl_core::first_run_ps2;
use mdl_core::game_profile::MADDEN09;
use mdl_core::onboarding::{Advance, Environment, Next, Onboarding, PrepTask, Satisfaction, Stage};
use mdl_core::platform::{DataDir, Platform};
use std::path::{Path, PathBuf};

fn arg(name: &str) -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(PathBuf::from)
}

fn main() {
    let platform = Platform::detect();
    let data = platform.paths.data_root().expect("no data root");
    let journal = platform.data_dir(DataDir::Config).expect("no config folder").join("onboarding.jsonl");
    if journal.exists() {
        eprintln!("REFUSED: {} already holds a first run. Use a clean data root.", data.display());
        std::process::exit(2);
    }
    println!("Data root {}", data.display());

    // Inputs: the player's, or synthetic ones made inside the data root.
    let synthetic = arg("--stock").is_none();
    let scratch = data.join("walk-inputs");
    let (emulator, stock, bios, cards) = if synthetic {
        std::fs::create_dir_all(scratch.join("bios")).unwrap();
        std::fs::create_dir_all(scratch.join("cards")).unwrap();
        let emu = scratch.join("PenguinScreen2-walk-x86_64.AppImage");
        std::fs::write(&emu, b"#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&emu, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // A stand-in with a BIOS's shape, which the BIOS step's check accepts;
        // it carries no code and nothing is booted in a synthetic walk.
        std::fs::write(scratch.join("bios").join("bios.bin"), mdl_core::ps2_bios::stand_in_image()).unwrap();
        std::fs::write(scratch.join("cards").join("Mcd001.ps2"), b"a card").unwrap();
        println!("Inputs   synthetic, in {}", scratch.display());
        (emu, scratch.join("stock.iso"), scratch.join("bios"), Some(scratch.join("cards")))
    } else {
        (
            arg("--emulator").expect("--emulator <PenguinScreen2 AppImage>"),
            arg("--stock").unwrap(),
            arg("--bios").expect("--bios <folder>"),
            arg("--cards"),
        )
    };

    let mut flow = Onboarding::open(&platform, Environment::penguinscreen2()).expect("could not open the journal");
    let plan: Vec<&str> = flow.plan().iter().map(|p| p.stage.slug()).collect();
    println!("Stages   {}\n", plan.join(", "));

    step(&mut flow, "welcome", |f| f.satisfy(Stage::Welcome, Satisfaction::Acknowledged));

    let emu = first_run_ps2::check_emulator(&emulator).unwrap_or_else(|e| fail(&e.to_string()));
    step(&mut flow, "emulator", |f| f.satisfy(Stage::Emulator, Satisfaction::EmulatorChosen { path: emu.clone() }));

    let (version, image, sha256) = if synthetic {
        // Nothing is downloaded or built in a synthetic walk: the image is a
        // stand-in file, and the Ready screen says so.
        let image = scratch.join("Madden 09 Deluxe vWALK.iso");
        std::fs::write(&image, b"stand-in").unwrap();
        ("walk (synthetic)".to_string(), image, "-".to_string())
    } else {
        let done = first_run_ps2::build_deluxe(&platform, &MADDEN09, &stock, |s| println!("  import    {s}"))
            .unwrap_or_else(|e| fail(&e.to_string()));
        println!("  built     {} ({}){}", done.path.display(), done.sha256, if done.reused { ", reused" } else { "" });
        (done.version, done.path, done.sha256)
    };
    step(&mut flow, "stock disc", |f| {
        f.satisfy(
            Stage::StockDisc,
            Satisfaction::DeluxeBuilt { stock: stock.clone(), version: version.clone(), image: image.clone(), sha256: sha256.clone() },
        )
    });

    let bios = first_run_ps2::check_bios_folder(&bios).unwrap_or_else(|e| fail(&e.to_string()));
    step(&mut flow, "bios folder", |f| f.satisfy(Stage::BiosFolder, Satisfaction::BiosFolder { folder: bios.clone() }));

    let managed = mdl_core::session::managed_penguinscreen2_dir(&platform).unwrap();
    match cards {
        Some(from) => {
            let done = first_run_ps2::copy_cards(&from, &first_run_ps2::managed_cards_dir(&managed))
                .unwrap_or_else(|e| fail(&e.to_string()));
            println!("  cards     copied {:?}, kept {:?}, not copied {:?}", done.copied, done.kept, done.not_copied);
            if let Some(note) = first_run_ps2::cards_sentence(&done, &first_run_ps2::slot_cards(&managed)) {
                println!("  cards     {note}");
            }
            step(&mut flow, "memory cards", |f| {
                f.satisfy(
                    Stage::MemoryCards,
                    Satisfaction::CardsCopied {
                        from: from.clone(),
                        copied: done.copied.clone(),
                        kept: done.kept.clone(),
                        not_copied: done.not_copied.clone(),
                    },
                )
            });
        }
        None => step(&mut flow, "memory cards (declined)", |f| f.satisfy(Stage::MemoryCards, Satisfaction::CardsDeclined)),
    }

    let view = mdl_core::devices::sdl::view();
    let pads: Vec<String> = view.gamepads().map(|p| format!("{} ({})", p.device(), p.name)).collect();
    match pads.first() {
        Some(device) => step(&mut flow, "controller", |f| {
            f.satisfy(
                Stage::ControllerSetup,
                Satisfaction::Controller { device: device.clone(), family: mdl_core::controller::DeviceFamily::Generic, port: 0 },
            )
        }),
        None => step(&mut flow, "controller (none)", |f| {
            f.satisfy(Stage::ControllerSetup, Satisfaction::NoController { because: "no pad was found during the walk".into() })
        }),
    }
    step(&mut flow, "updates", |f| f.satisfy(Stage::Updates, Satisfaction::Updates { automatic: false }));

    step(&mut flow, "reach preparation", |f| f.reach(Stage::Preparation));
    let problems = first_run_ps2::prepare(&platform, &MADDEN09, &emu, &image, &bios).unwrap_or_else(|e| fail(&e.to_string()));
    step(&mut flow, PrepTask::WriteConfig.slug(), |f| f.record_task(PrepTask::WriteConfig));
    if !problems.is_empty() {
        fail(&format!("the settings file is not ready: {}", problems.join(" ")));
    }
    step(&mut flow, PrepTask::CheckEverything.slug(), |f| f.record_task(PrepTask::CheckEverything));
    step(&mut flow, "prepared", |f| f.satisfy(Stage::Preparation, Satisfaction::Prepared));
    step(&mut flow, "reach completion", |f| f.reach(Stage::Completion));
    step(&mut flow, "finish", |f| f.finish());

    let s = flow.summary();
    let ini = managed.join("PenguinScreen2").join("inis").join("PenguinScreen2.ini");
    // The BIOS: the launcher's own copy is what the
    // settings name; the player's folder is only read.
    let written = mdl_core::ini::IniDocument::parse(&std::fs::read_to_string(&ini).unwrap_or_default());
    let own = std::fs::canonicalize(first_run_ps2::managed_bios_dir(&managed)).unwrap_or_default();
    let named = written.get("Folders", "Bios").map(str::trim).unwrap_or("").to_string();
    if Path::new(&named) != own || mdl_core::ps2_bios::find_bios(&own).is_none() {
        fail(&format!("[Folders] Bios is {named:?}, not the launcher's own BIOS copy in {}", own.display()));
    }
    println!("  bios copy         {named}");
    println!("\nReady screen:");
    println!("  emulator          {:?}", s.emulator);
    println!("  deluxe version    {:?}", s.deluxe_version);
    println!("  image             {:?}", s.deluxe_image);
    println!("  bios folder       {:?}", s.bios_folder);
    println!("  memory cards      {:?}", s.memory_cards);
    println!("  controller        {:?} {:?}", s.controller, s.no_controller_because);
    println!("  settings file     {}", ini.display());
    println!("{}", std::fs::read_to_string(&ini).unwrap_or_default());
    let done = flow.is_complete();
    match flow.next() {
        Next::AlreadyComplete { flow_version } => println!("next: already complete, flow version {flow_version}"),
        other => println!("next: {other:?}"),
    }
    if !done {
        fail("the flow did not reach completion");
    }
    println!("\nPASS: first run reached Ready on a clean data root ({})", if synthetic { "synthetic inputs" } else { "real inputs" });
}

fn fail(why: &str) -> ! {
    eprintln!("\nFAILED: {why}");
    std::process::exit(1);
}

fn step<F>(flow: &mut Onboarding, what: &str, f: F)
where
    F: FnOnce(&mut Onboarding) -> mdl_core::Result<Advance>,
{
    match f(flow) {
        Ok(Advance::Recorded) => println!("  ok        {what}"),
        Ok(Advance::AlreadyRecorded) => println!("  already   {what}"),
        Ok(Advance::Refused(why)) => fail(&format!("{what} refused: {}", why.message())),
        Err(e) => fail(&format!("{what}: {e}")),
    }
}
