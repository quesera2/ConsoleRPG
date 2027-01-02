use crate::game::condition::ConditionModifier;
use crate::game::dice::D20;
use crate::game::skill::{AttackType, Check, DamageKind, Power, ResistEffect};
use crate::game::status::Status;
use crate::game::world::Side;
use rand::{Rng, RngExt, distr::weighted::WeightedIndex};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::iter::successors;

/// 敵から狙われる係数、1, 0.6^2, 0.6^2...と減衰する
const TARGET_RATIO: f64 = 0.6;

/// 回避の基礎値（あげると攻撃が当たりにくくなる）
const BASE_DODGE: i32 = 4;
/// 魔法抵抗の基礎値（あげると魔法が抵抗されやすくなる）
const BASE_SPELL_RESISTANCE: i32 = 6;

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

/// 攻撃判定
pub(super) fn check_roll<T: Rng>(
    check: Option<Check>,
    actor_status: Status,
    target_status: Status,
    rng: &mut T,
) -> CheckResult {
    match check {
        Some(Check::AttackRoll) => {
            // 命中判定
            let hit_bonus = actor_status.hit_bonus();
            let dodge = target_status.dodge();
            let fumble_threshold = 1;
            let critical_threshold = 20;
            attack_roll(
                D20.roll(rng),
                hit_bonus,
                dodge,
                fumble_threshold,
                critical_threshold,
            )
        }
        Some(Check::SavingThrow { on_resist }) => {
            // 抵抗判定
            let spellcasting_bonus = actor_status.spellcasting_bonus();
            let spell_resistance = target_status.spell_resistance();
            saving_throw(
                D20.roll(rng),
                on_resist,
                spellcasting_bonus,
                spell_resistance,
            )
        }
        None => CheckResult::Hit,
    }
}

/// ダメージ算出を行う
///
/// `check_result` は前段の攻撃判定の結果
/// `actor_modifiers` / `target_modifiers` は、攻撃する側・される側にかかっている状態の補正
pub(super) fn attack<T: Rng>(
    attack_type: AttackType,
    check_result: CheckResult,
    actor_status: Status,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
    powers: &[Power],
    rng: &mut T,
) -> u32 {
    let (is_critical, resist_effect) = match check_result {
        CheckResult::Miss => return 0,
        CheckResult::Hit => (false, None),
        CheckResult::Resist(on_resist) => (false, Some(on_resist)),
        CheckResult::CriticalHit => (true, None),
    };
    match attack_type {
        AttackType::Weapon => weapon_damage(
            is_critical,
            actor_status,
            actor_modifiers,
            target_modifiers,
            powers,
            rng,
        ),
        AttackType::Magic => spell_damage(
            resist_effect,
            actor_status,
            actor_modifiers,
            target_modifiers,
            powers,
            rng,
        ),
        AttackType::All => unreachable!("攻撃種別として物理・魔法両方受け取らない"),
    }
}

/// 回復結果を返却する
pub(super) fn heal<T: Rng>(power: Power, rng: &mut T) -> u32 {
    power.roll(rng).max(1).unsigned_abs()
}

fn weapon_damage<T: Rng>(
    is_critical: bool,
    actor_status: Status,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
    powers: &[Power],
    rng: &mut T,
) -> u32 {
    DamageResult::new(AttackType::Weapon)
        .apply_base_damage(powers, is_critical, actor_status.attack_bonus().0, rng)
        .apply_actor_modifiers(actor_modifiers, rng)
        .apply_target_modifiers(target_modifiers, rng)
        .compute_damage(1)
}

fn spell_damage<T: Rng>(
    resist_effect: Option<ResistEffect>,
    actor_status: Status,
    actor_modifiers: &[ConditionModifier],
    target_modifiers: &[ConditionModifier],
    powers: &[Power],
    rng: &mut T,
) -> u32 {
    DamageResult::new(AttackType::Magic)
        .apply_base_damage(powers, false, 0, rng)
        .apply_actor_modifiers(actor_modifiers, rng)
        .apply_target_modifiers(target_modifiers, rng)
        .apply_resisted(resist_effect)
        .compute_damage(0)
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
    /// 呪文抵抗による効果
    resist_effect: Option<ResistEffect>,
}

impl DamageResult {
    fn new(attack_type: AttackType) -> Self {
        Self {
            attack_type,
            element_damages: HashMap::default(),
            element_reduces: HashMap::default(),
            all_element_reduction: 0,
            is_guarding: false,
            resist_effect: None,
        }
    }

    /// 武器・呪文の攻撃そのもののダメージを適用する
    fn apply_base_damage<T: Rng>(
        &mut self,
        powers: &[Power],
        is_critical: bool,
        attack_bonus: i32,
        rng: &mut T,
    ) -> &mut Self {
        for power in powers {
            let amount = if is_critical {
                power.roll_critical(rng)
            } else {
                power.roll(rng)
            };
            self.add_damage(power.element, amount);
        }
        // 能力による追加ダメージは最初の攻撃属性に加算する
        if let Some(first) = powers.first() {
            self.add_damage(first.element, attack_bonus);
        }
        self
    }

    /// 呪文が抵抗されたかを適用する
    fn apply_resisted(&mut self, resist_effect: Option<ResistEffect>) -> &mut Self {
        debug_assert!(
            !matches!(resist_effect, Some(ResistEffect::Shorten { .. })),
            "短縮の抵抗がダメージ計算で使われている"
        );
        self.resist_effect = resist_effect;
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
        let damage_ratio = match (self.is_guarding, self.resist_effect) {
            // 防御も抵抗もなし
            (false, None) => 1,
            // 防御または抵抗による半減がある
            (true, None) | (false, Some(ResistEffect::Halve)) => 2,
            // 防御かつ抵抗による半減がある
            (true, Some(ResistEffect::Halve)) => 4,
            // 抵抗によって無効化される
            (_, Some(ResistEffect::Negate)) => return 0,
            (_, Some(ResistEffect::Shorten { .. })) => {
                unreachable!("攻撃魔法で抵抗：短縮の効果はこない")
            }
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

/// 能力値から判定に使う値を算出する
impl Status {
    fn initiative_bonus(&self) -> InitiativeBonus {
        InitiativeBonus(Self::modifier(self.agility))
    }

    fn hit_bonus(&self) -> HitBonus {
        HitBonus(Self::modifier(self.dexterity))
    }

    fn dodge(&self) -> Dodge {
        Dodge(BASE_DODGE + Self::modifier(self.agility))
    }

    fn attack_bonus(&self) -> AttackBonus {
        AttackBonus(Self::modifier(self.strength))
    }

    fn spellcasting_bonus(&self) -> SpellcastingBonus {
        SpellcastingBonus(Self::modifier(self.intelligence))
    }

    fn spell_resistance(&self) -> SpellResistance {
        SpellResistance(BASE_SPELL_RESISTANCE + Self::modifier(self.wisdom))
    }

    /// 修正値を算出
    ///
    /// （能力値-10）を2で割り、マイナス方向に切り捨てる（例：9 → −1）
    fn modifier(ability: i32) -> i32 {
        (ability - 10).div_euclid(2)
    }
}

/// 攻撃判定の結果
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum CheckResult {
    Miss,
    Hit,
    Resist(ResistEffect),
    CriticalHit,
}

/// 攻撃判定ロール、`roll` は 1d20 の出目の合計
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

/// 魔法行使 ロール、`roll` は 1d20 の出目の合計
fn saving_throw(
    roll: i32,
    on_resist: ResistEffect,
    spellcasting_bonus: SpellcastingBonus,
    spell_resistance: SpellResistance,
) -> CheckResult {
    if roll + spellcasting_bonus.0 >= spell_resistance.0 {
        CheckResult::Hit
    } else {
        CheckResult::Resist(on_resist)
    }
}

#[cfg(test)]
mod tests {
    use crate::game::battle::rule;
    use crate::game::condition::ConditionModifier;
    use crate::game::dice::D6;
    use crate::game::skill::{AttackType, Check, DamageKind, Power, ResistEffect};
    use crate::game::status::Status;
    use crate::game::world::Side;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use rule::{
        AttackBonus, CheckResult, DamageResult, Dodge, HitBonus, InitiativeRoll, SpellResistance,
        SpellcastingBonus, attack, attack_roll, check_roll, heal, initiative, saving_throw,
    };
    use std::cmp::Ordering;

    /// 武器の攻撃に使う3つ以外は平均（10）にしたステータス
    fn status(strength: i32, dexterity: i32, agility: i32) -> Status {
        Status {
            strength,
            agility,
            vitality: 10,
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

    /// ゆうしゃ相当（命中 +2、回避 4、ダメージ +3）
    fn hero() -> Status {
        status(16, 14, 11)
    }

    /// スライム相当（命中 -2、回避 1、ダメージ +1）
    fn slime() -> Status {
        status(12, 6, 4)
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

    /// 固定値だけの威力
    fn flat_power(flat: i32, element: DamageKind) -> Power {
        Power {
            flat,
            dice: D6,
            count: 0,
            element: Some(element),
        }
    }

    /// 威力が固定値 `flat` だけの武器（斬）が命中したときのダメージ
    fn flat_weapon_attack(
        flat: i32,
        actor_status: Status,
        actor_modifiers: &[ConditionModifier],
    ) -> u32 {
        attack(
            AttackType::Weapon,
            CheckResult::Hit,
            actor_status,
            actor_modifiers,
            &[],
            &[flat_power(flat, DamageKind::Slash)],
            &mut StdRng::seed_from_u64(0),
        )
    }

    #[test]
    fn weapon_attack_adds_strength() {
        // 4 + 3（STR 16）= 7
        assert_eq!(flat_weapon_attack(4, hero(), &[]), 7);
    }

    #[test]
    fn weapon_attack_deals_at_least_one() {
        // 1 − 5（STR 1）= −4 → 最低保証の 1
        let weak = status(1, 10, 10);
        assert_eq!(flat_weapon_attack(1, weak, &[]), 1);
    }

    #[test]
    fn negative_weapon_damage_does_not_reduce_extra_damage() {
        // 武器そのもののダメージは 1 − 5 = −4 → 0 で、追加の聖 3 はそのまま通って 3
        // 0 で止めないと −4 + 3 = −1 → 最低保証の 1 になる
        let weak = status(1, 10, 10);
        let extra = [extra_damage(AttackType::Weapon, 3)];
        assert_eq!(flat_weapon_attack(1, weak, &extra), 3);
    }

    #[test]
    fn missed_attack_deals_no_damage() {
        // 武器の最低保証の 1 も、外れたら入らない
        for attack_type in [AttackType::Weapon, AttackType::Magic] {
            let damage = attack(
                attack_type,
                CheckResult::Miss,
                hero(),
                &[extra_damage(AttackType::All, 3)],
                &[],
                &[power_1d6()],
                &mut StdRng::seed_from_u64(0),
            );
            assert_eq!(damage, 0, "{attack_type:?}");
        }
    }

    // --- 本体と追加の威力 ---

    #[test]
    fn strength_belongs_to_element_of_first_power() {
        // 斬 4 + 3（STR 16）= 7 を斬の軽減 7 で消すと、残るのは追加の聖 2 だけ
        // STR が斬に含まれていないと、軽減されずに残って 5 になる
        let damage = attack(
            AttackType::Weapon,
            CheckResult::Hit,
            hero(),
            &[],
            &[reduction(AttackType::Weapon, Some(DamageKind::Slash), 7)],
            &[
                flat_power(4, DamageKind::Slash),
                flat_power(2, DamageKind::Holy),
            ],
            &mut StdRng::seed_from_u64(0),
        );
        assert_eq!(damage, 2);
    }

    #[test]
    fn critical_doubles_dice_of_every_power() {
        // 斬を軽減で消して、追加の聖 1d6 だけを見る。クリティカルなら 2d6 になる
        let holy = Power {
            element: Some(DamageKind::Holy),
            ..power_1d6()
        };
        let target = [reduction(AttackType::Weapon, Some(DamageKind::Slash), 1000)];
        let max_damage = |check_result| {
            let mut rng = StdRng::seed_from_u64(0);
            (0..1000)
                .map(|_| {
                    attack(
                        AttackType::Weapon,
                        check_result,
                        hero(),
                        &[],
                        &target,
                        &[power_1d6(), holy],
                        &mut rng,
                    )
                })
                .max()
        };
        assert_eq!(max_damage(CheckResult::Hit), Some(6));
        assert_eq!(max_damage(CheckResult::CriticalHit), Some(12));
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
            .apply_base_damage(&[flat_power(damage, DamageKind::Slash)], false, 0, &mut rng)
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
                .apply_base_damage(&[flat_power(10, DamageKind::Slash)], false, 0, &mut rng)
                .apply_target_modifiers(&[modifier], &mut rng)
                .compute_damage(0);
            assert!((2..=7).contains(&damage));
        }
    }

    #[test]
    fn condition_extra_damage_dice_are_not_doubled_by_critical() {
        // 武器は 2d6 + 3 = 5〜15 に増えるが、状態異常の追加は 1d6 のまま。同じシードの差が 1〜6 になる
        let critical = |actor_modifiers: &[ConditionModifier], seed| {
            attack(
                AttackType::Weapon,
                CheckResult::CriticalHit,
                hero(),
                actor_modifiers,
                &[],
                &[power_1d6()],
                &mut StdRng::seed_from_u64(seed),
            )
        };
        let extra = [ConditionModifier::ExtraDamage {
            attack_type: AttackType::Weapon,
            power: power_1d6(),
        }];
        for seed in 0..100 {
            let (base, boosted) = (critical(&[], seed), critical(&extra, seed));
            let diff = i64::from(boosted) - i64::from(base);
            assert!(
                (1..=6).contains(&diff),
                "seed={seed}: base={base}, boosted={boosted}"
            );
        }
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
    fn weapon_attack_damage_stays_within_range() {
        // 2 + 2d6 の威力：命中は 2d6 + 2 + 3 = 7〜17、クリティカルは 4d6 + 2 + 3 = 9〜29
        let power = Power {
            flat: 2,
            ..power_2d6()
        };
        let cases = [
            (CheckResult::Hit, 7..=17),
            (CheckResult::CriticalHit, 9..=29),
        ];
        let mut rng = StdRng::seed_from_u64(0);
        for (check_result, expected) in cases {
            for _ in 0..1000 {
                let damage = attack(
                    AttackType::Weapon,
                    check_result,
                    hero(),
                    &[],
                    &[],
                    &[power],
                    &mut rng,
                );
                assert!(expected.contains(&damage), "{check_result:?}: {damage}");
            }
        }
    }

    // --- 判定の種類 ---

    /// 同じ判定を 1000 回行った結果
    fn check_many(check: Option<Check>, actor: Status, target: Status) -> Vec<CheckResult> {
        let mut rng = StdRng::seed_from_u64(0);
        (0..1000)
            .map(|_| check_roll(check, actor, target, &mut rng))
            .collect()
    }

    #[test]
    fn attack_roll_produces_every_result_except_resist() {
        // スライムに対しては 1 以外の出目ならすべて当たる（2 + 2 ≧ 1）ので、外れも出ることでファンブルがあると確かめる
        let results = check_many(Some(Check::AttackRoll), hero(), slime());
        assert!(results.contains(&CheckResult::Miss));
        assert!(results.contains(&CheckResult::Hit));
        assert!(results.contains(&CheckResult::CriticalHit));
        assert!(!results.iter().any(|r| matches!(r, CheckResult::Resist(_))));
    }

    #[test]
    fn saving_throw_produces_only_hit_and_resist() {
        // d20 + 0 ≧ 6 は 75% なので、効く場合も抵抗される場合も出る
        let results = check_many(Some(HALVE_CHECK), mind(10, 10), mind(10, 10));
        assert!(results.contains(&CheckResult::Hit));
        assert!(results.contains(&HALVED));
        assert!(!results.contains(&CheckResult::Miss));
        assert!(!results.contains(&CheckResult::CriticalHit));
    }

    #[test]
    fn saving_throw_always_hits_when_resistance_is_too_low() {
        // けんじゃ（INT 17 → +3）からスライム（WIS 2 → 抵抗値 2）へ：最低でも 1 + 3 = 4 ≧ 2
        let results = check_many(Some(HALVE_CHECK), mind(17, 10), mind(10, 2));
        assert!(results.iter().all(|r| *r == CheckResult::Hit));
    }

    #[test]
    fn effect_without_check_always_hits() {
        // 命中も抵抗も期待できない相手（AGI 30・WIS 30）でも必中
        let target = Status {
            agility: 30,
            ..mind(10, 30)
        };
        let results = check_many(None, mind(1, 10), target);
        assert!(results.iter().all(|r| *r == CheckResult::Hit));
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
            let amount = heal(power, &mut rng);
            assert!((6..=11).contains(&amount), "{amount}");
        }
    }

    // --- 抵抗判定（呪文） ---

    /// 抵抗されたら半減する抵抗判定
    const HALVE_CHECK: Check = Check::SavingThrow {
        on_resist: ResistEffect::Halve,
    };
    const HALVED: CheckResult = CheckResult::Resist(ResistEffect::Halve);

    /// INT と WIS だけを指定したステータス（ほかは平均の 10）
    fn mind(intelligence: i32, wisdom: i32) -> Status {
        Status {
            intelligence,
            wisdom,
            ..status(10, 10, 10)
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
    fn saving_throw_total_equal_to_resistance_hits() {
        // 5 + 1 = 6 は抵抗値 6 ちょうど
        assert_eq!(
            saving_throw(
                5,
                ResistEffect::Halve,
                SpellcastingBonus(1),
                SpellResistance(6)
            ),
            CheckResult::Hit
        );
    }

    #[test]
    fn saving_throw_total_one_below_resistance_is_resisted() {
        // 5 + 0 = 5 は抵抗値 6 に1足りない
        assert_eq!(
            saving_throw(
                5,
                ResistEffect::Halve,
                SpellcastingBonus(0),
                SpellResistance(6)
            ),
            HALVED
        );
    }

    #[test]
    fn saving_throw_negative_bonus_lowers_total() {
        // 7 - 2 = 5 は抵抗値 6 に届かない。修正値を足さずに比べると効いてしまう
        assert_eq!(
            saving_throw(
                7,
                ResistEffect::Halve,
                SpellcastingBonus(-2),
                SpellResistance(6)
            ),
            HALVED
        );
    }

    #[test]
    fn saving_throw_has_no_fumble() {
        // 1 + 10 = 11 ≧ 6。命中判定と違い、出目が 1 でも外れにならない
        assert_eq!(
            saving_throw(
                1,
                ResistEffect::Halve,
                SpellcastingBonus(10),
                SpellResistance(6)
            ),
            CheckResult::Hit
        );
    }

    #[test]
    fn saving_throw_has_no_critical() {
        // 20 + 0 = 20 < 30。命中判定と違い、出目が 20 でも必ず効くわけではない
        assert_eq!(
            saving_throw(
                20,
                ResistEffect::Halve,
                SpellcastingBonus(0),
                SpellResistance(30)
            ),
            HALVED
        );
    }

    /// 威力が固定値 `flat` だけの呪文（斬）のダメージ
    fn flat_spell_attack(
        flat: i32,
        check_result: CheckResult,
        actor_modifiers: &[ConditionModifier],
        target_modifiers: &[ConditionModifier],
    ) -> u32 {
        attack(
            AttackType::Magic,
            check_result,
            mind(10, 10),
            actor_modifiers,
            target_modifiers,
            &[flat_power(flat, DamageKind::Slash)],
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
        assert_eq!(flat_spell_attack(10, CheckResult::Hit, &actor, &target), 5);
    }

    #[test]
    fn negative_spell_damage_does_not_reduce_extra_damage() {
        // 固定値が負の呪文でも、追加の聖 5 はそのまま通る。0 で止めないと −3 + 5 = 2 になる
        let extra = [extra_damage(AttackType::Magic, 5)];
        assert_eq!(flat_spell_attack(-3, CheckResult::Hit, &extra, &[]), 5);
    }

    #[test]
    fn resist_halves_every_element() {
        // 9 ÷ 2 + 5 ÷ 2 = 4 + 2 = 6（属性ごとに切り捨て）。本体だけ半分にすると 4 + 5 = 9 になる
        let extra = [extra_damage(AttackType::Magic, 5)];
        assert_eq!(flat_spell_attack(9, HALVED, &extra, &[]), 6);
    }

    #[test]
    fn resist_does_not_weaken_reduction() {
        // 10 ÷ 2 − 2 = 3。先に引くと (10 − 2) ÷ 2 = 4 になる
        for element in [None, Some(DamageKind::Slash)] {
            let target = [reduction(AttackType::Magic, element, 2)];
            let damage = flat_spell_attack(10, HALVED, &[], &target);
            assert_eq!(damage, 3, "{element:?}");
        }
    }

    #[test]
    fn negated_spell_deals_no_damage() {
        let extra = [extra_damage(AttackType::Magic, 5)];
        let negated = CheckResult::Resist(ResistEffect::Negate);
        assert_eq!(flat_spell_attack(9, negated, &extra, &[]), 0);
    }

    #[test]
    fn resist_and_guard_halve_twice() {
        // 10 ÷ 2 ÷ 2 = 2
        let target = [ConditionModifier::Guard];
        let damage = flat_spell_attack(10, HALVED, &[], &target);
        assert_eq!(damage, 2);
    }

    #[test]
    fn spell_attack_can_deal_zero() {
        // 2 − 5 = −3 → 0。武器と違い、最低 1 にはしない
        let target = [reduction(AttackType::All, None, 5)];
        assert_eq!(flat_spell_attack(2, CheckResult::Hit, &[], &target), 0);
    }

    #[test]
    fn spell_attack_damage_stays_within_range() {
        // 2d6：効けば 2〜12、抵抗されれば半分の 1〜6
        let cases = [(CheckResult::Hit, 2..=12), (HALVED, 1..=6)];
        let mut rng = StdRng::seed_from_u64(0);
        for (check_result, expected) in cases {
            for _ in 0..1000 {
                let damage = attack(
                    AttackType::Magic,
                    check_result,
                    mind(10, 10),
                    &[],
                    &[],
                    &[power_2d6()],
                    &mut rng,
                );
                assert!(expected.contains(&damage), "{check_result:?}: {damage}");
            }
        }
    }

    // --- イニシアチブ ---

    /// AGI だけを指定したステータス（AGI 10 で判定値 0、2 上がるごとに +1）
    fn agility(agility: i32) -> Status {
        status(10, 10, agility)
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
