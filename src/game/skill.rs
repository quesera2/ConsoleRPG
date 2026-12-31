use crate::game::condition::{
    BLESSED_ARMOR_CONDITION_ID, ConditionId, GUARD_CONDITION_ID, HOLY_WEAPON_CONDITION_ID,
};
use crate::game::dice::{D6, Dice};

/// 通常攻撃のスキル ID
pub(crate) const NORMAL_ATTACK_SKILL_ID: SkillId = SkillId(1);
/// 防御のスキル ID
pub(crate) const GUARD_SKILL_ID: SkillId = SkillId(2);

/// ファイアボルトのスキル ID
pub(super) const FIRE_BOLT_SKILL_ID: SkillId = SkillId(3);
/// サンダーウェイブのスキル ID
pub(super) const THUNDER_WAVE_SKILL_ID: SkillId = SkillId(4);
/// キュアウーンズのスキル ID
pub(super) const CURE_WOUNDS_SKILL_ID: SkillId = SkillId(5);
/// ホーリーウエポンのスキル ID
pub(super) const HOLY_WEAPON_SKILL_ID: SkillId = SkillId(6);
/// ブレスドアーマーのスキル ID
pub(super) const BLESSED_ARMOR_SKILL_ID: SkillId = SkillId(7);

const FORMAT_ACTOR_NAME: &str = "{actor_name}";
const FORMAT_SKILL_NAME: &str = "{skill_name}";

pub(crate) fn create_skills() -> Vec<Skill> {
    vec![
        Skill {
            id: NORMAL_ATTACK_SKILL_ID,
            name: "こうげき".to_string(),
            description: "そうびした　ぶきで\nこうげきする".to_string(),
            cost: None,
            target: TargetScope::SingleOpponent,
            effect: Effect::AttackMethod,
            message_format: format!("{FORMAT_ACTOR_NAME}のこうげき！"),
            effect_timing: EffectTiming::Main,
            message_timing: MessageTiming::Main,
        },
        Skill {
            id: GUARD_SKILL_ID,
            name: "ぼうぎょ".to_string(),
            description: "みをまもって\nダメージを\nけいげんする".to_string(),
            cost: None,
            target: TargetScope::Myself,
            effect: Effect::Condition {
                condition_id: GUARD_CONDITION_ID,
            },
            message_format: format!("{FORMAT_ACTOR_NAME}はみをまもっている！"),
            effect_timing: EffectTiming::Setup,
            message_timing: MessageTiming::Main,
        },
        Skill {
            id: FIRE_BOLT_SKILL_ID,
            name: "ファイアボルト".to_string(),
            description: "てき１たいに\nひのやをとばし\nこうげきする".to_string(),
            cost: Some(Cost::Mp(4)),
            target: TargetScope::SingleOpponent,
            effect: Effect::Damage {
                check: Check::SavingThrow,
                power: Power {
                    flat: 0,
                    dice: D6,
                    count: 2,
                },
                element: DamageKind::Fire,
            },
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            effect_timing: EffectTiming::Main,
            message_timing: MessageTiming::Main,
        },
        Skill {
            id: THUNDER_WAVE_SKILL_ID,
            name: "サンダーウェイブ".to_string(),
            description: "てきグループを\nしびれさせて\nこうげきする".to_string(),
            cost: Some(Cost::Mp(11)),
            target: TargetScope::OpponentGroup,
            effect: Effect::Damage {
                check: Check::SavingThrow,
                power: Power {
                    flat: 0,
                    dice: D6,
                    count: 2,
                },
                element: DamageKind::Lightning,
            },
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            effect_timing: EffectTiming::Main,
            message_timing: MessageTiming::Main,
        },
        Skill {
            id: CURE_WOUNDS_SKILL_ID,
            name: "キュアウーンズ".to_string(),
            description: "みかたひとりの\nきずを　すこし\nちりょうする".to_string(),
            cost: Some(Cost::Mp(8)),
            target: TargetScope::SingleAlly,
            effect: Effect::Heal {
                power: Power {
                    flat: 5,
                    dice: D6,
                    count: 1,
                },
            },
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            effect_timing: EffectTiming::Main,
            message_timing: MessageTiming::Main,
        },
        Skill {
            id: BLESSED_ARMOR_SKILL_ID,
            name: "ブレスドアーマー".to_string(),
            description: "みかたひとりの\nぼうぐを\nきょうかする".to_string(),
            cost: Some(Cost::Mp(4)),
            target: TargetScope::SingleAlly,
            effect: Effect::Condition {
                condition_id: BLESSED_ARMOR_CONDITION_ID,
            },
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            effect_timing: EffectTiming::Main,
            message_timing: MessageTiming::Main,
        },
        Skill {
            id: HOLY_WEAPON_SKILL_ID,
            name: "ホーリーウエポン".to_string(),
            description: "みかたすべての\nぶきを\nきょうかする".to_string(),
            cost: Some(Cost::Mp(9)),
            target: TargetScope::AllAllies,
            effect: Effect::Condition {
                condition_id: HOLY_WEAPON_CONDITION_ID,
            },
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            effect_timing: EffectTiming::Main,
            message_timing: MessageTiming::Main,
        },
    ]
}

#[derive(Copy, Clone, Hash, PartialOrd, Ord, Eq, PartialEq, Debug)]
pub(crate) struct SkillId(pub(super) u8);

/// アクションのターゲット種類
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum TargetScope {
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

impl TargetScope {
    pub(super) fn is_multiple_target(self) -> bool {
        match self {
            TargetScope::Myself | TargetScope::SingleAlly | TargetScope::SingleOpponent => false,
            TargetScope::AllAllies | TargetScope::OpponentGroup | TargetScope::OpponentAll => true,
        }
    }
}

/// 判定方法
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum Check {
    /// 命中判定
    AttackRoll,
    /// 抵抗判定
    SavingThrow,
}

/// 威力
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) struct Power {
    /// 固定値
    pub(super) flat: i32,
    /// ダイス種別
    pub(super) dice: Dice,
    /// ダイス回数
    pub(super) count: u32,
}

/// 攻撃手段（判定・威力・属性）
///
/// 味方は装備した武器から、敵は種族のデータから得る
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) struct AttackMethod {
    pub(super) check: Check,
    pub(super) power: Power,
    pub(super) element: DamageKind,
}

/// スキル効果
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Effect {
    /// 攻撃手段に依存した攻撃
    AttackMethod,
    /// スキル固定ダメージ攻撃
    Damage {
        check: Check,
        power: Power,
        element: DamageKind,
    },
    /// 回復
    Heal { power: Power },
    /// 状態異常
    Condition { condition_id: ConditionId },
}

/// 消費コスト
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum Cost {
    Mp(u32),
    Hp(u32),
}

/// 属性（フレーバー）
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum DamageKind {
    Slash,
    Strike,
    Pierce,
    Fire,
    Cold,
    Lightning,
}

/// エフェクトを表示するタイミング
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum EffectTiming {
    Setup,
    Main,
    Cleanup,
}

/// メッセージを表示するタイミング
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum MessageTiming {
    Setup,
    Main,
    Cleanup,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Skill {
    pub(crate) id: SkillId,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) cost: Option<Cost>,
    pub(crate) target: TargetScope,
    pub(super) effect: Effect,
    pub(super) message_format: String,
    pub(super) effect_timing: EffectTiming,
    pub(super) message_timing: MessageTiming,
}

impl Skill {
    pub(super) fn format_skill_message(&self, actor_name: &str) -> String {
        self.message_format
            .replace(FORMAT_ACTOR_NAME, actor_name)
            .replace(FORMAT_SKILL_NAME, self.name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 書式だけを指定したスキル（ほかの項目はこうげきと同じ）
    fn skill_with_format(message_format: String) -> Skill {
        Skill {
            id: SkillId(99),
            name: "テストのじゅもん".to_string(),
            description: String::new(),
            cost: None,
            target: TargetScope::SingleOpponent,
            effect: Effect::AttackMethod,
            message_format,
            effect_timing: EffectTiming::Main,
            message_timing: MessageTiming::Main,
        }
    }

    #[test]
    fn format_replaces_every_placeholder() {
        let skill = skill_with_format(format!(
            "{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"
        ));
        assert_eq!(
            skill.format_skill_message("けんじゃ"),
            "けんじゃはテストのじゅもんをとなえた！"
        );
    }

    #[test]
    fn format_keeps_text_without_placeholder() {
        // 置き換える印がない書式は、そのまま返る
        let skill = skill_with_format("しかしなにもおこらなかった！".to_string());
        assert_eq!(
            skill.format_skill_message("ゆうしゃ"),
            "しかしなにもおこらなかった！"
        );
    }

    #[test]
    fn multiple_target_scopes() {
        let cases = [
            (TargetScope::Myself, false),
            (TargetScope::SingleAlly, false),
            (TargetScope::SingleOpponent, false),
            (TargetScope::AllAllies, true),
            (TargetScope::OpponentGroup, true),
            (TargetScope::OpponentAll, true),
        ];
        for (scope, expected) in cases {
            assert_eq!(scope.is_multiple_target(), expected, "{scope:?}");
        }
    }

    #[test]
    fn format_replaces_same_placeholder_twice() {
        let skill = skill_with_format(format!("{FORMAT_ACTOR_NAME}！{FORMAT_ACTOR_NAME}！"));
        assert_eq!(
            skill.format_skill_message("ゆうしゃ"),
            "ゆうしゃ！ゆうしゃ！"
        );
    }
}
