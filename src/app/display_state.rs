use std::time::Instant;

// TODO: どういう実装にするかまだ決めていない
pub(super) struct PlayerDisplayState {}

pub(super) struct EnemyDisplayState {
    from_hp: u32,
    pub(super) displayed_hp: u32,
    last_hp_changed_at: Option<Instant>,
    dead_at: Option<Instant>,
}

impl EnemyDisplayState {
    pub(super) fn new(hp: u32) -> Self {
        Self {
            from_hp: hp,
            displayed_hp: hp,
            last_hp_changed_at: None,
            dead_at: None,
        }
    }

    pub(super) fn record_hp_change(&mut self, changed_at: Instant) {
        self.from_hp = self.displayed_hp;
        self.last_hp_changed_at = Some(changed_at);
    }

    pub(super) fn record_dead(&mut self, after_dead: bool, changed_at: Instant) {
        if after_dead {
            self.dead_at = Some(changed_at);
        } else {
            // 敵が復活した場合は死亡時間をリセットする
            self.dead_at = None;
        }
    }
}
