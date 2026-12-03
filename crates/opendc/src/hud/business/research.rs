//! The lab: what it has, and the projects it can work on.

use opendc_data::defs::{ResearchField, StaffJob};
use opendc_data::{Id, Registry};
use opendc_sim::business::{Lab, Standing};
use opendc_sim::{Command, Money};
use opendc_ui::{Font, Pass, Rect, WidgetId, theme};

use super::{BUTTON, TALL_ROW, command_button};
use crate::catalog::money;
use crate::hud::column::Column;
use crate::hud::servers::{row_colors, tall_row};
use crate::hud::words::{fill, name_of};
use crate::hud::{Action, Hud, World};

const PROJECTS: i32 = 200;
const PROJECT_LIST: WidgetId = WidgetId("business.projects", 0);
/// The names of what a project opens that are listed before the rest are
/// counted.
const OPENS_SHOWN: usize = 5;

#[derive(Default)]
pub struct ResearchState {
    project: Option<Id>,
}

#[cfg(test)]
impl ResearchState {
    pub fn show(&mut self, project: &Id) {
        self.project = Some(project.clone());
    }
}

fn field_key(field: ResearchField) -> &'static str {
    match field {
        ResearchField::Hardware => "hardware",
        ResearchField::Networking => "networking",
        ResearchField::Power => "power",
        ResearchField::Software => "software",
    }
}

/// The names of what a project makes buyable.
fn opens(registry: &Registry, project: &Id) -> Vec<String> {
    let mut names: Vec<String> = Registry::PART_KINDS
        .iter()
        .flat_map(|kind| registry.parts(kind))
        .filter(|part| part.listing.research.as_ref() == Some(project))
        .map(|part| part.name.to_owned())
        .collect();
    names.sort();
    names
}

impl Hud {
    pub(super) fn research_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, business) = (world.registry, world.game.business());
        let state = &mut self.business.research;
        let power = world.game.power_flow(registry);
        let lab = business.lab(registry, world.game.plant(), world.game.campus(), &power);

        let mut projects: Vec<&Id> = registry.research.keys().collect();
        projects.sort_by_key(|&p| {
            registry
                .research
                .get(p)
                .map(|r| (r.spec.field, r.spec.cost, p.clone()))
        });
        if state
            .project
            .as_ref()
            .is_none_or(|p| !registry.research.contains_key(p))
        {
            state.project = projects.first().map(|&p| p.clone());
        }
        let selected = projects
            .iter()
            .position(|&p| Some(p) == state.project.as_ref());
        let rect = Rect::new(area.x, area.y, PROJECTS, area.h);
        let clicked = pass.list(
            PROJECT_LIST,
            rect,
            TALL_ROW,
            projects.len(),
            selected.or(Some(usize::MAX)),
            |pass, i, row, _| {
                let Some(entry) = registry.research.get(projects[i]) else {
                    return;
                };
                let colors = row_colors(selected == Some(i));
                let under = status_words(
                    strings,
                    registry,
                    business.project_standing(registry, projects[i], &lab),
                    projects[i],
                    business,
                );
                tall_row(pass, row, colors, [&entry.name, ""], &under);
            },
        );
        if let Some(i) = clicked {
            state.project = Some(projects[i].clone());
        }

        let x = area.x + PROJECTS + 4;
        let side = Rect::new(x, area.y, area.right() - x, area.h);
        let mut column = Column::new(side);
        if let Some(id) = &state.project
            && let Some(entry) = registry.research.get(id)
        {
            column.text(pass, &entry.name, theme::HEADING);
            let field = strings.get(&format!(
                "ui.business.research.field.{}",
                field_key(entry.spec.field)
            ));
            column.text(pass, &field, theme::TEXT_SOFT);
            column.text(pass, &entry.description, theme::TEXT);
            column.gap();
            let spec = &entry.spec;
            let cost = fill(
                strings,
                "ui.business.research.cost",
                &[
                    &money(Money::from_units(spec.cost)),
                    &spec.work_days.to_string(),
                ],
            );
            column.text(pass, &cost, theme::MONEY);
            let mut needs: Vec<String> = Vec::new();
            if spec.benches > 0 {
                needs.push(strings.with(
                    "ui.business.research.need_benches",
                    &spec.benches.to_string(),
                ));
            }
            if spec.servers > 0 {
                needs.push(strings.with(
                    "ui.business.research.need_servers",
                    &spec.servers.to_string(),
                ));
            }
            if spec.min_reputation > 0 {
                let standing = crate::strings::standing(strings, spec.min_reputation);
                needs.push(strings.with("ui.business.research.need_reputation", &standing));
            }
            if !needs.is_empty() {
                let text = fill(strings, "ui.business.research.needs", &[&needs.join(", ")]);
                column.text(pass, &text, theme::TEXT);
            }
            if !spec.requires.is_empty() {
                let names: Vec<&str> = spec.requires.iter().map(|r| name_of(registry, r)).collect();
                let text = fill(
                    strings,
                    "ui.business.research.follows",
                    &[&names.join(", ")],
                );
                column.text(pass, &text, theme::TEXT);
            }
            let opened = opens(registry, id);
            if !opened.is_empty() {
                let more = opened.len().saturating_sub(OPENS_SHOWN);
                let mut shown = opened[..opened.len() - more].join(", ");
                if more > 0 {
                    shown = format!(
                        "{shown}, {}",
                        strings.with("ui.business.research.and_more", &more.to_string())
                    );
                }
                let text = fill(strings, "ui.business.research.opens", &[&shown]);
                column.text(pass, &text, theme::TEXT);
            }
            column.gap();
            let rect = Rect::new(side.x, column.y, side.w, BUTTON);
            column.y += BUTTON + 4;
            let standing = business.project_standing(registry, id, &lab);
            let working = matches!(standing, Standing::Working(_) | Standing::Waiting(_));
            if working {
                let label = strings.get("ui.business.research.stop");
                command_button(
                    pass,
                    strings,
                    world,
                    (WidgetId("business.stop_research", 0), rect),
                    &label,
                    Command::StopResearch {
                        project: id.clone(),
                    },
                    actions,
                );
            } else if standing == Standing::Done {
                column.text(
                    pass,
                    &strings.get("ui.business.research.finished"),
                    theme::MONEY,
                );
            } else {
                let key = if matches!(standing, Standing::Stopped(_)) {
                    "ui.business.research.resume"
                } else {
                    "ui.business.research.start"
                };
                let label = strings.get(key);
                command_button(
                    pass,
                    strings,
                    world,
                    (WidgetId("business.start_research", 0), rect),
                    &label,
                    Command::StartResearch {
                        project: id.clone(),
                    },
                    actions,
                );
            }
        }

        // What the lab has, below.
        let mut column = Column::new(Rect::new(
            side.x,
            side.bottom() - lab_height(&lab),
            side.w,
            lab_height(&lab),
        ));
        for (text, color) in lab_words(strings, registry, world, &lab) {
            column.text(pass, &text, color);
        }
    }
}

/// How tall the lab's summary is.
fn lab_height(lab: &Lab) -> i32 {
    // A line each for the furniture, the researchers, the day's work, the
    // upkeep and the hint, with room for each to wrap once.
    Font::LINE * if lab.room.is_none() { 4 } else { 8 }
}

fn lab_words(
    strings: &crate::strings::Strings,
    registry: &Registry,
    world: &World<'_>,
    lab: &Lab,
) -> Vec<(String, opendc_render::Rgba)> {
    let business = world.game.business();
    let mut lines = Vec::new();
    if lab.room.is_none() {
        lines.push((strings.get("ui.business.research.no_lab"), theme::TEXT_SOFT));
        return lines;
    }
    let furniture = fill(
        strings,
        "ui.business.research.lab",
        &[
            &lab.seats.to_string(),
            &lab.benches.to_string(),
            &lab.servers.to_string(),
        ],
    );
    lines.push((furniture, theme::HEADING));
    if !lab.is_lab() {
        lines.push((
            strings.get("ui.business.research.needs_both"),
            theme::WARNING,
        ));
    }
    let hired = business
        .staff()
        .iter()
        .filter_map(|e| registry.staff.get(&e.role))
        .filter(|s| s.spec.job == StaffJob::Researcher)
        .count() as u32;
    let seated = hired.min(lab.seats);
    let people = fill(
        strings,
        "ui.business.research.people",
        &[&hired.to_string(), &seated.to_string()],
    );
    let color = if hired == 0 {
        theme::WARNING
    } else {
        theme::TEXT
    };
    lines.push((people, color));
    let points = business.daily_points(registry, lab);
    let work = fill(
        strings,
        "ui.business.research.daily",
        &[
            &points.to_string(),
            &business.research_active().len().to_string(),
        ],
    );
    lines.push((work, theme::TEXT));
    let upkeep = strings.with("ui.business.research.upkeep", &money(lab.monthly));
    lines.push((upkeep, theme::TEXT_SOFT));
    lines
}

fn status_words(
    strings: &crate::strings::Strings,
    registry: &Registry,
    standing: Standing,
    project: &Id,
    business: &opendc_sim::business::Business,
) -> String {
    match standing {
        Standing::Done => strings.get("ui.business.research.status.done"),
        Standing::Working(p) => strings.with("ui.business.research.status.working", &p.to_string()),
        Standing::Waiting(p) => strings.with("ui.business.research.status.waiting", &p.to_string()),
        Standing::Stopped(p) => strings.with("ui.business.research.status.stopped", &p.to_string()),
        Standing::Blocked => {
            let first = registry
                .research
                .get(project)
                .and_then(|r| r.spec.requires.iter().find(|r| !business.researched(r)));
            first.map_or_else(String::new, |f| {
                strings.with("ui.business.research.status.blocked", name_of(registry, f))
            })
        }
        Standing::Open => registry
            .research
            .get(project)
            .map_or_else(String::new, |r| {
                fill(
                    strings,
                    "ui.business.research.status.open",
                    &[
                        &money(Money::from_units(r.spec.cost)),
                        &r.spec.work_days.to_string(),
                    ],
                )
            }),
    }
}
