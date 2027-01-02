use crate::game::dice::D6;
use crate::game::skill::{AttackType, DamageKind, Power};

/// ぼうぎょのID
pub(crate) const GUARD_CONDITION_ID: ConditionId = ConditionId(0);
/// ブレスドアーマーのID
pub(crate) const BLESSED_ARMOR_CONDITION_ID: ConditionId = ConditionId(1);
/// ホーリーウエポンのID
pub(crate) const HOLY_WEAPON_CONDITION_ID: ConditionId = ConditionId(2);

const FORMAT_ACTOR_NAME: &str = "{actor_name}";
const FORMAT_CONDITION_NAME: &str = "{condition_name}";

pub(crate) fn create_conditions() -> Vec<Condition> {
    vec![
        Condition {
            id: GUARD_CONDITION_ID,
            name: "ぼうぎょ".to_string(),
            added_message_format: None,
            reapplied_message_format: None,
            expired_message_format: None,
            modifiers: vec![ConditionModifier::Guard],
            duration: 1,
        },
        Condition {
            id: BLESSED_ARMOR_CONDITION_ID,
            name: "ブレスドアーマー".to_string(),
            added_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぼうぐがしゅくふくのひかりをおびた！"
            )),
            reapplied_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぼうぐがしゅくふくのひかりをおびた！"
            )),
            expired_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぼうぐからしゅくふくのひかりがきえた！"
            )),
            modifiers: vec![ConditionModifier::DamageReduction {
                attack_type: AttackType::All,
                power: Power {
                    flat: 2,
                    dice: D6,
                    count: 0,
                    element: None,
                },
            }],
            duration: 3,
        },
        Condition {
            id: HOLY_WEAPON_CONDITION_ID,
            name: "ホーリーウエポン".to_string(),
            added_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぶきがせいなるひかりをおびた！"
            )),
            reapplied_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぶきがせいなるひかりをおびた！"
            )),
            expired_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぶきからせいなるひかりがきえた！"
            )),
            modifiers: vec![ConditionModifier::ExtraDamage {
                attack_type: AttackType::Weapon,
                power: Power {
                    flat: 0,
                    dice: D6,
                    count: 1,
                    element: Some(DamageKind::Holy),
                },
            }],
            duration: 3,
        },
    ]
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) struct ActiveCondition {
    pub(super) id: ConditionId,
    pub(super) remaining_turns: u32,
}

impl ActiveCondition {
    pub(super) fn new(id: ConditionId, remaining_turns: u32) -> Self {
        Self {
            id,
            remaining_turns,
        }
    }
}

#[derive(Copy, Clone, Hash, PartialOrd, Ord, Eq, PartialEq, Debug)]
pub(crate) struct ConditionId(pub(super) u8);

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Condition {
    pub(super) id: ConditionId,
    /// 名称
    pub(super) name: String,
    /// 効果が発生した時のメッセージ
    pub(super) added_message_format: Option<String>,
    /// 効果が再度発生した時のメッセージ
    pub(super) reapplied_message_format: Option<String>,
    /// 効果が切れたときのメッセージ
    pub(super) expired_message_format: Option<String>,
    /// 効果一覧
    pub(super) modifiers: Vec<ConditionModifier>,
    /// 継続ターン数
    pub(super) duration: u32,
}

impl Condition {
    pub(super) fn format_expired_message(&self, actor_name: &str) -> Option<String> {
        self.expired_message_format.as_deref().map(|str| {
            str.replace(FORMAT_ACTOR_NAME, actor_name)
                .replace(FORMAT_CONDITION_NAME, self.name.as_str())
        })
    }

    pub(super) fn format_added_message(&self, actor_name: &str) -> Option<String> {
        self.added_message_format.as_deref().map(|str| {
            str.replace(FORMAT_ACTOR_NAME, actor_name)
                .replace(FORMAT_CONDITION_NAME, self.name.as_str())
        })
    }

    pub(super) fn format_reapplied_message(&self, actor_name: &str) -> Option<String> {
        self.reapplied_message_format.as_deref().map(|str| {
            str.replace(FORMAT_ACTOR_NAME, actor_name)
                .replace(FORMAT_CONDITION_NAME, self.name.as_str())
        })
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum ConditionModifier {
    /// 追加ダメージ
    ExtraDamage {
        attack_type: AttackType,
        power: Power,
    },
    /// ダメージ軽減、`power` の属性が `None` なら属性を問わず軽減する
    DamageReduction {
        attack_type: AttackType,
        power: Power,
    },
    /// 防御
    Guard,
}

impl ConditionModifier {
    /// `attack` の攻撃で使う補正か
    pub(super) fn applies_to(self, attack: AttackType) -> bool {
        match self {
            ConditionModifier::ExtraDamage { attack_type, .. }
            | ConditionModifier::DamageReduction { attack_type, .. } => {
                attack_type == AttackType::All || attack_type == attack
            }
            // 防御は物理と魔法両方に影響する
            ConditionModifier::Guard => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::test_data::{
        TEST_GUARD_CONDITION_ID, TEST_REDUCTION_CONDITION_ID, test_conditions,
    };

    fn condition(id: ConditionId) -> Condition {
        test_conditions()
            .into_iter()
            .find(|c| c.id == id)
            .expect("マスターに登録した状態を指定している")
    }

    #[test]
    fn expired_message_replaces_actor_and_condition_name() {
        assert_eq!(
            condition(TEST_REDUCTION_CONDITION_ID).format_expired_message("テスト戦士"),
            Some("テスト戦士のテスト軽減がきれた！".to_string())
        );
    }

    #[test]
    fn expired_message_is_none_without_format() {
        assert_eq!(
            condition(TEST_GUARD_CONDITION_ID).format_expired_message("テスト戦士"),
            None
        );
    }
}
