/// ブレスドアーマーのID
pub(crate) const BLESSED_ARMOR_CONDITION_ID: ConditionId = ConditionId(1);

pub(crate) fn create_conditions() -> Vec<Condition> {
    vec![Condition {
        id: BLESSED_ARMOR_CONDITION_ID,
        name: "ブレスドアーマー".to_string(),
        modifiers: vec![ConditionModifier {
            target_attribute: TargetAttribute::DamageTaken,
            operation: ModifierOperation::Add,
            amount: -2,
        }],
        duration: 3,
    }]
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) struct ActiveCondition {
    pub(super) id: ConditionId,
    pub(super) remaining_turns: u32,
}

#[derive(Copy, Clone, Hash, PartialOrd, Ord, Eq, PartialEq, Debug)]
pub(crate) struct ConditionId(pub(super) u8);

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Condition {
    pub(super) id: ConditionId,
    /// 名称
    pub(super) name: String,
    /// 効果一覧
    pub(super) modifiers: Vec<ConditionModifier>,
    /// 継続ターン数
    pub(super) duration: u32,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) struct ConditionModifier {
    /// 対象
    pub(super) target_attribute: TargetAttribute,
    /// 効果のかかり方
    pub(super) operation: ModifierOperation,
    /// 効果量、[`Self::operation`] が [ModifierOperation::Multiply] の場合、パーセンテージを入れる
    pub(super) amount: i32,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum TargetAttribute {
    /// 与える武器ダメージの補正
    WeaponDamageDealt,
    /// 受けるダメージの補正
    DamageTaken,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum ModifierOperation {
    Add,
    Multiply,
}
