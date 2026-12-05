//! The rule list of a router or firewall: what it lets through and what it
//! stops, by VLAN and service, in order. At the technician level it is kept
//! for the player and only shown.

use opendc_sim::plant::{MOST_RULES, NetService, Plant, Rule, on_guard};
use opendc_sim::{Command, Complexity, Skill};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::column::Column;
use super::rack::Selection;
use super::servers::row_colors;
use super::{Action, Hud, Screen, World};
use crate::gear::label;
use crate::strings::Strings;

const LIST: WidgetId = WidgetId("rules.list", 0);
const ROW: i32 = 16;
const SIDE: i32 = 168;

/// Which device the window is about, and the rule picked in it.
#[derive(Debug, Default)]
pub struct RulesState {
    pub device: Option<u32>,
    picked: Option<usize>,
}

/// One rule in words: what it does, to which VLAN and which service.
pub fn rule_line(strings: &Strings, plant: &Plant, number: usize, rule: Rule) -> String {
    let action = strings.get(if rule.allow {
        "ui.rules.allow"
    } else {
        "ui.rules.deny"
    });
    let vlan = match rule.vlan {
        Some(v) => super::rack::vlans::label(strings, plant, v),
        None => strings.get("ui.rules.any_vlan"),
    };
    let service = service_name(strings, rule.service);
    super::words::fill(
        strings,
        "ui.rules.line",
        &[&(number + 1).to_string(), &action, &vlan, &service],
    )
}

pub fn service_name(strings: &Strings, service: Option<NetService>) -> String {
    match service {
        Some(s) => strings.get(&format!("ui.rules.service.{}", s.name())),
        None => strings.get("ui.rules.any_service"),
    }
}

/// The routers and firewalls of the site.
fn devices(world: &World<'_>) -> Vec<u32> {
    let plant = world.game.plant();
    plant
        .gear()
        .filter(|(id, g)| g.kind.is_switch() && plant.has_rules(world.registry, *id))
        .map(|(id, _)| id)
        .collect()
}

/// The VLAN after this one, round through any.
fn next_vlan(plant: &Plant, now: Option<u16>) -> Option<u16> {
    let all = plant.vlan_numbers();
    match now {
        None => all.first().copied(),
        Some(v) => {
            let at = all.iter().position(|&n| n == v);
            at.and_then(|i| all.get(i + 1)).copied()
        }
    }
}

/// The service after this one, round through any.
fn next_service(now: Option<NetService>) -> Option<NetService> {
    let all = NetService::ALL;
    match now {
        None => Some(all[0]),
        Some(s) => {
            let at = all.iter().position(|&n| n == s).unwrap_or(0);
            all.get(at + 1).copied()
        }
    }
}

impl Hud {
    /// Opens the rule list of a router or firewall.
    pub fn show_rules(&mut self, gear: u32) {
        self.rules.device = Some(gear);
        self.rules.picked = None;
    }

    pub(super) fn rules_window(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let strings = &self.strings;
        let (registry, game) = (world.registry, world.game);
        let plant = game.plant();
        let title = strings.get("ui.window.rules");
        let area = pass.window(Screen::Rules.id(), &title, theme::TITLE_BLUE);
        let all = devices(world);
        // The device picked in the rack window, or the one asked for before.
        let chosen = match self.racks.selection {
            Selection::Gear(id) if all.contains(&id) => Some(id),
            _ => None,
        };
        let device = chosen
            .or(self.rules.device.filter(|d| all.contains(d)))
            .or(all.first().copied());
        if device != self.rules.device {
            self.rules.device = device;
            self.rules.picked = None;
        }
        let Some(device) = device else {
            pass.text(
                area.x + 4,
                area.y + 4,
                &strings.get("ui.rules.none"),
                theme::TEXT_SOFT,
            );
            return;
        };
        let Some(item) = plant.item(device) else {
            return;
        };
        let level = game.level_of(Skill::Network);
        let rules = plant.rules_of(device).into_owned();
        let automatic = plant.rules_automatic(device);
        let mut side = Column::new(Rect::new(
            area.right() - SIDE,
            area.y,
            SIDE,
            area.h,
        ));
        let head = strings.with("ui.rules.of", &label(strings, item));
        side.text(pass, &head, theme::HEADING);
        let (state, color) = if on_guard(&rules) {
            ("ui.rules.guarded", theme::TEXT)
        } else {
            ("ui.rules.open", theme::WARNING)
        };
        side.text(pass, &strings.get(state), color);
        let how = if level == Complexity::Technician {
            "ui.rules.kept"
        } else if automatic {
            "ui.rules.automatic"
        } else {
            "ui.rules.own"
        };
        side.text(pass, &strings.get(how), theme::TEXT_SOFT);
        if all.len() > 1 {
            let at = all.iter().position(|&d| d == device).unwrap_or(0);
            let next = all[(at + 1) % all.len()];
            let text = strings.get("ui.rules.next_device");
            if side.button(pass, WidgetId("rules.device", 0), &text, true, "") {
                self.rules.device = Some(next);
                self.rules.picked = None;
                if matches!(self.racks.selection, Selection::Gear(_)) {
                    self.racks.selection = Selection::Gear(next);
                }
            }
        }
        side.gap();
        // The list, with the implicit last rule below it.
        let list = Rect::new(area.x, area.y, area.w - SIDE - 4, area.h - 14);
        let picked = self.rules.picked.filter(|&i| i < rules.len());
        let lines: Vec<String> = rules
            .iter()
            .enumerate()
            .map(|(i, &r)| rule_line(strings, plant, i, r))
            .collect();
        if let Some(i) = pass.list(LIST, list, ROW, lines.len(), picked, |pass, i, row, on| {
            let [_, text_color] = row_colors(on);
            let color = if rules[i].allow {
                text_color
            } else {
                theme::WARNING
            };
            let words = pass.font().fit(&lines[i], row.w - 6);
            pass.text(row.x + 3, row.y + 4, &words, color);
        }) {
            self.rules.picked = Some(i);
        }
        pass.text(
            area.x + 2,
            area.bottom() - 12,
            &strings.get("ui.rules.implicit"),
            theme::TEXT_SOFT,
        );
        if level == Complexity::Technician {
            return;
        }
        let picked = self.rules.picked.filter(|&i| i < rules.len());
        let mut issue = |side: &mut Column, pass: &mut Pass<'_>, n: u32, key: &str, list: Option<Vec<Rule>>, tip: &str| {
            let command = Command::SetRules {
                gear: device,
                rules: list.clone(),
            };
            let error = game.quote(registry, &command).error;
            let tip = match error {
                Some(e) => strings.get(e.key()),
                None => strings.get(tip),
            };
            let clicked = side.button(pass, WidgetId("rules.edit", n), &strings.get(key), error.is_none(), &tip);
            if clicked {
                actions.push(Action::Issue(command));
            }
            clicked
        };
        // A new rule goes after the one picked, or before the last.
        let at = picked.map_or(rules.len().saturating_sub(1), |i| i + 1);
        let mut added = rules.clone();
        added.insert(
            at.min(added.len()),
            Rule {
                vlan: None,
                service: Some(NetService::Web),
                allow: true,
            },
        );
        let fits = rules.len() < MOST_RULES;
        if issue(
            &mut side,
            pass,
            0,
            "ui.rules.add",
            fits.then_some(added).or(Some(rules.clone())),
            "ui.rules.add_tip",
        ) {
            self.rules.picked = Some(at);
        }
        if let Some(i) = picked {
            let rule = rules[i];
            let mut change = |f: &dyn Fn(&mut Vec<Rule>)| {
                let mut list = rules.clone();
                f(&mut list);
                Some(list)
            };
            let vlan = change(&|l| l[i].vlan = next_vlan(plant, rule.vlan));
            let vlan_key = "ui.rules.vlan";
            let vlan_text = match rule.vlan {
                Some(v) => super::rack::vlans::label(strings, plant, v),
                None => strings.get("ui.rules.any_vlan"),
            };
            let text = strings.with(vlan_key, &vlan_text);
            let command = Command::SetRules {
                gear: device,
                rules: vlan,
            };
            let ok = game.quote(registry, &command).error.is_none();
            let tip = strings.get("ui.rules.vlan_tip");
            if side.button(pass, WidgetId("rules.vlan", 0), &text, ok, &tip) {
                actions.push(Action::Issue(command));
            }
            let text = strings.with("ui.rules.service", &service_name(strings, rule.service));
            let command = Command::SetRules {
                gear: device,
                rules: change(&|l| l[i].service = next_service(rule.service)),
            };
            let tip = strings.get("ui.rules.service_tip");
            if side.button(pass, WidgetId("rules.service", 0), &text, true, &tip) {
                actions.push(Action::Issue(command));
            }
            let key = if rule.allow {
                "ui.rules.make_deny"
            } else {
                "ui.rules.make_allow"
            };
            let flipped = change(&|l| l[i].allow = !rule.allow);
            issue(&mut side, pass, 1, key, flipped, "ui.rules.action_tip");
            if i > 0 && issue(&mut side, pass, 2, "ui.rules.up", change(&|l| l.swap(i, i - 1)), "ui.rules.move_tip") {
                self.rules.picked = Some(i - 1);
            }
            if i + 1 < rules.len()
                && issue(&mut side, pass, 3, "ui.rules.down", change(&|l| l.swap(i, i + 1)), "ui.rules.move_tip")
            {
                self.rules.picked = Some(i + 1);
            }
            if issue(&mut side, pass, 4, "ui.rules.remove", change(&|l| {
                l.remove(i);
            }), "ui.rules.remove_tip") {
                self.rules.picked = None;
            }
        }
        side.gap();
        if !automatic {
            issue(&mut side, pass, 5, "ui.rules.reset", None, "ui.rules.reset_tip");
        }
    }
}
