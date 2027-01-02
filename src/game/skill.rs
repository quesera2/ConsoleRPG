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
            setup: None,
            main: Some(SkillActivation {
                effects: vec![SkillEffect {
                    trigger: EffectTrigger::Always,
                    check: Some(Check::AttackRoll),
                    kind: EffectKind::Damage {
                        attack_type: AttackType::Weapon,
                        base_damage: BaseDamage::Weapon { extra_dice: 0 },
                        extra: vec![],
                    },
                }],
                message_format: Some(format!("{FORMAT_ACTOR_NAME}のこうげき！")),
            }),
        },
        Skill {
            id: GUARD_SKILL_ID,
            name: "ぼうぎょ".to_string(),
            description: "みをまもって\nダメージを\nけいげんする".to_string(),
            cost: None,
            target: TargetScope::Myself,
            setup: Some(SkillActivation {
                message_format: None,
                effects: vec![SkillEffect {
                    trigger: EffectTrigger::Always,
                    check: None,
                    kind: EffectKind::Condition {
                        condition_id: GUARD_CONDITION_ID,
                    },
                }],
            }),
            main: Some(SkillActivation {
                message_format: Some(format!("{FORMAT_ACTOR_NAME}はみをまもっている！")),
                effects: vec![],
            }),
        },
        Skill {
            id: FIRE_BOLT_SKILL_ID,
            name: "ファイアボルト".to_string(),
            description: "てき１たいに\nひのやをとばし\nこうげきする".to_string(),
            cost: Some(Cost::Mp(4)),
            target: TargetScope::SingleOpponent,
            setup: None,
            main: Some(SkillActivation {
                effects: vec![SkillEffect {
                    trigger: EffectTrigger::Always,
                    check: Some(Check::SavingThrow {
                        on_resist: ResistEffect::Halve,
                    }),
                    kind: EffectKind::Damage {
                        attack_type: AttackType::Magic,
                        base_damage: BaseDamage::Fixed {
                            power: Power {
                                flat: 0,
                                dice: D6,
                                count: 2,
                                element: Some(DamageKind::Fire),
                            },
                        },
                        extra: vec![],
                    },
                }],
                message_format: Some(format!(
                    "{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"
                )),
            }),
        },
        Skill {
            id: THUNDER_WAVE_SKILL_ID,
            name: "サンダーウェイブ".to_string(),
            description: "てきグループを\nしびれさせて\nこうげきする".to_string(),
            cost: Some(Cost::Mp(11)),
            target: TargetScope::OpponentGroup,
            setup: None,
            main: Some(SkillActivation {
                effects: vec![SkillEffect {
                    trigger: EffectTrigger::Always,
                    check: Some(Check::SavingThrow {
                        on_resist: ResistEffect::Halve,
                    }),
                    kind: EffectKind::Damage {
                        attack_type: AttackType::Magic,
                        base_damage: BaseDamage::Fixed {
                            power: Power {
                                flat: 0,
                                dice: D6,
                                count: 2,
                                element: Some(DamageKind::Lightning),
                            },
                        },
                        extra: vec![],
                    },
                }],
                message_format: Some(format!(
                    "{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"
                )),
            }),
        },
        Skill {
            id: CURE_WOUNDS_SKILL_ID,
            name: "キュアウーンズ".to_string(),
            description: "みかたひとりの\nきずを　すこし\nちりょうする".to_string(),
            cost: Some(Cost::Mp(8)),
            target: TargetScope::SingleAlly,
            setup: None,
            main: Some(SkillActivation {
                effects: vec![SkillEffect {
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
                message_format: Some(format!(
                    "{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"
                )),
            }),
        },
        Skill {
            id: BLESSED_ARMOR_SKILL_ID,
            name: "ブレスドアーマー".to_string(),
            description: "みかたひとりの\nぼうぐを\nきょうかする".to_string(),
            cost: Some(Cost::Mp(4)),
            target: TargetScope::SingleAlly,
            setup: None,
            main: Some(SkillActivation {
                effects: vec![SkillEffect {
                    trigger: EffectTrigger::Always,
                    check: None,
                    kind: EffectKind::Condition {
                        condition_id: BLESSED_ARMOR_CONDITION_ID,
                    },
                }],
                message_format: Some(format!(
                    "{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"
                )),
            }),
        },
        Skill {
            id: HOLY_WEAPON_SKILL_ID,
            name: "ホーリーウエポン".to_string(),
            description: "みかたすべての\nぶきを\nきょうかする".to_string(),
            cost: Some(Cost::Mp(9)),
            target: TargetScope::AllAllies,
            setup: None,
            main: Some(SkillActivation {
                effects: vec![SkillEffect {
                    trigger: EffectTrigger::Always,
                    check: None,
                    kind: EffectKind::Condition {
                        condition_id: HOLY_WEAPON_CONDITION_ID,
                    },
                }],
                message_format: Some(format!(
                    "{FORMAT_ACTOR_NAME}は{FORMAT_SKILL_NAME}をとなえた！"
                )),
            }),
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

/// スキルが発動する条件
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum EffectTrigger {
    /// 常に発動
    Always,
    /// 最初の効果が有効な場合に発動
    OnFirstSuccess,
}

#[derive(Clone, Eq, PartialEq, Debug)]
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
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum EffectKind {
    /// スキル固定ダメージ攻撃
    Damage {
        /// 攻撃種別
        attack_type: AttackType,
        /// 基礎ダメージ
        base_damage: BaseDamage,
        /// 追加ダメージ
        extra: Vec<Power>,
    },
    /// 回復
    Heal { power: Power },
    /// 状態異常
    Condition { condition_id: ConditionId },
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum BaseDamage {
    /// 武器攻撃力を参照、追加でダイスを振る場合は `extra_dice` に足す
    Weapon { extra_dice: u32 },
    /// 固定ダメージ
    Fixed { power: Power },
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

/// スキルがプロセスごとに行う効果
///
/// スキルのコストはメッセージを表示するときに支払うため、
/// [`Self::message_format`] はひとつのスキルにつき1つだけ記述すること
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct SkillActivation {
    /// 行動宣言で表示するメッセージ、`None` の場合は何も表示しない
    pub(super) message_format: Option<String>,
    /// 発動する効果（空の場合は何もしない）
    pub(super) effects: Vec<SkillEffect>,
}

impl SkillActivation {
    pub(super) fn format_message(&self, skill_name: &str, actor_name: &str) -> Option<String> {
        self.message_format.as_deref().map(|format| {
            format
                .replace(FORMAT_ACTOR_NAME, actor_name)
                .replace(FORMAT_SKILL_NAME, skill_name)
        })
    }
}

/// スキル定義
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Skill {
    pub(crate) id: SkillId,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) cost: Option<Cost>,
    pub(crate) target: TargetScope,
    /// セットアッププロセスで実行する効果
    pub(super) setup: Option<SkillActivation>,
    /// メインプロセスで実行する効果
    pub(super) main: Option<SkillActivation>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 「テストのじゅもん」という名前のスキルで、`message_format` に名前を入れた結果
    fn format_message(message_format: &str, actor_name: &str) -> String {
        let activation = SkillActivation {
            message_format: Some(message_format.to_string()),
            effects: vec![],
        };
        activation
            .format_message("テストのじゅもん", actor_name)
            .expect("書式を指定している")
    }

    #[test]
    fn format_replaces_every_placeholder() {
        assert_eq!(
            format_message("{actor_name}は{skill_name}をとなえた！", "けんじゃ"),
            "けんじゃはテストのじゅもんをとなえた！"
        );
    }

    #[test]
    fn format_keeps_text_without_placeholder() {
        // 置き換える印がない書式は、そのまま返る
        assert_eq!(
            format_message("しかしなにもおこらなかった！", "ゆうしゃ"),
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
        assert_eq!(
            format_message("{actor_name}！{actor_name}！", "ゆうしゃ"),
            "ゆうしゃ！ゆうしゃ！"
        );
    }
}
