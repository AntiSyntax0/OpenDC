//! Reputation. It fills a level at a time: a level that has been reached is
//! kept, with whatever it unlocked, though the points within it can all be
//! lost. Good days only count for so much, so that a level takes a while
//! however big the company, and after trouble the name mends slowly at first.

use opendc_data::Date;

use super::{Business, Event};

/// Points of reputation in a level.
pub const LEVEL_POINTS: u32 = 1000;
pub(super) const START_REPUTATION: u32 = 100;
/// Standing is reputation in thousandths.
const STANDING: i64 = 1000;
const A_LEVEL: i64 = LEVEL_POINTS as i64 * STANDING;
/// The first level takes this many days of the best gains from nothing, each
/// further level this many more, and none more than the last of these.
const FIRST_LEVEL_DAYS: i64 = 100;
const MORE_DAYS_A_LEVEL: i64 = 30;
const MOST_LEVEL_DAYS: i64 = 360;
/// Days of unused room for gains that are held over, and days of gains that
/// can wait for room.
const ROOM_DAYS: i64 = 10;
const WAITING_DAYS: i64 = 14;
/// How fast gains come in, in thousandths of a percent of usual.
pub(super) const FULL_TRUST: u32 = 100_000;
const LEAST_TRUST: i64 = 25_000;
/// Each point lost takes this many percent off the rate of gain,
const TRUST_A_POINT: i64 = 2;
/// and each day that loses less than this much standing gives these back.
const BAD_DAY: i64 = STANDING;
const TRUST_A_DAY: u32 = 2_000;

/// The most standing that a day at this level can add.
fn best_day(level: u32) -> i64 {
    let days = FIRST_LEVEL_DAYS + MORE_DAYS_A_LEVEL * i64::from(level.saturating_sub(1));
    A_LEVEL / days.min(MOST_LEVEL_DAYS)
}

pub(super) const fn first_level() -> u32 {
    1
}

pub(super) const fn full_trust() -> u32 {
    FULL_TRUST
}

impl Business {
    /// Every point of the levels filled and of the one being filled. What is
    /// locked behind reputation is judged against this.
    pub fn reputation(&self) -> u32 {
        u32::try_from(self.standing / STANDING).unwrap_or(u32::MAX)
    }

    /// The level reached, from 1. It is never lost.
    pub fn level(&self) -> u32 {
        self.level
    }

    /// The points within the level, from 0 up to [`LEVEL_POINTS`].
    pub fn level_progress(&self) -> u32 {
        let within = (self.standing - self.level_floor()) / STANDING;
        u32::try_from(within).unwrap_or(0).min(LEVEL_POINTS - 1)
    }

    /// How fast reputation is coming in, in percent of usual. Less than 100
    /// after trouble.
    pub fn recovery_percent(&self) -> u32 {
        self.trust / 1000
    }

    /// The reputation that locked things are judged against.
    pub fn unlock_reputation(&self) -> u32 {
        if self.all_unlocked {
            u32::MAX
        } else {
            self.reputation()
        }
    }

    fn level_floor(&self) -> i64 {
        i64::from(self.level.saturating_sub(1)) * A_LEVEL
    }

    /// Moves reputation by thousandths of a point. Gains wait for the end of
    /// the day; losses are felt at once.
    pub(super) fn credit(&mut self, thousandths: i64) {
        if thousandths > 0 {
            let gain = thousandths.saturating_mul(i64::from(self.trust)) / i64::from(FULL_TRUST);
            let most = best_day(self.level) * WAITING_DAYS;
            self.waiting = self.waiting.saturating_add(gain).min(most);
        } else if thousandths < 0 {
            let loss = thousandths.saturating_neg();
            self.waiting = self.waiting.saturating_sub(loss).max(0);
            let floor = self.level_floor();
            self.standing = self.standing.saturating_sub(loss).max(floor);
            self.lost_today = self.lost_today.saturating_add(loss);
            let trust = i64::from(self.trust).saturating_sub(loss.saturating_mul(TRUST_A_POINT));
            self.trust = u32::try_from(trust.max(LEAST_TRUST)).unwrap_or(FULL_TRUST);
        }
    }

    /// The end of a day: what was gained is added, as far as a day allows,
    /// and a good day mends some of the harm of bad ones.
    pub(super) fn settle_reputation(&mut self, date: Date) {
        let full = best_day(self.level);
        let today = full * i64::from(self.trust) / i64::from(FULL_TRUST);
        self.room = (self.room + today).min(full * ROOM_DAYS);
        let paid = self.waiting.min(self.room);
        self.waiting -= paid;
        self.room -= paid;
        self.standing = self.standing.saturating_add(paid);
        let reached = u32::try_from(self.standing / A_LEVEL).unwrap_or(u32::MAX - 1) + 1;
        if reached > self.level {
            self.level = reached;
            self.tell(date, "", &reached.to_string(), Event::LevelUp);
        }
        if self.lost_today < BAD_DAY {
            self.trust = (self.trust + TRUST_A_DAY).min(FULL_TRUST);
        }
        self.lost_today = 0;
    }

    /// A company saved before there were levels had its reputation stop at
    /// the top of the first one.
    pub(crate) fn count_levels(&mut self) {
        self.level = u32::try_from(self.standing / A_LEVEL).unwrap_or(0) + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day() -> Date {
        "2027-01-01".parse().unwrap()
    }

    /// Days of all the gains there can be until a level is reached.
    fn days_to(company: &mut Business, level: u32) -> u32 {
        let mut days = 0;
        while company.level() < level {
            company.credit(1_000_000_000);
            company.settle_reputation(day());
            days += 1;
            assert!(days < 10_000);
        }
        days
    }

    #[test]
    fn each_level_takes_longer_than_the_one_before() {
        let mut company = Business::new(1);
        assert_eq!((company.level(), company.reputation()), (1, 100));
        assert_eq!(days_to(&mut company, 2), 90);
        let second = days_to(&mut company, 3);
        assert!((129..=131).contains(&second), "{second}");
        let third = days_to(&mut company, 4);
        assert!((159..=161).contains(&third), "{third}");
        assert!(company.news().any(|n| n.event == Event::LevelUp));
    }

    #[test]
    fn a_level_is_kept_and_a_name_mends_slowly() {
        let mut company = Business::new(1);
        days_to(&mut company, 2);
        company.credit(-5_000_000);
        // All the points of the level go, but not the level.
        assert_eq!((company.level(), company.level_progress()), (2, 0));
        assert_eq!(company.reputation(), 1000);
        assert_eq!(company.recovery_percent(), 25);
        // The bad day itself mends nothing.
        company.settle_reputation(day());
        assert_eq!(company.recovery_percent(), 25);
        company.settle_reputation(day());
        assert_eq!(company.recovery_percent(), 27);
        let before = company.reputation();
        for _ in 0..40 {
            company.credit(1_000_000);
            company.settle_reputation(day());
        }
        assert_eq!(company.recovery_percent(), 100);
        let slow = company.reputation() - before;
        let before = company.reputation();
        for _ in 0..40 {
            company.credit(1_000_000);
            company.settle_reputation(day());
        }
        assert!(slow < company.reputation() - before);
    }

    #[test]
    fn a_company_from_before_levels_that_was_full_is_at_the_second() {
        let mut company = Business::new(1);
        company.standing = A_LEVEL;
        company.count_levels();
        assert_eq!((company.level(), company.level_progress()), (2, 0));
        company.standing = A_LEVEL - 1;
        company.count_levels();
        assert_eq!((company.level(), company.level_progress()), (1, 999));
    }
}
