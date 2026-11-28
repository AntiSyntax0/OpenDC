//! The updater at work. Anything slow happens on a thread of its own, and the
//! game hears how it went when it next asks.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;

use super::github::{self, Web};
use super::install::{self, Layout};
use super::{Build, Found, Problem, Status, UpdateSettings, wanted};

enum Message {
    Checked(Result<Found, Problem>),
    Arrived(u8),
    Installed(Result<u64, Problem>),
}

pub struct Updater {
    build: Build,
    /// How the game is installed, as it was when it started: once files have
    /// moved, the running program is somewhere else.
    layout: Result<Layout, Problem>,
    status: Status,
    from: Option<Receiver<Message>>,
}

impl Updater {
    pub fn new() -> Self {
        let layout = std::env::current_exe()
            .and_then(|p| p.canonicalize())
            .map_err(|e| Problem::Files(e.to_string()))
            .and_then(|program| Layout::of(&plain_path(program)));
        Self {
            build: Build::this(),
            layout,
            status: Status::Idle,
            from: None,
        }
    }

    pub fn build(&self) -> Build {
        self.build
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Why this copy cannot be replaced, if it cannot.
    pub fn blocked(&self) -> Option<Problem> {
        self.layout.as_ref().err().cloned()
    }

    /// The number of the build that can be gone back to.
    pub fn previous(&self) -> Option<u64> {
        let layout = self.layout.as_ref().ok()?;
        install::previous(layout).map(|r| r.build)
    }

    /// What starts the game as it is now installed.
    pub fn relaunch(&self) -> Option<std::process::Command> {
        self.layout.as_ref().ok().map(Layout::relaunch)
    }

    /// Drops what is known, as when the player looks somewhere else.
    pub fn forget(&mut self) {
        if !matches!(self.status, Status::Fetching(..) | Status::Ready(_)) {
            self.status = Status::Idle;
            self.from = None;
        }
    }

    fn begin(&mut self, status: Status, work: impl FnOnce(&Sender<Message>) + Send + 'static) {
        let (to, from) = channel();
        self.status = status;
        self.from = Some(from);
        thread::spawn(move || work(&to));
    }

    pub fn check(&mut self, settings: &UpdateSettings) {
        if self.status.busy() {
            return;
        }
        let (repo, on) = (settings.repo.clone(), settings.channel);
        self.begin(Status::Checking, move |to| {
            let found = github::find(&Web::new(), &repo, on, install::system());
            // Nobody may be listening any more.
            let _ = to.send(Message::Checked(found));
        });
    }

    /// Fetches and installs the build that was found.
    pub fn install(&mut self) {
        let Status::Available(found) = self.status.clone() else {
            return;
        };
        let layout = match &self.layout {
            Ok(layout) => layout.clone(),
            Err(problem) => {
                self.status = Status::Failed(problem.clone());
                return;
            }
        };
        let current = self.build.number;
        self.begin(Status::Fetching(found.clone(), 0), move |to| {
            let mut said = 0;
            let size = found.asset.size.max(1);
            let mut arrived = |bytes: u64| {
                let percent = (bytes.saturating_mul(100) / size).min(100) as u8;
                if percent != said {
                    said = percent;
                    let _ = to.send(Message::Arrived(percent));
                }
            };
            let done = install::install(
                &layout,
                &Web::new(),
                &found,
                current,
                &install::trial,
                &mut arrived,
            );
            let _ = to.send(Message::Installed(done.map(|()| found.manifest.build)));
        });
    }

    /// Goes back to the build that was replaced.
    pub fn roll_back(&mut self) {
        if matches!(self.status, Status::Checking | Status::Fetching(..)) {
            return;
        }
        let done = self
            .layout
            .clone()
            .and_then(|layout| install::roll_back(&layout, self.build.number));
        self.from = None;
        self.status = match done {
            Ok(build) => Status::Ready(build),
            Err(problem) => Status::Failed(problem),
        };
    }

    /// Takes in what the thread has said. Returns whether anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Some(from) = &self.from {
            let message = match from.try_recv() {
                Ok(message) => message,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.from = None;
                    if matches!(self.status, Status::Checking | Status::Fetching(..)) {
                        self.status = Status::Failed(Problem::Files("it stopped".into()));
                        changed = true;
                    }
                    break;
                }
            };
            changed = true;
            match message {
                Message::Checked(Ok(found)) => {
                    self.status = if wanted(self.build, &found) {
                        Status::Available(Box::new(found))
                    } else {
                        Status::UpToDate
                    };
                }
                Message::Checked(Err(problem)) | Message::Installed(Err(problem)) => {
                    log::warn!("updating: {problem:?}");
                    self.status = Status::Failed(problem);
                }
                Message::Arrived(percent) => {
                    if let Status::Fetching(_, shown) = &mut self.status {
                        *shown = percent;
                    }
                }
                Message::Installed(Ok(build)) => self.status = Status::Ready(build),
            }
        }
        changed
    }
}

/// Windows gives full paths a prefix that other programs trip over.
pub(super) fn plain_path(path: std::path::PathBuf) -> std::path::PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => rest.into(),
        _ => path,
    }
}
