use super::skill::{Check, Power};
use super::status::Status;
use rand::{Rng, RngExt, distr::weighted::WeightedIndex};
use std::cmp::Ordering;
use std::iter::successors;

// ルールメモ：
// 行動順：AGI の修正値 ＋ 1d20 で判定、同着の場合は AGI の修正値が高い方を、それでも同着の場合は味方を優先
// 命中：2d6 ＋ DEX の修正値 ≧ 4 ＋ AGI の修正値（1ゾロは外れ、6ゾロはクリティカル）
// ダメージ ＝ ダメージの出目 ＋ STR の修正値、VIT の修正値 /2 で軽減（最低0）、ダメージは最低 1 発生

const FUMBLE: i32 = 2;
const CRITICAL: i32 = 12;

/// 敵から狙われる係数、1, 0.6^2, 0.6^2...と減衰する
const TARGET_RATIO: f64 = 0.6;

pub(super) const D6: Dice = Dice(6);

pub(super) const D8: Dice = Dice(8);

pub(super) const D20: Dice = Dice(20);

/// ダイスを表す構造体、面数をタプルで持つ
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub(super) struct Dice(i32);

impl Dice {
    /// ダイスを一度だけ回す
    fn roll<T: Rng>(self, rng: &mut T) -> i32 {
        self.roll_times(rng, 1)
    }

    /// ダイスを `count` 回回す
    fn roll_times<T: Rng>(self, rng: &mut T, count: u32) -> i32 {
        (0..count).map(|_| rng.random_range(1..=self.0)).sum()
    }
}

/// 陣営（敵または味方）
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Side {
    Party,
    Enemy,
}

/// イニシアチブ判定の結果
#[derive(Copy, Clone, PartialEq, Eq)]
struct InitiativeRoll {
    /// 達成値（d20 の出目＋判定値）
    total: i32,
    /// 判定値（AGI の修正値）
    bonus: InitiativeBonus,
    side: Side,
}

impl InitiativeRoll {
    fn new(status: Status, side: Side, roll: i32) -> Self {
        let bonus = status.initiative_bonus();
        Self {
            total: roll + bonus.0,
            bonus,
            side,
        }
    }
}

impl Ord for InitiativeRoll {
    fn cmp(&self, other: &Self) -> Ordering {
        // 達成値（判定値＋ダイスの値）で比較
        // 結果が同じ場合、判定値で比較
        // いずれも同じ値の場合、味方を優先
        self.total
            .cmp(&other.total)
            .reverse()
            .then(self.bonus.cmp(&other.bonus).reverse())
            .then(self.side.cmp(&other.side))
    }
}

impl PartialOrd for InitiativeRoll {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// イニシアチブ判定を行う
pub(super) fn initiative<T: Rng, Item>(
    status_with_items: Vec<(Status, Side, Item)>,
    rng: &mut T,
) -> Vec<Item> {
    let mut item_with_roll: Vec<(Item, InitiativeRoll)> = status_with_items
        .into_iter()
        .map(|(status, side, item)| (item, InitiativeRoll::new(status, side, D20.roll(rng))))
        .collect();

    item_with_roll.sort_by_key(|(_, roll)| *roll);

    item_with_roll.into_iter().map(|(item, _)| item).collect()
}

/// `member_count` の人数の味方に対して誰を狙うのかを index で返す
pub(super) fn choose_target<T: Rng>(member_count: usize, rng: &mut T) -> usize {
    // 重み付き抽選でターゲットする
    let weights: Vec<f64> = successors(Some(1.0), |v| Some(v * TARGET_RATIO))
        .take(member_count)
        .collect();
    let dist = WeightedIndex::new(&weights).expect("対象となるメンバーは1人以上存在する");
    rng.sample(dist)
}

pub(super) enum AttackResult {
    Miss,
    Hit { damage: u32 },
    CriticalHit { damage: u32 },
}

/// 攻撃判定を行い、結果をダメージとともに返却する
pub(super) fn attack<T: Rng>(
    attacker_status: Status,
    defender_status: Status,
    check: Check,
    power: Power,
    rng: &mut T,
) -> AttackResult {
    let hit_bonus = attacker_status.hit_bonus();
    let dodge = defender_status.dodge();
    let attack_bonus = attacker_status.attack_bonus();
    let damage_reduction = defender_status.damage_reduction();

    match check {
        Check::AttackRoll => {
            let damage_result = |roll| damage(roll, attack_bonus, damage_reduction, power.flat);
            // 攻撃判定
            match attack_roll(D6.roll_times(rng, 2), hit_bonus, dodge) {
                AttackRollResult::Miss => AttackResult::Miss,
                AttackRollResult::Hit => AttackResult::Hit {
                    damage: damage_result(power.roll(rng)),
                },
                AttackRollResult::CriticalHit => AttackResult::CriticalHit {
                    damage: damage_result(power.roll_critical(rng)),
                },
            }
        }
        Check::SavingThrow => todo!("耐性チェックする攻撃は未実装"),
    }
}

impl Power {
    fn roll<T: Rng>(self, rng: &mut T) -> i32 {
        self.dice.roll_times(rng, self.count)
    }

    fn roll_critical<T: Rng>(self, rng: &mut T) -> i32 {
        self.dice.roll_times(rng, self.count * 2)
    }
}

#[derive(Clone, Copy, Eq, PartialEq, PartialOrd, Ord, Debug)]
struct InitiativeBonus(i32);

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct Dodge(i32);

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct HitBonus(i32);

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct AttackBonus(i32);

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct DamageReduction(i32);

/// 能力値から判定に使う値を算出する
impl Status {
    fn initiative_bonus(&self) -> InitiativeBonus {
        InitiativeBonus(Self::modifier(self.agility))
    }

    fn hit_bonus(&self) -> HitBonus {
        HitBonus(Self::modifier(self.dexterity))
    }

    fn dodge(&self) -> Dodge {
        Dodge(4 + Self::modifier(self.agility))
    }

    fn attack_bonus(&self) -> AttackBonus {
        AttackBonus(Self::modifier(self.strength))
    }

    fn damage_reduction(&self) -> DamageReduction {
        DamageReduction(Self::modifier(self.vitality).div_euclid(2).max(0))
    }

    /// 修正値を算出
    ///
    /// （能力値-10）を2で割り、マイナス方向に切り捨てる（例：9 → −1）
    fn modifier(ability: i32) -> i32 {
        (ability - 10).div_euclid(2)
    }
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
fn damage(
    roll: i32,
    attack_bonus: AttackBonus,
    damage_reduction: DamageReduction,
    flat_damage: i32,
) -> u32 {
    (roll + attack_bonus.0 - damage_reduction.0 + flat_damage)
        .max(1)
        .unsigned_abs()
}

#[cfg(test)]
mod tests {
    use crate::app::rule;
    use crate::app::skill::{Check, Power};
    use crate::app::status::Status;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use rule::{
        AttackBonus, AttackResult, AttackRollResult, D6, D20, DamageReduction, Dodge, HitBonus,
        InitiativeRoll, Side, attack, attack_roll, damage, initiative,
    };
    use std::cmp::Ordering;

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

    /// こうげき相当の威力（1d6、固定値なし）
    fn power_1d6() -> Power {
        Power {
            flat: 0,
            dice: D6,
            count: 1,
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
        assert_eq!(Status::modifier(10), 0);
        assert_eq!(Status::modifier(11), 0);
    }

    #[test]
    fn modifier_increases_every_two_points_above_average() {
        assert_eq!(Status::modifier(12), 1);
        assert_eq!(Status::modifier(13), 1);
        assert_eq!(Status::modifier(16), 3);
        assert_eq!(Status::modifier(18), 4);
    }

    #[test]
    fn modifier_just_below_average_is_minus_one() {
        // (9 - 10) / 2 = -0.5。ゼロの方向に切り捨てると 0 になってしまう
        assert_eq!(Status::modifier(9), -1);
    }

    #[test]
    fn modifier_below_average_rounds_toward_negative() {
        assert_eq!(Status::modifier(8), -1);
        assert_eq!(Status::modifier(7), -2);
        assert_eq!(Status::modifier(4), -3);
        assert_eq!(Status::modifier(1), -5);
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
        assert_eq!(hero().hit_bonus(), HitBonus(2));
        // DEX 6 → -2
        assert_eq!(slime().hit_bonus(), HitBonus(-2));
    }

    #[test]
    fn dodge_adds_agility_modifier_to_four() {
        // 4 + 0（AGI 11）
        assert_eq!(hero().dodge(), Dodge(4));
        // 4 - 3（AGI 4）
        assert_eq!(slime().dodge(), Dodge(1));
    }

    #[test]
    fn attack_bonus_is_strength_modifier() {
        assert_eq!(hero().attack_bonus(), AttackBonus(3));
        assert_eq!(slime().attack_bonus(), AttackBonus(1));
    }

    #[test]
    fn damage_reduction_is_half_of_vitality_modifier() {
        // VIT 14 → +2 → 1
        assert_eq!(
            status(10, 10, 10, 14).damage_reduction(),
            DamageReduction(1)
        );
        // VIT 12 → +1 → 0（半分にすると切り捨てで 0）
        assert_eq!(hero().damage_reduction(), DamageReduction(0));
        // VIT 18 → +4 → 2
        assert_eq!(
            status(10, 10, 10, 18).damage_reduction(),
            DamageReduction(2)
        );
    }

    #[test]
    fn damage_reduction_is_not_negative_for_low_vitality() {
        // VIT 9 → -1 → -1（マイナス方向に切り捨て）→ 最低 0
        assert_eq!(status(10, 10, 10, 9).damage_reduction(), DamageReduction(0));
        // VIT 1 → -5 → -3 → 最低 0
        assert_eq!(status(10, 10, 10, 1).damage_reduction(), DamageReduction(0));
    }

    #[test]
    fn damage_adds_bonus_to_roll() {
        assert_eq!(damage(4, AttackBonus(3), DamageReduction(0), 0), 7);
    }

    #[test]
    fn damage_subtracts_reduction() {
        assert_eq!(damage(4, AttackBonus(3), DamageReduction(2), 0), 5);
    }

    #[test]
    fn damage_is_at_least_one_when_total_is_zero() {
        assert_eq!(damage(3, AttackBonus(-3), DamageReduction(0), 0), 1);
    }

    #[test]
    fn damage_is_at_least_one_when_total_is_negative() {
        assert_eq!(damage(1, AttackBonus(-3), DamageReduction(0), 0), 1);
    }

    #[test]
    fn damage_is_at_least_one_when_reduction_exceeds_total() {
        assert_eq!(damage(2, AttackBonus(0), DamageReduction(5), 0), 1);
    }

    #[test]
    fn damage_adds_flat_value() {
        assert_eq!(damage(4, AttackBonus(3), DamageReduction(0), 2), 9);
    }

    #[test]
    fn damage_reduction_applies_to_flat_value() {
        // 出目＋固定値をまとめて軽減してから最低 1 にする（2 + 0 - 2 + 3 = 3）
        assert_eq!(damage(2, AttackBonus(0), DamageReduction(2), 3), 3);
    }

    #[test]
    fn power_roll_stays_within_range() {
        let mut rng = StdRng::seed_from_u64(0);
        let power = Power {
            flat: 0,
            dice: D6,
            count: 2,
        };
        for _ in 0..1000 {
            // 2d6
            assert!((2..=12).contains(&power.roll(&mut rng)));
            // クリティカルはダイスの個数が2倍（4d6）
            assert!((4..=24).contains(&power.roll_critical(&mut rng)));
        }
    }

    #[test]
    fn dice_roll_stays_within_range() {
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            assert!((1..=6).contains(&D6.roll_times(&mut rng, 1)));
            assert!((2..=12).contains(&D6.roll_times(&mut rng, 2)));
            assert!((1..=20).contains(&D20.roll_times(&mut rng, 1)));
        }
    }

    #[test]
    fn hero_attack_damage_stays_within_range() {
        // スライムの軽減は 0 なので、命中は 1d6 + 3 = 4〜9、クリティカルは 2d6 + 3 = 5〜15
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            match attack(hero(), slime(), Check::AttackRoll, power_1d6(), &mut rng) {
                AttackResult::Miss => {}
                AttackResult::Hit { damage } => assert!((4..=9).contains(&damage)),
                AttackResult::CriticalHit { damage } => assert!((5..=15).contains(&damage)),
            }
        }
    }

    #[test]
    fn attack_uses_skill_power() {
        // 2 + 2d6 の威力：命中は 2d6 + 2 + 3 = 7〜17、クリティカルは 4d6 + 2 + 3 = 9〜29
        let power = Power {
            flat: 2,
            dice: D6,
            count: 2,
        };
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            match attack(hero(), slime(), Check::AttackRoll, power, &mut rng) {
                AttackResult::Miss => {}
                AttackResult::Hit { damage } => assert!((7..=17).contains(&damage)),
                AttackResult::CriticalHit { damage } => assert!((9..=29).contains(&damage)),
            }
        }
    }

    #[test]
    fn attack_produces_every_result() {
        // スライムに対しては 1ゾロ以外すべて当たる（2 + 2 ≧ 1）ので、外れも出ることで出目が判定に使われていると確かめる
        let mut rng = StdRng::seed_from_u64(0);
        let results: Vec<AttackResult> = (0..1000)
            .map(|_| attack(hero(), slime(), Check::AttackRoll, power_1d6(), &mut rng))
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

    // --- イニシアチブ ---

    /// AGI だけを指定したステータス（AGI 10 で判定値 0、2 上がるごとに +1）
    fn agility(agility: i32) -> Status {
        status(10, 10, agility, 10)
    }

    #[test]
    fn higher_total_acts_first() {
        // 味方：出目 10 ＋ 判定値 0 ＝ 10、敵：出目 15 ＋ 判定値 -3 ＝ 12
        let party = InitiativeRoll::new(agility(11), Side::Party, 10);
        let enemy = InitiativeRoll::new(agility(4), Side::Enemy, 15);
        assert_eq!(enemy.cmp(&party), Ordering::Less);
        assert_eq!(party.cmp(&enemy), Ordering::Greater);
    }

    #[test]
    fn higher_bonus_acts_first_when_totals_are_equal() {
        // どちらも達成値 10（出目 7 ＋ 判定値 3、出目 10 ＋ 判定値 0）。陣営の影響を除くため両方敵にする
        let quick = InitiativeRoll::new(agility(16), Side::Enemy, 7);
        let slow = InitiativeRoll::new(agility(10), Side::Enemy, 10);
        assert_eq!(quick.cmp(&slow), Ordering::Less);
        assert_eq!(slow.cmp(&quick), Ordering::Greater);
    }

    #[test]
    fn party_acts_first_when_total_and_bonus_are_equal() {
        let party = InitiativeRoll::new(agility(10), Side::Party, 10);
        let enemy = InitiativeRoll::new(agility(10), Side::Enemy, 10);
        assert_eq!(party.cmp(&enemy), Ordering::Less);
        assert_eq!(enemy.cmp(&party), Ordering::Greater);
    }

    #[test]
    fn rolls_are_equal_when_total_bonus_and_side_are_equal() {
        let first = InitiativeRoll::new(agility(10), Side::Enemy, 10);
        let second = InitiativeRoll::new(agility(10), Side::Enemy, 10);
        assert_eq!(first.cmp(&second), Ordering::Equal);
        assert!(first == second);
    }

    #[test]
    fn sorting_rolls_follows_all_rules() {
        let mut rolls = [
            (
                InitiativeRoll::new(agility(10), Side::Enemy, 10),
                "達成値10・判定値0・敵",
            ),
            (InitiativeRoll::new(agility(10), Side::Party, 5), "達成値5"),
            (
                InitiativeRoll::new(agility(10), Side::Party, 10),
                "達成値10・判定値0・味方",
            ),
            (
                InitiativeRoll::new(agility(16), Side::Enemy, 7),
                "達成値10・判定値3",
            ),
            (
                InitiativeRoll::new(agility(10), Side::Enemy, 20),
                "達成値20",
            ),
        ];
        rolls.sort_by_key(|(roll, _)| *roll);
        let order: Vec<&str> = rolls.iter().map(|(_, name)| *name).collect();
        assert_eq!(
            order,
            vec![
                "達成値20",
                "達成値10・判定値3",
                "達成値10・判定値0・味方",
                "達成値10・判定値0・敵",
                "達成値5",
            ]
        );
    }

    #[test]
    fn initiative_keeps_every_item_exactly_once() {
        let mut rng = StdRng::seed_from_u64(0);
        let entries = vec![
            (agility(11), Side::Party, "P1"),
            (agility(16), Side::Party, "P2"),
            (agility(4), Side::Enemy, "E0"),
            (agility(4), Side::Enemy, "E1"),
            (agility(4), Side::Enemy, "E2"),
        ];
        for _ in 0..100 {
            let mut order = initiative(entries.clone(), &mut rng);
            order.sort_unstable();
            assert_eq!(order, vec!["E0", "E1", "E2", "P1", "P2"]);
        }
    }

    #[test]
    fn initiative_puts_much_faster_unit_first() {
        // AGI 50 は判定値 +20 で達成値 21〜40、AGI 1 は判定値 -5 で達成値 -4〜15 なので、必ず先に動く
        // 荷物は組のまま運ばれ、行動順で返ってくる
        let mut rng = StdRng::seed_from_u64(0);
        let entries = vec![
            (agility(1), Side::Enemy, "遅い敵"),
            (agility(50), Side::Party, "速い味方"),
        ];
        for _ in 0..100 {
            assert_eq!(
                initiative(entries.clone(), &mut rng),
                vec!["速い味方", "遅い敵"]
            );
        }
    }

    #[test]
    fn initiative_order_varies_with_rolls() {
        // 判定値の差が 3 なら、d20 の出目次第で順番が入れ替わることもある
        let mut rng = StdRng::seed_from_u64(0);
        let entries = vec![
            (agility(4), Side::Enemy, "敵"),
            (agility(10), Side::Party, "味方"),
        ];
        let first_actors: Vec<&str> = (0..100)
            .map(|_| initiative(entries.clone(), &mut rng)[0])
            .collect();
        assert!(first_actors.contains(&"味方"));
        assert!(first_actors.contains(&"敵"));
    }
}
