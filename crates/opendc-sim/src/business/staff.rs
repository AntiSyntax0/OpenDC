//! The people the company employs, and what each of them adds.

use opendc_data::defs::{Staff, StaffJob};
use opendc_data::{Id, Registry};
use serde::{Deserialize, Serialize};

use super::{Business, Event, Ground, security};
use crate::plant::{Hand, MAX_LEVEL, Stock, Trade, Worked};
use crate::server::Goods;
use crate::{CommandError as E, Money};
use crate::{Complexity, Skill};
use opendc_data::Date;

pub const MAX_STAFF: usize = 20;
/// Candidates on offer each week, without and with a recruiter.
pub const POOL_SMALL: u8 = 3;
pub const POOL_LARGE: u8 = 8;
/// Days a course takes.
pub const COURSE_DAYS: u32 = 5;
/// Fatigue, in thousandths, at which people start to count the days.
const WEARY: u16 = 800;
/// Days of being worn out before someone quits.
const QUIT_AFTER_TIRED: u8 = 14;
/// Days of unpaid wages before someone quits.
const QUIT_AFTER_UNPAID: u8 = 3;
/// Overtime pays this many percent of the usual.
const OVERTIME_PERCENT: u128 = 150;

/// How long work kept for a person or a team waits for them before anyone
/// else may take it: a pinned ticket,
pub const PIN_WAIT_MINUTES: u64 = 60;

/// When someone works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Shift {
    /// 08:00 to 16:00.
    #[default]
    Day,
    /// 16:00 to midnight.
    Evening,
    /// Midnight to 08:00.
    Night,
}

impl Shift {
    pub const ALL: [Self; 3] = [Self::Day, Self::Evening, Self::Night];

    /// Whether a minute of the day is within the shift.
    pub fn covers(self, minute_of_day: u32) -> bool {
        let hour = minute_of_day / 60 % 24;
        match self {
            Self::Day => (8..16).contains(&hour),
            Self::Evening => hour >= 16,
            Self::Night => hour < 8,
        }
    }
}

/// Who a kind of ticket, or a maintenance plan, is given to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Assignee {
    #[default]
    Anyone,
    /// One person, by number.
    Person(u32),
    /// A team: everyone whose shift it is. Night support count as the night
    /// team, whatever their shift says.
    Team(Shift),
}

/// A desk at the support desk this minute: whose it is, if anyone's, and its
/// speed in percent of the usual.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seat {
    pub number: Option<u32>,
    pub speed: u16,
}

/// A course that someone is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Course {
    pub trade: Trade,
    pub minutes_left: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Employee {
    pub number: u32,
    /// What they were hired as, from the content.
    pub role: Id,
    pub since: Date,
    #[serde(default)]
    pub shift: Shift,
    /// Works outside the shift too, at overtime pay and a price in tiredness.
    #[serde(default)]
    pub on_call: bool,
    /// What they have reached in each trade. Zero means what the role starts
    /// with.
    #[serde(default)]
    pub levels: [u8; 4],
    /// Minutes of work in each trade.
    #[serde(default)]
    pub xp: [u32; 4],
    /// Thousandths: 0 is fresh, 1000 is worn out.
    #[serde(default)]
    pub fatigue: u16,
    /// Days in a row of being worn out.
    #[serde(default)]
    pub tired_days: u8,
    /// Days in a row without pay.
    #[serde(default)]
    pub unpaid_days: u8,
    #[serde(default)]
    pub course: Option<Course>,
    /// Minutes worked outside the shift today.
    #[serde(default)]
    pub overtime_minutes: u32,
    /// What they ask, in percent of the role's wage. Zero means all of it.
    #[serde(default)]
    pub wage_percent: u16,
}

/// Someone looking for work, until the week is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub slot: u8,
    pub role: Id,
    /// Levels above what the role starts with.
    pub lift: u8,
    pub fee: Money,
    pub monthly: Money,
}

/// Total minutes of work in a trade that it takes to pass the level.
pub fn xp_for_next(level: u8) -> u32 {
    300 * u32::from(level) * (u32::from(level) + 1)
}

impl Employee {
    fn new(number: u32, role: Id, since: Date) -> Self {
        Self {
            number,
            role,
            since,
            shift: Shift::Day,
            on_call: false,
            levels: [0; 4],
            xp: [0; 4],
            fatigue: 0,
            tired_days: 0,
            unpaid_days: 0,
            course: None,
            overtime_minutes: 0,
            wage_percent: 0,
        }
    }

    /// Where the role starts in a trade.
    fn start_level(spec: &Staff, trade: Trade) -> u8 {
        let senior = match spec.job {
            StaffJob::Technician => spec.power >= 100,
            StaffJob::Support | StaffJob::NightSupport => spec.power >= 175,
            _ => false,
        };
        let fits = match spec.job {
            StaffJob::Technician => trade != Trade::Support,
            StaffJob::Support | StaffJob::NightSupport => trade == Trade::Support,
            _ => false,
        };
        if fits && senior { 3 } else { 1 }
    }

    /// The level reached in a trade.
    pub fn level(&self, registry: &Registry, trade: Trade) -> u8 {
        match self.levels[trade.index()] {
            0 => registry
                .staff
                .get(&self.role)
                .map_or(1, |s| Self::start_level(&s.spec, trade)),
            n => n,
        }
    }

    /// What they are paid in a month.
    pub fn monthly(&self, registry: &Registry) -> Money {
        let base = registry
            .staff
            .get(&self.role)
            .map_or(Money::ZERO, |s| Money::from_units(s.spec.monthly));
        match self.wage_percent {
            0 => base,
            p => Money::from_cents(base.cents() * i64::from(p) / 100),
        }
    }

    /// Whether they are due at work at a minute of the day.
    pub fn at_work(&self, minute_of_day: u32) -> bool {
        self.shift.covers(minute_of_day) || self.on_call
    }

    /// The team they are on.
    pub fn team(&self, registry: &Registry) -> Shift {
        let night = registry
            .staff
            .get(&self.role)
            .is_some_and(|s| s.spec.job == StaffJob::NightSupport);
        if night { Shift::Night } else { self.shift }
    }

    /// Whether work given to someone is theirs.
    pub fn is_assigned(&self, registry: &Registry, to: Assignee) -> bool {
        match to {
            Assignee::Anyone => true,
            Assignee::Person(n) => n == self.number,
            Assignee::Team(shift) => self.team(registry) == shift,
        }
    }

    /// How fast their desk is, in percent of the usual: what the role gives,
    /// and a quarter more for each level of support above where it starts.
    pub fn desk_speed(&self, registry: &Registry) -> u16 {
        let Some(entry) = registry.staff.get(&self.role) else {
            return 0;
        };
        let start = Self::start_level(&entry.spec, Trade::Support);
        let above = self.level(registry, Trade::Support).saturating_sub(start);
        let speed = u32::from(entry.spec.power) * (100 + 25 * u32::from(above)) / 100;
        speed.min(u32::from(u16::MAX)) as u16
    }
}

/// The most that people in one job can add between them. The desks have no
/// limit but [`MAX_STAFF`].
fn most(job: StaffJob) -> u32 {
    match job {
        StaffJob::Technician => 300,
        StaffJob::Logistics => 40,
        StaffJob::Sales => 60,
        StaffJob::Support | StaffJob::NightSupport | StaffJob::Researcher | StaffJob::Recruiter => {
            u32::MAX
        }
    }
}

impl Business {
    /// Everyone employed, in the order they were hired.
    pub fn staff(&self) -> &[Employee] {
        &self.staff
    }

    /// What the people in one job add up to: a desk's speed, or percent more
    /// from the technician, off delivery times or on top of the shoppers.
    pub fn staff_power(&self, registry: &Registry, job: StaffJob) -> u32 {
        self.staff
            .iter()
            .filter_map(|e| registry.staff.get(&e.role))
            .filter(|s| s.spec.job == job)
            .fold(0u32, |sum, s| sum.saturating_add(s.spec.power.into()))
            .min(most(job))
    }

    /// The speed of each desk a job opens, in percent of the usual.
    pub(super) fn desks(&self, registry: &Registry, job: StaffJob) -> Vec<u16> {
        self.seats(registry, job)
            .into_iter()
            .map(|s| s.speed)
            .collect()
    }

    /// The desks a job opens, with whose each is. Nobody on a course is at a
    /// desk.
    pub(super) fn seats(&self, registry: &Registry, job: StaffJob) -> Vec<Seat> {
        self.staff
            .iter()
            .filter(|e| e.course.is_none())
            .filter(|e| {
                registry
                    .staff
                    .get(&e.role)
                    .is_some_and(|s| s.spec.job == job)
            })
            .map(|e| Seat {
                number: Some(e.number),
                speed: e.desk_speed(registry),
            })
            .collect()
    }

    /// Who a kind of ticket is pinned to.
    pub fn pin(&self, kind: &Id) -> Assignee {
        self.pins.get(kind).copied().unwrap_or_default()
    }

    /// Pins a kind of ticket to a person or a team, or to anyone.
    pub(crate) fn set_pin(
        &mut self,
        registry: &Registry,
        kind: &Id,
        to: Assignee,
    ) -> Result<(), E> {
        if !registry.ticket.contains_key(kind) {
            return Err(E::UnknownItem);
        }
        if let Assignee::Person(n) = to
            && self.staff.iter().all(|e| e.number != n)
        {
            return Err(E::NothingToDo);
        }
        if self.pin(kind) == to {
            return Err(E::NothingToDo);
        }
        if to == Assignee::Anyone {
            self.pins.remove(kind);
        } else {
            self.pins.insert(kind.clone(), to);
        }
        Ok(())
    }

    /// The numbers of the people that work given to someone is theirs.
    pub fn assigned(&self, registry: &Registry, to: Assignee) -> Vec<u32> {
        self.staff
            .iter()
            .filter(|e| e.is_assigned(registry, to))
            .map(|e| e.number)
            .collect()
    }

    /// Someone at a desk answered tickets for a minute, and learns from it.
    pub(super) fn desk_worked(&mut self, registry: &Registry, date: Date, number: u32) {
        let Some(e) = self.staff.iter_mut().find(|e| e.number == number) else {
            return;
        };
        let i = Trade::Support.index();
        e.xp[i] = e.xp[i].saturating_add(1);
        let level = e.level(registry, Trade::Support);
        if level < MAX_LEVEL && e.xp[i] >= xp_for_next(level) {
            e.levels[i] = level + 1;
            self.tell(date, &number.to_string(), "", Event::Learned);
        }
    }

    /// Wages for a month, as things stand.
    pub fn monthly_wages(&self, registry: &Registry) -> Money {
        self.staff
            .iter()
            .fold(Money::ZERO, |sum, e| sum.plus(e.monthly(registry)))
    }

    /// Takes someone on and returns the fee for finding them.
    pub(crate) fn hire(&mut self, ground: &mut Ground<'_>, role: &Id) -> Result<Money, E> {
        let entry = ground.registry.staff.get(role).ok_or(E::UnknownItem)?;
        if self.staff.len() >= MAX_STAFF {
            return Err(E::TooMuchAtOnce);
        }
        let number = self.next_number();
        self.staff
            .push(Employee::new(number, role.clone(), ground.date));
        self.hurry_deliveries(ground);
        let fee = Money::from_units(entry.spec.hire_fee);
        self.books.today.wages = self.books.today.wages.plus(fee);
        Ok(fee)
    }

    /// Takes on one of the week's candidates and returns the fee.
    pub(crate) fn hire_candidate(
        &mut self,
        ground: &mut Ground<'_>,
        week: u32,
        slot: u8,
    ) -> Result<Money, E> {
        if week != self.day / 7 {
            return Err(E::NothingToDo);
        }
        let found = self
            .candidates(ground.registry)
            .into_iter()
            .find(|c| c.slot == slot)
            .ok_or(E::NothingToDo)?;
        if self.staff.len() >= MAX_STAFF {
            return Err(E::TooMuchAtOnce);
        }
        let spec = &ground
            .registry
            .staff
            .get(&found.role)
            .ok_or(E::UnknownItem)?
            .spec;
        let number = self.next_number();
        let mut employee = Employee::new(number, found.role.clone(), ground.date);
        if found.lift > 0 {
            for trade in Trade::ALL {
                let start = Employee::start_level(spec, trade);
                employee.levels[trade.index()] = (start + found.lift).min(MAX_LEVEL);
            }
            employee.wage_percent = 100 + 25 * u16::from(found.lift);
        }
        self.staff.push(employee);
        self.hurry_deliveries(ground);
        self.books.today.wages = self.books.today.wages.plus(found.fee);
        Ok(found.fee)
    }

    /// The week the candidates belong to.
    pub fn candidate_week(&self) -> u32 {
        self.day / 7
    }

    /// The candidates on offer this week. They are the same for everyone who
    /// asks in the same week of the same game.
    pub fn candidates(&self, registry: &Registry) -> Vec<Candidate> {
        let mut roles: Vec<&Id> = registry
            .staff
            .iter()
            .filter(|(_, s)| s.spec.job != StaffJob::Recruiter)
            .map(|(id, _)| id)
            .collect();
        roles.sort();
        if roles.is_empty() {
            return Vec::new();
        }
        let size = if self.recruiters(registry) > 0 {
            POOL_LARGE
        } else {
            POOL_SMALL
        };
        // Some places have fewer people to hire, but never none.
        let size = (u32::from(size) * u32::from(self.candidate_percent) / 100).clamp(1, 16) as u8;
        let week = self.day / 7;
        (0..size)
            .filter_map(|slot| {
                let salt = 0x5741_4745 + u64::from(slot) * 16;
                let at = security::dice(self.security_seed, week * 7, salt, roles.len() as u32);
                let role = roles[at as usize];
                let spec = &registry.staff.get(role)?.spec;
                let lift = match security::dice(self.security_seed, week * 7, salt + 1, 10) {
                    0..=4 => 0,
                    5..=8 => 1,
                    _ => 2,
                };
                let percent = 100 + 25 * i64::from(lift);
                Some(Candidate {
                    slot,
                    role: role.clone(),
                    lift,
                    fee: Money::from_units(spec.hire_fee * percent / 100),
                    monthly: Money::from_units(spec.monthly * percent / 100),
                })
            })
            .collect()
    }

    fn recruiters(&self, registry: &Registry) -> usize {
        self.staff
            .iter()
            .filter_map(|e| registry.staff.get(&e.role))
            .filter(|s| s.spec.job == StaffJob::Recruiter)
            .count()
    }

    fn employee_mut(&mut self, number: u32) -> Result<&mut Employee, E> {
        self.staff
            .iter_mut()
            .find(|e| e.number == number)
            .ok_or(E::NothingToDo)
    }

    pub(crate) fn set_shift(&mut self, number: u32, shift: Shift) -> Result<(), E> {
        let e = self.employee_mut(number)?;
        if e.shift == shift {
            return Err(E::NothingToDo);
        }
        e.shift = shift;
        Ok(())
    }

    pub(crate) fn set_on_call(&mut self, number: u32, on_call: bool) -> Result<(), E> {
        let e = self.employee_mut(number)?;
        if e.on_call == on_call {
            return Err(E::NothingToDo);
        }
        e.on_call = on_call;
        Ok(())
    }

    /// What a course costs: a month's wage for each level the person has.
    pub fn course_cost(&self, registry: &Registry, number: u32, trade: Trade) -> Option<Money> {
        let e = self.staff.iter().find(|e| e.number == number)?;
        let level = e.level(registry, trade);
        Some(Money::from_cents(
            e.monthly(registry).cents() * i64::from(level),
        ))
    }

    pub(crate) fn send_on_course(
        &mut self,
        ground: &mut Ground<'_>,
        number: u32,
        trade: Trade,
    ) -> Result<Money, E> {
        let registry = ground.registry;
        let cost = self
            .course_cost(registry, number, trade)
            .ok_or(E::NothingToDo)?;
        let e = self.employee_mut(number)?;
        if e.course.is_some() || e.level(registry, trade) >= MAX_LEVEL {
            return Err(E::NothingToDo);
        }
        e.course = Some(Course {
            trade,
            minutes_left: COURSE_DAYS * 24 * 60,
        });
        Ok(cost)
    }

    /// The technicians who can work at a minute of the day.
    pub(crate) fn hands(&self, registry: &Registry, minute: u32) -> Vec<Hand> {
        self.staff
            .iter()
            .filter(|e| e.course.is_none() && e.at_work(minute))
            .filter(|e| {
                registry
                    .staff
                    .get(&e.role)
                    .is_some_and(|s| s.spec.job == StaffJob::Technician)
            })
            .map(|e| Hand {
                number: e.number,
                levels: Trade::ALL.map(|t| e.level(registry, t)),
                pace: 1000 - e.fatigue.min(1000) * 3 / 10,
            })
            .collect()
    }

    /// Notes who worked this minute: they learn, and tire if it was overtime.
    /// Everyone else rests, and those on a course get on with it.
    pub(crate) fn after_minute(
        &mut self,
        registry: &Registry,
        date: Date,
        worked: &[Worked],
        minute: u32,
        rest_bonus: u32,
    ) {
        let mut news: Vec<u32> = Vec::new();
        for e in &mut self.staff {
            if let Some(mut course) = e.course {
                course.minutes_left = course.minutes_left.saturating_sub(1);
                e.course = Some(course);
                if course.minutes_left == 0 {
                    let i = course.trade.index();
                    let level = e.level(registry, course.trade);
                    e.levels[i] = (level + 1).min(MAX_LEVEL);
                    e.xp[i] = e.xp[i].max(xp_for_next(level));
                    e.course = None;
                    news.push(e.number);
                }
                continue;
            }
            match worked.iter().find(|w| w.number == e.number) {
                Some(w) => {
                    let i = w.trade.index();
                    e.xp[i] += 1;
                    let level = e.level(registry, w.trade);
                    if level < MAX_LEVEL && e.xp[i] >= xp_for_next(level) {
                        e.levels[i] = level + 1;
                        news.push(e.number);
                    }
                    if !e.shift.covers(minute) {
                        e.overtime_minutes += 1;
                        e.fatigue = (e.fatigue + 2).min(1000);
                    }
                }
                None => {
                    // Comfort adds a rest now and then, spread evenly.
                    let extra = u16::from(minute * rest_bonus % 100 < rest_bonus);
                    e.fatigue = e.fatigue.saturating_sub(1 + extra);
                }
            }
        }
        for number in news {
            self.tell(date, &number.to_string(), "", Event::Learned);
        }
    }

    /// The end of the day: overtime is paid, and people who are worn out or
    /// unpaid may leave.
    pub(super) fn staff_day(&mut self, ground: &mut Ground<'_>) {
        let broke = ground.company.cash.cents() < 0;
        let mut extra: u128 = 0;
        for e in &mut self.staff {
            let monthly = e.monthly(ground.registry).cents().max(0) as u128;
            // A month's wage, twelve of them a year, over 365 days of eight
            // hours of sixty minutes.
            let minute = monthly * 12 * OVERTIME_PERCENT / 100;
            extra += minute * u128::from(e.overtime_minutes) / (365 * 8 * 60);
            e.overtime_minutes = 0;
            if e.fatigue >= WEARY {
                e.tired_days = e.tired_days.saturating_add(1);
            } else if e.fatigue < 400 {
                e.tired_days = 0;
            }
            e.unpaid_days = if broke {
                e.unpaid_days.saturating_add(1)
            } else {
                0
            };
        }
        let extra = Money::from_cents(i64::try_from(extra).unwrap_or(i64::MAX));
        self.books.today.wages = self.books.today.wages.plus(extra);
        ground.company.cash = ground.company.cash.minus(extra);
        let leaving: Vec<u32> = self
            .staff
            .iter()
            .filter(|e| e.tired_days >= QUIT_AFTER_TIRED || e.unpaid_days >= QUIT_AFTER_UNPAID)
            .map(|e| e.number)
            .collect();
        for number in leaving {
            let _ = self.dismiss(ground, number);
            self.tell(ground.date, &number.to_string(), "", Event::Quit);
        }
    }

    /// Turns rush delivery on or off for new orders, from the Engineer level
    /// of chores.
    pub(crate) fn set_rush(&mut self, ground: &mut Ground<'_>, rush: bool) -> Result<(), E> {
        if self.level_of(Skill::Chores) == Complexity::Technician || ground.shop.rush() == rush {
            return Err(E::NothingToDo);
        }
        ground.shop.set_rush(rush);
        Ok(())
    }

    /// The least of a part that the store keeps, by ordering more.
    pub fn spare_floors(&self) -> impl Iterator<Item = (&Id, u16)> {
        self.spare_floor.iter().map(|(p, &n)| (p, n))
    }

    /// Sets how many of a part to keep in the store, from the Engineer level
    /// of chores. Zero stops it.
    pub(crate) fn set_spare_floor(
        &mut self,
        registry: &Registry,
        part: &Id,
        least: u16,
    ) -> Result<(), E> {
        if self.level_of(Skill::Chores) == Complexity::Technician {
            return Err(E::NothingToDo);
        }
        registry.listing(part).ok_or(E::UnknownItem)?;
        if least > 200 {
            return Err(E::TooMuchAtOnce);
        }
        if least == 0 {
            self.spare_floor.remove(part);
        } else {
            self.spare_floor.insert(part.clone(), least);
        }
        Ok(())
    }

    /// Takes on someone who has come from another site, as they were.
    pub(crate) fn admit(&mut self, mut employee: Employee) {
        employee.number = self.next_number();
        employee.course = None;
        employee.unpaid_days = 0;
        self.staff.push(employee);
    }

    pub(crate) fn dismiss(&mut self, ground: &mut Ground<'_>, number: u32) -> Result<(), E> {
        let at = self.staff.iter().position(|e| e.number == number);
        self.staff.remove(at.ok_or(E::NothingToDo)?);
        // What was given to them goes back to anyone.
        self.pins.retain(|_, to| *to != Assignee::Person(number));
        self.maintenance.forget_person(number);
        self.hurry_deliveries(ground);
        Ok(())
    }

    fn hurry_deliveries(&self, ground: &mut Ground<'_>) {
        let cut = self.staff_power(ground.registry, StaffJob::Logistics);
        ground.shop.set_haste(cut as u8);
    }

    /// Someone in logistics orders a spare for each dead drive that has none
    /// in the store or on the way, if there is the money for it.
    pub(super) fn restock(&mut self, ground: &mut Ground<'_>) {
        let free = self.level_of(Skill::Chores) == Complexity::Technician;
        let helped = free || self.staff_power(ground.registry, StaffJob::Logistics) > 0;
        let mut wanted: Vec<(Id, usize)> = Vec::new();
        // The least to keep of a part, whoever is looking after the store.
        for (part, &least) in &self.spare_floor {
            wanted.push((part.clone(), usize::from(least)));
        }
        if !helped && wanted.is_empty() {
            return;
        }
        for (&(gear, _), fault) in &self.failed {
            if !helped {
                break;
            }
            if fault.queued || fault.swapped || !self.members.contains_key(&gear) {
                continue;
            }
            match wanted.iter_mut().find(|(part, _)| *part == fault.part) {
                Some((_, count)) => *count += 1,
                None => wanted.push((fault.part.clone(), 1)),
            }
        }
        if helped {
            wanted.extend(self.supplies_wanted(ground));
        }
        let reputation = self.trust(ground.registry);
        for (part, count) in wanted {
            let stock = Stock {
                part: part.clone(),
                length_m: 0,
            };
            let stored = ground
                .plant
                .spares()
                .filter(|&(s, _)| *s == stock)
                .map(|(_, n)| n as usize)
                .sum::<usize>();
            let coming = ground
                .shop
                .orders()
                .iter()
                .flat_map(|o| &o.lines)
                .filter(|l| matches!(&l.goods, Goods::Part { part: p, .. } if *p == part))
                .map(|l| usize::from(l.count))
                .sum::<usize>();
            let short = count.saturating_sub(stored + coming);
            if short == 0 {
                continue;
            }
            let mut shop = ground.shop.clone();
            let when = (ground.date, ground.now);
            let Ok(cost) = shop.order_parts(
                ground.registry,
                when,
                &part,
                0,
                short.min(usize::from(u16::MAX)) as u16,
                reputation,
            ) else {
                continue;
            };
            if ground.company.can_pay(cost) {
                *ground.shop = shop;
                ground.company.cash = ground.company.cash.minus(cost);
            }
        }
    }
}
