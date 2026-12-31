use super::{GameInput, MenuEvent, PartyCommandSelect};
use crate::app::timer::BlinkTimer;
use crate::app::{BattlePhase, DisplayBattleMessage};
use crate::game::battle::{GameAction, Selection, resolve_turn};
use crate::game::party::PartyMemberId;
use crate::game::skill::{GUARD_SKILL_ID, NORMAL_ATTACK_SKILL_ID, SkillId};
use crate::game::world::World;
use rand::rngs::StdRng;

/// メンバーのコマンド入力：一番上の画面への振り分け、コマンド選択、行動の確定
/// メンバーごとのコマンド入力
pub(crate) struct MemberCommandInput {
    pub(crate) blink_timer: BlinkTimer,
    /// 現在の味方のコマンド入力スタック（必ず1つ以上存在する）
    pub(crate) selected_input_stack: Vec<CommandSelect>,
    /// 味方の入力済みコマンド
    pub(crate) selected_commands: Vec<GameAction>,
}

impl MemberCommandInput {
    pub(crate) fn new() -> Self {
        Self {
            blink_timer: BlinkTimer::start(),
            selected_input_stack: CommandSelect::initial_stack(),
            selected_commands: vec![],
        }
    }

    /// コマンドウインドウを重ねる
    pub(super) fn push_command(&mut self, command: CommandSelect) {
        self.selected_input_stack.push(command);
        self.blink_timer = BlinkTimer::start();
    }

    /// コマンドウインドウを取り除く、取り除けない場合は false
    pub(super) fn pop_command(&mut self) -> bool {
        if self.selected_input_stack.len() == 1 {
            return false;
        }
        self.selected_input_stack.pop();
        self.blink_timer = BlinkTimer::start();
        true
    }

    /// 次のメンバー入力に進む、最後のメンバー入力の場合は false を返す
    fn next_member(&mut self, world: &World, action: GameAction) -> bool {
        self.selected_commands.push(action);
        let has_next_member = world
            .state
            .living_members()
            .nth(self.selected_commands.len())
            .is_some();
        if has_next_member {
            self.selected_input_stack = CommandSelect::initial_stack();
            self.blink_timer = BlinkTimer::start();
        }
        has_next_member
    }

    /// 前のメンバー入力に戻す、最初のメンバー入力の場合は false を返す
    fn previous_member(&mut self) -> bool {
        let has_previous_member = self.selected_commands.pop().is_some();
        if has_previous_member {
            self.selected_input_stack = CommandSelect::initial_stack();
            self.blink_timer = BlinkTimer::start();
        }
        has_previous_member
    }

    /// 操作中（一番上）の画面
    fn current_phase(&self) -> &CommandSelect {
        self.selected_input_stack
            .last()
            .expect("入力コマンドスタックは必ずひとつ以上存在する")
    }

    /// カーソル位置を更新する
    pub(super) fn update_cursor_position(&mut self, new_cursor_position: usize) {
        let Some(current_input_stack) = self.selected_input_stack.last_mut() else {
            return;
        };
        *current_input_stack.cursor_position_mut() = new_cursor_position;
        self.blink_timer = BlinkTimer::start();
    }

    pub(crate) fn current_input_member(&self, world: &World) -> PartyMemberId {
        let current_member = world
            .state
            .living_members()
            .map(|m| m.id)
            .nth(self.selected_commands.len());
        current_member.expect("このメソッドが呼ばれるときは必ず入力中のメンバーがいる")
    }

    /// 一番上の画面に応じて入力を振り分ける
    pub(crate) fn handle_input(
        &mut self,
        world: &World,
        rng: &mut StdRng,
        input: GameInput,
    ) -> Option<BattlePhase> {
        // 一番上の画面を値として取り出す。self の借用と切り離して、各処理で self を書き換えられるようにする
        match self.current_phase().clone() {
            CommandSelect::Command { cursor_position } => {
                self.handle_command_select(world, rng, cursor_position, input)
            }
            CommandSelect::PartyMember {
                cursor_position,
                skill_id,
            } => self.handle_member_select(world, rng, cursor_position, skill_id, input),
            CommandSelect::Enemy {
                cursor_position,
                skill_id,
            } => self.handle_enemy_select(world, rng, cursor_position, skill_id, input),
            CommandSelect::Spell {
                cursor_position,
                spell_list,
            } => self.handle_spell_select(world, rng, cursor_position, &spell_list, input),
        }
    }

    /// メンバーのコマンド選択
    fn handle_command_select(
        &mut self,
        world: &World,
        rng: &mut StdRng,
        cursor_position: usize,
        input: GameInput,
    ) -> Option<BattlePhase> {
        match MenuEvent::from_game_input(&MemberCommand::ALL, cursor_position, 1, input)? {
            MenuEvent::Confirm => {
                let current_command = MemberCommand::ALL.get(cursor_position)?;
                match current_command {
                    MemberCommand::Attack => {
                        self.push_command(CommandSelect::Enemy {
                            skill_id: NORMAL_ATTACK_SKILL_ID,
                            cursor_position: 0,
                        });
                    }
                    MemberCommand::Magic => {
                        self.push_command(CommandSelect::Spell {
                            cursor_position: 0,
                            spell_list: world.learned_spell_ids(self.current_input_member(world)),
                        });
                    }
                    MemberCommand::Guard => {
                        return self.confirm_action(world, rng, GUARD_SKILL_ID, Selection::MySelf);
                    }
                    MemberCommand::Item => {}
                }
            }
            MenuEvent::Cancel => {
                // コマンド選択は一番下なので、前のメンバーに戻る。1人目ならパーティーコマンドへ
                if !self.previous_member() {
                    return Some(BattlePhase::PartyCommandSelect(PartyCommandSelect::new()));
                }
            }
            MenuEvent::UpdateCursorPosition(new_cursor_position) => {
                self.update_cursor_position(new_cursor_position);
            }
        }
        None
    }

    /// 入力中のメンバーの行動を確定して、次のメンバーの入力に進む
    ///
    /// 全員の入力が終わったら、ターンを解決して戦闘メッセージの表示を返す
    #[must_use]
    pub(super) fn confirm_action(
        &mut self,
        world: &World,
        rng: &mut StdRng,
        skill_id: SkillId,
        selection: Selection,
    ) -> Option<BattlePhase> {
        let action = GameAction {
            actor: self.current_input_member(world).into(),
            skill_id,
            selection,
        };
        if self.next_member(world, action) {
            return None;
        }
        let pending_events = resolve_turn(world, &self.selected_commands, rng);
        Some(BattlePhase::DisplayBattleMessage(
            DisplayBattleMessage::new(pending_events),
        ))
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum CommandSelect {
    Command {
        cursor_position: usize,
    },
    PartyMember {
        cursor_position: usize,
        skill_id: SkillId,
    },
    Enemy {
        cursor_position: usize,
        skill_id: SkillId,
    },
    Spell {
        cursor_position: usize,
        spell_list: Vec<SkillId>,
    },
}

impl CommandSelect {
    fn initial_stack() -> Vec<CommandSelect> {
        vec![CommandSelect::Command { cursor_position: 0 }]
    }

    pub(crate) fn cursor_position(&self) -> usize {
        match self {
            CommandSelect::Command { cursor_position }
            | CommandSelect::PartyMember {
                cursor_position, ..
            }
            | CommandSelect::Enemy {
                cursor_position, ..
            }
            | CommandSelect::Spell {
                cursor_position, ..
            } => *cursor_position,
        }
    }

    fn cursor_position_mut(&mut self) -> &mut usize {
        match self {
            CommandSelect::Command { cursor_position }
            | CommandSelect::PartyMember {
                cursor_position, ..
            }
            | CommandSelect::Enemy {
                cursor_position, ..
            }
            | CommandSelect::Spell {
                cursor_position, ..
            } => cursor_position,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) enum MemberCommand {
    Attack,
    Magic,
    Guard,
    Item,
}

impl MemberCommand {
    pub(crate) const ALL: [MemberCommand; 4] = [
        MemberCommand::Attack,
        MemberCommand::Magic,
        MemberCommand::Guard,
        MemberCommand::Item,
    ];

    pub(crate) fn display_name(&self) -> &'static str {
        match self {
            MemberCommand::Attack => "こうげき",
            MemberCommand::Magic => "じゅもん",
            MemberCommand::Guard => "ぼうぎょ",
            MemberCommand::Item => "どうぐ",
        }
    }
}
