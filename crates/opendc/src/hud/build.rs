//! The build window: what to build, or take away.

use opendc_data::Registry;
use opendc_data::defs::TrayCarries;
use opendc_sim::Money;
use opendc_sim::campus::Caller;
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Info, Screen, World, text_area, wrapped};
use crate::catalog::money;
use crate::clock::Speed;
use crate::strings::Strings;
use crate::tools::Tool;

const ITEMS: WidgetId = WidgetId("build.items", 0);
const ROW: i32 = 12;

/// Something the window offers. Land has no price here, because it depends on
/// the site.
pub struct BuildItem {
    pub tool: Tool,
    name: String,
    description: String,
    price: Option<Money>,
    /// Which mod it comes from. Land comes from none.
    from: Option<String>,
    /// The page it is on: an index into `CATEGORIES`.
    category: usize,
}

/// The pages of the window, by their names in the language files.
const CATEGORIES: [&str; 6] = ["land", "floors", "walls", "doors", "trays", "shelving"];

/// Land, then floorings, walls, doors, trays and shelving, each cheapest first.
pub fn items(registry: &Registry, strings: &Strings) -> Vec<BuildItem> {
    let mut items = vec![BuildItem {
        tool: Tool::Land,
        name: strings.get("ui.build.land"),
        description: strings.get("ui.build.land_about"),
        price: None,
        from: None,
        category: 0,
    }];
    let from = |id: &opendc_data::Id| Some(strings.with("ui.from_mod", registry.mod_of(id)));
    macro_rules! add {
        ($kind:ident, $tool:ident, $group:expr) => {{
            let mut found: Vec<_> = registry.$kind.iter().collect();
            let group = $group;
            found.sort_by_key(|(id, e)| (group(&e.spec), e.spec.price, (*id).clone()));
            for (id, entry) in found {
                items.push(BuildItem {
                    tool: Tool::$tool(id.clone()),
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    price: Some(Money::from_units(entry.spec.price)),
                    from: from(id),
                    category: 0,
                });
            }
        }};
    }
    add!(flooring, Floor, |_: &_| false);
    add!(wall, Wall, |w: &opendc_data::defs::Wall| w.door);
    add!(tray, Tray, |_: &_| false);
    // Shelving, which holds what is delivered until it is used.
    let mut shelving: Vec<_> = registry.shelving.iter().collect();
    shelving.sort_by_key(|(id, e)| (e.spec.price, (*id).clone()));
    for (id, entry) in shelving {
        items.push(BuildItem {
            tool: Tool::Shelving(id.clone()),
            name: entry.name.clone(),
            description: entry.description.clone(),
            price: Some(Money::from_units(entry.spec.price)),
            from: from(id),
            category: 0,
        });
    }
    for item in &mut items {
        item.category = match &item.tool {
            Tool::Land => 0,
            Tool::Floor(_) => 1,
            Tool::Wall(id) if registry.wall.get(id).is_some_and(|w| w.spec.door) => 3,
            Tool::Wall(_) => 2,
            Tool::Tray(_) => 4,
            _ => 5,
        };
    }
    items
}

impl Hud {
    pub(super) fn build_window(
        &mut self,
        pass: &mut Pass<'_>,
        info: &Info,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get("ui.window.build");
        let area = pass.window(Screen::Build.id(), &title, theme::TITLE_BROWN);
        // A tool picked some other way brings its page to the front.
        if let Some(tool) = &info.tool
            && self.build_seen.as_ref() != Some(tool)
        {
            if let Some(item) = self.build_items.iter().find(|i| &i.tool == tool) {
                self.build_page = item.category;
            }
            self.build_seen = Some(tool.clone());
        } else if info.tool.is_none() {
            self.build_seen = None;
        }
        let strings = &self.strings;

        let half = area.w / 2;
        let modes = [
            (false, "ui.build.build", "ui.build.build_tip"),
            (true, "ui.build.remove", "ui.build.remove_tip"),
        ];
        for (i, (remove, label, tip)) in modes.into_iter().enumerate() {
            let rect = Rect::new(area.x + i as i32 * half, area.y, half - 1, 16);
            let id = WidgetId("build.mode", i as u32);
            let (label, tip) = (strings.get(label), strings.get(tip));
            if pass.button(id, rect, &label, info.remove == remove, &tip) {
                actions.push(Action::SetRemove(remove));
            }
        }

        // The pages, as buttons in two rows.
        let third = area.w / 3;
        for (i, key) in CATEGORIES.into_iter().enumerate() {
            let rect = Rect::new(
                area.x + (i as i32 % 3) * third,
                area.y + 19 + (i as i32 / 3) * 15,
                third - 1,
                14,
            );
            let label = strings.get(&format!("ui.build.page.{key}"));
            let id = WidgetId("build.page", i as u32);
            if pass.button(id, rect, &label, self.build_page == i, "") {
                self.build_page = i;
            }
        }
        let shown: Vec<usize> = (0..self.build_items.len())
            .filter(|&i| self.build_items[i].category == self.build_page)
            .collect();
        let list = Rect::new(area.x, area.y + 50, area.w, 7 * ROW + 2);
        let selected = shown
            .iter()
            .position(|&i| Some(&self.build_items[i].tool) == info.tool.as_ref());
        let land_price = world.game.campus().land_price();
        let clicked = pass.list(
            ITEMS,
            list,
            ROW,
            shown.len(),
            // The list highlights the row under the pointer only when it has
            // a selection, even one that is out of range.
            Some(selected.unwrap_or(usize::MAX)),
            |pass, i, row, hovered| {
                let item = &self.build_items[shown[i]];
                if hovered && let Some(from) = &item.from {
                    pass.hint(from);
                }
                let color = if selected == Some(i) {
                    theme::TEXT_LIGHT
                } else {
                    theme::TEXT
                };
                let price = money(item.price.unwrap_or(land_price));
                let price_width = pass.font().width(&price);
                let name = pass.font().fit(&item.name, row.w - price_width - 12);
                pass.text(row.x + 3, row.y + 3, &name, color);
                pass.text(row.right() - price_width - 3, row.y + 3, &price, color);
            },
        );
        if let Some(index) = clicked {
            // Clicking the chosen tool again puts it down.
            let tool =
                (selected != Some(index)).then(|| self.build_items[shown[index]].tool.clone());
            actions.push(Action::PickTool(tool));
        }

        let about = Rect::new(
            area.x,
            list.bottom() + 3,
            area.w,
            area.bottom() - list.bottom() - 3,
        );
        let mut rows = Vec::new();
        let campus = world.game.campus();
        let jobs = campus.queue().len();
        if jobs > 0 {
            let minutes = campus.minutes_of_building();
            let (hours, rest) = (minutes / 60, minutes % 60);
            let time = if hours == 0 {
                strings.with("ui.build.minutes", &rest.to_string())
            } else {
                strings.with("ui.build.hours", &hours.to_string()).replacen(
                    "{}",
                    &rest.to_string(),
                    1,
                )
            };
            let status = strings
                .with("ui.build.jobs", &jobs.to_string())
                .replacen("{}", &time, 1);
            wrapped(pass, about, &status, theme::HEADING, &mut rows);
            if world.game.street().is_waiting(Caller::Builders) {
                let held = strings.get("ui.build.in_line");
                wrapped(pass, about, &held, theme::TEXT, &mut rows);
            }
            if info.speed == Speed::Paused {
                let waiting = strings.get("ui.build.jobs_paused");
                wrapped(pass, about, &waiting, theme::TEXT, &mut rows);
            }
        }
        let chosen = info
            .tool
            .as_ref()
            .and_then(|t| self.build_items.iter().find(|i| &i.tool == t));
        match chosen {
            Some(item) => {
                if !item.description.is_empty() {
                    wrapped(pass, about, &item.description, theme::TEXT_SOFT, &mut rows);
                }
                let hint = match &item.tool {
                    Tool::Land | Tool::Floor(_) => "ui.build.hint_area",
                    Tool::Wall(id) if world.registry.wall.get(id).is_some_and(|w| w.spec.door) => {
                        "ui.build.hint_door"
                    }
                    Tool::Wall(_) => "ui.build.hint_wall",
                    Tool::Shelving(_) => "ui.build.hint_shelving",
                    Tool::Tray(id)
                        if world.registry.tray.get(id).is_some_and(|t| {
                            matches!(t.spec.carries, TrayCarries::ColdDuct | TrayCarries::HotDuct)
                        }) =>
                    {
                        "ui.build.hint_duct"
                    }
                    _ => "ui.build.hint_tray",
                };
                wrapped(pass, about, &strings.get(hint), theme::HEADING, &mut rows);
                if let Some(from) = &item.from {
                    wrapped(pass, about, from, theme::TEXT_SOFT, &mut rows);
                }
            }
            None => wrapped(
                pass,
                about,
                &strings.get("ui.build.choose"),
                theme::TEXT_SOFT,
                &mut rows,
            ),
        }
        text_area(pass, WidgetId("build.about", 0), about, &rows);
    }
}
