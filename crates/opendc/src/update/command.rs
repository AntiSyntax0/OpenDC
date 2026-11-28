//! Updating from the command line, with the settings the game keeps.

use std::io::Write;

use anyhow::{Result, anyhow, bail};

use super::github::{self, Web};
use super::install::{self, Layout};
use super::{Build, Found, Problem, keeps_saves, own_manifest, same_saves, wanted};
use crate::settings::Settings;
use crate::{hud, mods, saves, strings::Strings};

fn explain(problem: &Problem) -> anyhow::Error {
    match mods::load_bundled() {
        Ok((outcome, ..)) => {
            let strings = Strings::new(&outcome.registry, "en");
            anyhow!(hud::update_problem(&strings, problem))
        }
        Err(_) => anyhow!("{problem:?}"),
    }
}

fn this_layout() -> Result<Layout> {
    Layout::running().map_err(|p| explain(&p))
}

/// The newest build there is, if it is one to move to.
fn look() -> Result<Option<Found>> {
    let settings = Settings::load(&saves::settings_file()).updates;
    println!(
        "Looking at the {} builds of {}",
        settings.channel.name(),
        settings.repo
    );
    let system = Layout::running().map_or_else(|_| install::system().to_owned(), |l| l.system());
    let found = github::find(&Web::new(), &settings.repo, settings.channel, &system)
        .map_err(|p| explain(&p))?;
    Ok(wanted(Build::this(), &found).then_some(found))
}

pub fn check() -> Result<()> {
    println!("This is build {}.", Build::this().number);
    match look()? {
        Some(found) => {
            println!("Build {} can be had.", found.manifest.build);
            if !keeps_saves(&found.manifest, mods::base_fingerprint()?) {
                println!("Your saves will not load in it.");
            }
        }
        None => println!("There is nothing newer."),
    }
    Ok(())
}

pub fn update() -> Result<()> {
    let layout = this_layout()?;
    let Some(found) = look()? else {
        println!("There is nothing newer.");
        return Ok(());
    };
    let current = Build::this().number;
    let content = mods::base_fingerprint()?;
    if !same_saves(&found.manifest, content) {
        let label = format!("build-{current}-{}", saves::now());
        if let Some(folder) = saves::back_up(&saves::folder(), &label)? {
            if !keeps_saves(&found.manifest, content) {
                println!("Your saves will not load in it.");
            }
            println!("Your saves were copied to {}", folder.display());
        }
    }
    println!("Fetching build {}...", found.manifest.build);
    let mut tenth = 0;
    let size = found.asset.size.max(1);
    let mut arrived = |bytes: u64| {
        let now = bytes * 10 / size;
        if now > tenth {
            tenth = now;
            print!("{}% ", now * 10);
            let _ = std::io::stdout().flush();
        }
    };
    install::install(
        &layout,
        &Web::new(),
        &found,
        current,
        &install::trial,
        &mut arrived,
    )
    .map_err(|p| explain(&p))?;
    println!("\nBuild {} is installed.", found.manifest.build);
    Ok(())
}

pub fn roll_back() -> Result<()> {
    let layout = this_layout()?;
    if install::previous(&layout).is_none() {
        bail!(explain(&Problem::NoPrevious));
    }
    let current = Build::this().number;
    saves::back_up(
        &saves::folder(),
        &format!("build-{current}-{}", saves::now()),
    )?;
    let build = install::roll_back(&layout, current).map_err(|p| explain(&p))?;
    println!("Build {build} is back.");
    Ok(())
}

/// What a release is to say about this build. The new build is also asked
/// this before it is installed.
pub fn manifest() -> Result<()> {
    let manifest = own_manifest(mods::base_fingerprint()?);
    println!("{}", serde_json::to_string(&manifest)?);
    Ok(())
}
