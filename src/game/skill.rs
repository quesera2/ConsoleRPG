use crate::game::condition::{
    BLESSED_ARMOR_CONDITION_ID, ConditionId, GUARD_CONDITION_ID, HOLY_WEAPON_CONDITION_ID,
};
use crate::game::dice::{D6, Dice};
use crate::game::skill::Check::AttackRoll;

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
            main_effects: vec![SkillEffect {
                trigger: EffectTrigger::Always,
                check: Some(AttackRoll),
                kind: EffectKind::AttackMethod,
            }],
            message_format: format!("{FORMAT_ACTOR_NAME}のこうげき！"),
            action_timing: ActionTiming::Main,
        },
        Skill {
            id: GUARD_SKILL_ID,
            name: "ぼうぎょ".to_string(),
            description: "みをまもって\nダメージを\nけいげんする".to_string(),
            cost: None,
            target: TargetScope::Myself,
            main_effects: vec![SkillEffect {
                trigger: EffectTrigger::Always,
                check: None,
                kind: EffectKind::Condition {
                    condition_id: GUARD_CONDITION_ID,
                },
            }],
            message_format: format!("{FORMAT_ACTOR_NAME}はみをまもっている！"),
            action_timing: ActionTiming::Setup,
        },
        Skill {
            id: FIRE_BOLT_SKILL_ID,
            name: "ファイアボルト".to_string(),
            description: "てき１たいに\nひのやをとばし\nこうげきする".to_string(),
            cost: Some(Cost::Mp(4)),
            target: TargetScope::SingleOpponent,
            main_effects: vec![SkillEffect {
                trigger: EffectTrigger::Always,
                check: Some(Check::SavingThrow {
                    on_resist: ResistEffect::Halve,
                }),
                kind: EffectKind::Damage {
                    attack_type: AttackType::Magic,
                    power: Power {
                        flat: 0,
                        dice: D6,
                        count: 2,
                        element: Some(DamageKind::Fire),
                    },
                },
            }],
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            action_timing: ActionTiming::Main,
        },
        Skill {
            id: THUNDER_WAVE_SKILL_ID,
            name: "サンダーウェイブ".to_string(),
            description: "てきグループを\nしびれさせて\nこうげきする".to_string(),
            cost: Some(Cost::Mp(11)),
            target: TargetScope::OpponentGroup,
            main_effects: vec![SkillEffect {
                trigger: EffectTrigger::Always,
                check: Some(Check::SavingThrow {
                    on_resist: ResistEffect::Halve,
                }),
                kind: EffectKind::Damage {
                    attack_type: AttackType::Magic,
                    power: Power {
                        flat: 0,
                        dice: D6,
                        count: 2,
                        element: Some(DamageKind::Lightning),
                    },
                },
            }],
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            action_timing: ActionTiming::Main,
        },
        Skill {
            id: CURE_WOUNDS_SKILL_ID,
            name: "キュアウーンズ".to_string(),
            description: "みかたひとりの\nきずを　すこし\nちりょうする".to_string(),
            cost: Some(Cost::Mp(8)),
            target: TargetScope::SingleAlly,
            main_effects: vec![SkillEffect {
                trigger: EffectTrigger::Always,
                check: None,
                kind: EffectKind::Heal {
                    power: Power {
                        flat: 5,
                        dice: D6,
                        count: 1,
                        element: Some(DamageKind::Holy),
                    },
                },
            }],
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            action_timing: ActionTiming::Main,
        },
        Skill {
            id: BLESSED_ARMOR_SKILL_ID,
            name: "ブレスドアーマー".to_string(),
            description: "みかたひとりの\nぼうぐを\nきょうかする".to_string(),
            cost: Some(Cost::Mp(4)),
            target: TargetScope::SingleAlly,
            main_effects: vec![SkillEffect {
                trigger: EffectTrigger::Always,
                check: None,
                kind: EffectKind::Condition {
                    condition_id: BLESSED_ARMOR_CONDITION_ID,
                },
            }],
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            action_timing: ActionTiming::Main,
        },
        Skill {
            id: HOLY_WEAPON_SKILL_ID,
            name: "ホーリーウエポン".to_string(),
            description: "みかたすべての\nぶきを\nきょうかする".to_string(),
            cost: Some(Cost::Mp(9)),
            target: TargetScope::AllAllies,
            main_effects: vec![SkillEffect {
                trigger: EffectTrigger::Always,
                check: None,
                kind: EffectKind::Condition {
                    condition_id: HOLY_WEAPON_CONDITION_ID,
                },
            }],
            message_format: format!("{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"),
            action_timing: ActionTiming::Main,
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
    SavingThrow { on_resist: ResistEffect },
}

/// 抵抗時の効果
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum ResistEffect {
    /// 抵抗：半減（ダメージが半分になる）
    Halve,
    /// 抵抗：短縮（効果ターン数が減る）
    Shorten(u32),
    /// 抵抗：消滅（何も起きない）
    Negate,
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
    /// 属性
    pub(super) element: Option<DamageKind>,
}

/// 攻撃手段
///
/// 味方は装備した武器から、敵は種族のデータから得る
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) struct AttackMethod {
    pub(super) power: Power,
}

/// スキルが発動する条件
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum EffectTrigger {
    /// 常に発動
    Always,
    /// 最初の効果が有効な場合に発動
    OnFirstSuccess,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) struct SkillEffect {
    /// 発動条件
    pub(super) trigger: EffectTrigger,
    /// 判定方法、None の場合は必中
    pub(super) check: Option<Check>,
    /// スキル効果
    pub(super) kind: EffectKind,
}

/// 攻撃種別
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum AttackType {
    /// 武器
    Weapon,
    /// 魔法
    Magic,
    /// すべて
    All,
}

/// スキル効果の種別
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum EffectKind {
    /// 攻撃手段に依存した攻撃
    AttackMethod,
    /// スキル固定ダメージ攻撃
    Damage {
        attack_type: AttackType,
        power: Power,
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

/// 属性
#[derive(Copy, Clone, Hash, Eq, PartialEq, Debug)]
pub(super) enum DamageKind {
    Slash,
    Strike,
    Pierce,
    Fire,
    Cold,
    Lightning,
    Holy,
}

/// スキル実行タイミング
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum ActionTiming {
    /// セットアッププロセス
    Setup,
    /// メインプロセス
    Main,
    /// クリンナッププロセス
    Cleanup,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Skill {
    pub(crate) id: SkillId,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) cost: Option<Cost>,
    pub(crate) target: TargetScope,
    pub(super) main_effects: Vec<SkillEffect>,
    pub(super) message_format: String,
    pub(super) action_timing: ActionTiming,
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

    /// 書式だけを指定したスキル
    fn skill_with_format(message_format: String) -> Skill {
        Skill {
            id: SkillId(99),
            name: "テストのじゅもん".to_string(),
            description: String::new(),
            cost: None,
            target: TargetScope::SingleOpponent,
            main_effects: vec![],
            message_format,
            action_timing: ActionTiming::Main,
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
