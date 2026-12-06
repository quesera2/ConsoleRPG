use std::time::Instant;

// TODO: どういう実装にするかまだ決めていない
pub(super) struct PlayerDisplayState {}

pub(super) struct EnemyDisplayState {
    from_hp: u32,
    displayed_hp: u32,
    last_hp_changed_at: Option<Instant>,
}

impl EnemyDisplayState {
    pub(super) fn new(hp: u32) -> Self {
        Self {
            from_hp: hp,
            displayed_hp: hp,
            last_hp_changed_at: None,
        }
    }
}
