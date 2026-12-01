use super::status::{Pool, Vitals};

#[derive(Clone, Eq, PartialEq)]
pub(super) struct Player {
    pub(super) name: String,
    pub(super) vitals: Vitals,
    pub(super) is_dead: bool,
}

impl Player {
    pub(super) fn new(name: String, hp: u32, mp: u32) -> Self {
        Self {
            name,
            vitals: Vitals {
                hp: Pool::full(hp),
                mp: Pool::full(mp),
            },
            is_dead: false,
        }
    }
}
