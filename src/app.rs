mod display_state;
mod input;
mod timer;
mod ui;

use crate::game::battle::{
    BattleEvent, BattleResult, GameAction, Selection, check_battle_result, resolve_turn,
};
use crate::game::enemies::{EnemyGroup, EnemyId, create_enemy_groups};
use crate::game::party::{PartyMemberId, create_party_data};
use crate::game::skill::{NORMAL_ATTACK_SKILL_ID, SkillId, TargetScope, create_skills};
use crate::game::status::HpChangedReason;
use crate::game::world::{GameUnit, MessageEffect, World};
use crossterm::event;
use display_state::{EnemyDisplayState, EnemyDisplayStatesExt, PartyDisplayState};
use input::{GameInput, Input, SystemInput};
use rand::{
    SeedableRng,
    rngs::{StdRng, SysRng},
};
use ratatui::DefaultTerminal;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::time::{Duration, Instant};
use timer::BlinkTimer;

const TICK_RATE: u64 = 30;
const TICK_INTERVAL: Duration = Duration::from_millis(1000 / TICK_RATE);

const INITIAL_MESSAGE_INTERVAL: Duration = Duration::from_millis(200);
const MESSAGE_INTERVAL: Duration = Duration::from_millis(400);
const PAGE_BREAK_INTERVAL: Duration = Duration::from_millis(600);

pub struct App {
    world: World,
    battle_phase: BattlePhase,
    party_display_state: PartyDisplayState,
    enemy_display_states: HashMap<EnemyId, EnemyDisplayState>,
    // 終了フラグ
    should_quit: bool,
    rng: StdRng,
}

impl Default for App {
    fn default() -> Self {
        let world = World::new(create_party_data(), create_skills(), create_enemy_groups());
        let enemy_display_states = world
            .state
            .enemies()
            .map(|e| (e.id, EnemyDisplayState::new(e.vitals.hp.current)))
            .collect();

        Self {
            world,
            party_display_state: PartyDisplayState::new(),
            enemy_display_states,
            battle_phase: BattlePhase::PartyCommandSelect {
                blink_timer: BlinkTimer::start(),
                cursor_position: 0,
            },
            should_quit: false,
            rng: StdRng::try_from_rng(&mut SysRng).expect("起動時に乱数のシードを取得できるはず"),
        }
    }
}

impl App {
    pub fn run(&mut self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        while !self.should_quit {
            self.update(Instant::now());
            self.draw(terminal)?;
            let input = Self::handle_events()?;
            self.handle_input(input);
        }
        Ok(())
    }

    fn update(&mut self, now: Instant) {
        if let Some(effect) = self.advance_message(now) {
            self.apply_effect(effect, now);
        }

        for enemy in self.world.state.enemies() {
            let display_state = self.enemy_display_states.state_mut(enemy.id);

            display_state.update_displayed_hp(enemy.vitals.hp.current, now);
        }
    }

    /// 戦闘メッセージを1行進め、Effect が存在した場合にそれを返す
    /// メッセージ表示以外の BattlePhase では None を返す
    fn advance_message(&mut self, now: Instant) -> Option<MessageEffect> {
        match &mut self.battle_phase {
            BattlePhase::PartyCommandSelect { .. }
            | BattlePhase::MemberCommandInput { .. }
            | BattlePhase::DisplayBattleResult { .. } => None,
            BattlePhase::DisplayBattleMessage {
                pending_events,
                messages,
                last_shown_at,
                show_next,
                blink_timer,
            } => {
                let wait_time = if messages.is_empty() {
                    INITIAL_MESSAGE_INTERVAL
                } else {
                    match pending_events.front() {
                        Some(BattleEvent::Message { .. }) | None => MESSAGE_INTERVAL,
                        Some(BattleEvent::PageBreak) => PAGE_BREAK_INTERVAL,
                    }
                };
                if *show_next || now.duration_since(*last_shown_at) <= wait_time {
                    return None;
                }
                match pending_events.pop_front() {
                    Some(BattleEvent::Message { text, effect }) => {
                        messages.push(text);
                        *last_shown_at = now;
                        effect
                    }
                    Some(BattleEvent::PageBreak) => {
                        messages.clear();
                        *last_shown_at = now;
                        None
                    }
                    None => {
                        *show_next = true;
                        *blink_timer = BlinkTimer::start();
                        None
                    }
                }
            }
        }
    }

    fn apply_effect(&mut self, effect: MessageEffect, now: Instant) {
        let target = effect.target();

        // Effect を反映する前後の状態を保持しておき、変化が起きたらその時間を保持する
        let previous_hp = self.world.state.hp(target);
        self.world.state.apply(effect);
        let after_hp = self.world.state.hp(target);

        let reason = HpChangedReason::between(previous_hp.current, after_hp.current);
        if let Some(reason) = reason {
            match target {
                GameUnit::Party { .. } => {
                    self.party_display_state.record_hp_change(reason, now);
                }
                GameUnit::Enemy { enemy_id } => {
                    let display_state = self.enemy_display_states.state_mut(enemy_id);
                    display_state.record_hp_change(reason, now);
                }
            }
        }
    }

    fn draw(&self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        terminal.draw(|frame| frame.render_widget(self, frame.area()))?;
        Ok(())
    }

    fn active_enemy_groups(&self) -> Vec<&EnemyGroup> {
        self.world
            .state
            .enemy_groups
            .iter()
            .filter(|g| !g.is_terminated())
            .collect()
    }

    /// 現在コマンド入力中のメンバーIDを返す
    /// 入力中でない場合、すべてのキャラの入力が決まっている場合はNone
    fn current_input_member(&self) -> Option<PartyMemberId> {
        match &self.battle_phase {
            BattlePhase::MemberCommandInput {
                selected_commands, ..
            } => self
                .world
                .state
                .living_members()
                .map(|m| m.id)
                .nth(selected_commands.len()),
            BattlePhase::PartyCommandSelect { .. }
            | BattlePhase::DisplayBattleMessage { .. }
            | BattlePhase::DisplayBattleResult { .. } => None,
        }
    }

    fn handle_events() -> io::Result<Option<Input>> {
        if event::poll(TICK_INTERVAL)? {
            let event = event::read()?;
            Ok(event.as_key_press_event().and_then(Input::from_key_event))
        } else {
            Ok(None)
        }
    }

    fn handle_input(&mut self, input: Option<Input>) {
        let Some(input) = input else { return };
        match input {
            Input::System(SystemInput::Quit) => self.should_quit = true,
            Input::Game(game_input) => match &self.battle_phase {
                BattlePhase::PartyCommandSelect {
                    cursor_position, ..
                } => self.handle_party_command_select_input(*cursor_position, game_input),
                BattlePhase::MemberCommandInput {
                    selected_input_stack,
                    selected_commands,
                    ..
                } => {
                    debug_assert!(
                        !selected_input_stack.is_empty(),
                        "入力コマンドスタックは必ずひとつ以上存在する"
                    );
                    match selected_input_stack.last().unwrap() {
                        MemberCommandInputPhase::CommandSelect { cursor_position } => self
                            .handle_member_command_select_input(
                                *cursor_position,
                                selected_input_stack.clone(),
                                selected_commands.clone(),
                                game_input,
                            ),
                        MemberCommandInputPhase::AttackEnemySelect {
                            cursor_position,
                            skill_id,
                        } => self.handle_enemy_select_input(
                            *cursor_position,
                            *skill_id,
                            selected_input_stack.clone(),
                            selected_commands.clone(),
                            game_input,
                        ),
                        MemberCommandInputPhase::SpellSelect {
                            cursor_position,
                            spell_list,
                        } => self.handle_spell_input(
                            *cursor_position,
                            spell_list.clone(),
                            selected_input_stack.clone(),
                            selected_commands.clone(),
                            game_input,
                        ),
                    }
                }
                BattlePhase::DisplayBattleMessage { show_next, .. } => {
                    self.handle_command_display_battle_message(*show_next, game_input)
                }
                BattlePhase::DisplayBattleResult { .. } => {
                    self.handle_command_display_result_message(game_input)
                }
            },
        }
    }

    /// パーティー全体のコマンド入力
    fn handle_party_command_select_input(&mut self, cursor_position: usize, input: GameInput) {
        let mut new_cursor_position = cursor_position;
        match input {
            GameInput::Up => {
                new_cursor_position = cursor_position.saturating_sub(1);
            }
            GameInput::Down => {
                new_cursor_position = (cursor_position + 1).min(PartyCommand::ALL.len() - 1);
            }
            GameInput::Confirm => {
                let Some(current_command) = PartyCommand::ALL.get(cursor_position) else {
                    return;
                };
                match current_command {
                    PartyCommand::Fight => {
                        self.battle_phase = BattlePhase::MemberCommandInput {
                            blink_timer: BlinkTimer::start(),
                            selected_input_stack: vec![MemberCommandInputPhase::CommandSelect {
                                cursor_position: 0,
                            }],
                            selected_commands: vec![],
                        };
                        return;
                    }
                    PartyCommand::Flee => {}
                }
            }
            GameInput::Left | GameInput::Right | GameInput::Cancel => {}
        }
        if new_cursor_position != cursor_position {
            self.battle_phase = BattlePhase::PartyCommandSelect {
                blink_timer: BlinkTimer::start(),
                cursor_position: new_cursor_position,
            };
        }
    }

    /// パーティーキャラのコマンド
    fn handle_member_command_select_input(
        &mut self,
        cursor_position: usize,
        mut selected_input_stack: Vec<MemberCommandInputPhase>,
        mut selected_commands: Vec<GameAction>,
        input: GameInput,
    ) {
        let mut new_cursor_position = cursor_position;
        match input {
            GameInput::Up => {
                new_cursor_position = cursor_position.saturating_sub(1);
            }
            GameInput::Down => {
                new_cursor_position = (cursor_position + 1).min(MemberCommand::ALL.len() - 1);
            }
            GameInput::Confirm => {
                let Some(current_command) = MemberCommand::ALL.get(cursor_position) else {
                    return;
                };
                match current_command {
                    MemberCommand::Attack => {
                        selected_input_stack.push(MemberCommandInputPhase::AttackEnemySelect {
                            skill_id: NORMAL_ATTACK_SKILL_ID,
                            cursor_position: 0,
                        });
                        self.battle_phase = BattlePhase::MemberCommandInput {
                            blink_timer: BlinkTimer::start(),
                            selected_input_stack,
                            selected_commands,
                        };
                        return;
                    }
                    MemberCommand::Magic => {
                        let Some(member_id) = self.current_input_member() else {
                            return;
                        };
                        selected_input_stack.push(MemberCommandInputPhase::SpellSelect {
                            cursor_position: 0,
                            spell_list: self.world.learned_spell_ids(member_id),
                        });
                        self.battle_phase = BattlePhase::MemberCommandInput {
                            blink_timer: BlinkTimer::start(),
                            selected_input_stack,
                            selected_commands,
                        };
                        return;
                    }
                    MemberCommand::Guard | MemberCommand::Item => {}
                }
            }
            GameInput::Cancel => {
                match selected_commands.pop() {
                    Some(_) => {
                        self.battle_phase = BattlePhase::MemberCommandInput {
                            blink_timer: BlinkTimer::start(),
                            selected_input_stack: vec![MemberCommandInputPhase::CommandSelect {
                                cursor_position: 0,
                            }],
                            selected_commands,
                        };
                    }
                    None => {
                        self.battle_phase = BattlePhase::PartyCommandSelect {
                            blink_timer: BlinkTimer::start(),
                            cursor_position: 0,
                        }
                    }
                }
                return;
            }
            GameInput::Left | GameInput::Right => {}
        }
        if new_cursor_position != cursor_position {
            if let Some(MemberCommandInputPhase::CommandSelect { cursor_position }) =
                selected_input_stack.last_mut()
            {
                *cursor_position = new_cursor_position;
            }
            self.battle_phase = BattlePhase::MemberCommandInput {
                blink_timer: BlinkTimer::start(),
                selected_input_stack,
                selected_commands,
            };
        }
    }

    /// 呪文選択
    fn handle_spell_input(
        &mut self,
        cursor_position: usize,
        spell_list: Vec<SkillId>,
        mut selected_input_stack: Vec<MemberCommandInputPhase>,
        mut selected_commands: Vec<GameAction>,
        input: GameInput,
    ) {
        let mut new_cursor_position = cursor_position;
        match input {
            GameInput::Up => new_cursor_position = cursor_position.saturating_sub(1),
            GameInput::Down => {
                new_cursor_position = (cursor_position + 1).min(spell_list.len().saturating_sub(1))
            }
            GameInput::Confirm => {
                let Some(spell_id) = spell_list.get(cursor_position) else {
                    return;
                };
                let spell = self.world.skill(*spell_id);
                match spell.target {
                    TargetScope::Myself | TargetScope::AllAllies => {
                        todo!("この辺も未実装")
                    }
                    TargetScope::SingleAlly => todo!("味方選択は未実装"),
                    TargetScope::SingleOpponent | TargetScope::OpponentGroup => {
                        selected_input_stack.push(MemberCommandInputPhase::AttackEnemySelect {
                            cursor_position: 0,
                            skill_id: spell.id,
                        });
                        self.battle_phase = BattlePhase::MemberCommandInput {
                            blink_timer: BlinkTimer::start(),
                            selected_input_stack,
                            selected_commands,
                        };
                    }
                    TargetScope::OpponentAll => {
                        let Some(member_id) = self.current_input_member() else {
                            return;
                        };
                        selected_commands.push(GameAction {
                            actor: member_id.into(),
                            skill_id: spell.id,
                            selection: Selection::EnemyAll,
                        });
                        // 次のメンバー入力または戦闘へ
                        self.battle_phase =
                            self.search_not_entered_member_or_battle(member_id, selected_commands);
                    }
                }
                return;
            }
            GameInput::Cancel => {
                selected_input_stack.pop();
                self.battle_phase = BattlePhase::MemberCommandInput {
                    blink_timer: BlinkTimer::start(),
                    selected_input_stack,
                    selected_commands,
                };
                return;
            }
            GameInput::Left | GameInput::Right => {}
        }
        if new_cursor_position != cursor_position {
            if let Some(MemberCommandInputPhase::SpellSelect {
                cursor_position, ..
            }) = selected_input_stack.last_mut()
            {
                *cursor_position = new_cursor_position;
            }
            self.battle_phase = BattlePhase::MemberCommandInput {
                blink_timer: BlinkTimer::start(),
                selected_input_stack,
                selected_commands,
            };
        }
    }

    /// 敵選択
    fn handle_enemy_select_input(
        &mut self,
        cursor_position: usize,
        skill_id: SkillId,
        mut selected_input_stack: Vec<MemberCommandInputPhase>,
        mut selected_commands: Vec<GameAction>,
        input: GameInput,
    ) {
        let mut new_cursor_position = cursor_position;
        let groups = self.active_enemy_groups();
        debug_assert!(!groups.is_empty(), "敵選択時、必ず１グループ以上存在する");
        match input {
            GameInput::Up => new_cursor_position = cursor_position.saturating_sub(1),
            GameInput::Down => new_cursor_position = (cursor_position + 1).min(groups.len() - 1),
            GameInput::Confirm => {
                let Some(group) = groups.get(cursor_position) else {
                    return;
                };
                let Some(member_id) = self.current_input_member() else {
                    return;
                };
                let actor: GameUnit = member_id.into();
                selected_commands.push(GameAction {
                    actor,
                    skill_id,
                    selection: Selection::EnemyGroup(group.id),
                });

                // まだ未入力のメンバーを探す
                self.battle_phase =
                    self.search_not_entered_member_or_battle(member_id, selected_commands);
                return;
            }
            GameInput::Cancel => {
                selected_input_stack.pop();
                self.battle_phase = BattlePhase::MemberCommandInput {
                    blink_timer: BlinkTimer::start(),
                    selected_input_stack,
                    selected_commands,
                };
                return;
            }
            GameInput::Left | GameInput::Right => {}
        }
        if new_cursor_position != cursor_position {
            if let Some(MemberCommandInputPhase::AttackEnemySelect {
                cursor_position, ..
            }) = selected_input_stack.last_mut()
            {
                *cursor_position = new_cursor_position;
            }
            self.battle_phase = BattlePhase::MemberCommandInput {
                blink_timer: BlinkTimer::start(),
                selected_input_stack,
                selected_commands,
            };
        }
    }

    /// 未入力のメンバーがいる場合はそのメンバーの入力、全員入力している場合は戦闘画面へ
    fn search_not_entered_member_or_battle(
        &mut self,
        member_id: PartyMemberId,
        selected_commands: Vec<GameAction>,
    ) -> BattlePhase {
        match self
            .world
            .state
            .living_members()
            .skip_while(|m| m.id != member_id)
            .nth(1)
        {
            Some(_) => {
                // 次のメンバーを入力
                BattlePhase::MemberCommandInput {
                    blink_timer: BlinkTimer::start(),
                    selected_input_stack: vec![MemberCommandInputPhase::CommandSelect {
                        cursor_position: 0,
                    }],
                    selected_commands,
                }
            }
            None => {
                // 戦闘へ
                BattlePhase::DisplayBattleMessage {
                    pending_events: resolve_turn(&self.world, &selected_commands, &mut self.rng),
                    messages: Vec::new(),
                    last_shown_at: Instant::now(),
                    show_next: false,
                    blink_timer: BlinkTimer::start(),
                }
            }
        }
    }

    fn handle_command_display_battle_message(&mut self, show_next: bool, input: GameInput) {
        match input {
            GameInput::Confirm => {
                if show_next {
                    match check_battle_result(&self.world) {
                        Some(result) => {
                            self.battle_phase = BattlePhase::DisplayBattleResult {
                                battle_result: result,
                                blink_timer: BlinkTimer::start(),
                            };
                        }
                        None => {
                            self.battle_phase = BattlePhase::PartyCommandSelect {
                                blink_timer: BlinkTimer::start(),
                                cursor_position: 0,
                            };
                        }
                    }
                }
            }
            GameInput::Up
            | GameInput::Down
            | GameInput::Left
            | GameInput::Right
            | GameInput::Cancel => {}
        }
    }

    fn handle_command_display_result_message(&mut self, input: GameInput) {
        match input {
            GameInput::Confirm => {
                self.should_quit = true;
            }
            GameInput::Up
            | GameInput::Down
            | GameInput::Left
            | GameInput::Right
            | GameInput::Cancel => {}
        }
    }
}

enum BattlePhase {
    /// パーティーコマンド選択
    PartyCommandSelect {
        blink_timer: BlinkTimer,
        cursor_position: usize,
    },
    /// キャラコマンド選択
    MemberCommandInput {
        blink_timer: BlinkTimer,
        /// 現在の味方のコマンド入力スタック（必ず1つ以上存在する）
        selected_input_stack: Vec<MemberCommandInputPhase>,
        /// 味方の入力済みコマンド
        selected_commands: Vec<GameAction>,
    },
    /// 戦闘メッセージ表示
    DisplayBattleMessage {
        /// 未処理イベント
        pending_events: VecDeque<BattleEvent>,
        /// 表示中メッセージ
        messages: Vec<String>,
        /// 最後に表示を更新した時間
        last_shown_at: Instant,
        /// 次へカーソルを表示するかどうか
        show_next: bool,
        /// 次へカーソルの点滅用
        blink_timer: BlinkTimer,
    },
    /// 戦闘結果表示
    DisplayBattleResult {
        blink_timer: BlinkTimer,
        battle_result: BattleResult,
    },
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum MemberCommandInputPhase {
    CommandSelect {
        cursor_position: usize,
    },
    AttackEnemySelect {
        cursor_position: usize,
        skill_id: SkillId,
    },
    SpellSelect {
        cursor_position: usize,
        spell_list: Vec<SkillId>,
    },
}

enum PartyCommand {
    Fight,
    Flee,
}

impl PartyCommand {
    const ALL: [PartyCommand; 2] = [PartyCommand::Fight, PartyCommand::Flee];

    fn display_name(&self) -> &'static str {
        match self {
            PartyCommand::Fight => "たたかう",
            PartyCommand::Flee => "にげる",
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum MemberCommand {
    Attack,
    Magic,
    Guard,
    Item,
}

impl MemberCommand {
    const ALL: [MemberCommand; 4] = [
        MemberCommand::Attack,
        MemberCommand::Magic,
        MemberCommand::Guard,
        MemberCommand::Item,
    ];

    fn display_name(&self) -> &'static str {
        match self {
            MemberCommand::Attack => "こうげき",
            MemberCommand::Magic => "じゅもん",
            MemberCommand::Guard => "ぼうぎょ",
            MemberCommand::Item => "どうぐ",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::enemies::create_two_enemy_groups;

    #[test]
    fn quit_sets_should_quit() {
        let mut app = App::default();
        app.handle_input(Some(Input::System(SystemInput::Quit)));
        assert!(app.should_quit);
    }

    // --- パーティーコマンド選択 ---

    #[test]
    fn down_moves_party_command_cursor() {
        let mut app = App::default();
        app.handle_input(Some(Input::Game(GameInput::Down)));
        assert_eq!(party_command_cursor(&app), 1);
    }

    #[test]
    fn up_moves_party_command_cursor() {
        let mut app = party_command_app(1);
        app.handle_input(Some(Input::Game(GameInput::Up)));
        assert_eq!(party_command_cursor(&app), 0);
    }

    #[test]
    fn up_at_top_stays_at_top() {
        let mut app = App::default();
        app.handle_input(Some(Input::Game(GameInput::Up)));
        assert_eq!(party_command_cursor(&app), 0);
    }

    #[test]
    fn down_at_bottom_stays_at_bottom() {
        let last = PartyCommand::ALL.len() - 1;
        let mut app = party_command_app(last);
        app.handle_input(Some(Input::Game(GameInput::Down)));
        assert_eq!(party_command_cursor(&app), last);
    }

    #[test]
    fn confirm_fight_moves_to_member_command_select_with_empty_stack() {
        let mut app = App::default();
        // 初期位置は先頭の「たたかう」
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        let (input_stack, selected_commands) = member_command_input(&app);
        assert_eq!(input_stack, &vec![command_select(0)]);
        assert!(selected_commands.is_empty());
        assert_eq!(app.current_input_member(), Some(member_id(&app, 0)));
    }

    // --- キャラコマンド選択 ---

    #[test]
    fn down_in_member_command_select_moves_cursor_and_keeps_stack() {
        let app = App::default();
        let stack = vec![attack_action(&app, 0)];
        let mut app = member_command_app(vec![command_select(0)], stack);
        app.handle_input(Some(Input::Game(GameInput::Down)));
        let (input_stack, selected_commands) = member_command_input(&app);
        // 一番上を置き換えるだけで、積み増さない
        assert_eq!(input_stack, &vec![command_select(1)]);
        assert_eq!(selected_commands.len(), 1);
    }

    #[test]
    fn confirm_attack_in_member_command_select_moves_to_enemy_select() {
        let mut app = member_command_app(vec![command_select(0)], vec![]);
        // 初期位置は先頭の「こうげき」
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        let (input_stack, _) = member_command_input(&app);
        // コマンド選択の上に、通常攻撃を持った敵選択が積まれる
        assert_eq!(
            input_stack,
            &vec![
                command_select(0),
                MemberCommandInputPhase::AttackEnemySelect {
                    skill_id: NORMAL_ATTACK_SKILL_ID,
                    cursor_position: 0,
                },
            ]
        );
    }

    #[test]
    fn cancel_in_first_member_command_select_returns_to_party_command_select() {
        let mut app = member_command_app(vec![command_select(1)], vec![]);
        app.handle_input(Some(Input::Game(GameInput::Cancel)));
        assert_eq!(party_command_cursor(&app), 0);
    }

    #[test]
    fn cancel_in_second_member_command_select_pops_and_returns_to_previous_member() {
        let app = App::default();
        let stack = vec![attack_action(&app, 0)];
        let mut app = member_command_app(vec![command_select(1)], stack);
        assert_eq!(app.current_input_member(), Some(member_id(&app, 1)));

        app.handle_input(Some(Input::Game(GameInput::Cancel)));

        let (input_stack, selected_commands) = member_command_input(&app);
        // 前のメンバーの入力はコマンド選択から作り直す
        assert_eq!(input_stack, &vec![command_select(0)]);
        assert!(selected_commands.is_empty());
        assert_eq!(app.current_input_member(), Some(member_id(&app, 0)));
    }

    // --- 敵選択 ---

    #[test]
    fn down_in_enemy_select_moves_cursor() {
        let mut app = member_command_app(enemy_select(0), vec![]);
        // 初期の敵は1グループだけなので、カーソルを動かせるよう2グループにする
        app.world.state.enemy_groups = create_two_enemy_groups();

        app.handle_input(Some(Input::Game(GameInput::Down)));
        let (input_stack, _) = member_command_input(&app);
        // 下のコマンド選択はそのままで、一番上のカーソルだけ動く
        assert_eq!(input_stack, &enemy_select(1));
    }

    #[test]
    fn cancel_in_enemy_select_returns_to_same_member_command_select() {
        let app = App::default();
        let stack = vec![attack_action(&app, 0)];
        let mut app = member_command_app(enemy_select(1), stack);
        app.handle_input(Some(Input::Game(GameInput::Cancel)));
        let (input_stack, selected_commands) = member_command_input(&app);
        // 敵選択だけが取り除かれる
        assert_eq!(input_stack, &vec![command_select(0)]);
        // 決定済みの行動は捨てない
        assert_eq!(selected_commands.len(), 1);
    }

    #[test]
    fn confirm_in_enemy_select_pushes_action_and_moves_to_next_member() {
        let mut app = member_command_app(enemy_select(0), vec![]);
        let first = member_id(&app, 0);
        let group_id = app.world.state.enemy_groups[0].id;

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        let (input_stack, selected_commands) = member_command_input(&app);
        // 次のメンバーはコマンド選択だけのスタックから始まる
        assert_eq!(input_stack, &vec![command_select(0)]);
        assert_eq!(selected_commands.len(), 1);
        assert_eq!(selected_commands[0].actor, GameUnit::from(first));
        assert_eq!(selected_commands[0].skill_id, NORMAL_ATTACK_SKILL_ID);
        assert!(matches!(
            selected_commands[0].selection,
            Selection::EnemyGroup(id) if id == group_id
        ));
        assert_eq!(app.current_input_member(), Some(member_id(&app, 1)));
    }

    #[test]
    fn confirm_in_enemy_select_by_last_member_moves_to_display_message() {
        let app = App::default();
        let stack = vec![attack_action(&app, 0)];
        let mut app = member_command_app(enemy_select(0), stack);
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleMessage { .. }
        ));
    }

    #[test]
    fn dead_member_is_skipped_in_command_input() {
        let mut app = member_command_app(enemy_select(0), vec![]);
        let first = member_id(&app, 0).into();
        app.world.state.apply(MessageEffect::Defeat { unit: first });
        // 先頭が死んでいるので、2人目から入力する
        assert_eq!(app.current_input_member(), Some(member_id(&app, 1)));

        // 生きているのは2人目だけなので、決定したらターン解決へ進む
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleMessage { .. }
        ));
    }

    // --- メッセージ表示 ---

    #[test]
    fn confirm_in_display_message_returns_to_party_command_select() {
        let mut app = all_messages_shown_app();
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        // カーソルは先頭から
        assert_eq!(party_command_cursor(&app), 0);
    }

    #[test]
    fn confirm_in_display_message_moves_to_win_result_when_all_enemies_defeated() {
        let mut app = all_messages_shown_app();
        defeat_all(&mut app, |world| {
            world.state.enemies().map(|e| e.id.into()).collect()
        });

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleResult {
                battle_result: BattleResult::Win,
                ..
            }
        ));
    }

    #[test]
    fn confirm_in_display_message_moves_to_lose_result_when_all_members_defeated() {
        let mut app = all_messages_shown_app();
        defeat_all(&mut app, |world| {
            world.state.living_members().map(|m| m.id.into()).collect()
        });

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleResult {
                battle_result: BattleResult::Lose,
                ..
            }
        ));
    }

    /// パーティーコマンド選択中の App を作るヘルパー
    fn party_command_app(cursor_position: usize) -> App {
        App {
            battle_phase: BattlePhase::PartyCommandSelect {
                blink_timer: BlinkTimer::start(),
                cursor_position,
            },
            ..App::default()
        }
    }

    /// キャラコマンド入力中の App を作るヘルパー
    fn member_command_app(
        selected_input_stack: Vec<MemberCommandInputPhase>,
        selected_commands: Vec<GameAction>,
    ) -> App {
        App {
            battle_phase: BattlePhase::MemberCommandInput {
                blink_timer: BlinkTimer::start(),
                selected_input_stack,
                selected_commands,
            },
            ..App::default()
        }
    }

    fn command_select(cursor_position: usize) -> MemberCommandInputPhase {
        MemberCommandInputPhase::CommandSelect { cursor_position }
    }

    /// 「こうげき」を選んだ後の敵選択（下にコマンド選択が積まれたスタック）
    fn enemy_select(cursor_position: usize) -> Vec<MemberCommandInputPhase> {
        vec![
            // 「こうげき」は先頭
            command_select(0),
            MemberCommandInputPhase::AttackEnemySelect {
                skill_id: NORMAL_ATTACK_SKILL_ID,
                cursor_position,
            },
        ]
    }

    /// パーティーコマンド選択のカーソル位置を取り出す
    fn party_command_cursor(app: &App) -> usize {
        match &app.battle_phase {
            BattlePhase::PartyCommandSelect {
                cursor_position, ..
            } => *cursor_position,
            _ => panic!("PartyCommandSelect ではない"),
        }
    }

    /// キャラコマンド入力中の入力スタックと、決定済みの行動を取り出す
    fn member_command_input(app: &App) -> (&Vec<MemberCommandInputPhase>, &Vec<GameAction>) {
        match &app.battle_phase {
            BattlePhase::MemberCommandInput {
                selected_input_stack,
                selected_commands,
                ..
            } => (selected_input_stack, selected_commands),
            _ => panic!("MemberCommandInput ではない"),
        }
    }

    /// パーティーの index 番目のメンバーID
    fn member_id(app: &App, index: usize) -> PartyMemberId {
        app.world.state.party_members[index].id
    }

    /// パーティーの index 番目のメンバーが、先頭の敵グループを攻撃する行動
    fn attack_action(app: &App, index: usize) -> GameAction {
        GameAction {
            actor: member_id(app, index).into(),
            skill_id: NORMAL_ATTACK_SKILL_ID,
            selection: Selection::EnemyGroup(app.world.state.enemy_groups[0].id),
        }
    }

    #[test]
    fn confirm_before_all_messages_shown_is_ignored() {
        let mut app = App {
            battle_phase: BattlePhase::DisplayBattleMessage {
                pending_events: VecDeque::from([BattleEvent::Message {
                    text: "つぎ".to_string(),
                    effect: None,
                }]),
                messages: vec!["メッセージ".to_string()],
                blink_timer: BlinkTimer::start(),
                show_next: false,
                last_shown_at: Instant::now(),
            },
            ..App::default()
        };
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleMessage { .. }
        ));
    }

    /// メッセージをすべて表示し終え、▼ を出している App を作るヘルパー
    fn all_messages_shown_app() -> App {
        App {
            battle_phase: BattlePhase::DisplayBattleMessage {
                pending_events: VecDeque::default(),
                messages: vec!["メッセージ".to_string()],
                blink_timer: BlinkTimer::start(),
                show_next: true,
                last_shown_at: Instant::now(),
            },
            ..App::default()
        }
    }

    /// メッセージ表示中の App を作るヘルパー。基準時刻 `base` を返り値でも返す
    fn display_message_app(pending: Vec<BattleEvent>, messages: Vec<&str>) -> (App, Instant) {
        let base = Instant::now();
        let app = App {
            battle_phase: BattlePhase::DisplayBattleMessage {
                pending_events: VecDeque::from(pending),
                messages: messages.into_iter().map(String::from).collect(),
                blink_timer: BlinkTimer::start(),
                show_next: false,
                last_shown_at: base,
            },
            ..App::default()
        };
        (app, base)
    }

    /// 表示済みの行と ▼ を表示するかを取り出す
    fn shown(app: &App) -> (Vec<String>, bool) {
        match &app.battle_phase {
            BattlePhase::DisplayBattleMessage {
                messages,
                show_next,
                ..
            } => (messages.clone(), *show_next),
            _ => panic!("DisplayMessage ではない"),
        }
    }

    const ONE_MS: Duration = Duration::from_millis(1);

    #[test]
    fn update_waits_initial_interval_before_first_line() {
        let (mut app, base) = display_message_app(
            vec![BattleEvent::Message {
                text: "1行目".to_string(),
                effect: None,
            }],
            vec![],
        );

        app.update(base + INITIAL_MESSAGE_INTERVAL);
        assert_eq!(shown(&app).0, Vec::<String>::new());

        app.update(base + INITIAL_MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0, vec!["1行目"]);
    }

    #[test]
    fn update_waits_message_interval_after_first_line() {
        let (mut app, base) = display_message_app(
            vec![BattleEvent::Message {
                text: "2行目".to_string(),
                effect: None,
            }],
            vec!["1行目"],
        );

        // 1行目用の短い待ち時間では、まだ出ない
        app.update(base + INITIAL_MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0, vec!["1行目"]);

        app.update(base + MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0, vec!["1行目", "2行目"]);
    }

    #[test]
    fn update_shows_next_marker_after_all_lines() {
        let (mut app, base) = display_message_app(vec![], vec!["1行目"]);

        app.update(base + MESSAGE_INTERVAL);
        assert!(!shown(&app).1);

        app.update(base + MESSAGE_INTERVAL + ONE_MS);
        assert!(shown(&app).1);
    }

    #[test]
    fn update_clears_lines_on_page_break() {
        let (mut app, base) = display_message_app(
            vec![
                BattleEvent::PageBreak,
                BattleEvent::Message {
                    text: "次のページ".to_string(),
                    effect: None,
                },
            ],
            vec!["1行目", "2行目"],
        );

        // 次が改ページのときは、改ページ用の待ち時間が過ぎるまで消えない
        app.update(base + PAGE_BREAK_INTERVAL);
        assert_eq!(shown(&app).0, vec!["1行目", "2行目"]);

        let cleared_at = base + PAGE_BREAK_INTERVAL + ONE_MS;
        app.update(cleared_at);
        assert_eq!(shown(&app).0, Vec::<String>::new());

        // 改ページ後の1行目は、改ページの時刻から1行目用の待ち時間で出る
        app.update(cleared_at + INITIAL_MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0, vec!["次のページ"]);
    }

    #[test]
    fn update_applies_effect_when_line_is_shown() {
        let (mut app, base) = display_message_app(
            vec![
                BattleEvent::Message {
                    text: "ゆうしゃのこうげき！".to_string(),
                    effect: None,
                },
                BattleEvent::Message {
                    text: "スライムＡに5のダメージを与えた！".to_string(),
                    effect: Some(MessageEffect::Damage {
                        unit: first_enemy(),
                        amount: 5,
                    }),
                },
            ],
            vec![],
        );
        let full_hp = app.world.state.hp(first_enemy()).current;

        // 1行目が出た時点では、まだ HP は変わらない
        let first_shown_at = base + INITIAL_MESSAGE_INTERVAL + ONE_MS;
        app.update(first_shown_at);
        assert_eq!(shown(&app).0, vec!["ゆうしゃのこうげき！"]);
        assert_eq!(app.world.state.hp(first_enemy()).current, full_hp);

        // ダメージの行が出た瞬間に HP が減る
        app.update(first_shown_at + MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0.len(), 2);
        assert_eq!(app.world.state.hp(first_enemy()).current, full_hp - 5);
    }

    /// 先頭の敵（`App::default` と同じデータの1体目）
    fn first_enemy() -> GameUnit {
        App::default()
            .world
            .state
            .enemies()
            .next()
            .expect("敵は1体以上いる")
            .id
            .into()
    }

    /// `units` が返す全員を、撃破のエフェクトで倒れた状態にする
    fn defeat_all(app: &mut App, units: impl Fn(&World) -> Vec<GameUnit>) {
        for unit in units(&app.world) {
            app.world.state.apply(MessageEffect::Defeat { unit });
        }
    }
}
