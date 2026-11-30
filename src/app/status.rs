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

#[cfg(test)]
mod tests {
    use super::Pool;

    fn pool(current: u32, max: u32) -> Pool {
        Pool { current, max }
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
}
