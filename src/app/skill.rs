use super::rule::{D6, Dice};

/// 通常攻撃のスキル ID
pub(super) const NORMAL_ATTACK_SKILL_ID: SkillId = SkillId(1);

pub(super) fn create_skills() -> Vec<Skill> {
    vec![Skill {
        id: NORMAL_ATTACK_SKILL_ID,
        name: "こうげき".to_string(),
        description: "そうびした　ぶきで\nこうげきする".to_string(),
        cost: None,
        target: TargetScope::SingleOpponent,
        effect: Effect::Damage {
            check: Check::AttackRoll,
            power: Power::POWER_1D6,
        },
        element: DamageKind::Slash,
    }]
}

#[derive(Copy, Clone, Hash, Eq, PartialEq, Debug)]
pub(super) struct SkillId(pub(super) u8);

/// アクションのターゲット種類
#[derive(Copy, Clone, Debug)]
pub(super) enum TargetScope {
    /// 自分自身
    Myself,
    /// 味方一人を選択する
    SingleAlly,
    /// 味方全体が対象
    AllAllies,
    /// 敵グループ内の1人が対象
    SingleOpponent,
    /// 敵グループ全体が対象
    OpponentGroup,
    /// 敵全体が対象
    OpponentAll,
}

/// 判定方法
#[derive(Copy, Clone, Debug)]
pub(super) enum Check {
    /// 命中判定
    AttackRoll,
    /// 抵抗判定
    SavingThrow,
}

/// 威力
#[derive(Copy, Clone, Debug)]
pub(super) struct Power {
    /// 固定値
    pub(super) flat: i32,
    /// ダイス種別
    pub(super) dice: Dice,
    /// ダイス回数
    pub(super) count: u32,
}

impl Power {
    const POWER_1D6: Self = Self {
        flat: 0,
        dice: D6,
        count: 1,
    };
}

/// スキル効果
#[derive(Copy, Clone, Debug)]
pub(super) enum Effect {
    /// 攻撃
    Damage { check: Check, power: Power },
    /// 回復
    Heal { power: Power },
}

/// 消費コスト
#[derive(Copy, Clone, Debug)]
pub(super) enum Cost {
    Mp(u32),
    Hp(u32),
}

/// 属性（フレーバー）
#[derive(Copy, Clone, Debug)]
pub(super) enum DamageKind {
    Slash,
    Strike,
    Pierce,
    Fire,
    Cold,
    Lightning,
}

#[derive(Clone, Debug)]
pub(super) struct Skill {
    pub(super) id: SkillId,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) cost: Option<Cost>,
    pub(super) target: TargetScope,
    pub(super) effect: Effect,
    pub(super) element: DamageKind,
}
