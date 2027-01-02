use crate::game::condition::ActiveCondition;
use crate::game::skill::{
    BLESSED_ARMOR_SKILL_ID, CURE_WOUNDS_SKILL_ID, FIRE_BOLT_SKILL_ID, HOLY_WEAPON_SKILL_ID,
    SkillId, THUNDER_WAVE_SKILL_ID,
};
use crate::game::status::{Pool, Status, Vitals};
use crate::game::weapon::{Weapon, long_sword, quarterstaff};
use std::collections::BTreeSet;

pub(crate) fn create_party_data() -> Vec<PartyData> {
    vec![
        PartyData {
            id: PartyMemberId(1),
            name: "ゆうしゃ".to_string(),
            vitals: Vitals {
                hp: Pool::full(30),
                mp: Pool::full(10),
            },
            status: Status {
                strength: 16,
                agility: 11,
                vitality: 12,
                intelligence: 8,
                dexterity: 14,
                wisdom: 9,
            },
            learned_spells: BTreeSet::from([CURE_WOUNDS_SKILL_ID]),
            weapon: long_sword(),
        },
        PartyData {
            id: PartyMemberId(2),
            name: "けんじゃ".to_string(),
            vitals: Vitals {
                hp: Pool::full(18),
                mp: Pool::full(22),
            },
            status: Status {
                strength: 8,
                agility: 16,
                vitality: 8,
                intelligence: 17,
                dexterity: 12,
                wisdom: 9,
            },
            learned_spells: BTreeSet::from([
                FIRE_BOLT_SKILL_ID,
                THUNDER_WAVE_SKILL_ID,
                CURE_WOUNDS_SKILL_ID,
                BLESSED_ARMOR_SKILL_ID,
                HOLY_WEAPON_SKILL_ID,
            ]),
            weapon: quarterstaff(),
        },
    ]
}

/// フィールド（実装しない）のプレイヤーの状態
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct PartyData {
    pub(super) id: PartyMemberId,
    pub(super) name: String,
    pub(super) vitals: Vitals,
    pub(super) status: Status,
    pub(super) learned_spells: BTreeSet<SkillId>,
    /// 装備している武器（装備の仕組みがないので暫定的にここで持つ）
    pub(super) weapon: Weapon,
}

#[derive(Copy, Clone, Hash, Eq, PartialEq, Debug)]
pub(crate) struct PartyMemberId(pub(super) u8);

/// 戦闘中メンバーの状態
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct PartyMember {
    pub(crate) id: PartyMemberId,
    pub(crate) vitals: Vitals,
    pub(super) status: Status,
    pub(super) is_dead: bool,
    pub(super) conditions: Vec<ActiveCondition>,
}

impl PartyMember {
    pub(super) fn new(player_data: &PartyData) -> Self {
        Self {
            id: player_data.id,
            vitals: player_data.vitals,
            status: player_data.status,
            is_dead: false,
            conditions: vec![],
        }
    }
}
