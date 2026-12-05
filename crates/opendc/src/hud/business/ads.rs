//! Advertising: a daily budget for each kind of client the company can reach.

use opendc_data::Registry;
use opendc_render::Rgba;
use opendc_sim::business::{BIG_BUDGET, FULL_SCORE, extra_percent};
use opendc_sim::plant::room_of;
use opendc_sim::{Command, GameState};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{BUTTON, Tab, command_button};
use crate::hud::column::Column;
use crate::hud::words::fill;
use crate::hud::{Action, Hud, World};
use crate::scene::Mark;
use crate::tools::Tool;

const ROW: i32 = BUTTON + 6;
const BUTTON_WIDTH: i32 = 56;
/// The budgets the buttons set, in whole units a day.
/// How the lobby's room is tinted on the map.
const LOBBY_MARK: Rgba = [255, 210, 90, 70];
const STEPS: [u32; 6] = [0, 50, 100, 250, 500, 1000];

impl Hud {
    /// The tiles of the marked lobby, to show on the map while the Ads tab is
    /// open.
    pub fn lobby_marks(&self, registry: &Registry, game: &GameState, open: bool) -> Vec<Mark> {
        match game.business().lobby() {
            Some(tile) if open && self.business.finance == Some(Tab::Ads) => {
                room_of(registry, game.campus(), tile)
                    .into_iter()
                    .map(|t| Mark::Fill(t, LOBBY_MARK))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn ads_tab(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, business) = (world.registry, world.game.business());
        let mut column = Column::new(area);

        column.text(
            pass,
            &strings.get("ui.business.ads.heading"),
            theme::HEADING,
        );
        column.text(pass, &strings.get("ui.business.ads.hint"), theme::TEXT_SOFT);
        column.text(
            pass,
            &strings.with(
                "ui.business.ads.spending",
                &business.ad_spending().to_string(),
            ),
            theme::TEXT,
        );
        column.gap();

        column.text(
            pass,
            &strings.get("ui.business.lobby.heading"),
            theme::HEADING,
        );
        let (campus, lobby) = (world.game.campus(), business.lobby());
        let site = (world.game.plant(), campus);
        let now = world.game.tick();
        let line = match lobby {
            None => strings.get("ui.business.lobby.none"),
            Some(_) => fill(
                strings,
                "ui.business.lobby.score",
                &[
                    &business.tour_score(registry, site, now).to_string(),
                    &FULL_SCORE.to_string(),
                    &business.tour_points(registry, site, now).to_string(),
                ],
            ),
        };
        column.text(pass, &line, theme::TEXT);
        if lobby.is_some() {
            let tidy = business.tidiness(registry, site, now);
            let line = fill(
                strings,
                "ui.ops.tidiness",
                &[
                    &business.amenity_score(registry, campus).to_string(),
                    &tidy.score.to_string(),
                ],
            );
            column.text(pass, &line, theme::TEXT_SOFT);
            let mut why = Vec::new();
            if tidy.dusty > 0 {
                why.push(strings.with("ui.ops.untidy.dusty", &tidy.dusty.to_string()));
            }
            if tidy.failed_cables > 0 {
                let n = tidy.failed_cables.to_string();
                why.push(strings.with("ui.ops.untidy.cables", &n));
            }
            if tidy.neglected > 0 {
                let n = tidy.neglected.to_string();
                why.push(strings.with("ui.ops.untidy.neglected", &n));
            }
            if tidy.crowded {
                why.push(strings.get("ui.ops.untidy.crowded"));
            }
            if tidy.building > 0 {
                let n = tidy.building.to_string();
                why.push(strings.with("ui.ops.untidy.building", &n));
            }
            if !why.is_empty() {
                let text = strings.with("ui.ops.untidy", &why.join(", "));
                column.text(pass, &text, theme::WARNING);
            }
        }
        let (mark, tip) = ("ui.business.lobby.mark", "ui.business.lobby.mark_tip");
        if column.button(
            pass,
            WidgetId("business.lobby_mark", 0),
            &strings.get(mark),
            true,
            &strings.get(tip),
        ) {
            actions.push(Action::PickTool(Some(Tool::Lobby)));
        }
        if lobby.is_some() {
            let y = column.y;
            column.y += ROW;
            let rect = Rect::new(area.x + 2, y, area.w - 4, BUTTON);
            command_button(
                pass,
                strings,
                world,
                (WidgetId("business.lobby_clear", 0), rect),
                &strings.get("ui.business.lobby.clear"),
                Command::SetLobby { tile: None },
                actions,
            );
        }
        column.gap();

        let reach = business.unlock_reputation();
        for (n, (id, entry)) in registry.segment.iter().enumerate() {
            if entry.spec.min_reputation > reach {
                continue;
            }
            if column.room() < 2 * ROW + 16 {
                break;
            }
            let budget = business.ad_budget(id);
            let line = fill(
                strings,
                "ui.business.ads.segment",
                &[
                    &entry.name,
                    &budget.to_string(),
                    &extra_percent(budget).to_string(),
                ],
            );
            column.text(pass, &line, theme::TEXT);
            let y = column.y;
            column.y += ROW;
            for (i, step) in STEPS.into_iter().enumerate() {
                let rect = Rect::new(
                    area.x + 2 + i as i32 * (BUTTON_WIDTH + 4),
                    y,
                    BUTTON_WIDTH,
                    BUTTON,
                );
                let base = if step == 0 {
                    strings.get("ui.business.ads.off")
                } else {
                    step.to_string()
                };
                // The budget in force is shown in brackets.
                let label = if step == budget {
                    format!("[{base}]")
                } else {
                    base
                };
                command_button(
                    pass,
                    strings,
                    world,
                    (
                        WidgetId("business.ads_set", (n * STEPS.len() + i) as u32),
                        rect,
                    ),
                    &label,
                    Command::SetAdBudget {
                        segment: id.clone(),
                        daily: step,
                    },
                    actions,
                );
            }
            if budget >= BIG_BUDGET {
                column.text(pass, &strings.get("ui.business.ads.big"), theme::TEXT_SOFT);
            }
            column.gap();
        }
    }
}
