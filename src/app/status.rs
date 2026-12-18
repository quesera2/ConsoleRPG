#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Pool {
    pub(super) current: u32,
    pub(super) max: u32,
}

impl Pool {
    pub(super) fn full(max: u32) -> Self {
        Self { current: max, max }
    }

    #[must_use]
    pub(super) fn decrease(self, amount: u32) -> Self {
        Self {
            current: self.current.saturating_sub(amount),
            ..self
        }
    }

    #[must_use]
    pub(super) fn increase(self, amount: u32) -> Self {
        Self {
            current: self.current.saturating_add(amount).min(self.max),
            ..self
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Vitals {
    pub(super) hp: Pool,
    pub(super) mp: Pool,
}

impl Vitals {
    pub(super) fn is_critical(&self) -> bool {
        f64::from(self.hp.current) <= f64::from(self.hp.max) / 4.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Status {
    pub(super) strength: i32,
    pub(super) agility: i32,
    pub(super) vitality: i32,
    pub(super) intelligence: i32,
    pub(super) dexterity: i32,
    pub(super) charisma: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum HpChangedReason {
    Heal,
    Damage,
}

impl HpChangedReason {
    pub(super) fn between(previous: u32, after: u32) -> Option<HpChangedReason> {
        if after < previous {
            Some(HpChangedReason::Damage)
        } else if after > previous {
            Some(HpChangedReason::Heal)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HpChangedReason, Pool, Vitals};

    fn pool(current: u32, max: u32) -> Pool {
        Pool { current, max }
    }

    fn vitals_with_hp(current: u32, max: u32) -> Vitals {
        Vitals {
            hp: pool(current, max),
            mp: Pool::full(0),
        }
    }

    #[test]
    fn full_hp_is_not_critical() {
        assert!(!vitals_with_hp(30, 30).is_critical());
    }

    #[test]
    fn hp_at_quarter_or_below_is_critical() {
        // 30 / 4 = 7.5 なので 7 以下が瀕死
        assert!(vitals_with_hp(7, 30).is_critical());
    }

    #[test]
    fn hp_just_above_quarter_is_not_critical() {
        assert!(!vitals_with_hp(8, 30).is_critical());
    }

    #[test]
    fn hp_exactly_quarter_is_critical() {
        assert!(vitals_with_hp(1, 4).is_critical());
        assert!(!vitals_with_hp(2, 4).is_critical());
    }

    #[test]
    fn small_max_hp_is_not_truncated() {
        // 3 / 4 = 0.75。整数の割り算だと 0 に切り捨てられ、HP 0 以外は瀕死にならない
        assert!(!vitals_with_hp(1, 3).is_critical());
        assert!(vitals_with_hp(0, 3).is_critical());
    }

    #[test]
    fn zero_hp_is_critical() {
        assert!(vitals_with_hp(0, 30).is_critical());
    }

    #[test]
    fn full_starts_at_max() {
        assert_eq!(Pool::full(30), pool(30, 30));
    }

    #[test]
    fn decrease_reduces_current() {
        assert_eq!(pool(10, 30).decrease(3), pool(7, 30));
    }

    #[test]
    fn decrease_by_exact_remaining_reaches_zero() {
        assert_eq!(pool(10, 30).decrease(10), pool(0, 30));
    }

    #[test]
    fn decrease_beyond_remaining_stops_at_zero() {
        assert_eq!(pool(10, 30).decrease(15), pool(0, 30));
    }

    #[test]
    fn increase_raises_current() {
        assert_eq!(pool(10, 30).increase(5), pool(15, 30));
    }

    #[test]
    fn increase_beyond_max_stops_at_max() {
        assert_eq!(pool(25, 30).increase(10), pool(30, 30));
    }

    #[test]
    fn increase_when_full_stays_full() {
        assert_eq!(pool(30, 30).increase(1), pool(30, 30));
    }

    #[test]
    fn increase_does_not_overflow() {
        assert_eq!(
            pool(10, u32::MAX).increase(u32::MAX),
            pool(u32::MAX, u32::MAX)
        );
    }

    #[test]
    fn decreased_hp_is_damage() {
        assert_eq!(
            HpChangedReason::between(20, 10),
            Some(HpChangedReason::Damage)
        );
    }

    #[test]
    fn increased_hp_is_heal() {
        assert_eq!(
            HpChangedReason::between(10, 20),
            Some(HpChangedReason::Heal)
        );
    }

    #[test]
    fn unchanged_hp_is_none() {
        assert_eq!(HpChangedReason::between(10, 10), None);
    }

    #[test]
    fn decrease_to_zero_is_damage() {
        assert_eq!(
            HpChangedReason::between(10, 0),
            Some(HpChangedReason::Damage)
        );
    }
}
