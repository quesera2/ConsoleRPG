use super::status::{Status, Vitals};

/// フィールド（実装しない）のプレイヤーの状態
#[derive(Clone, Eq, PartialEq)]
pub(super) struct PartyData {
    pub(super) id: PartyMemberId,
    pub(super) name: String,
    pub(super) vitals: Vitals,
    pub(super) status: Status,
}

impl PartyData {
    pub(super) fn new(id: PartyMemberId, name: String, vitals: Vitals, status: Status) -> Self {
        Self {
            id,
            name,
            vitals,
            status,
        }
    }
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
