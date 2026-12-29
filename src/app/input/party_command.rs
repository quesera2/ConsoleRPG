use super::{GameInput, MemberCommandInput, MenuEvent};
use crate::app::BattlePhase;
use crate::app::timer::BlinkTimer;

/// パーティー全体のコマンド選択（たたかう・にげる）
pub(crate) struct PartyCommandSelect {
    pub(crate) blink_timer: BlinkTimer,
    pub(crate) cursor_position: usize,
}

impl PartyCommandSelect {
    /// カーソルを先頭に置いて始める
    pub(crate) fn new() -> Self {
        Self {
            blink_timer: BlinkTimer::start(),
            cursor_position: 0,
        }
    }

    /// カーソル位置を更新する
    fn update_cursor_position(&mut self, new_cursor_position: usize) {
        self.cursor_position = new_cursor_position;
        self.blink_timer = BlinkTimer::start();
    }

    pub(crate) fn handle_input(&mut self, input: GameInput) -> Option<BattlePhase> {
        match MenuEvent::from_game_input(&PartyCommand::ALL, self.cursor_position, 1, input)? {
            MenuEvent::Confirm => {
                let current_command = PartyCommand::ALL.get(self.cursor_position)?;
                match current_command {
                    PartyCommand::Fight => {
                        return Some(BattlePhase::MemberCommandInput(MemberCommandInput::new()));
                    }
                    PartyCommand::Flee => {}
                }
            }
            MenuEvent::Cancel => {}
            MenuEvent::UpdateCursorPosition(new_cursor_position) => {
                self.update_cursor_position(new_cursor_position);
            }
        }
        None
    }
}

pub(crate) enum PartyCommand {
    Fight,
    Flee,
}

impl PartyCommand {
    pub(crate) const ALL: [PartyCommand; 2] = [PartyCommand::Fight, PartyCommand::Flee];

    pub(crate) fn display_name(&self) -> &'static str {
        match self {
            PartyCommand::Fight => "たたかう",
            PartyCommand::Flee => "にげる",
        }
    }
}
