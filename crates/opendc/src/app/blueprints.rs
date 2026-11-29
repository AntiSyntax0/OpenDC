//! What the game does for the blueprint window: keeping the library, and
//! running the workbench in place of the site.

use std::path::Path;

use opendc_data::Registry;
use opendc_render::iso::Camera;
use opendc_sim::blueprint::{Blueprint, BlueprintFile, Workbench};
use opendc_sim::{Command, GameState};

use super::App;
use crate::audio;
use crate::blueprints::{self, Key};
use crate::clock::{Clock, Speed};
use crate::hud::{BenchPanel, BlueprintAction, Screen};
use crate::planmode::Planner;
use crate::saves;
use crate::scene;
use crate::tools::{self, Tool};

/// A blueprint set out to be drawn again.
pub(super) struct Bench {
    work: Workbench,
    /// What it came from, which it can be saved over if it is the player's.
    from: Option<Key>,
    name: String,
    tags: Vec<String>,
    /// Where the view of the site was.
    camera: Camera,
}

/// The game on show, and the one that is real: the site, or while a
/// blueprint is on the workbench, the bench for both.
pub(super) fn games<'a>(
    bench: &'a Option<Bench>,
    planner: &'a Planner,
    clock: &'a Clock,
) -> (&'a GameState, &'a GameState) {
    match bench {
        Some(bench) => (&bench.work.game, &bench.work.game),
        None => (planner.shown(clock.game()), clock.game()),
    }
}

/// Where the library is kept.
pub(super) fn folder(demo: bool) -> Option<std::path::PathBuf> {
    (!demo).then(|| saves::folder().join(blueprints::FOLDER))
}

impl App {
    /// The game on the map.
    pub(super) fn site(&self) -> &GameState {
        games(&self.bench, &self.planner, &self.clock).0
    }

    /// The game that tools are tried on.
    pub(super) fn tried_on(&self) -> &GameState {
        match &self.bench {
            Some(bench) => &bench.work.game,
            None => self.planner.view(self.clock.game()),
        }
    }

    pub(super) fn show_library(&mut self) {
        self.hud
            .show_blueprints(self.blueprints.entries(), &self.blueprints.broken);
    }

    /// Does something on the workbench.
    pub(super) fn bench_order(&mut self, command: &Command) -> bool {
        // Server designs are the player's own, wherever they are drawn up.
        if matches!(
            command,
            Command::SaveDesign { .. } | Command::DeleteDesign { .. }
        ) && !self.issue(command)
        {
            return false;
        }
        let Some(bench) = &mut self.bench else {
            return false;
        };
        match bench.work.apply(&self.registry, command) {
            Ok(()) => {
                self.changes += 1;
                if let Some(sound) = audio::command_sound(command, opendc_sim::Money::ZERO) {
                    self.sound.effect(sound);
                    self.ordered = true;
                }
                self.refused = None;
                true
            }
            Err(error) => {
                self.refuse(error);
                false
            }
        }
    }

    pub(super) fn place_blueprint(&mut self, command: &Command) {
        let Command::PlaceBlueprint {
            placement,
            plan,
            carry,
        } = command
        else {
            return;
        };
        if !self.issue(command) {
            return;
        }
        let name = placement.name.clone();
        self.hud.blueprint_placed();
        self.drop_tool();
        self.refresh_plan();
        let key = match (plan, carry) {
            (Some(_), _) => "ui.blueprints.said.added",
            (None, None) => "ui.blueprints.said.planned",
            (None, Some(_)) => "ui.blueprints.said.placed",
        };
        self.ui.close(Screen::Blueprints.id());
        let text = self.hud.text(key, &name);
        self.notify((text, false));
    }

    pub(super) fn move_area(&mut self, command: &Command) {
        let Command::MoveArea { request } = command else {
            return;
        };
        if !self.issue(command) {
            return;
        }
        self.hud.move_started();
        self.drop_tool();
        let text = self.hud.text("ui.areas.said.moving", &request.name);
        self.notify((text, false));
    }

    /// A press on the map with a blueprint in hand.
    pub(super) fn aim_blueprint(&mut self, at: (f32, f32)) {
        let (tile, facing) = tools::floor_spot(at, self.turned());
        let game = self.planner.shown(self.clock.game());
        if self.hud.aim_blueprint(game, tile, facing) {
            self.drop_tool();
            Screen::Blueprints.open(&mut self.ui);
        }
    }

    /// Puts away the tool in hand, and what it was in the middle of.
    pub(super) fn cancel_tool(&mut self) {
        if let Some(tool @ (Tool::Blueprint | Tool::PickRacks | Tool::SelectArea)) = &self.tool {
            self.hud.cancel_blueprint_tool(tool);
        }
        self.drop_tool();
    }

    fn open_bench(&mut self, from: Option<Key>) {
        if self.bench.is_some() {
            return;
        }
        let entry = from.as_ref().and_then(|k| self.blueprints.get(k)).cloned();
        let blueprint = entry
            .as_ref()
            .map_or_else(Blueprint::default, |e| e.file.blueprint.clone());
        match self.clock.game().workbench(&self.registry, &blueprint) {
            Ok(work) => {
                self.drop_tool();
                if self.planner.on {
                    self.toggle_planning();
                }
                self.clock
                    .set_speed(&self.registry, Speed::Paused, web_time::Instant::now());
                let name = match &entry {
                    Some(entry) => entry.file.name.clone(),
                    None => {
                        let name = self.hud.text("ui.blueprints.new_name", "");
                        self.blueprints.free_name(&name)
                    }
                };
                let camera = self.camera;
                self.camera = scene::default_camera(work.game.campus(), camera.zoom);
                self.camera.rotation = camera.rotation;
                self.bench = Some(Bench {
                    work,
                    from,
                    name,
                    tags: entry.map(|e| e.file.tags).unwrap_or_default(),
                    camera,
                });
                self.changes += 1;
                self.hud.forget_selections();
                self.hud.set_bench_panel(self.bench_panel());
                Screen::Blueprints.open(&mut self.ui);
            }
            Err(error) => {
                let why = self.hud.text(error.key(), "");
                self.hud
                    .say_blueprints("ui.blueprints.said.failed", &why, true);
            }
        }
    }

    pub(super) fn close_bench(&mut self) {
        let Some(bench) = self.bench.take() else {
            return;
        };
        self.drop_tool();
        self.camera = bench.camera;
        self.changes += 1;
        self.hud.forget_selections();
        self.hud.set_bench_panel(None);
        if let Some(key) = bench.from {
            self.hud.choose_blueprint(key);
        }
    }

    fn bench_panel(&self) -> Option<BenchPanel> {
        let bench = self.bench.as_ref()?;
        Some(BenchPanel {
            name: bench.name.clone(),
            mine: matches!(bench.from, Some(Key::Mine(_))),
            lost: bench.work.left_out.len(),
        })
    }

    fn save_bench(&mut self, over: bool, name: &str) {
        let Some(bench) = &self.bench else {
            return;
        };
        let Some(blueprint) = bench.work.read().filter(Blueprint::is_sound) else {
            self.hud
                .say_blueprints("ui.blueprints.said.unsound", "", true);
            return;
        };
        let mut file = BlueprintFile::new(name, blueprint);
        file.tags.clone_from(&bench.tags);
        let over = bench.from.clone().filter(|_| over);
        let kept = match over {
            Some(key) => self
                .blueprints
                .replace(&self.registry, &key, &file)
                .map(|()| key),
            None => {
                file.name = self.blueprints.free_name(&file.name);
                self.blueprints.add(&self.registry, &file)
            }
        };
        self.show_library();
        match kept {
            Ok(key) => {
                if let Some(bench) = &mut self.bench {
                    bench.from = Some(key.clone());
                    bench.name.clone_from(&file.name);
                }
                self.hud.choose_blueprint(key);
                self.hud.set_bench_panel(self.bench_panel());
                self.hud
                    .say_blueprints("ui.blueprints.said.saved", &file.name, false);
            }
            Err(error) => self.could_not(&error),
        }
    }

    fn could_not(&mut self, error: &std::io::Error) {
        log::warn!("blueprints: {error}");
        self.hud
            .say_blueprints("ui.blueprints.said.failed", &error.to_string(), true);
    }

    /// Chooses what has just been kept, and says so.
    fn kept(&mut self, result: std::io::Result<Key>, said: &str) {
        self.show_library();
        match result {
            Ok(key) => {
                let name = self.blueprints.get(&key).map(|e| e.file.name.clone());
                self.hud.choose_blueprint(key);
                self.hud
                    .say_blueprints(said, &name.unwrap_or_default(), false);
            }
            Err(error) => self.could_not(&error),
        }
    }

    pub(super) fn blueprint_action(&mut self, action: BlueprintAction) {
        let registry: &Registry = &self.registry;
        let library = &mut self.blueprints;
        match action {
            BlueprintAction::Refresh => {
                library.reload(registry);
                self.show_library();
            }
            BlueprintAction::SaveNew(mut file) => {
                file.name = library.free_name(&file.name);
                let result = library.add(registry, &file);
                self.kept(result, "ui.blueprints.said.saved");
            }
            BlueprintAction::Replace(key, file) => {
                let result = library.replace(registry, &key, &file).map(|()| key);
                self.kept(result, "ui.blueprints.said.saved");
            }
            BlueprintAction::Delete(key) => {
                let result = library.delete(registry, &key);
                self.show_library();
                if let Err(error) = result {
                    self.could_not(&error);
                }
            }
            BlueprintAction::Duplicate(key) => {
                let Some(mut file) = library.get(&key).map(|e| e.file.clone()) else {
                    return;
                };
                file.name = library.free_name(&file.name);
                let result = library.add(registry, &file);
                self.kept(result, "ui.blueprints.said.saved");
            }
            BlueprintAction::Browse(at) => {
                // An empty path asks to start somewhere good, and once
                // looking, is the list of drives.
                let at = if at.as_os_str().is_empty() && !self.hud.browsing_blueprints() {
                    saves::home()
                } else {
                    at
                };
                let (folders, files) = blueprints::look_in(&at);
                self.hud.blueprint_files(at, folders, files);
            }
            BlueprintAction::Import(path) => {
                let result = library.import(registry, &path);
                self.kept(result, "ui.blueprints.said.imported");
            }
            BlueprintAction::Export(key, into) => match library.export(&key, &into) {
                Ok(path) => self.hud.say_blueprints(
                    "ui.blueprints.said.exported",
                    &path.display().to_string(),
                    false,
                ),
                Err(error) => self.could_not(&error),
            },
            BlueprintAction::OpenFolder => {
                let shown = library
                    .folder()
                    .map(Path::to_path_buf)
                    .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::Unsupported))
                    .and_then(|f| blueprints::show_folder(&f).map(|()| f));
                match shown {
                    Ok(folder) => self.hud.say_blueprints(
                        "ui.blueprints.said.folder",
                        &folder.display().to_string(),
                        false,
                    ),
                    Err(error) => self.could_not(&error),
                }
            }
            BlueprintAction::OpenBench(key) => self.open_bench(key),
            BlueprintAction::CloseBench => self.close_bench(),
            BlueprintAction::SaveBench { over, name } => self.save_bench(over, &name),
        }
    }
}
