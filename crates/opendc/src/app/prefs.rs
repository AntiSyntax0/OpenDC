//! The settings as the running game uses them: the size of the interface, what
//! is kept from one run to the next, and keeping the game up to date.

use std::path::PathBuf;
use std::time::Duration;

use web_time::Instant;

use super::App;
use crate::hud::{self, Screen, SettingsTab as Tab};
use crate::locale;
use crate::saves;
use crate::settings::Settings;
use crate::update::{UpdateAction, UpdateView};

/// How long a size of the interface that may not be usable is tried.
const TRIAL: Duration = Duration::from_secs(10);

/// What is kept between runs.
pub struct Prefs {
    /// As in the file, or as it will be written.
    pub kept: Settings,
    /// Nothing is written in the browser.
    file: Option<PathBuf>,
    /// The size in use. The command line or a trial can make it differ from
    /// the one that is kept.
    pub scale: Option<u16>,
    /// The size to go back to, and when.
    trial: Option<(Option<u16>, Instant)>,
}

impl Prefs {
    pub fn open(demo: bool, scale_asked: Option<u16>) -> Self {
        let file = (!demo).then(saves::settings_file);
        let kept = file.as_deref().map(Settings::load).unwrap_or_default();
        Self {
            scale: scale_asked.or(kept.ui_scale),
            kept,
            file,
            trial: None,
        }
    }

    pub fn seconds_left(&self) -> Option<u32> {
        self.trial.map(|(_, until)| {
            let left = until.saturating_duration_since(Instant::now());
            left.as_millis().div_ceil(1000) as u32
        })
    }
}

impl App {
    /// Shows money and lengths as the settings ask.
    pub(super) fn show_as_chosen(&mut self) {
        let kept = &self.prefs.kept;
        locale::show_as(locale::chosen(
            &self.registry,
            kept.currency.as_deref(),
            kept.units,
            &self.countries,
        ));
        self.hud.show_afresh(&self.registry);
    }

    /// Writes the settings down.
    pub(super) fn keep_settings(&mut self) {
        let prefs = &mut self.prefs;
        prefs.kept.walls = self.walls;
        prefs.kept.day_night = self.day_night;
        if let Some(file) = &prefs.file
            && let Err(error) = prefs.kept.save(file)
        {
            log::warn!("could not save the settings: {error}");
            let text = self.hud.text("ui.settings.not_kept", "");
            self.notify((text, true));
        }
    }

    pub(super) fn set_scale(&mut self, choice: Option<u16>) {
        let viewport = self.graphics.as_ref().map(|g| g.viewport());
        let before = self.prefs.trial.map_or(self.prefs.scale, |(old, _)| old);
        self.prefs.scale = choice;
        let risky = choice
            .zip(viewport)
            .is_some_and(|(percent, viewport)| hud::risky(percent, viewport));
        if risky && choice != before {
            self.prefs.trial = Some((before, Instant::now() + TRIAL));
            // Centered on the screen as it will now be.
            self.sync_ui();
            self.ui.close(Screen::KeepScale.id());
            Screen::KeepScale.open(&mut self.ui);
        } else {
            self.keep_scale();
        }
    }

    pub(super) fn keep_scale(&mut self) {
        self.prefs.trial = None;
        self.ui.close(Screen::KeepScale.id());
        self.prefs.kept.ui_scale = self.prefs.scale;
        self.keep_settings();
    }

    pub(super) fn revert_scale(&mut self) {
        if let Some((before, _)) = self.prefs.trial.take() {
            self.prefs.scale = before;
        }
        self.ui.close(Screen::KeepScale.id());
        self.redraw_soon();
    }

    /// Goes back from a size that was not kept in time, or whose question was
    /// closed.
    pub(super) fn watch_trial(&mut self) {
        if let Some((_, until)) = self.prefs.trial
            && (Instant::now() >= until || !self.ui.is_open(Screen::KeepScale.id()))
        {
            self.revert_scale();
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use desktop::Updates;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::*;
    use crate::update::worker::Updater;
    use crate::update::{CheckMode, Status, keeps_saves, same_saves};

    pub struct Updates {
        updater: Updater,
        /// The fingerprint of the content this build came with.
        content: u64,
        /// Whether the check under way is the one made at the start.
        at_start: bool,
        /// Whether the check under way was made by itself, and when the last
        /// was begun.
        by_itself: bool,
        last_check: web_time::Instant,
        /// What to start once the game has closed.
        pub restart: Option<std::process::Command>,
    }

    impl Updates {
        /// To be made before anything is installed, while the files beside the
        /// program are still its own.
        pub fn new() -> Self {
            let content = crate::mods::base_fingerprint().unwrap_or_else(|error| {
                log::warn!("{error:#}");
                0
            });
            Self {
                updater: Updater::new(),
                content,
                at_start: false,
                by_itself: false,
                last_check: web_time::Instant::now(),
                restart: None,
            }
        }
    }

    impl App {
        pub fn update_view(&self) -> UpdateView {
            let updates = &self.updates;
            let status = updates.updater.status().clone();
            let keeps_saves = match &status {
                Status::Available(found) => keeps_saves(&found.manifest, updates.content),
                _ => true,
            };
            UpdateView {
                build: updates.updater.build(),
                settings: self.prefs.kept.updates.clone(),
                previous: updates.updater.previous(),
                blocked: updates.updater.blocked(),
                status,
                keeps_saves,
            }
        }

        /// Looks for a newer build, if the player wants that done at the
        /// start. A build made by hand never does it by itself.
        pub(in crate::app) fn check_at_start(&mut self) {
            let settings = &self.prefs.kept.updates;
            if settings.check != CheckMode::Manual
                && self.updates.updater.build().number != 0
                && self.options.exit_after.is_none()
            {
                self.updates.at_start = true;
                self.updates.last_check = Instant::now();
                self.updates.updater.check(settings);
            }
        }

        /// Looks again now and then, if the player set the game to.
        pub(in crate::app) fn check_by_itself(&mut self) {
            let settings = &self.prefs.kept.updates;
            let every = std::time::Duration::from_secs(60 * crate::update::AUTOMATIC_MINUTES);
            if settings.check == CheckMode::Automatic
                && self.updates.updater.build().number != 0
                && self.options.exit_after.is_none()
                && !self.updates.updater.status().busy()
                && self.updates.last_check.elapsed() >= every
            {
                self.updates.last_check = Instant::now();
                self.updates.by_itself = true;
                self.updates.updater.check(settings);
            }
        }

        /// Acts on what the updater has found out.
        pub(in crate::app) fn watch_updates(&mut self) {
            if !self.updates.updater.poll() {
                return;
            }
            match self.updates.updater.status() {
                Status::Available(found) => {
                    let auto = self.prefs.kept.updates.auto_install;
                    let at_start = std::mem::take(&mut self.updates.at_start);
                    let by_itself = std::mem::take(&mut self.updates.by_itself);
                    // A build that cannot load the saves is never put in
                    // without asking.
                    let safe = keeps_saves(&found.manifest, self.updates.content);
                    if auto && safe && self.updates.updater.blocked().is_none() {
                        if self.ready_saves() {
                            self.updates.updater.install();
                        }
                    } else if at_start {
                        self.hud.settings.show(Tab::Updates);
                        Screen::Settings.open(&mut self.ui);
                    } else if by_itself {
                        let number = found.manifest.build.to_string();
                        let text = self.hud.text("ui.updates.notice_found", &number);
                        self.notify((text, false));
                    }
                }
                Status::Ready(build) => {
                    let text = self.hud.text("ui.updates.notice_ready", &build.to_string());
                    self.notify((text, false));
                }
                Status::UpToDate | Status::Failed(_) => {
                    self.updates.at_start = false;
                    self.updates.by_itself = false;
                }
                _ => {}
            }
            self.redraw_soon();
        }

        /// Copies the saves aside if the build on offer differs in how it
        /// saves or in its content. Says whether it is safe to go on.
        fn ready_saves(&mut self) -> bool {
            let same = match self.updates.updater.status() {
                Status::Available(found) => same_saves(&found.manifest, self.updates.content),
                _ => true,
            };
            same || self.back_up_saves()
        }

        /// Copies the saves aside before a build that may not load them takes
        /// over. Says whether it is safe to go on.
        fn back_up_saves(&mut self) -> bool {
            let build = self.updates.updater.build().number;
            let label = format!("build-{build}-{}", saves::now());
            // What is in play counts too.
            self.autosave();
            match saves::back_up(&saves::folder(), &label) {
                Ok(_) => true,
                Err(error) => {
                    let text = self.hud.text("ui.updates.no_backup", &error.to_string());
                    self.notify((text, true));
                    false
                }
            }
        }

        pub(in crate::app) fn update(&mut self, action: UpdateAction) {
            if self.options.demo {
                return;
            }
            let settings = &mut self.prefs.kept.updates;
            match action {
                UpdateAction::Check => {
                    self.updates.at_start = false;
                    self.updates.last_check = Instant::now();
                    self.updates.updater.check(settings);
                }
                UpdateAction::Install => {
                    if self.ready_saves() {
                        self.updates.updater.install();
                    }
                }
                UpdateAction::RollBack => {
                    // Nobody knows what the old build can load.
                    if self.back_up_saves() {
                        self.updates.updater.roll_back();
                    }
                }
                UpdateAction::Restart => {
                    let program = self.updates.updater.relaunch();
                    if program.is_some() {
                        self.updates.restart = program;
                        self.quitting = true;
                    }
                }
                UpdateAction::SetCheck(check) => {
                    settings.check = check;
                    self.keep_settings();
                }
                UpdateAction::SetAutoInstall(on) => {
                    settings.auto_install = on;
                    self.keep_settings();
                }
                UpdateAction::SetChannel(channel) => {
                    settings.channel = channel;
                    self.updates.updater.forget();
                    self.keep_settings();
                }
                UpdateAction::SetRepo(repo) => {
                    settings.repo = repo;
                    self.updates.updater.forget();
                    self.keep_settings();
                }
            }
        }
    }
}

/// The browser demo is always the newest there is.
#[cfg(target_arch = "wasm32")]
pub struct Updates;

#[cfg(target_arch = "wasm32")]
impl Updates {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    pub fn update_view(&self) -> UpdateView {
        UpdateView::default()
    }

    pub(super) fn check_at_start(&mut self) {}

    pub(super) fn watch_updates(&mut self) {}

    pub(super) fn check_by_itself(&mut self) {}

    pub(super) fn update(&mut self, _: UpdateAction) {}
}
