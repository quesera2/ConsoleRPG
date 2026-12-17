use super::status::Status;
use rand::{Rng, RngExt};

// AC ＝ 6 ＋ AGI の修正値 ＋ VIT の修正値
// 命中：2d6 ＋ 攻撃ボーナス（STR の修正値）≧ AC（1ゾロは外れ、6ゾロはクリティカル）
// ダメージ ＝ ダメージの出目 ＋ STR の修正値、軽減なし、最低 1

pub(super) enum AttackResult {
    Miss,
    Hit { damage: u32 },
    CriticalHit { damage: u32 },
}

pub(super) fn attack<T: Rng>(
    attacker_status: Status,
    defender_status: Status,
    rng: &mut T,
) -> AttackResult {
    let attack_bonus = AttackBonus::attack_bonus(attacker_status);
    let ac = ArmorClass::armor_class(defender_status);

    // 攻撃判定
    match attack_roll(roll_dice(rng, 2), attack_bonus, ac) {
        AttackRollResult::Miss => AttackResult::Miss,
        AttackRollResult::Hit => AttackResult::Hit {
            damage: damage(roll_dice(rng, 1), attack_bonus),
        },
        AttackRollResult::CriticalHit => AttackResult::CriticalHit {
            damage: damage(roll_dice(rng, 2), attack_bonus),
        },
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct ArmorClass(i32);

impl ArmorClass {
    fn armor_class(status: Status) -> ArmorClass {
        ArmorClass(6 + ability_modifier(status.agility) + ability_modifier(status.vitality))
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct AttackBonus(i32);

impl AttackBonus {
    fn attack_bonus(status: Status) -> AttackBonus {
        AttackBonus(ability_modifier(status.strength))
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
fn attack_roll(roll: i32, attack_bonus: AttackBonus, ac: ArmorClass) -> AttackRollResult {
    match roll {
        2 => AttackRollResult::Miss,
        12 => AttackRollResult::CriticalHit,
        _ if roll + attack_bonus.0 >= ac.0 => AttackRollResult::Hit,
        _ => AttackRollResult::Miss,
    }
}

/// ダメージ計算、`roll` はクリティカルならダメージのサイコロを2回分振った合計
fn damage(roll: i32, attack_bonus: AttackBonus) -> u32 {
    (roll + attack_bonus.0).max(1).unsigned_abs()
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
        ArmorClass, AttackBonus, AttackResult, AttackRollResult, ability_modifier, attack,
        attack_roll, damage, roll_dice,
    };

    /// 判定に使う3つ以外は平均（10）にしたステータス
    fn status(strength: i32, agility: i32, vitality: i32) -> Status {
        Status {
            strength,
            agility,
            vitality,
            intelligence: 10,
            dexterity: 10,
            luck: 10,
        }
    }

    /// ゆうしゃ相当（攻撃ボーナス +3、AC 7）
    fn hero() -> Status {
        status(16, 11, 12)
    }

    /// スライム相当（攻撃ボーナス +1、AC 3）
    fn slime() -> Status {
        status(12, 4, 11)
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
        // 2 + 10 = 12 は AC 7 を超えるが、1ゾロなので外れ
        assert!(matches!(
            attack_roll(2, AttackBonus(10), ArmorClass(7)),
            AttackRollResult::Miss
        ));
    }

    #[test]
    fn critical_hits_even_against_high_ac() {
        // 12 + 0 = 12 は AC 20 に届かないが、6ゾロなので当たり
        assert!(matches!(
            attack_roll(12, AttackBonus(0), ArmorClass(20)),
            AttackRollResult::CriticalHit
        ));
    }

    #[test]
    fn total_equal_to_ac_hits() {
        // 7 + 1 = 8 は AC 8 ちょうど
        assert!(matches!(
            attack_roll(7, AttackBonus(1), ArmorClass(8)),
            AttackRollResult::Hit
        ));
    }

    #[test]
    fn total_one_below_ac_misses() {
        // 7 + 1 = 8 は AC 9 に1足りない
        assert!(matches!(
            attack_roll(7, AttackBonus(1), ArmorClass(9)),
            AttackRollResult::Miss
        ));
    }

    #[test]
    fn negative_bonus_lowers_total() {
        // 8 - 1 = 7 は AC 8 に届かない。修正値を足さずに比べると当たってしまう
        assert!(matches!(
            attack_roll(8, AttackBonus(-1), ArmorClass(8)),
            AttackRollResult::Miss
        ));
    }

    #[test]
    fn attack_bonus_is_strength_modifier() {
        assert_eq!(AttackBonus::attack_bonus(hero()), AttackBonus(3));
        assert_eq!(AttackBonus::attack_bonus(slime()), AttackBonus(1));
    }

    #[test]
    fn armor_class_adds_agility_and_vitality_modifiers_to_six() {
        // 6 + 0（AGI 11） + 1（VIT 12）
        assert_eq!(ArmorClass::armor_class(hero()), ArmorClass(7));
        // 6 - 3（AGI 4） + 0（VIT 11）
        assert_eq!(ArmorClass::armor_class(slime()), ArmorClass(3));
    }

    #[test]
    fn damage_adds_bonus_to_roll() {
        assert_eq!(damage(4, AttackBonus(3)), 7);
    }

    #[test]
    fn damage_is_at_least_one_when_total_is_zero() {
        assert_eq!(damage(3, AttackBonus(-3)), 1);
    }

    #[test]
    fn damage_is_at_least_one_when_total_is_negative() {
        assert_eq!(damage(1, AttackBonus(-3)), 1);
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
        // 命中は 1d6 + 3 = 4〜9、クリティカルは 2d6 + 3 = 5〜15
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
        // スライムに対しては 1ゾロ以外すべて当たるので、外れも出ることで出目が判定に使われていると確かめる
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
