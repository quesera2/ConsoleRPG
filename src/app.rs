mod battle;
mod display_state;
mod enemies;
mod input;
mod party;
mod rule;
mod status;
mod timer;
mod ui;
mod world;

use battle::{ActionDetail, BattleResult, Effect, GameAction, GameUnit, Target, resolve_turn};
use crossterm::event;
use display_state::{EnemyDisplayState, EnemyDisplayStatesExt, PartyDisplayState};
use enemies::{EnemyGroup, EnemyGroupExt, create_enemy_groups};
use input::{GameInput, Input, SystemInput};
use party::{PartyData, PartyMemberId};
use rand::{
    SeedableRng,
    rngs::{StdRng, SysRng},
};
use ratatui::DefaultTerminal;
use status::{HpChangedReason, Pool, Status, Vitals};
use std::collections::{HashMap, VecDeque};
use std::io;
use std::time::{Duration, Instant};
use timer::BlinkTimer;
use world::World;

const TICK_RATE: u64 = 30;
const TICK_INTERVAL: Duration = Duration::from_millis(1000 / TICK_RATE);

const INITIAL_MESSAGE_INTERVAL: Duration = Duration::from_millis(200);
const MESSAGE_INTERVAL: Duration = Duration::from_millis(400);
const PAGE_BREAK_INTERVAL: Duration = Duration::from_millis(600);

pub struct App {
    world: World,
    battle_phase: BattlePhase,
    party_display_state: PartyDisplayState,
    enemy_display_states: HashMap<GameUnit, EnemyDisplayState>,
    // 終了フラグ
    should_quit: bool,
    cursor_position: CursorPosition,
    rng: StdRng,
}

impl Default for App {
    fn default() -> Self {
        let enemy_groups = create_enemy_groups();
        let enemy_display_states = enemy_groups
            .enemies_with_unit()
            .map(|(u, e)| (u, EnemyDisplayState::new(e.vitals.hp.current)))
            .collect();
        let party_data = vec![
            PartyData::new(
                PartyMemberId(1),
                "ゆうしゃ".to_string(),
                Vitals {
                    hp: Pool::full(30),
                    mp: Pool::full(10),
                },
                Status {
                    strength: 16,
                    agility: 11,
                    vitality: 12,
                    intelligence: 8,
                    dexterity: 14,
                    charisma: 9,
                },
            ),
            PartyData::new(
                PartyMemberId(2),
                "けんじゃ".to_string(),
                Vitals {
                    hp: Pool::full(18),
                    mp: Pool::full(22),
                },
                Status {
                    strength: 8,
                    agility: 16,
                    vitality: 8,
                    intelligence: 17,
                    dexterity: 12,
                    charisma: 9,
                },
            ),
        ];

        Self {
            world: World::new(party_data, enemy_groups),
            party_display_state: PartyDisplayState::new(),
            enemy_display_states,
            battle_phase: BattlePhase::CommandSelect {
                blink_timer: BlinkTimer::start(),
            },
            should_quit: false,
            cursor_position: CursorPosition::default(),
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

        for (unit, enemy) in self.world.enemy_groups.enemies_with_unit() {
            let display_state = self.enemy_display_states.state_mut(unit);

            display_state.update_displayed_hp(enemy.vitals.hp.current, now);
        }
    }

    /// 戦闘メッセージを1行進め、Effect が存在した場合にそれを返す
    /// メッセージ表示以外の BattlePhase では None を返す
    fn advance_message(&mut self, now: Instant) -> Option<Effect> {
        match &mut self.battle_phase {
            BattlePhase::CommandSelect { .. }
            | BattlePhase::AttackEnemySelect { .. }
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

    fn apply_effect(&mut self, effect: Effect, now: Instant) {
        let target = effect.target();

        // Effect を反映する前後の状態を保持しておき、変化が起きたらその時間を保持する
        let previous_hp = self.world.hp(target);
        self.world.apply(effect);
        let after_hp = self.world.hp(target);

        let reason = HpChangedReason::between(previous_hp.current, after_hp.current);
        if let Some(reason) = reason {
            match target {
                GameUnit::Party { .. } => {
                    self.party_display_state.record_hp_change(reason, now);
                }
                GameUnit::Enemy { .. } => {
                    let display_state = self.enemy_display_states.state_mut(target);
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
            .enemy_groups
            .iter()
            .filter(|g| !g.is_terminated())
            .collect()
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
            Input::Game(game_input) => match self.battle_phase {
                BattlePhase::CommandSelect { .. } => self.handle_command_select_input(game_input),
                BattlePhase::AttackEnemySelect { .. } => self.handle_enemy_select_input(game_input),
                BattlePhase::DisplayBattleMessage { show_next, .. } => {
                    self.handle_command_display_battle_message(show_next, game_input)
                }
                BattlePhase::DisplayBattleResult { .. } => {
                    self.handle_command_display_result_message(game_input)
                }
            },
        }
    }

    fn handle_command_select_input(&mut self, input: GameInput) {
        let previous_cursor_position = self.cursor_position.command_position;
        match input {
            GameInput::Up => {
                self.cursor_position.command_position =
                    self.cursor_position.command_position.saturating_sub(1)
            }
            GameInput::Down => {
                self.cursor_position.command_position =
                    (self.cursor_position.command_position + 1).min(Command::ALL.len() - 1)
            }
            GameInput::Confirm => {
                let Some(current_command) = Command::ALL.get(self.cursor_position.command_position)
                else {
                    return;
                };
                match current_command {
                    Command::Attack => {
                        self.battle_phase = BattlePhase::AttackEnemySelect {
                            blink_timer: BlinkTimer::start(),
                        }
                    }
                    Command::Magic | Command::Flee => {}
                }
            }
            GameInput::Left | GameInput::Right | GameInput::Cancel => {}
        }
        if previous_cursor_position != self.cursor_position.command_position {
            self.battle_phase = BattlePhase::CommandSelect {
                blink_timer: BlinkTimer::start(),
            };
        }
    }

    fn handle_enemy_select_input(&mut self, input: GameInput) {
        let previous_cursor_position = self.cursor_position.enemy_group_position;
        let groups = self.active_enemy_groups();
        debug_assert!(!groups.is_empty(), "敵選択時、必ず１グループ以上存在する");
        match input {
            GameInput::Up => {
                self.cursor_position.enemy_group_position =
                    self.cursor_position.enemy_group_position.saturating_sub(1)
            }
            GameInput::Down => {
                self.cursor_position.enemy_group_position =
                    (self.cursor_position.enemy_group_position + 1).min(groups.len() - 1)
            }
            GameInput::Confirm => {
                let Some(group) = groups.get(self.cursor_position.enemy_group_position) else {
                    return;
                };
                let group_id = group.id;
                // TODO: 全員分のコマンド入力。今はパーティーの先頭だけが行動する
                let member_id = self
                    .world
                    .party_members
                    .first()
                    .expect("パーティーは必ず1人以上いる")
                    .id;
                self.battle_phase = BattlePhase::DisplayBattleMessage {
                    pending_events: resolve_turn(
                        &self.world,
                        GameAction {
                            actor: GameUnit::Party { member_id },
                            action_detail: ActionDetail::Attack(Target::EnemyGroup(group_id)),
                        },
                        &mut self.rng,
                    ),
                    messages: Vec::new(),
                    last_shown_at: Instant::now(),
                    show_next: false,
                    blink_timer: BlinkTimer::start(),
                };
                return;
            }
            GameInput::Cancel => {
                self.battle_phase = BattlePhase::CommandSelect {
                    blink_timer: BlinkTimer::start(),
                };
            }
            GameInput::Left | GameInput::Right => {}
        }
        if previous_cursor_position != self.cursor_position.enemy_group_position {
            self.battle_phase = BattlePhase::AttackEnemySelect {
                blink_timer: BlinkTimer::start(),
            };
        }
    }

    fn handle_command_display_battle_message(&mut self, show_next: bool, input: GameInput) {
        match input {
            GameInput::Confirm => {
                if show_next {
                    match self.world.check_battle_result() {
                        Some(result) => {
                            self.battle_phase = BattlePhase::DisplayBattleResult {
                                battle_result: result,
                                blink_timer: BlinkTimer::start(),
                            };
                        }
                        None => {
                            self.cursor_position.reset();
                            self.battle_phase = BattlePhase::CommandSelect {
                                blink_timer: BlinkTimer::start(),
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

enum BattleEvent {
    /// 戦闘メッセージ
    Message {
        text: String,
        effect: Option<Effect>,
    },
    /// メッセージをクリア
    PageBreak,
}

impl BattleEvent {
    fn message(text: String, effect: Option<Effect>) -> Self {
        BattleEvent::Message { text, effect }
    }
}

enum BattlePhase {
    /// コマンド選択
    CommandSelect { blink_timer: BlinkTimer },
    /// こうげきの敵選択
    AttackEnemySelect { blink_timer: BlinkTimer },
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

enum Command {
    Attack,
    Magic,
    Flee,
}

impl Command {
    const ALL: [Command; 3] = [Command::Attack, Command::Magic, Command::Flee];

    fn display_name(&self) -> &'static str {
        match self {
            Command::Attack => "たたかう",
            Command::Magic => "じゅもん",
            Command::Flee => "にげる",
        }
    }
}

#[derive(Default)]
struct CursorPosition {
    command_position: usize,
    enemy_group_position: usize,
}

impl CursorPosition {
    fn reset(&mut self) {
        self.command_position = 0;
        self.enemy_group_position = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::enemies::EnemyGroupId;
    use super::*;

    #[test]
    fn quit_sets_should_quit() {
        let mut app = App::default();
        app.handle_input(Some(Input::System(SystemInput::Quit)));
        assert!(app.should_quit);
    }

    #[test]
    fn down_moves_command_cursor() {
        let mut app = App::default();
        app.handle_input(Some(Input::Game(GameInput::Down)));
        assert_eq!(app.cursor_position.command_position, 1);
    }

    #[test]
    fn up_moves_command_cursor() {
        let mut app = App::default();
        app.cursor_position.command_position = 1;
        app.handle_input(Some(Input::Game(GameInput::Up)));
        assert_eq!(app.cursor_position.command_position, 0);
    }

    #[test]
    fn up_at_top_stays_at_top() {
        let mut app = App::default();
        app.handle_input(Some(Input::Game(GameInput::Up)));
        assert_eq!(app.cursor_position.command_position, 0);
    }

    #[test]
    fn down_at_bottom_stays_at_bottom() {
        let mut app = App::default();
        let last = Command::ALL.len() - 1;
        app.cursor_position.command_position = last;
        app.handle_input(Some(Input::Game(GameInput::Down)));
        assert_eq!(app.cursor_position.command_position, last);
    }

    #[test]
    fn confirm_attack_moves_to_enemy_select() {
        let mut app = App::default();
        // 初期位置は先頭の「たたかう」
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        assert!(matches!(
            app.battle_phase,
            BattlePhase::AttackEnemySelect { .. }
        ));
    }

    #[test]
    fn cancel_in_enemy_select_returns_to_command_select() {
        let mut app = App {
            battle_phase: BattlePhase::AttackEnemySelect {
                blink_timer: BlinkTimer::start(),
            },
            ..App::default()
        };
        app.handle_input(Some(Input::Game(GameInput::Cancel)));
        assert!(matches!(
            app.battle_phase,
            BattlePhase::CommandSelect { .. }
        ));
    }

    #[test]
    fn confirm_in_enemy_select_moves_to_display_message() {
        let mut app = App {
            battle_phase: BattlePhase::AttackEnemySelect {
                blink_timer: BlinkTimer::start(),
            },
            ..App::default()
        };
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleMessage { .. }
        ));
    }

    #[test]
    fn confirm_in_display_message_returns_to_command_select() {
        let mut app = all_messages_shown_app();
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        assert!(matches!(
            app.battle_phase,
            BattlePhase::CommandSelect { .. }
        ));
    }

    #[test]
    fn confirm_in_display_message_moves_to_win_result_when_all_enemies_defeated() {
        let mut app = all_messages_shown_app();
        for enemy in app
            .world
            .enemy_groups
            .iter_mut()
            .flat_map(|g| &mut g.enemies)
        {
            enemy.is_dead = true;
        }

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
        for member in &mut app.world.party_members {
            member.is_dead = true;
        }

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleResult {
                battle_result: BattleResult::Lose,
                ..
            }
        ));
    }

    #[test]
    fn confirm_in_display_message_resets_cursor_position() {
        let mut app = all_messages_shown_app();
        app.cursor_position = CursorPosition {
            command_position: 1,
            enemy_group_position: 1,
        };
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        assert_eq!(app.cursor_position.command_position, 0);
        assert_eq!(app.cursor_position.enemy_group_position, 0);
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
                    effect: Some(Effect::Damage {
                        unit: GameUnit::Enemy {
                            group_id: EnemyGroupId(0),
                            index: 0,
                        },
                        amount: 5,
                    }),
                },
            ],
            vec![],
        );
        let full_hp = app.world.enemy_groups[0].enemies[0].vitals.hp.current;

        // 1行目が出た時点では、まだ HP は変わらない
        let first_shown_at = base + INITIAL_MESSAGE_INTERVAL + ONE_MS;
        app.update(first_shown_at);
        assert_eq!(shown(&app).0, vec!["ゆうしゃのこうげき！"]);
        assert_eq!(
            app.world.enemy_groups[0].enemies[0].vitals.hp.current,
            full_hp
        );

        // ダメージの行が出た瞬間に HP が減る
        app.update(first_shown_at + MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0.len(), 2);
        assert_eq!(
            app.world.enemy_groups[0].enemies[0].vitals.hp.current,
            full_hp - 5
        );
    }
}
