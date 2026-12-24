//! ダイス（面数と、出目を振る処理）
use rand::{Rng, RngExt};

pub(super) const D6: Dice = Dice(6);

pub(super) const D8: Dice = Dice(8);

pub(super) const D20: Dice = Dice(20);

/// ダイスを表す構造体、面数をタプルで持つ
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub(super) struct Dice(i32);

impl Dice {
    /// ダイスを一度だけ回す
    pub(super) fn roll<T: Rng>(self, rng: &mut T) -> i32 {
        self.roll_times(rng, 1)
    }

    /// ダイスを `count` 回回す
    pub(super) fn roll_times<T: Rng>(self, rng: &mut T, count: u32) -> i32 {
        (0..count).map(|_| rng.random_range(1..=self.0)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    #[test]
    fn dice_roll_stays_within_range() {
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            assert!((1..=6).contains(&D6.roll_times(&mut rng, 1)));
            assert!((2..=12).contains(&D6.roll_times(&mut rng, 2)));
            assert!((1..=20).contains(&D20.roll_times(&mut rng, 1)));
        }
    }
}
