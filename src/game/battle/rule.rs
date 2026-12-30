use crate::game::condition::{ConditionModifier, ModifierOperation, TargetAttribute};
use crate::game::dice::{D6, D20};
use crate::game::skill::{Check, Power};
use crate::game::status::Status;
use crate::game::world::Side;
use rand::{Rng, RngExt, distr::weighted::WeightedIndex};
use std::cmp::Ordering;
use std::iter::successors;

const FUMBLE: i32 = 2;
const CRITICAL: i32 = 12;

/// 敵から狙われる係数、1, 0.6^2, 0.6^2...と減衰する
const TARGET_RATIO: f64 = 0.6;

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
    Resist { damage: u32 },
    Hit { damage: u32 },
    CriticalHit { damage: u32 },
}

/// 攻撃判定を行い、結果をダメージとともに返却する
///
/// `actor_modifiers` / `target_modifiers` は、攻撃する側・される側にかかっている状態の補正
pub(super) fn attack<T: Rng>(
    actor_status: Status,
    target_status: Status,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
    check: Check,
    power: Power,
    rng: &mut T,
) -> AttackResult {
    match check {
        Check::AttackRoll => weapon_attack(
            actor_status,
            target_status,
            actor_modifiers,
            target_modifiers,
            power,
            rng,
        ),
        Check::SavingThrow => spell_attack(
            actor_status,
            target_status,
            actor_modifiers,
            target_modifiers,
            power,
            rng,
        ),
    }
}

pub(super) struct HealResult {
    pub(super) amount: u32,
}

/// 回復結果を返却する
pub(super) fn heal<T: Rng>(power: Power, rng: &mut T) -> HealResult {
    HealResult {
        amount: (power.roll(rng) + power.flat).max(1).unsigned_abs(),
    }
}

fn weapon_attack<T: Rng>(
    actor_status: Status,
    target_status: Status,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
    power: Power,
    rng: &mut T,
) -> AttackResult {
    let hit_bonus = actor_status.hit_bonus();
    let dodge = target_status.dodge();
    let attack_bonus = actor_status.attack_bonus();
    let damage_reduction = target_status.damage_reduction();
    let damage_result = |roll| {
        weapon_damage(
            roll,
            attack_bonus,
            damage_reduction,
            power.flat,
            actor_modifiers,
            target_modifiers,
        )
    };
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

fn spell_attack<T: Rng>(
    actor_status: Status,
    target_status: Status,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
    power: Power,
    rng: &mut T,
) -> AttackResult {
    let spellcasting_bonus = actor_status.spellcasting_bonus();
    let spell_resistance = target_status.spell_resistance();
    // 抵抗判定
    let casting_result = casting_roll(D6.roll_times(rng, 2), spellcasting_bonus, spell_resistance);
    let damage = spell_damage(
        power.roll(rng),
        power.flat,
        casting_result,
        actor_modifiers,
        target_modifiers,
    );
    match casting_result {
        CastingRollResult::Resist => AttackResult::Resist { damage },
        CastingRollResult::Hit => AttackResult::Hit { damage },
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
struct SpellResistance(i32);

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
struct SpellcastingBonus(i32);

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

    fn spellcasting_bonus(&self) -> SpellcastingBonus {
        SpellcastingBonus(Self::modifier(self.intelligence))
    }

    fn spell_resistance(&self) -> SpellResistance {
        SpellResistance(6 + Self::modifier(self.wisdom))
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

/// 武器のダメージ計算、`roll` はクリティカルならダメージのサイコロを2回分振った合計
///
/// （出目 ＋ 攻撃ボーナス − 軽減 ＋ 固定値）に補正を反映してから最低 1 にする。
fn weapon_damage(
    roll: i32,
    attack_bonus: AttackBonus,
    damage_reduction: DamageReduction,
    flat_damage: i32,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
) -> u32 {
    let base_damage = roll + attack_bonus.0 - damage_reduction.0 + flat_damage;
    compute_final_damage(
        base_damage,
        &actor_modifiers.filter_targets(&[TargetAttribute::WeaponDamageDealt]),
        &target_modifiers.filter_targets(&[TargetAttribute::DamageTaken]),
    )
    .max(1)
    .unsigned_abs()
}

/// 魔法行使判定の結果
#[derive(Copy, Clone, PartialEq, Debug)]
enum CastingRollResult {
    Resist,
    Hit,
}

/// 魔法行使 ロール、`roll` は 2d6 の出目の合計
fn casting_roll(
    roll: i32,
    spellcasting_bonus: SpellcastingBonus,
    spell_resistance: SpellResistance,
) -> CastingRollResult {
    if roll + spellcasting_bonus.0 >= spell_resistance.0 {
        CastingRollResult::Hit
    } else {
        CastingRollResult::Resist
    }
}

/// 呪文のダメージ計算
///
/// 抵抗されたら（出目 ＋ 固定値）を半分にし、補正を反映してから最低 0 にする
fn spell_damage(
    roll: i32,
    flat_damage: i32,
    casting_result: CastingRollResult,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
) -> u32 {
    let base_damage = roll + flat_damage;
    let base_damage = match casting_result {
        CastingRollResult::Hit => base_damage,
        CastingRollResult::Resist => base_damage / 2,
    };
    compute_final_damage(
        base_damage,
        &actor_modifiers.filter_targets(&[]),
        &target_modifiers.filter_targets(&[TargetAttribute::DamageTaken]),
    )
    .max(0)
    .unsigned_abs()
}

trait ConditionModifierExt {
    fn filter_targets(&self, targets: &[TargetAttribute]) -> Vec<ConditionModifier>;
}

impl ConditionModifierExt for [ConditionModifier] {
    fn filter_targets(&self, targets: &[TargetAttribute]) -> Vec<ConditionModifier> {
        self.iter()
            .copied()
            .filter(|modifier| targets.contains(&modifier.target_attribute))
            .collect()
    }
}

/// 補正を適用して最終ダメージを算出する
fn compute_final_damage(
    base_damage: i32,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
) -> i32 {
    let damage = apply_modifiers(base_damage, actor_modifiers);
    apply_modifiers(damage, target_modifiers)
}

/// `base` に補正を反映する
///
/// 乗算補正適用後に加算補正を適用する
fn apply_modifiers(base: i32, modifiers: &[ConditionModifier]) -> i32 {
    let mut multiply: f64 = 1.0;
    let mut addition: f64 = 0.0;
    for modifier in modifiers {
        match modifier.operation {
            ModifierOperation::Multiply => multiply *= f64::from(modifier.amount) / 100.0,
            ModifierOperation::Add => addition += f64::from(modifier.amount),
        }
    }
    (f64::from(base) * multiply + addition).round() as i32
}

#[cfg(test)]
mod tests {
    use crate::game::battle::rule;
    use crate::game::condition::{ConditionModifier, ModifierOperation, TargetAttribute};
    use crate::game::dice::D6;
    use crate::game::skill::{Check, Power};
    use crate::game::status::Status;
    use crate::game::world::Side;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use rule::{
        AttackBonus, AttackResult, AttackRollResult, CastingRollResult, DamageReduction, Dodge,
        HitBonus, InitiativeRoll, SpellResistance, SpellcastingBonus, apply_modifiers, attack,
        attack_roll, casting_roll, heal, initiative, spell_damage, weapon_damage,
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
            wisdom: 10,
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
        assert_eq!(
            weapon_damage(4, AttackBonus(3), DamageReduction(0), 0, &[], &[]),
            7
        );
    }

    #[test]
    fn damage_subtracts_reduction() {
        assert_eq!(
            weapon_damage(4, AttackBonus(3), DamageReduction(2), 0, &[], &[]),
            5
        );
    }

    #[test]
    fn damage_is_at_least_one_when_total_is_zero() {
        assert_eq!(
            weapon_damage(3, AttackBonus(-3), DamageReduction(0), 0, &[], &[]),
            1
        );
    }

    #[test]
    fn damage_is_at_least_one_when_total_is_negative() {
        assert_eq!(
            weapon_damage(1, AttackBonus(-3), DamageReduction(0), 0, &[], &[]),
            1
        );
    }

    #[test]
    fn damage_is_at_least_one_when_reduction_exceeds_total() {
        assert_eq!(
            weapon_damage(2, AttackBonus(0), DamageReduction(5), 0, &[], &[]),
            1
        );
    }

    #[test]
    fn damage_adds_flat_value() {
        assert_eq!(
            weapon_damage(4, AttackBonus(3), DamageReduction(0), 2, &[], &[]),
            9
        );
    }

    #[test]
    fn damage_reduction_applies_to_flat_value() {
        // 出目＋固定値をまとめて軽減してから最低 1 にする（2 + 0 - 2 + 3 = 3）
        assert_eq!(
            weapon_damage(2, AttackBonus(0), DamageReduction(2), 3, &[], &[]),
            3
        );
    }

    // --- 状態の補正 ---

    /// 足す補正
    fn add(target: TargetAttribute, amount: i32) -> ConditionModifier {
        ConditionModifier {
            target_attribute: target,
            operation: ModifierOperation::Add,
            amount,
        }
    }

    /// 掛ける補正（パーセント）
    fn multiply(target: TargetAttribute, percentage: i32) -> ConditionModifier {
        ConditionModifier {
            target_attribute: target,
            operation: ModifierOperation::Multiply,
            amount: percentage,
        }
    }

    #[test]
    fn apply_modifiers_returns_base_without_modifiers() {
        assert_eq!(apply_modifiers(7, &[]), 7);
    }

    #[test]
    fn apply_modifiers_multiplies_before_adding() {
        // 並び順に関係なく、10 × 50% − 2 = 3（先に足すと (10 − 2) × 50% = 4 になってしまう）
        let modifiers = [
            add(TargetAttribute::DamageTaken, -2),
            multiply(TargetAttribute::DamageTaken, 50),
        ];
        assert_eq!(apply_modifiers(10, &modifiers), 3);
    }

    #[test]
    fn apply_modifiers_combines_multipliers_regardless_of_order() {
        // 倍率は掛け合わせる：7 × 50% × 30% = 1.05 → 四捨五入で 1。並び順を入れ替えても同じ
        let half = multiply(TargetAttribute::DamageTaken, 50);
        let thirty = multiply(TargetAttribute::DamageTaken, 30);
        assert_eq!(apply_modifiers(7, &[half, thirty]), 1);
        assert_eq!(apply_modifiers(7, &[thirty, half]), 1);
    }

    #[test]
    fn weapon_damage_multiplies_flat_value() {
        // (6 + 0 − 0 + 4) × 50% = 5。固定値も倍率の内側
        let guard = [multiply(TargetAttribute::DamageTaken, 50)];
        assert_eq!(
            weapon_damage(6, AttackBonus(0), DamageReduction(0), 4, &[], &guard),
            5
        );
    }

    #[test]
    fn weapon_damage_uses_actor_dealt_and_target_taken_modifiers() {
        // 攻撃する側の「与える武器ダメージ +2」を反映してから、される側の「受けるダメージ ×50%」
        // (6 + 2) × 50% = 4。攻撃側の加算も、防御側の倍率で半減される
        let holy_weapon = [add(TargetAttribute::WeaponDamageDealt, 2)];
        let guard = [multiply(TargetAttribute::DamageTaken, 50)];
        assert_eq!(
            weapon_damage(
                6,
                AttackBonus(0),
                DamageReduction(0),
                0,
                &holy_weapon,
                &guard
            ),
            4
        );
    }

    #[test]
    fn weapon_damage_ignores_modifiers_for_the_other_side() {
        // 攻撃する側の「受けるダメージ」、される側の「与える武器ダメージ」は使わない
        let actor = [add(TargetAttribute::DamageTaken, -2)];
        let target = [add(TargetAttribute::WeaponDamageDealt, 2)];
        assert_eq!(
            weapon_damage(6, AttackBonus(0), DamageReduction(0), 0, &actor, &target),
            6
        );
    }

    #[test]
    fn weapon_damage_is_at_least_one_after_modifiers() {
        // 1 × 50% − 2 = −2 でも、最後に最低 1 にする
        let target = [
            multiply(TargetAttribute::DamageTaken, 50),
            add(TargetAttribute::DamageTaken, -2),
        ];
        assert_eq!(
            weapon_damage(1, AttackBonus(0), DamageReduction(0), 0, &[], &target),
            1
        );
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
    fn hero_attack_damage_stays_within_range() {
        // スライムの軽減は 0 なので、命中は 1d6 + 3 = 4〜9、クリティカルは 2d6 + 3 = 5〜15
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            match attack(
                hero(),
                slime(),
                &[],
                &[],
                Check::AttackRoll,
                power_1d6(),
                &mut rng,
            ) {
                AttackResult::Miss => {}
                AttackResult::Hit { damage } => assert!((4..=9).contains(&damage)),
                AttackResult::CriticalHit { damage } => assert!((5..=15).contains(&damage)),
                AttackResult::Resist { .. } => panic!("命中判定では抵抗の結果にならない"),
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
            match attack(
                hero(),
                slime(),
                &[],
                &[],
                Check::AttackRoll,
                power,
                &mut rng,
            ) {
                AttackResult::Miss => {}
                AttackResult::Hit { damage } => assert!((7..=17).contains(&damage)),
                AttackResult::CriticalHit { damage } => assert!((9..=29).contains(&damage)),
                AttackResult::Resist { .. } => panic!("命中判定では抵抗の結果にならない"),
            }
        }
    }

    #[test]
    fn attack_produces_every_result() {
        // スライムに対しては 1ゾロ以外すべて当たる（2 + 2 ≧ 1）ので、外れも出ることで出目が判定に使われていると確かめる
        let mut rng = StdRng::seed_from_u64(0);
        let results: Vec<AttackResult> = (0..1000)
            .map(|_| {
                attack(
                    hero(),
                    slime(),
                    &[],
                    &[],
                    Check::AttackRoll,
                    power_1d6(),
                    &mut rng,
                )
            })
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

    // --- 回復 ---

    #[test]
    fn heal_stays_within_power_range() {
        // 5 + 1d6 の威力：6〜11
        let power = Power {
            flat: 5,
            dice: D6,
            count: 1,
        };
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            let amount = heal(power, &mut rng).amount;
            assert!((6..=11).contains(&amount), "{amount}");
        }
    }

    // --- 抵抗判定（呪文） ---

    /// INT と WIS だけを指定したステータス（ほかは平均の 10）
    fn mind(intelligence: i32, wisdom: i32) -> Status {
        Status {
            intelligence,
            wisdom,
            ..status(10, 10, 10, 10)
        }
    }

    /// 呪文相当の威力（2d6、固定値なし）
    fn power_2d6() -> Power {
        Power {
            flat: 0,
            dice: D6,
            count: 2,
        }
    }

    #[test]
    fn spellcasting_bonus_is_intelligence_modifier() {
        // INT 17 → +3（けんじゃ相当）
        assert_eq!(mind(17, 10).spellcasting_bonus(), SpellcastingBonus(3));
        // INT 2 → -4（スライム相当）
        assert_eq!(mind(2, 10).spellcasting_bonus(), SpellcastingBonus(-4));
    }

    #[test]
    fn spell_resistance_adds_wisdom_modifier_to_six() {
        // 6 + 0（WIS 10）
        assert_eq!(mind(10, 10).spell_resistance(), SpellResistance(6));
        // 6 - 1（WIS 9、ゆうしゃ・けんじゃ相当）
        assert_eq!(mind(10, 9).spell_resistance(), SpellResistance(5));
        // 6 - 4（WIS 2、スライム相当）
        assert_eq!(mind(10, 2).spell_resistance(), SpellResistance(2));
    }

    #[test]
    fn casting_total_equal_to_resistance_hits() {
        // 5 + 1 = 6 は抵抗値 6 ちょうど
        assert_eq!(
            casting_roll(5, SpellcastingBonus(1), SpellResistance(6)),
            CastingRollResult::Hit
        );
    }

    #[test]
    fn casting_total_one_below_resistance_is_resisted() {
        // 5 + 0 = 5 は抵抗値 6 に1足りない
        assert_eq!(
            casting_roll(5, SpellcastingBonus(0), SpellResistance(6)),
            CastingRollResult::Resist
        );
    }

    #[test]
    fn casting_negative_bonus_lowers_total() {
        // 7 - 2 = 5 は抵抗値 6 に届かない。修正値を足さずに比べると効いてしまう
        assert_eq!(
            casting_roll(7, SpellcastingBonus(-2), SpellResistance(6)),
            CastingRollResult::Resist
        );
    }

    #[test]
    fn casting_roll_has_no_fumble() {
        // 2 + 10 = 12 ≧ 6。命中判定と違い、1ゾロでも外れにならない
        assert_eq!(
            casting_roll(2, SpellcastingBonus(10), SpellResistance(6)),
            CastingRollResult::Hit
        );
    }

    #[test]
    fn casting_roll_has_no_critical() {
        // 12 + 0 = 12 < 20。命中判定と違い、6ゾロでも必ず効くわけではない
        assert_eq!(
            casting_roll(12, SpellcastingBonus(0), SpellResistance(20)),
            CastingRollResult::Resist
        );
    }

    #[test]
    fn spell_damage_is_roll_plus_flat_when_hit() {
        assert_eq!(spell_damage(7, 2, CastingRollResult::Hit, &[], &[]), 9);
    }

    #[test]
    fn spell_damage_is_halved_when_resisted() {
        assert_eq!(spell_damage(8, 0, CastingRollResult::Resist, &[], &[]), 4);
    }

    #[test]
    fn spell_damage_rounds_down_when_resisted() {
        // 7 / 2 = 3.5 → 3
        assert_eq!(spell_damage(7, 0, CastingRollResult::Resist, &[], &[]), 3);
    }

    #[test]
    fn spell_damage_halves_after_adding_flat() {
        // (3 + 2) / 2 = 2.5 → 2。先に半分にすると 1 + 2 = 3 になってしまう
        assert_eq!(spell_damage(3, 2, CastingRollResult::Resist, &[], &[]), 2);
    }

    #[test]
    fn spell_damage_can_be_zero_when_resisted() {
        // 1 / 2 = 0.5 → 0。物理と違い、最低 1 にはしない
        assert_eq!(spell_damage(1, 0, CastingRollResult::Resist, &[], &[]), 0);
    }

    #[test]
    fn spell_damage_is_not_negative() {
        // 負の固定値で合計が負になっても 0 にする（u32 への変換で巨大な値にならない）
        assert_eq!(spell_damage(2, -5, CastingRollResult::Hit, &[], &[]), 0);
        assert_eq!(spell_damage(2, -5, CastingRollResult::Resist, &[], &[]), 0);
    }

    #[test]
    fn spell_damage_applies_target_taken_modifiers_after_resist() {
        // (8 + 0) ÷ 2 = 4 → 4 × 50% − 1 = 1
        let target = [
            add(TargetAttribute::DamageTaken, -1),
            multiply(TargetAttribute::DamageTaken, 50),
        ];
        assert_eq!(
            spell_damage(8, 0, CastingRollResult::Resist, &[], &target),
            1
        );
    }

    #[test]
    fn spell_damage_is_not_negative_after_modifiers() {
        let target = [add(TargetAttribute::DamageTaken, -5)];
        assert_eq!(spell_damage(2, 0, CastingRollResult::Hit, &[], &target), 0);
    }

    #[test]
    fn spell_attack_damage_stays_within_range() {
        // 2d6：効けば 2〜12、抵抗されれば半分の 1〜6。VIT による軽減はかからない
        let caster = mind(10, 10);
        let target = Status {
            vitality: 18,
            ..mind(10, 10)
        };
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            match attack(
                caster,
                target,
                &[],
                &[],
                Check::SavingThrow,
                power_2d6(),
                &mut rng,
            ) {
                AttackResult::Hit { damage } => assert!((2..=12).contains(&damage)),
                AttackResult::Resist { damage } => assert!((1..=6).contains(&damage)),
                AttackResult::Miss | AttackResult::CriticalHit { .. } => {
                    panic!("抵抗判定では外れやクリティカルにならない")
                }
            }
        }
    }

    #[test]
    fn spell_attack_produces_both_results() {
        // 2d6 + 0 ≧ 6 は約72%なので、効く場合も抵抗される場合も出る
        let mut rng = StdRng::seed_from_u64(0);
        let results: Vec<AttackResult> = (0..1000)
            .map(|_| {
                attack(
                    mind(10, 10),
                    mind(10, 10),
                    &[],
                    &[],
                    Check::SavingThrow,
                    power_2d6(),
                    &mut rng,
                )
            })
            .collect();
        assert!(
            results
                .iter()
                .any(|r| matches!(r, AttackResult::Hit { .. }))
        );
        assert!(
            results
                .iter()
                .any(|r| matches!(r, AttackResult::Resist { .. }))
        );
    }

    #[test]
    fn spell_attack_always_hits_when_resistance_is_too_low() {
        // けんじゃ（INT 17 → +3）からスライム（WIS 2 → 抵抗値 2）へ：最低でも 2 + 3 = 5 ≧ 2
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            assert!(matches!(
                attack(
                    mind(17, 10),
                    mind(10, 2),
                    &[],
                    &[],
                    Check::SavingThrow,
                    power_2d6(),
                    &mut rng
                ),
                AttackResult::Hit { .. }
            ));
        }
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
