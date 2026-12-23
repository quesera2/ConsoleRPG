use super::skill::{NORMAL_ATTACK_SKILL_ID, SkillId};
use super::status::{Pool, Status, Vitals};

pub(super) fn create_party_data() -> Vec<PartyData> {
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
                charisma: 9,
            },
            attack_skill_id: NORMAL_ATTACK_SKILL_ID,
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
                charisma: 9,
            },
            attack_skill_id: NORMAL_ATTACK_SKILL_ID,
        },
    ]
}

/// フィールド（実装しない）のプレイヤーの状態
#[derive(Clone, Eq, PartialEq)]
pub(super) struct PartyData {
    pub(super) id: PartyMemberId,
    pub(super) name: String,
    pub(super) vitals: Vitals,
    pub(super) status: Status,
    // 通常攻撃のスキルID、武器などから参照するべきだが暫定的にここで持つ
    pub(super) attack_skill_id: SkillId,
}

#[derive(Copy, Clone, Hash, Eq, PartialEq, Debug)]
pub(super) struct PartyMemberId(pub(super) u8);

/// 戦闘中メンバーの状態
#[derive(Clone, Eq, PartialEq)]
pub(super) struct PartyMember {
    pub(super) id: PartyMemberId,
    pub(super) vitals: Vitals,
    pub(super) status: Status,
    pub(super) is_dead: bool,
}

impl PartyMember {
    pub(super) fn new(player_data: &PartyData) -> Self {
        Self {
            id: player_data.id,
            vitals: player_data.vitals,
            status: player_data.status,
            is_dead: false,
        }
    }
}
