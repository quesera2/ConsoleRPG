//! テスト専用のマスターデータ
//!
//! 本番のマスター（`create_party_data` など）の数値や名前を調整してもテストが壊れないように、テストではこちらを使う。
//! 本番に存在しない呪文や状態異常も、仕組みを確かめるために自由に作ってよい。
use crate::game::condition::{Condition, ConditionId, ConditionModifier};
use crate::game::dice::D6;
use crate::game::enemies::{Enemy, EnemyGroup, EnemyGroupId, EnemyId, EnemyType};
use crate::game::party::{PartyData, PartyMemberId};
use crate::game::skill::{
    AttackType, BaseDamage, Check, Cost, DamageKind, EffectKind, EffectTrigger, GUARD_SKILL_ID,
    NORMAL_ATTACK_SKILL_ID, Power, ResistEffect, Skill, SkillActivation, SkillEffect, SkillId,
    TargetScope,
};
use crate::game::status::{Pool, Status, Vitals};
use crate::game::weapon::Weapon;
use crate::game::world::World;
use std::collections::BTreeSet;
use std::ops::Range;

// --- 味方 ---

/// テスト戦士（先頭のメンバー、覚えている呪文は回復だけ）
pub(crate) const TEST_FIGHTER_ID: PartyMemberId = PartyMemberId(1);
/// テスト魔法使い（2人目のメンバー、テスト用の呪文をすべて覚えている）
pub(crate) const TEST_MAGE_ID: PartyMemberId = PartyMemberId(2);

fn test_weapon() -> Weapon {
    Weapon {
        name: "テスト武器",
        powers: vec![Power {
            flat: 0,
            dice: D6,
            count: 1,
            element: Some(DamageKind::Slash),
        }],
    }
}

/// 修正値がすべて 0 になる能力値。特徴を付けたい能力だけを上書きして使う
const AVERAGE_STATUS: Status = Status {
    strength: 10,
    agility: 10,
    vitality: 10,
    intelligence: 10,
    dexterity: 10,
    wisdom: 10,
};

fn test_party_data() -> Vec<PartyData> {
    vec![
        PartyData {
            id: TEST_FIGHTER_ID,
            name: "テスト戦士".to_string(),
            vitals: Vitals {
                hp: Pool::full(100),
                mp: Pool::full(20),
            },
            status: Status {
                strength: 16,
                ..AVERAGE_STATUS
            },
            learned_spells: BTreeSet::from([TEST_HEAL_SPELL_ID]),
            weapon: test_weapon(),
        },
        PartyData {
            id: TEST_MAGE_ID,
            name: "テスト魔法使い".to_string(),
            vitals: Vitals {
                hp: Pool::full(50),
                mp: Pool::full(50),
            },
            // INT の修正値が +5 なので、テスト敵（抵抗値 6）には 2d6 が最小の 2 でも必ず効く
            status: Status {
                intelligence: 20,
                ..AVERAGE_STATUS
            },
            learned_spells: BTreeSet::from([
                TEST_ATTACK_SPELL_ID,
                TEST_GROUP_ATTACK_SPELL_ID,
                TEST_HEAL_SPELL_ID,
                TEST_REDUCTION_SPELL_ID,
                TEST_WEAPON_BOOST_SPELL_ID,
                TEST_MAGIC_BOOST_SPELL_ID,
            ]),
            weapon: test_weapon(),
        },
    ]
}

// --- スキル ---
// こうげきとぼうぎょは、本番のコードが ID を直接指定するので、本番と同じ ID で登録する

/// 敵ひとりへの攻撃呪文（2d6、MP 5）
pub(crate) const TEST_ATTACK_SPELL_ID: SkillId = SkillId(101);
/// 敵グループへの攻撃呪文（2d6、MP 10）
pub(crate) const TEST_GROUP_ATTACK_SPELL_ID: SkillId = SkillId(102);
/// 味方ひとりの回復呪文（5 + 1d6、MP 5）
pub(crate) const TEST_HEAL_SPELL_ID: SkillId = SkillId(103);
/// 味方ひとりに [`TEST_REDUCTION_CONDITION_ID`] をかける呪文（MP 5）
pub(crate) const TEST_REDUCTION_SPELL_ID: SkillId = SkillId(104);
/// 味方全体に [`TEST_WEAPON_BOOST_CONDITION_ID`] をかける呪文（MP 5）
pub(crate) const TEST_WEAPON_BOOST_SPELL_ID: SkillId = SkillId(105);
/// 味方ひとりに [`TEST_MAGIC_BOOST_CONDITION_ID`] をかける呪文（MP 5）
pub(crate) const TEST_MAGIC_BOOST_SPELL_ID: SkillId = SkillId(106);
/// 回復してから [`TEST_REDUCTION_CONDITION_ID`] をかける、効果が2つの呪文（MP 5）
pub(crate) const TEST_HEAL_AND_REDUCTION_SPELL_ID: SkillId = SkillId(107);
/// 武器で攻撃し、当たったら抵抗判定（抵抗：消滅）をして [`TEST_REDUCTION_CONDITION_ID`] をかける技（MP 5）
pub(crate) const TEST_ATTACK_AND_CONDITION_SKILL_ID: SkillId = SkillId(108);
/// 敵ひとりに [`TEST_REDUCTION_CONDITION_ID`] をかける呪文（抵抗：短縮 2ターン、MP 5）
pub(crate) const TEST_SHORTEN_SPELL_ID: SkillId = SkillId(109);
/// ターンの最初に味方ひとりを回復し、自分の番は回ってこない呪文（5 + 1d6、MP 5）
pub(crate) const TEST_QUICK_HEAL_SPELL_ID: SkillId = SkillId(110);
/// ターンの最初に宣言なしで [`TEST_REDUCTION_CONDITION_ID`] をかけ、自分の番に回復する技（MP 5）
pub(crate) const TEST_TWO_ACTIVATIONS_SKILL_ID: SkillId = SkillId(111);
/// ターンの最初に敵ひとりを攻撃し、自分の番は回ってこない呪文（2d6、MP 5）
pub(crate) const TEST_PREEMPTIVE_SPELL_ID: SkillId = SkillId(112);
/// 武器の攻撃に炎 10 を足す技（MP 5）
pub(crate) const TEST_FLAME_SLASH_SKILL_ID: SkillId = SkillId(113);
/// 武器のダイスを 2 個増やして攻撃する技（MP 5）
pub(crate) const TEST_POWER_SLASH_SKILL_ID: SkillId = SkillId(114);

fn test_skills() -> Vec<Skill> {
    let attack_spell_effect = always(
        Some(Check::SavingThrow {
            on_resist: ResistEffect::Halve,
        }),
        EffectKind::Damage {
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
    );
    let weapon_effect = |extra_dice: u32, extra: Vec<Power>| {
        always(
            Some(Check::AttackRoll),
            EffectKind::Damage {
                attack_type: AttackType::Weapon,
                base_damage: BaseDamage::Weapon { extra_dice },
                extra,
            },
        )
    };
    let heal_effect = always(
        None,
        EffectKind::Heal {
            power: Power {
                flat: 5,
                dice: D6,
                count: 1,
                element: None,
            },
        },
    );
    let condition_effect =
        |condition_id: ConditionId| always(None, EffectKind::Condition { condition_id });
    vec![
        Skill {
            id: NORMAL_ATTACK_SKILL_ID,
            name: "テストこうげき".to_string(),
            description: String::new(),
            cost: None,
            target: TargetScope::SingleOpponent,
            setup: None,
            main: Some(SkillActivation {
                message_format: Some("{actor_name}のテストこうげき！".to_string()),
                effects: vec![weapon_effect(0, vec![])],
            }),
        },
        Skill {
            id: GUARD_SKILL_ID,
            name: "テストぼうぎょ".to_string(),
            description: String::new(),
            cost: None,
            target: TargetScope::Myself,
            setup: Some(SkillActivation {
                message_format: None,
                effects: vec![condition_effect(TEST_GUARD_CONDITION_ID)],
            }),
            main: Some(SkillActivation {
                message_format: Some("{actor_name}はテストぼうぎょをした！".to_string()),
                effects: vec![],
            }),
        },
        Skill {
            id: TEST_QUICK_HEAL_SPELL_ID,
            name: "テスト即時回復".to_string(),
            description: String::new(),
            cost: Some(Cost::Mp(5)),
            target: TargetScope::SingleAlly,
            setup: Some(SkillActivation {
                message_format: Some("{actor_name}は{skill_name}をとなえた！".to_string()),
                effects: vec![heal_effect.clone()],
            }),
            main: None,
        },
        Skill {
            id: TEST_PREEMPTIVE_SPELL_ID,
            name: "テスト先制攻撃".to_string(),
            description: String::new(),
            cost: Some(Cost::Mp(5)),
            target: TargetScope::SingleOpponent,
            setup: Some(SkillActivation {
                message_format: Some("{actor_name}は{skill_name}をとなえた！".to_string()),
                effects: vec![attack_spell_effect.clone()],
            }),
            main: None,
        },
        Skill {
            id: TEST_TWO_ACTIVATIONS_SKILL_ID,
            name: "テスト二段階".to_string(),
            description: String::new(),
            cost: Some(Cost::Mp(5)),
            target: TargetScope::SingleAlly,
            setup: Some(SkillActivation {
                message_format: None,
                effects: vec![condition_effect(TEST_REDUCTION_CONDITION_ID)],
            }),
            main: Some(SkillActivation {
                message_format: Some("{actor_name}の{skill_name}！".to_string()),
                effects: vec![heal_effect.clone()],
            }),
        },
        test_spell(
            TEST_ATTACK_SPELL_ID,
            "テスト単体攻撃",
            5,
            TargetScope::SingleOpponent,
            vec![attack_spell_effect.clone()],
        ),
        test_spell(
            TEST_GROUP_ATTACK_SPELL_ID,
            "テストグループ攻撃",
            10,
            TargetScope::OpponentGroup,
            vec![attack_spell_effect.clone()],
        ),
        test_spell(
            TEST_HEAL_SPELL_ID,
            "テスト回復",
            5,
            TargetScope::SingleAlly,
            vec![heal_effect.clone()],
        ),
        test_spell(
            TEST_REDUCTION_SPELL_ID,
            "テスト軽減",
            5,
            TargetScope::SingleAlly,
            vec![condition_effect(TEST_REDUCTION_CONDITION_ID)],
        ),
        test_spell(
            TEST_WEAPON_BOOST_SPELL_ID,
            "テスト武器強化",
            5,
            TargetScope::AllAllies,
            vec![condition_effect(TEST_WEAPON_BOOST_CONDITION_ID)],
        ),
        test_spell(
            TEST_MAGIC_BOOST_SPELL_ID,
            "テスト呪文強化",
            5,
            TargetScope::SingleAlly,
            vec![condition_effect(TEST_MAGIC_BOOST_CONDITION_ID)],
        ),
        test_spell(
            TEST_HEAL_AND_REDUCTION_SPELL_ID,
            "テスト回復と軽減",
            5,
            TargetScope::SingleAlly,
            vec![
                heal_effect.clone(),
                condition_effect(TEST_REDUCTION_CONDITION_ID),
            ],
        ),
        test_spell(
            TEST_ATTACK_AND_CONDITION_SKILL_ID,
            "テスト追加効果",
            5,
            TargetScope::SingleOpponent,
            vec![
                weapon_effect(0, vec![]),
                SkillEffect {
                    trigger: EffectTrigger::OnFirstSuccess,
                    check: Some(Check::SavingThrow {
                        on_resist: ResistEffect::Negate,
                    }),
                    kind: EffectKind::Condition {
                        condition_id: TEST_REDUCTION_CONDITION_ID,
                    },
                },
            ],
        ),
        test_spell(
            TEST_SHORTEN_SPELL_ID,
            "テスト短縮",
            5,
            TargetScope::SingleOpponent,
            vec![always(
                Some(Check::SavingThrow {
                    on_resist: ResistEffect::Shorten(2),
                }),
                EffectKind::Condition {
                    condition_id: TEST_REDUCTION_CONDITION_ID,
                },
            )],
        ),
        // 固定値だけにして、同じシードで比べたときの差をちょうど 10 にする
        test_spell(
            TEST_FLAME_SLASH_SKILL_ID,
            "テスト火炎斬り",
            5,
            TargetScope::SingleOpponent,
            vec![weapon_effect(
                0,
                vec![Power {
                    flat: 10,
                    dice: D6,
                    count: 0,
                    element: Some(DamageKind::Fire),
                }],
            )],
        ),
        test_spell(
            TEST_POWER_SLASH_SKILL_ID,
            "テスト強打",
            5,
            TargetScope::SingleOpponent,
            vec![weapon_effect(2, vec![])],
        ),
    ]
}

/// ほかの効果の結果に関係なく、必ず判定する効果
fn always(check: Option<Check>, kind: EffectKind) -> SkillEffect {
    SkillEffect {
        trigger: EffectTrigger::Always,
        check,
        kind,
    }
}

/// MP を使い、メインプロセスで唱える呪文
fn test_spell(
    id: SkillId,
    name: &str,
    mp: u32,
    target: TargetScope,
    effects: Vec<SkillEffect>,
) -> Skill {
    Skill {
        id,
        name: name.to_string(),
        description: String::new(),
        cost: Some(Cost::Mp(mp)),
        target,
        setup: None,
        main: Some(SkillActivation {
            message_format: Some("{actor_name}は{skill_name}をとなえた！".to_string()),
            effects,
        }),
    }
}

// --- 状態異常 ---

/// 防御（1ターン、かかったとき・切れたときのメッセージなし）
pub(crate) const TEST_GUARD_CONDITION_ID: ConditionId = ConditionId(101);
/// 受けるダメージ -2（3ターン）
pub(crate) const TEST_REDUCTION_CONDITION_ID: ConditionId = ConditionId(102);
/// 武器のダメージ + 2d6（3ターン）
pub(crate) const TEST_WEAPON_BOOST_CONDITION_ID: ConditionId = ConditionId(103);
/// 呪文のダメージ + 10（3ターン）
pub(crate) const TEST_MAGIC_BOOST_CONDITION_ID: ConditionId = ConditionId(104);

pub(crate) fn test_conditions() -> Vec<Condition> {
    vec![
        Condition {
            id: TEST_GUARD_CONDITION_ID,
            name: "テストぼうぎょ".to_string(),
            added_message_format: None,
            reapplied_message_format: None,
            expired_message_format: None,
            modifiers: vec![ConditionModifier::Guard],
            duration: 1,
        },
        test_buff(
            TEST_REDUCTION_CONDITION_ID,
            "テスト軽減",
            ConditionModifier::DamageReduction {
                attack_type: AttackType::All,
                power: Power {
                    flat: 2,
                    dice: D6,
                    count: 0,
                    element: None,
                },
            },
        ),
        test_buff(
            TEST_WEAPON_BOOST_CONDITION_ID,
            "テスト武器強化",
            ConditionModifier::ExtraDamage {
                attack_type: AttackType::Weapon,
                power: Power {
                    flat: 0,
                    dice: D6,
                    count: 2,
                    element: Some(DamageKind::Holy),
                },
            },
        ),
        // 固定値だけにして、同じシードで比べたときの差をちょうど 10 にする
        test_buff(
            TEST_MAGIC_BOOST_CONDITION_ID,
            "テスト呪文強化",
            ConditionModifier::ExtraDamage {
                attack_type: AttackType::Magic,
                power: Power {
                    flat: 10,
                    dice: D6,
                    count: 0,
                    element: Some(DamageKind::Holy),
                },
            },
        ),
    ]
}

/// 3ターン続き、かかったとき・延びたとき・切れたときにメッセージが出る状態異常
fn test_buff(id: ConditionId, name: &str, modifier: ConditionModifier) -> Condition {
    Condition {
        id,
        name: name.to_string(),
        added_message_format: Some("{actor_name}に{condition_name}がかかった！".to_string()),
        reapplied_message_format: Some("{actor_name}の{condition_name}がのびた！".to_string()),
        expired_message_format: Some("{actor_name}の{condition_name}がきれた！".to_string()),
        modifiers: vec![modifier],
        duration: 3,
    }
}

// --- 敵 ---
// 種族のデータ（`EnemyType::TestDummy`）は、`EnemyType::data` から引けるように enemies.rs に置いている

/// テスト敵のグループを1つ作る
pub(crate) fn test_enemy_group(group_id: u8, enemy_ids: Range<u8>) -> EnemyGroup {
    EnemyGroup {
        id: EnemyGroupId(group_id),
        enemies: enemy_ids
            .map(|id| Enemy::new(EnemyId(id), EnemyType::TestDummy, Some(id)))
            .collect(),
    }
}

// --- World ---

/// テスト敵3体のグループが1つの World（グループ ID 0、敵の ID は 0〜2）
pub(crate) fn test_world() -> World {
    test_world_with(vec![test_enemy_group(0, 0..3)])
}

/// テスト敵3体のグループが2つの World（グループ ID 0・1、敵の ID は 0〜2 と 10〜12）
pub(crate) fn test_world_with_two_groups() -> World {
    test_world_with(vec![test_enemy_group(0, 0..3), test_enemy_group(1, 10..13)])
}

/// 出現する敵のグループを指定した World
pub(crate) fn test_world_with(enemy_groups: Vec<EnemyGroup>) -> World {
    World::new(
        test_party_data(),
        test_skills(),
        test_conditions(),
        enemy_groups,
    )
}
