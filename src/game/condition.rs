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
            expired_message_format: None,
            modifiers: vec![ConditionModifier {
                target_attribute: TargetAttribute::DamageTaken,
                operation: ModifierOperation::Multiply,
                amount: 50,
            }],
            duration: 1,
        },
        Condition {
            id: BLESSED_ARMOR_CONDITION_ID,
            name: "ブレスドアーマー".to_string(),
            added_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぼうぐがしゅくふくのひかりをおびた！"
            )),
            expired_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぼうぐからしゅくふくのひかりがきえた！"
            )),
            modifiers: vec![ConditionModifier {
                target_attribute: TargetAttribute::DamageTaken,
                operation: ModifierOperation::Add,
                amount: -2,
            }],
            duration: 3,
        },
        Condition {
            id: HOLY_WEAPON_CONDITION_ID,
            name: "ホーリーウエポン".to_string(),
            added_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぶきがせいなるひかりをおびた！"
            )),
            expired_message_format: Some(format!(
                "{FORMAT_ACTOR_NAME}のぶきからせいなるひかりがきえた！"
            )),
            modifiers: vec![ConditionModifier {
                target_attribute: TargetAttribute::WeaponDamageDealt,
                operation: ModifierOperation::Multiply,
                amount: 150,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn condition(id: ConditionId) -> Condition {
        create_conditions()
            .into_iter()
            .find(|c| c.id == id)
            .expect("マスターに登録した状態を指定している")
    }

    #[test]
    fn expired_message_replaces_actor_name() {
        assert_eq!(
            condition(BLESSED_ARMOR_CONDITION_ID).format_expired_message("ゆうしゃ"),
            Some("ゆうしゃのぼうぐからしゅくふくのひかりがきえた！".to_string())
        );
    }

    #[test]
    fn expired_message_is_none_without_format() {
        assert_eq!(
            condition(GUARD_CONDITION_ID).format_expired_message("ゆうしゃ"),
            None
        );
    }
}
