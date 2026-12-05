//! The business windows. Business has the money, the pools of servers, the
//! plans on sale, the clients, their support tickets and contracts; Staff, Finance
//! (the bank, ads and rivals) and Research are windows of their own, drawn from
//! the same tabs.

mod ads;
mod bank;
mod clients;
pub(super) mod contracts;
pub(in crate::hud) mod overview;
mod plans;
mod pools;
mod research;
mod rivals;
mod staff;
pub(super) use pools::offline_reason;
mod tickets;
pub(super) mod words;

#[cfg(test)]
mod tests;

use opendc_sim::{Command, CommandError};
use opendc_ui::{Pass, Rect, WidgetId, theme};

use super::{Action, Hud, Screen, World};
use crate::strings::Strings;

const BUTTON: i32 = 16;
const TALL_ROW: i32 = 22;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Overview,
    Pools,
    Plans,
    Clients,
    Contracts,
    Tickets,
    Staff,
    Research,
    Rivals,
    Bank,
    Ads,
}

impl Tab {
    pub const ALL: [Self; 11] = [
        Self::Overview,
        Self::Pools,
        Self::Plans,
        Self::Clients,
        Self::Contracts,
        Self::Tickets,
        Self::Staff,
        Self::Research,
        Self::Rivals,
        Self::Bank,
        Self::Ads,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Pools => "pools",
            Self::Plans => "plans",
            Self::Clients => "clients",
            Self::Contracts => "contracts",
            Self::Tickets => "tickets",
            Self::Staff => "staff",
            Self::Research => "research",
            Self::Rivals => "rivals",
            Self::Bank => "bank",
            Self::Ads => "ads",
        }
    }

    /// The window the tab is in.
    pub fn screen(self) -> Screen {
        match self {
            Self::Staff => Screen::Staff,
            Self::Research => Screen::Research,
            Self::Bank | Self::Ads | Self::Rivals => Screen::Finance,
            _ => Screen::Business,
        }
    }
}

/// The tabs of each of the business windows, in order.
fn tabs_of(screen: Screen) -> &'static [Tab] {
    match screen {
        Screen::Staff => &[Tab::Staff],
        Screen::Research => &[Tab::Research],
        Screen::Finance => &[Tab::Bank, Tab::Ads, Tab::Rivals],
        _ => &[
            Tab::Overview,
            Tab::Pools,
            Tab::Plans,
            Tab::Clients,
            Tab::Tickets,
            Tab::Contracts,
        ],
    }
}

#[derive(Default)]
pub struct BusinessState {
    /// The tab of the Business window.
    pub tab: Tab,
    /// The tab of the Finance window, if one was picked: it starts on the
    /// bank.
    pub finance: Option<Tab>,
    pools: pools::PoolsState,
    plans: plans::PlansState,
    staff: staff::StaffState,
    research: research::ResearchState,
    pub contracts: contracts::ContractsState,
    /// The ticket being answered, by number.
    ticket: Option<u32>,
    /// The chosen client, by number.
    client: Option<u32>,
    /// The client whose service is to be ended, once asked twice.
    ending: Option<u32>,
}

impl BusinessState {
    /// Brings a tab forward in its window, which is the one to open.
    pub fn show(&mut self, tab: Tab) -> Screen {
        match tab.screen() {
            Screen::Business => self.tab = tab,
            Screen::Finance => self.finance = Some(tab),
            _ => {}
        }
        self.ending = None;
        tab.screen()
    }
}

#[cfg(test)]
impl BusinessState {
    pub fn show_pool(&mut self, number: u32, server: Option<u32>) {
        self.tab = Tab::Pools;
        self.pools.pool = Some(number);
        self.pools.server = server;
        self.pools.about_server = server.is_some();
    }

    pub fn show_plan(&mut self, number: u32) {
        self.tab = Tab::Plans;
        self.plans.open(number);
    }

    /// The price in the plan that is being worked on.
    pub fn drafted_price(&self) -> Option<opendc_sim::Money> {
        self.plans.drafted_price()
    }

    pub fn show_project(&mut self, project: &opendc_data::Id) {
        self.tab = Tab::Research;
        self.research.show(project);
    }

    pub fn show_client(&mut self, number: u32) {
        self.tab = Tab::Clients;
        self.client = Some(number);
    }
}

/// Why a command would be refused, if it would.
pub(super) fn refusal(world: &World<'_>, command: &Command) -> Option<CommandError> {
    world.game.quote(world.registry, command).error
}

/// A button that issues a command, out of use while the command would be
/// refused. Its tooltip says why.
fn command_button(
    pass: &mut Pass<'_>,
    strings: &Strings,
    world: &World<'_>,
    (id, rect): (WidgetId, Rect),
    label: &str,
    command: Command,
    actions: &mut Vec<Action>,
) -> Option<CommandError> {
    let error = refusal(world, &command);
    let tip = error.map_or_else(String::new, |e| strings.get(e.key()));
    if super::servers::action_button(pass, id, rect, label, error.is_none(), &tip) {
        actions.push(Action::Issue(command));
    }
    error
}

impl Hud {
    /// One of the business windows: Business, Staff, Finance or Research.
    pub(super) fn business_window(
        &mut self,
        pass: &mut Pass<'_>,
        screen: Screen,
        world: &World<'_>,
        actions: &mut Vec<Action>,
    ) {
        let title = self.strings.get(&format!("ui.window.{}", screen.name()));
        let area = pass.window(screen.id(), &title, theme::TITLE_BROWN);
        let tabs = tabs_of(screen);
        let shown = match screen {
            Screen::Business => self.business.tab,
            Screen::Finance => self.business.finance.unwrap_or(Tab::Bank),
            _ => tabs[0],
        };
        // A window of one tab has no row of tabs.
        let body = if tabs.len() > 1 {
            self.business_tabs(pass, world, area, tabs, shown);
            let top = area.y + BUTTON + 4;
            Rect::new(area.x, top, area.w, area.bottom() - top)
        } else {
            area
        };
        match shown {
            Tab::Overview => self.overview_tab(pass, world, body, actions),
            Tab::Pools => self.pools_tab(pass, world, body, actions),
            Tab::Plans => self.plans_tab(pass, world, body, actions),
            Tab::Clients => self.clients_tab(pass, world, body, actions),
            Tab::Contracts => self.contracts_tab(pass, world, body, actions),
            Tab::Tickets => self.tickets_tab(pass, world, body, actions),
            Tab::Staff => self.staff_tab(pass, world, body, actions),
            Tab::Research => self.research_tab(pass, world, body, actions),
            Tab::Rivals => self.rivals_tab(pass, world, body, actions),
            Tab::Bank => self.bank_tab(pass, world, body, actions),
            Tab::Ads => self.ads_tab(pass, world, body, actions),
        }
    }

    /// The row of tabs at the top of a business window.
    fn business_tabs(
        &mut self,
        pass: &mut Pass<'_>,
        world: &World<'_>,
        area: Rect,
        tabs: &[Tab],
        shown: Tab,
    ) {
        let waiting = world
            .game
            .business()
            .clients()
            .filter(|c| {
                use opendc_sim::business::ClientState;
                // Those who ask, and those behind who are still served.
                c.state == ClientState::Requested
                    || (c.state == ClientState::Active && c.arrears.is_some())
            })
            .count();
        let open = world.game.business().tickets().len();
        // Work that was brought to the company and waits for an answer.
        let brought = world
            .game
            .business()
            .offers()
            .iter()
            .filter(|o| o.source != opendc_sim::business::Source::Board)
            .count();
        let mut x = area.x;
        let width = area.w / tabs.len() as i32 - 2;
        for &tab in tabs {
            let mut label = self.strings.get(&format!("ui.business.tab.{}", tab.name()));
            // What wants attention is counted on the tab.
            let count = match tab {
                Tab::Clients => waiting,
                Tab::Contracts => brought,
                Tab::Tickets => open,
                _ => 0,
            };
            if count > 0 {
                label = format!("{label} ({count})");
            }
            let rect = Rect::new(x, area.y, width, BUTTON);
            let number = Tab::ALL.iter().position(|t| *t == tab).unwrap_or(0) as u32;
            if pass.button(
                WidgetId("business.tab", number),
                rect,
                &label,
                shown == tab,
                "",
            ) {
                self.business.show(tab);
            }
            x += width + 2;
        }
    }
}
