use super::status::{Status, Vitals};

/// フィールド（実装しない）のプレイヤーの状態
#[derive(Clone, Eq, PartialEq)]
pub(super) struct PlayerData {
    pub(super) name: String,
    pub(super) vitals: Vitals,
    pub(super) status: Status,
}

impl PlayerData {
    pub(super) fn new(name: String, vitals: Vitals, status: Status) -> Self {
        Self {
            name,
            vitals,
            status,
        }
    }
}

/// 戦闘中のプレイヤーの状態
#[derive(Clone, Eq, PartialEq)]
pub(super) struct Player {
    pub(super) vitals: Vitals,
    pub(super) status: Status,
    pub(super) data: PlayerData,
    pub(super) is_dead: bool,
}

impl Player {
    pub(super) fn new(player_data: PlayerData) -> Self {
        Self {
            vitals: player_data.vitals,
            status: player_data.status,
            data: player_data,
            is_dead: false,
        }
    }
}
