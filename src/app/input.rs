//! キー入力を、ゲームの中での意味（Input・MenuEvent）に変換する
//!
//! 子モジュールでは、その意味を受けて各コマンド入力の状態を変える

mod enemy_select;
mod member_command;
mod member_select;
mod party_command;
mod spell_select;

pub(super) use member_command::{CommandSelect, MemberCommand, MemberCommandInput};
pub(super) use party_command::{PartyCommand, PartyCommandSelect};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Input {
    System(SystemInput),
    Game(GameInput),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum GameInput {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum SystemInput {
    Quit,
}

impl Input {
    pub(super) fn from_key_event(key: KeyEvent) -> Option<Input> {
        match key.code {
            KeyCode::Char('q' | 'Q') => Some(Input::System(SystemInput::Quit)),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                Some(Input::System(SystemInput::Quit))
            }
            KeyCode::Up => Some(Input::Game(GameInput::Up)),
            KeyCode::Down => Some(Input::Game(GameInput::Down)),
            KeyCode::Left => Some(Input::Game(GameInput::Left)),
            KeyCode::Right => Some(Input::Game(GameInput::Right)),
            KeyCode::Enter | KeyCode::Char('z' | 'Z') => Some(Input::Game(GameInput::Confirm)),
            KeyCode::Esc | KeyCode::Char('x' | 'X') => Some(Input::Game(GameInput::Cancel)),
            _ => None,
        }
    }
}

/// 一覧の入力を解釈した結果
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum MenuEvent {
    Confirm,
    Cancel,
    UpdateCursorPosition(usize),
}

impl MenuEvent {
    /// 一覧（`columns` 列で横に並べる。左上 → 右上 → 左の2段目 …）の入力を解釈する
    ///
    /// カーソルが動かなかったときは `None` を返す
    pub(super) fn from_game_input<T>(
        items: &[T],
        cursor_position: usize,
        columns: usize,
        input: GameInput,
    ) -> Option<MenuEvent> {
        let mut new_cursor_position = cursor_position;
        // 現在のカーソル列
        let column = cursor_position % columns;
        match input {
            GameInput::Up => {
                new_cursor_position = cursor_position
                    .checked_sub(columns)
                    .unwrap_or(cursor_position);
            }
            GameInput::Down => {
                let below = cursor_position + columns;
                if below < items.len() {
                    new_cursor_position = below;
                }
            }
            GameInput::Left => {
                if column > 0 {
                    new_cursor_position = cursor_position - 1;
                }
            }
            GameInput::Right => {
                let right = cursor_position + 1;
                if column + 1 < columns && right < items.len() {
                    new_cursor_position = right;
                }
            }
            GameInput::Confirm => return Some(MenuEvent::Confirm),
            GameInput::Cancel => return Some(MenuEvent::Cancel),
        }
        if new_cursor_position != cursor_position {
            Some(MenuEvent::UpdateCursorPosition(new_cursor_position))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q_keys_map_to_quit() {
        for key in [KeyCode::Char('q'), KeyCode::Char('Q')] {
            let input = Input::from_key_event(KeyEvent::from(key));
            assert_eq!(input, Some(Input::System(SystemInput::Quit)), "{key:?}");
        }
    }

    #[test]
    fn ctrl_c_maps_to_quit() {
        let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(
            Input::from_key_event(key),
            Some(Input::System(SystemInput::Quit))
        );
    }

    #[test]
    fn c_without_ctrl_maps_to_none() {
        let key = KeyEvent::from(KeyCode::Char('c'));
        assert_eq!(Input::from_key_event(key), None);
    }

    #[test]
    fn arrow_keys_map_to_direction() {
        for (key, expect) in [
            (KeyCode::Up, GameInput::Up),
            (KeyCode::Down, GameInput::Down),
            (KeyCode::Left, GameInput::Left),
            (KeyCode::Right, GameInput::Right),
        ] {
            let input = Input::from_key_event(KeyEvent::from(key));
            assert_eq!(input, Some(Input::Game(expect)), "{key:?}");
        }
    }

    #[test]
    fn confirm_keys_map_to_confirm() {
        for key in [KeyCode::Enter, KeyCode::Char('z'), KeyCode::Char('Z')] {
            let input = Input::from_key_event(KeyEvent::from(key));
            assert_eq!(input, Some(Input::Game(GameInput::Confirm)), "{key:?}");
        }
    }

    #[test]
    fn cancel_keys_map_to_cancel() {
        for key in [KeyCode::Esc, KeyCode::Char('x'), KeyCode::Char('X')] {
            let input = Input::from_key_event(KeyEvent::from(key));
            assert_eq!(input, Some(Input::Game(GameInput::Cancel)), "{key:?}");
        }
    }
}
