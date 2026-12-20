use super::status::Status;
use rand::{Rng, RngExt, distr::weighted::WeightedIndex};
use std::iter::successors;
// ルールメモ：
// 命中：2d6 ＋ DEX の修正値 ≧ 4 ＋ AGI の修正値（1ゾロは外れ、6ゾロはクリティカル）
// ダメージ ＝ ダメージの出目 ＋ STR の修正値、VIT の修正値 /2 で軽減（最低0）、ダメージは最低 1 発生

const FUMBLE: i32 = 2;
const CRITICAL: i32 = 12;

/// 敵から狙われる係数、1, 0.6^2, 0.6^2...と減衰する
const TARGET_RATIO: f64 = 0.6;

pub(super) enum AttackResult {
    Miss,
    Hit { damage: u32 },
    CriticalHit { damage: u32 },
}

pub(super) fn choose_target<T: Rng>(member_count: usize, rng: &mut T) -> usize {
    // 重み付き抽選でターゲットする
    let weights: Vec<f64> = successors(Some(1.0), |v| Some(v * TARGET_RATIO))
        .take(member_count)
        .collect();
    let dist = WeightedIndex::new(&weights).expect("対象となるメンバーは1人以上存在する");
    rng.sample(dist)
}

pub(super) fn attack<T: Rng>(
    attacker_status: Status,
    defender_status: Status,
    rng: &mut T,
) -> AttackResult {
    let hit_bonus = HitBonus::from_status(attacker_status);
    let dodge = Dodge::from_status(defender_status);
    let attack_bonus = AttackBonus::from_status(attacker_status);
    let damage_reduction = DamageReduction::from_status(defender_status);

    // 攻撃判定
    match attack_roll(roll_dice(rng, 2), hit_bonus, dodge) {
        AttackRollResult::Miss => AttackResult::Miss,
        AttackRollResult::Hit => AttackResult::Hit {
            damage: damage(roll_dice(rng, 1), attack_bonus, damage_reduction),
        },
        AttackRollResult::CriticalHit => AttackResult::CriticalHit {
            damage: damage(roll_dice(rng, 2), attack_bonus, damage_reduction),
        },
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct Dodge(i32);

impl Dodge {
    fn from_status(status: Status) -> Self {
        Self(4 + ability_modifier(status.agility))
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct HitBonus(i32);

impl HitBonus {
    fn from_status(status: Status) -> Self {
        Self(ability_modifier(status.dexterity))
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct AttackBonus(i32);

impl AttackBonus {
    fn from_status(status: Status) -> Self {
        Self(ability_modifier(status.strength))
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct DamageReduction(i32);

impl DamageReduction {
    fn from_status(status: Status) -> Self {
        Self(ability_modifier(status.vitality).div_euclid(2).max(0))
    }
}

/// 修正値を算出
///
/// （能力値-10）を2で割り、マイナス方向に切り捨てる（例：9 → −1）
fn ability_modifier(ability: i32) -> i32 {
    (ability - 10).div_euclid(2)
}

/// 攻撃判定の結果
#[derive(PartialEq, Debug)]
enum AttackRollResult {
    Miss,
    Hit,
    CriticalHit,
}

/// 攻撃判定ロール、`roll` は 2d6 の出目の合計
fn attack_roll(roll: i32, hit_bonus: HitBonus, dodge: Dodge) -> AttackRollResult {
    match roll {
        FUMBLE => AttackRollResult::Miss,
        CRITICAL => AttackRollResult::CriticalHit,
        _ if roll + hit_bonus.0 >= dodge.0 => AttackRollResult::Hit,
        _ => AttackRollResult::Miss,
    }
}

/// ダメージ計算、`roll` はクリティカルならダメージのサイコロを2回分振った合計
fn damage(roll: i32, attack_bonus: AttackBonus, damage_reduction: DamageReduction) -> u32 {
    (roll + attack_bonus.0 - damage_reduction.0)
        .max(1)
        .unsigned_abs()
}

/// 6面ダイスを `count` 回回す
fn roll_dice<T: Rng>(rng: &mut T, count: u32) -> i32 {
    (0..count).map(|_| rng.random_range(1..=6)).sum()
}

#[cfg(test)]
mod tests {
    use crate::app::rule;
    use crate::app::status::Status;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use rule::{
        AttackBonus, AttackResult, AttackRollResult, DamageReduction, Dodge, HitBonus,
        ability_modifier, attack, attack_roll, damage, roll_dice,
    };

    /// 判定に使う4つ以外は平均（10）にしたステータス
    fn status(strength: i32, dexterity: i32, agility: i32, vitality: i32) -> Status {
        Status {
            strength,
            agility,
            vitality,
            intelligence: 10,
            dexterity,
            charisma: 10,
        }
    }

    /// ゆうしゃ相当（命中 +2、回避 4、ダメージ +3、軽減 0）
    fn hero() -> Status {
        status(16, 14, 11, 12)
    }

    /// スライム相当（命中 -2、回避 1、ダメージ +1、軽減 0）
    fn slime() -> Status {
        status(12, 6, 4, 11)
    }

    #[test]
    fn modifier_of_average_ability_is_zero() {
        assert_eq!(ability_modifier(10), 0);
        assert_eq!(ability_modifier(11), 0);
    }

    #[test]
    fn modifier_increases_every_two_points_above_average() {
        assert_eq!(ability_modifier(12), 1);
        assert_eq!(ability_modifier(13), 1);
        assert_eq!(ability_modifier(16), 3);
        assert_eq!(ability_modifier(18), 4);
    }

    #[test]
    fn modifier_just_below_average_is_minus_one() {
        // (9 - 10) / 2 = -0.5。ゼロの方向に切り捨てると 0 になってしまう
        assert_eq!(ability_modifier(9), -1);
    }

    #[test]
    fn modifier_below_average_rounds_toward_negative() {
        assert_eq!(ability_modifier(8), -1);
        assert_eq!(ability_modifier(7), -2);
        assert_eq!(ability_modifier(4), -3);
        assert_eq!(ability_modifier(1), -5);
    }

    #[test]
    fn fumble_misses_even_with_high_bonus() {
        // 2 + 10 = 12 は回避 7 を超えるが、1ゾロなので外れ
        assert!(matches!(
            attack_roll(2, HitBonus(10), Dodge(7)),
            AttackRollResult::Miss
        ));
    }

    #[test]
    fn critical_hits_even_against_high_dodge() {
        // 12 + 0 = 12 は回避 20 に届かないが、6ゾロなので当たり
        assert!(matches!(
            attack_roll(12, HitBonus(0), Dodge(20)),
            AttackRollResult::CriticalHit
        ));
    }

    #[test]
    fn total_equal_to_dodge_hits() {
        // 7 + 1 = 8 は回避 8 ちょうど
        assert!(matches!(
            attack_roll(7, HitBonus(1), Dodge(8)),
            AttackRollResult::Hit
        ));
    }

    #[test]
    fn total_one_below_dodge_misses() {
        // 7 + 1 = 8 は回避 9 に1足りない
        assert!(matches!(
            attack_roll(7, HitBonus(1), Dodge(9)),
            AttackRollResult::Miss
        ));
    }

    #[test]
    fn negative_bonus_lowers_total() {
        // 8 - 1 = 7 は回避 8 に届かない。修正値を足さずに比べると当たってしまう
        assert!(matches!(
            attack_roll(8, HitBonus(-1), Dodge(8)),
            AttackRollResult::Miss
        ));
    }

    #[test]
    fn hit_bonus_is_dexterity_modifier() {
        // DEX 14 → +2
        assert_eq!(HitBonus::from_status(hero()), HitBonus(2));
        // DEX 6 → -2
        assert_eq!(HitBonus::from_status(slime()), HitBonus(-2));
    }

    #[test]
    fn dodge_adds_agility_modifier_to_four() {
        // 4 + 0（AGI 11）
        assert_eq!(Dodge::from_status(hero()), Dodge(4));
        // 4 - 3（AGI 4）
        assert_eq!(Dodge::from_status(slime()), Dodge(1));
    }

    #[test]
    fn attack_bonus_is_strength_modifier() {
        assert_eq!(AttackBonus::from_status(hero()), AttackBonus(3));
        assert_eq!(AttackBonus::from_status(slime()), AttackBonus(1));
    }

    #[test]
    fn damage_reduction_is_half_of_vitality_modifier() {
        // VIT 14 → +2 → 1
        assert_eq!(
            DamageReduction::from_status(status(10, 10, 10, 14)),
            DamageReduction(1)
        );
        // VIT 12 → +1 → 0（半分にすると切り捨てで 0）
        assert_eq!(DamageReduction::from_status(hero()), DamageReduction(0));
        // VIT 18 → +4 → 2
        assert_eq!(
            DamageReduction::from_status(status(10, 10, 10, 18)),
            DamageReduction(2)
        );
    }

    #[test]
    fn damage_reduction_is_not_negative_for_low_vitality() {
        // VIT 9 → -1 → -1（マイナス方向に切り捨て）→ 最低 0
        assert_eq!(
            DamageReduction::from_status(status(10, 10, 10, 9)),
            DamageReduction(0)
        );
        // VIT 1 → -5 → -3 → 最低 0
        assert_eq!(
            DamageReduction::from_status(status(10, 10, 10, 1)),
            DamageReduction(0)
        );
    }

    #[test]
    fn damage_adds_bonus_to_roll() {
        assert_eq!(damage(4, AttackBonus(3), DamageReduction(0)), 7);
    }

    #[test]
    fn damage_subtracts_reduction() {
        assert_eq!(damage(4, AttackBonus(3), DamageReduction(2)), 5);
    }

    #[test]
    fn damage_is_at_least_one_when_total_is_zero() {
        assert_eq!(damage(3, AttackBonus(-3), DamageReduction(0)), 1);
    }

    #[test]
    fn damage_is_at_least_one_when_total_is_negative() {
        assert_eq!(damage(1, AttackBonus(-3), DamageReduction(0)), 1);
    }

    #[test]
    fn damage_is_at_least_one_when_reduction_exceeds_total() {
        assert_eq!(damage(2, AttackBonus(0), DamageReduction(5)), 1);
    }

    #[test]
    fn roll_dice_stays_within_range() {
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            assert!((1..=6).contains(&roll_dice(&mut rng, 1)));
            assert!((2..=12).contains(&roll_dice(&mut rng, 2)));
        }
    }

    #[test]
    fn hero_attack_damage_stays_within_range() {
        // スライムの軽減は 0 なので、命中は 1d6 + 3 = 4〜9、クリティカルは 2d6 + 3 = 5〜15
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            match attack(hero(), slime(), &mut rng) {
                AttackResult::Miss => {}
                AttackResult::Hit { damage } => assert!((4..=9).contains(&damage)),
                AttackResult::CriticalHit { damage } => assert!((5..=15).contains(&damage)),
            }
        }
    }

    #[test]
    fn attack_produces_every_result() {
        // スライムに対しては 1ゾロ以外すべて当たる（2 + 2 ≧ 1）ので、外れも出ることで出目が判定に使われていると確かめる
        let mut rng = StdRng::seed_from_u64(0);
        let results: Vec<AttackResult> = (0..1000)
            .map(|_| attack(hero(), slime(), &mut rng))
            .collect();
        assert!(results.iter().any(|r| matches!(r, AttackResult::Miss)));
        assert!(
            results
                .iter()
                .any(|r| matches!(r, AttackResult::Hit { .. }))
        );
        assert!(
            results
                .iter()
                .any(|r| matches!(r, AttackResult::CriticalHit { .. }))
        );
    }
}
