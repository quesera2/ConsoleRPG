use crate::game::condition::{AttackType, ConditionModifier};
use crate::game::dice::D20;
use crate::game::skill::{Check, DamageKind, Power};
use crate::game::status::Status;
use crate::game::world::Side;
use rand::{Rng, RngExt, distr::weighted::WeightedIndex};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::iter::successors;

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
        amount: power.roll(rng).max(1).unsigned_abs(),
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
    let damage_result = |is_critical, rng: &mut T| {
        let base_damage = weapon_damage(
            if is_critical {
                power.roll_critical(rng)
            } else {
                power.roll(rng)
            },
            actor_status.attack_bonus(),
            target_status.damage_reduction(),
        );
        DamageResult::new(AttackType::Weapon)
            .apply_base_damage(power.element, base_damage)
            .apply_actor_modifiers(actor_modifiers, rng)
            .apply_target_modifiers(target_modifiers, rng)
            .compute_damage(1)
    };
    // 攻撃判定
    let fumble_threshold = 1;
    let critical_threshold = 20;
    match attack_roll(
        D20.roll_times(rng, 1),
        hit_bonus,
        dodge,
        fumble_threshold,
        critical_threshold,
    ) {
        CheckResult::Miss => AttackResult::Miss,
        CheckResult::Hit => AttackResult::Hit {
            damage: damage_result(false, rng),
        },
        CheckResult::CriticalHit => AttackResult::CriticalHit {
            damage: damage_result(true, rng),
        },
        CheckResult::Resist => unreachable!("物理攻撃は抵抗されない"),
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
    let casting_result = casting_roll(D20.roll_times(rng, 1), spellcasting_bonus, spell_resistance);

    let damage_result = |is_resisted, rng: &mut T| {
        let base_damage = spell_damage(power.roll(rng));
        DamageResult::new(AttackType::Magic)
            .apply_base_damage(power.element, base_damage)
            .apply_actor_modifiers(actor_modifiers, rng)
            .apply_target_modifiers(target_modifiers, rng)
            .apply_resisted(is_resisted)
            .compute_damage(0)
    };
    match casting_result {
        CheckResult::Resist => AttackResult::Resist {
            damage: damage_result(true, rng),
        },
        CheckResult::Hit => AttackResult::Hit {
            damage: damage_result(false, rng),
        },
        CheckResult::CriticalHit | CheckResult::Miss => {
            unreachable!("魔法攻撃は必中でクリティカルしない")
        }
    }
}

/// ダメージ計算を行う構造体
/// 属性ごとのダメージの加算・減算を行い最終ダメージを算出する
struct DamageResult {
    /// 攻撃種別
    attack_type: AttackType,
    /// 属性ごとのダメージ
    element_damages: HashMap<DamageKind, i32>,
    /// 属性ごとの軽減値
    element_reduces: HashMap<DamageKind, i32>,
    /// 全属性の軽減
    all_element_reduction: i32,
    /// 受ける側が防御しているか
    is_guarding: bool,
    /// 呪文が抵抗を受けたか
    is_resisting: bool,
}

impl DamageResult {
    fn new(attack_type: AttackType) -> Self {
        Self {
            attack_type,
            element_damages: HashMap::default(),
            element_reduces: HashMap::default(),
            all_element_reduction: 0,
            is_guarding: false,
            is_resisting: false,
        }
    }

    /// 武器・呪文の攻撃そのもののダメージを適用する
    fn apply_base_damage(&mut self, element: Option<DamageKind>, amount: i32) -> &mut Self {
        self.add_damage(element, amount);
        self
    }

    /// 呪文が抵抗されたかを適用する
    fn apply_resisted(&mut self, is_resisting: bool) -> &mut Self {
        self.is_resisting = is_resisting;
        self
    }

    /// 攻撃側の補正を適用する
    fn apply_actor_modifiers<T: Rng>(
        &mut self,
        actor_modifiers: &[ConditionModifier],
        rng: &mut T,
    ) -> &mut Self {
        let attack_type = self.attack_type;
        for modifier in actor_modifiers.iter().filter(|m| m.applies_to(attack_type)) {
            match modifier {
                ConditionModifier::ExtraDamage { power, .. } => {
                    self.add_damage(power.element, power.roll(rng));
                }
                ConditionModifier::DamageReduction { .. } | ConditionModifier::Guard => {}
            }
        }
        self
    }

    /// 防御側の補正を適用する
    fn apply_target_modifiers<T: Rng>(
        &mut self,
        target_modifiers: &[ConditionModifier],
        rng: &mut T,
    ) -> &mut Self {
        let attack_type = self.attack_type;
        for modifier in target_modifiers
            .iter()
            .filter(|m| m.applies_to(attack_type))
        {
            match modifier {
                ConditionModifier::DamageReduction { power, .. } => {
                    self.reduce_damage(power.element, power.roll(rng));
                }
                ConditionModifier::Guard => self.is_guarding = true,
                ConditionModifier::ExtraDamage { .. } => {}
            }
        }
        self
    }

    /// ダメージの合計を算出する
    ///
    /// 1. 属性ごとのダメージを合計する
    /// 2. 防御・抵抗していればそれぞれでダメージを半分にする（切り捨て）
    /// 3. 属性ごとの軽減を行う（防御によって半減されないように軽減処理は後で行う）
    /// 4. 属性を問わない軽減を引く
    /// 5. 最小値以下であれば引き上げて u32 に変換する
    fn compute_damage(&self, min_value: i32) -> u32 {
        let damage_ratio = match (self.is_guarding, self.is_resisting) {
            // 防御も抵抗もなし
            (false, false) => 1,
            // 防御または抵抗による半減がある
            (true, false) | (false, true) => 2,
            // 防御かつ抵抗による半減がある
            (true, true) => 4,
        };
        self.element_damages
            .iter()
            .map(|(k, v)| {
                // 防御・抵抗による軽減を適用した後、属性軽減を引く
                let damage = v / damage_ratio;
                let reduction = self.element_reduces.get(k).copied().unwrap_or(0);
                (damage - reduction).max(0)
            })
            .sum::<i32>()
            .saturating_sub(self.all_element_reduction)
            .max(min_value)
            .unsigned_abs()
    }

    /// `element` 属性の攻撃ダメージを追加する
    /// 攻撃側には必ず属性が存在する
    fn add_damage(&mut self, element: Option<DamageKind>, amount: i32) {
        debug_assert!(element.is_some(), "攻撃に属性が付いていない");
        if let Some(element) = element {
            *self.element_damages.entry(element).or_default() += amount;
        }
    }

    /// `element` 属性のダメージを軽減する
    /// 無属性の軽減はすべてのダメージを軽減する
    fn reduce_damage(&mut self, element: Option<DamageKind>, amount: i32) {
        match element {
            Some(element) => {
                *self.element_reduces.entry(element).or_default() += amount;
            }
            None => self.all_element_reduction += amount,
        }
    }
}

impl Power {
    /// ダイスを振り、固定値を足す
    fn roll<T: Rng>(self, rng: &mut T) -> i32 {
        self.dice.roll_times(rng, self.count) + self.flat
    }

    /// クリティカル用、2倍になるのはダイスの個数だけで固定値は増えない
    fn roll_critical<T: Rng>(self, rng: &mut T) -> i32 {
        self.dice.roll_times(rng, self.count * 2) + self.flat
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
enum CheckResult {
    Miss,
    Hit,
    Resist,
    CriticalHit,
}

/// 攻撃判定ロール、`roll` は 2d6 の出目の合計
fn attack_roll(
    roll: i32,
    hit_bonus: HitBonus,
    dodge: Dodge,
    fumble_threshold: i32,
    critical_threshold: i32,
) -> CheckResult {
    if roll <= fumble_threshold {
        CheckResult::Miss
    } else if roll >= critical_threshold {
        CheckResult::CriticalHit
    } else if roll + hit_bonus.0 >= dodge.0 {
        CheckResult::Hit
    } else {
        CheckResult::Miss
    }
}

/// 魔法行使 ロール、`roll` は 2d6 の出目の合計
fn casting_roll(
    roll: i32,
    spellcasting_bonus: SpellcastingBonus,
    spell_resistance: SpellResistance,
) -> CheckResult {
    if roll + spellcasting_bonus.0 >= spell_resistance.0 {
        CheckResult::Hit
    } else {
        CheckResult::Resist
    }
}

/// 武器そのもののダメージ計算、`roll` は [`Power`] を振った結果
///
/// 負になっても、追加ダメージを減らさないように 0 で止める
fn weapon_damage(roll: i32, attack_bonus: AttackBonus, damage_reduction: DamageReduction) -> i32 {
    (roll + attack_bonus.0 - damage_reduction.0).max(0)
}

/// 呪文そのもののダメージ計算、`roll` は [`Power`] を振った結果
fn spell_damage(roll: i32) -> i32 {
    roll.max(0)
}

#[cfg(test)]
mod tests {
    use crate::game::battle::rule;
    use crate::game::condition::{AttackType, ConditionModifier};
    use crate::game::dice::D6;
    use crate::game::skill::{Check, DamageKind, Power};
    use crate::game::status::Status;
    use crate::game::world::Side;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use rule::{
        AttackBonus, AttackResult, CheckResult, DamageReduction, DamageResult, Dodge, HitBonus,
        InitiativeRoll, SpellResistance, SpellcastingBonus, attack, attack_roll, casting_roll,
        heal, initiative, spell_damage, weapon_damage,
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
            element: Some(DamageKind::Slash),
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
        // 修正値を足せば回避 7 を超えるが、ファンブルの値以下の出目なので外れ
        for (roll, fumble_threshold) in [(1, 1), (3, 3), (2, 3)] {
            assert_eq!(
                attack_roll(roll, HitBonus(10), Dodge(7), fumble_threshold, 20),
                CheckResult::Miss,
                "roll={roll}, fumble_threshold={fumble_threshold}"
            );
        }
    }

    #[test]
    fn critical_hits_even_against_high_dodge() {
        // 回避 30 には届かないが、クリティカルの値以上の出目なので当たり
        for (roll, critical_threshold) in [(20, 20), (18, 18), (19, 18)] {
            assert_eq!(
                attack_roll(roll, HitBonus(0), Dodge(30), 1, critical_threshold),
                CheckResult::CriticalHit,
                "roll={roll}, critical_threshold={critical_threshold}"
            );
        }
    }

    #[test]
    fn total_equal_to_dodge_hits() {
        // 7 + 1 = 8 は回避 8 ちょうど
        assert!(matches!(
            attack_roll(7, HitBonus(1), Dodge(8), 1, 20),
            CheckResult::Hit
        ));
    }

    #[test]
    fn total_one_below_dodge_misses() {
        // 7 + 1 = 8 は回避 9 に1足りない
        assert!(matches!(
            attack_roll(7, HitBonus(1), Dodge(9), 1, 20),
            CheckResult::Miss
        ));
    }

    #[test]
    fn negative_bonus_lowers_total() {
        // 8 - 1 = 7 は回避 8 に届かない。修正値を足さずに比べると当たってしまう
        assert!(matches!(
            attack_roll(8, HitBonus(-1), Dodge(8), 1, 20),
            CheckResult::Miss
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
    fn weapon_damage_adds_bonus_to_roll() {
        assert_eq!(weapon_damage(4, AttackBonus(3), DamageReduction(0)), 7);
    }

    #[test]
    fn weapon_damage_subtracts_reduction() {
        assert_eq!(weapon_damage(4, AttackBonus(3), DamageReduction(2)), 5);
    }

    #[test]
    fn weapon_damage_is_not_negative() {
        // 負のまま返すと、追加ダメージまで減ってしまう
        assert_eq!(weapon_damage(1, AttackBonus(-3), DamageReduction(0)), 0);
        assert_eq!(weapon_damage(2, AttackBonus(0), DamageReduction(5)), 0);
    }

    #[test]
    fn weapon_attack_deals_at_least_one() {
        // STR 1 → −5 なので、1d6 の武器そのもののダメージは 0 か 1。クリティカル以外は必ず 1 になる
        let weak = status(1, 14, 11, 10);
        let mut hit_count = 0;
        for seed in 0..100 {
            let mut rng = StdRng::seed_from_u64(seed);
            if let AttackResult::Hit { damage } = attack(
                weak,
                slime(),
                &[],
                &[],
                Check::AttackRoll,
                power_1d6(),
                &mut rng,
            ) {
                hit_count += 1;
                assert_eq!(damage, 1);
            }
        }
        assert!(hit_count > 0);
    }

    #[test]
    fn negative_weapon_damage_does_not_reduce_extra_damage() {
        // STR 1 → −5 なので、固定値 1 の武器そのもののダメージは 1 − 5 = −4 → 0
        // 追加の聖 3 はそのまま通って 3。0 で止めないと −4 + 3 = −1 → 最低保証の 1 になる
        let weak = status(1, 14, 11, 10);
        let power = Power {
            flat: 1,
            dice: D6,
            count: 0,
            element: Some(DamageKind::Slash),
        };
        let mut hit_count = 0;
        for seed in 0..100 {
            let mut rng = StdRng::seed_from_u64(seed);
            match attack(
                weak,
                slime(),
                &[extra_damage(AttackType::Weapon, 3)],
                &[],
                Check::AttackRoll,
                power,
                &mut rng,
            ) {
                AttackResult::Hit { damage } | AttackResult::CriticalHit { damage } => {
                    hit_count += 1;
                    assert_eq!(damage, 3, "seed={seed}");
                }
                AttackResult::Miss | AttackResult::Resist { .. } => {}
            }
        }
        assert!(hit_count > 0);
    }

    // --- 属性ごとの足し引き ---

    /// 属性ごとのダメージと軽減から、ダメージの合計を求める
    fn compute(
        damages: &[(Option<DamageKind>, i32)],
        reductions: &[(Option<DamageKind>, i32)],
        is_guarding: bool,
    ) -> u32 {
        let mut result = DamageResult {
            is_guarding,
            ..DamageResult::new(AttackType::Magic)
        };
        for &(element, amount) in damages {
            result.add_damage(element, amount);
        }
        for &(element, amount) in reductions {
            result.reduce_damage(element, amount);
        }
        result.compute_damage(0)
    }

    #[test]
    fn reduction_left_over_does_not_reduce_other_elements() {
        // 聖 4 を 5 減らして余った 1 は、斬から引かない
        let damages = [(Some(DamageKind::Slash), 8), (Some(DamageKind::Holy), 4)];
        let reductions = [(Some(DamageKind::Holy), 5)];
        assert_eq!(compute(&damages, &reductions, false), 8);
    }

    #[test]
    fn reduction_applies_once_even_if_element_appears_twice() {
        // 斬 (8 + 2) − 3 = 7。1つずつ引くと 5 になってしまう
        let damages = [(Some(DamageKind::Slash), 8), (Some(DamageKind::Slash), 2)];
        let reductions = [(Some(DamageKind::Slash), 3)];
        assert_eq!(compute(&damages, &reductions, false), 7);
    }

    #[test]
    fn common_reduction_applies_once_to_total() {
        // (8 + 4) − 2 = 10。属性ごとに引くと 8 になってしまう
        let damages = [(Some(DamageKind::Slash), 8), (Some(DamageKind::Holy), 4)];
        assert_eq!(compute(&damages, &[(None, 2)], false), 10);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "攻撃に属性が付いていない")]
    fn damage_without_element_panics() {
        compute(&[(None, 8)], &[], false);
    }

    #[test]
    fn compute_damage_is_at_least_min_value() {
        // 3 − 5 = −2 なので、渡した最小値になる
        let mut result = DamageResult::new(AttackType::Weapon);
        result.add_damage(Some(DamageKind::Slash), 3);
        result.reduce_damage(None, 5);
        assert_eq!(result.compute_damage(0), 0);
        assert_eq!(result.compute_damage(1), 1);
    }

    #[test]
    fn guard_halves_total_and_rounds_down() {
        // (4 + 3) ÷ 2 = 3.5 → 3
        let damages = [(Some(DamageKind::Slash), 4), (Some(DamageKind::Holy), 3)];
        assert_eq!(compute(&damages, &[], true), 3);
    }

    #[test]
    fn guard_does_not_weaken_common_reduction() {
        // 10 ÷ 2 − 2 = 3。先に引くと (10 − 2) ÷ 2 = 4 になり、ダメージが 1 しか減らない
        let damages = [(Some(DamageKind::Slash), 10)];
        assert_eq!(compute(&damages, &[(None, 2)], true), 3);
    }

    #[test]
    fn guard_does_not_weaken_reduction_with_element() {
        // 10 ÷ 2 − 2 = 3。先に引くと (10 − 2) ÷ 2 = 4 になる
        let damages = [(Some(DamageKind::Fire), 10)];
        let reductions = [(Some(DamageKind::Fire), 2)];
        assert_eq!(compute(&damages, &reductions, true), 3);
    }

    // --- 補正の反映 ---

    /// 固定値だけの追加ダメージ（聖）
    fn extra_damage(attack_type: AttackType, flat: i32) -> ConditionModifier {
        ConditionModifier::ExtraDamage {
            attack_type,
            power: Power {
                flat,
                dice: D6,
                count: 0,
                element: Some(DamageKind::Holy),
            },
        }
    }

    /// 固定値だけの軽減
    fn reduction(
        attack_type: AttackType,
        element: Option<DamageKind>,
        flat: i32,
    ) -> ConditionModifier {
        ConditionModifier::DamageReduction {
            attack_type,
            power: Power {
                flat,
                dice: D6,
                count: 0,
                element,
            },
        }
    }

    /// 斬属性の `damage` に補正を反映する
    fn modified(
        attack_type: AttackType,
        damage: i32,
        actor_modifiers: &[ConditionModifier],
        target_modifiers: &[ConditionModifier],
    ) -> u32 {
        let mut rng = StdRng::seed_from_u64(0);
        DamageResult::new(attack_type)
            .apply_base_damage(Some(DamageKind::Slash), damage)
            .apply_actor_modifiers(actor_modifiers, &mut rng)
            .apply_target_modifiers(target_modifiers, &mut rng)
            .compute_damage(0)
    }

    #[test]
    fn extra_damage_applies_only_to_its_attack_type() {
        // 武器だけ 1、呪文だけ 10、すべて 100
        let modifiers = [
            extra_damage(AttackType::Weapon, 1),
            extra_damage(AttackType::Magic, 10),
            extra_damage(AttackType::All, 100),
        ];
        assert_eq!(modified(AttackType::Weapon, 1000, &modifiers, &[]), 1101);
        assert_eq!(modified(AttackType::Magic, 1000, &modifiers, &[]), 1110);
    }

    #[test]
    fn reduction_applies_only_to_its_attack_type() {
        // 武器だけ 1、呪文だけ 10、すべて 100
        let modifiers = [
            reduction(AttackType::Weapon, None, 1),
            reduction(AttackType::Magic, None, 10),
            reduction(AttackType::All, None, 100),
        ];
        assert_eq!(modified(AttackType::Weapon, 1000, &[], &modifiers), 899);
        assert_eq!(modified(AttackType::Magic, 1000, &[], &modifiers), 890);
    }

    #[test]
    fn guard_applies_to_every_attack_type() {
        for attack_type in [AttackType::Weapon, AttackType::Magic] {
            assert_eq!(
                modified(attack_type, 10, &[], &[ConditionModifier::Guard]),
                5
            );
        }
    }

    #[test]
    fn modifiers_on_the_other_side_are_ignored() {
        // 攻撃する側の軽減と防御、受ける側の追加ダメージは使わない
        let actor = [
            reduction(AttackType::All, None, 2),
            reduction(AttackType::All, Some(DamageKind::Slash), 2),
            ConditionModifier::Guard,
        ];
        let target = [extra_damage(AttackType::All, 4)];
        assert_eq!(modified(AttackType::Weapon, 10, &actor, &target), 10);
    }

    #[test]
    fn reduction_dice_are_rolled() {
        // 1d6 + 2 の軽減なので、10 のダメージは 2〜7 になる
        let modifier = ConditionModifier::DamageReduction {
            attack_type: AttackType::All,
            power: Power {
                flat: 2,
                element: None,
                ..power_1d6()
            },
        };
        let mut rng = StdRng::seed_from_u64(0);
        for _ in 0..1000 {
            let damage = DamageResult::new(AttackType::Weapon)
                .apply_base_damage(Some(DamageKind::Slash), 10)
                .apply_target_modifiers(&[modifier], &mut rng)
                .compute_damage(0);
            assert!((2..=7).contains(&damage));
        }
    }

    /// ゆうしゃがスライムを 1d6 の武器で攻撃する
    fn hero_attack(
        actor_modifiers: &[ConditionModifier],
        target_modifiers: &[ConditionModifier],
        seed: u64,
    ) -> AttackResult {
        attack(
            hero(),
            slime(),
            actor_modifiers,
            target_modifiers,
            Check::AttackRoll,
            power_1d6(),
            &mut StdRng::seed_from_u64(seed),
        )
    }

    #[test]
    fn extra_damage_dice_are_not_doubled_by_critical() {
        // 武器は 2d6 + 3 = 5〜15 に増えるが、追加は 1d6 のまま。同じシードの差が 1〜6 になる
        let extra = [ConditionModifier::ExtraDamage {
            attack_type: AttackType::Weapon,
            power: power_1d6(),
        }];
        let mut critical_count = 0;
        for seed in 0..1000 {
            if let (
                AttackResult::CriticalHit { damage: base },
                AttackResult::CriticalHit { damage: boosted },
            ) = (hero_attack(&[], &[], seed), hero_attack(&extra, &[], seed))
            {
                critical_count += 1;
                let diff = i64::from(boosted) - i64::from(base);
                assert!(
                    (1..=6).contains(&diff),
                    "seed={seed}: base={base}, boosted={boosted}"
                );
            }
        }
        assert!(critical_count > 0);
    }

    #[test]
    fn power_roll_stays_within_range() {
        let mut rng = StdRng::seed_from_u64(0);
        let power = power_2d6();
        for _ in 0..1000 {
            // 2d6
            assert!((2..=12).contains(&power.roll(&mut rng)));
            // クリティカルはダイスの個数が2倍（4d6）
            assert!((4..=24).contains(&power.roll_critical(&mut rng)));
        }
    }

    #[test]
    fn power_roll_adds_flat_value_once() {
        // ダイスなしなら固定値だけになる。クリティカルでも固定値は2倍にならない
        let mut rng = StdRng::seed_from_u64(0);
        let power = Power {
            flat: 3,
            count: 0,
            ..power_1d6()
        };
        assert_eq!(power.roll(&mut rng), 3);
        assert_eq!(power.roll_critical(&mut rng), 3);
    }

    #[test]
    fn attack_uses_skill_power() {
        // 2 + 2d6 の威力：命中は 2d6 + 2 + 3 = 7〜17、クリティカルは 4d6 + 2 + 3 = 9〜29
        let power = Power {
            flat: 2,
            dice: D6,
            count: 2,
            element: Some(DamageKind::Slash),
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
        // スライムに対しては 1 以外の出目ならすべて当たる（2 + 2 ≧ 1）ので、外れも出ることでファンブルがあると確かめる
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
            element: Some(DamageKind::Slash),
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
            element: Some(DamageKind::Slash),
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
            CheckResult::Hit
        );
    }

    #[test]
    fn casting_total_one_below_resistance_is_resisted() {
        // 5 + 0 = 5 は抵抗値 6 に1足りない
        assert_eq!(
            casting_roll(5, SpellcastingBonus(0), SpellResistance(6)),
            CheckResult::Resist
        );
    }

    #[test]
    fn casting_negative_bonus_lowers_total() {
        // 7 - 2 = 5 は抵抗値 6 に届かない。修正値を足さずに比べると効いてしまう
        assert_eq!(
            casting_roll(7, SpellcastingBonus(-2), SpellResistance(6)),
            CheckResult::Resist
        );
    }

    #[test]
    fn casting_roll_has_no_fumble() {
        // 1 + 10 = 11 ≧ 6。命中判定と違い、出目が 1 でも外れにならない
        assert_eq!(
            casting_roll(1, SpellcastingBonus(10), SpellResistance(6)),
            CheckResult::Hit
        );
    }

    #[test]
    fn casting_roll_has_no_critical() {
        // 20 + 0 = 20 < 30。命中判定と違い、出目が 20 でも必ず効くわけではない
        assert_eq!(
            casting_roll(20, SpellcastingBonus(0), SpellResistance(30)),
            CheckResult::Resist
        );
    }

    #[test]
    fn spell_damage_is_not_negative() {
        assert_eq!(spell_damage(9), 9);
        // 負の固定値で、振った結果が負になったとき
        assert_eq!(spell_damage(-3), 0);
    }

    /// 威力が固定値 `flat` だけの呪文（炎）で攻撃する。抵抗値が低いので、抵抗されることはない
    fn flat_spell_attack(
        flat: i32,
        actor_modifiers: &[ConditionModifier],
        target_modifiers: &[ConditionModifier],
    ) -> AttackResult {
        attack(
            mind(17, 10),
            mind(10, 2),
            actor_modifiers,
            target_modifiers,
            Check::SavingThrow,
            Power {
                flat,
                dice: D6,
                count: 0,
                element: Some(DamageKind::Fire),
            },
            &mut StdRng::seed_from_u64(0),
        )
    }

    #[test]
    fn spell_attack_uses_spell_modifiers() {
        // (10 + 4) ÷ 2 − 2 = 5。武器だけの補正は使わない
        let actor = [
            extra_damage(AttackType::Magic, 4),
            extra_damage(AttackType::Weapon, 100),
        ];
        let target = [
            reduction(AttackType::Magic, None, 2),
            reduction(AttackType::Weapon, None, 100),
            ConditionModifier::Guard,
        ];
        assert!(matches!(
            flat_spell_attack(10, &actor, &target),
            AttackResult::Hit { damage: 5 }
        ));
    }

    /// 威力が固定値 `flat` だけの呪文（斬）が、必ず抵抗されたときのダメージ
    fn resisted_spell_damage(
        flat: i32,
        actor_modifiers: &[ConditionModifier],
        target_modifiers: &[ConditionModifier],
    ) -> u32 {
        // INT 1（−5）では出目が 20 でも 20 − 5 = 15 で、WIS 30 の抵抗値 16 に届かない
        let result = attack(
            mind(1, 10),
            mind(10, 30),
            actor_modifiers,
            target_modifiers,
            Check::SavingThrow,
            Power {
                flat,
                count: 0,
                ..power_2d6()
            },
            &mut StdRng::seed_from_u64(0),
        );
        let AttackResult::Resist { damage } = result else {
            panic!("必ず抵抗される組み合わせにしている");
        };
        damage
    }

    #[test]
    fn resist_halves_every_element() {
        // 9 ÷ 2 + 5 ÷ 2 = 4 + 2 = 6（属性ごとに切り捨て）。本体だけ半分にすると 4 + 5 = 9 になる
        let extra = [extra_damage(AttackType::Magic, 5)];
        assert_eq!(resisted_spell_damage(9, &extra, &[]), 6);
    }

    #[test]
    fn resist_does_not_weaken_reduction() {
        // 10 ÷ 2 − 2 = 3。先に引くと (10 − 2) ÷ 2 = 4 になる
        for element in [None, Some(DamageKind::Slash)] {
            let target = [reduction(AttackType::Magic, element, 2)];
            assert_eq!(resisted_spell_damage(10, &[], &target), 3, "{element:?}");
        }
    }

    #[test]
    fn resist_and_guard_halve_twice() {
        // 10 ÷ 2 ÷ 2 = 2
        let target = [ConditionModifier::Guard];
        assert_eq!(resisted_spell_damage(10, &[], &target), 2);
    }

    #[test]
    fn spell_attack_can_deal_zero() {
        // 2 − 5 = −3 → 0。武器と違い、最低 1 にはしない
        assert!(matches!(
            flat_spell_attack(2, &[], &[reduction(AttackType::All, None, 5)]),
            AttackResult::Hit { damage: 0 }
        ));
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
        // d20 + 0 ≧ 6 は 75% なので、効く場合も抵抗される場合も出る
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
        // けんじゃ（INT 17 → +3）からスライム（WIS 2 → 抵抗値 2）へ：最低でも 1 + 3 = 4 ≧ 2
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
