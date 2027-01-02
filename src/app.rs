mod display_state;
mod input;
mod timer;
mod ui;

use crate::game::battle::{BattleEvent, BattleResult, check_battle_result};
use crate::game::condition::create_conditions;
use crate::game::enemies::{EnemyGroup, EnemyId, create_enemy_groups};
use crate::game::party::create_party_data;
use crate::game::skill::create_skills;
use crate::game::world::{GameUnit, HpChangedReason, MessageEffect, World};
use crossterm::event;
use display_state::{EnemyDisplayState, EnemyDisplayStatesExt, PartyDisplayState};
use input::{GameInput, Input, MemberCommandInput, PartyCommandSelect, SystemInput};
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

/// 呪文一覧を何列で並べるか（入力と描画の両方で使う）
const SPELL_COLUMNS: usize = 2;
const TICK_INTERVAL: Duration = Duration::from_millis(1000 / TICK_RATE);

const INITIAL_MESSAGE_INTERVAL: Duration = Duration::from_millis(200);
const MESSAGE_INTERVAL: Duration = Duration::from_millis(400);
const PAGE_BREAK_INTERVAL: Duration = Duration::from_millis(600);
const INTERVAL_NONE: Duration = Duration::ZERO;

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
        Self::with_enemy_groups(create_enemy_groups())
    }
}

impl App {
    /// 出現する敵のグループを指定して作る
    fn with_enemy_groups(enemy_groups: Vec<EnemyGroup>) -> Self {
        let world = World::new(
            create_party_data(),
            create_skills(),
            create_conditions(),
            enemy_groups,
        );
        let enemy_display_states = world
            .state
            .enemies()
            .map(|e| (e.id, EnemyDisplayState::new(e.vitals.hp.current)))
            .collect();

        Self {
            world,
            party_display_state: PartyDisplayState::new(),
            enemy_display_states,
            battle_phase: BattlePhase::PartyCommandSelect(PartyCommandSelect::new()),
            should_quit: false,
            rng: StdRng::try_from_rng(&mut SysRng).expect("起動時に乱数のシードを取得できるはず"),
        }
    }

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
        match &mut self.battle_phase {
            BattlePhase::DisplayBattleMessage(display_message) => {
                display_message.advance(now, |effect| {
                    Self::apply_effect(
                        &mut self.world,
                        &mut self.party_display_state,
                        &mut self.enemy_display_states,
                        effect,
                        now,
                    )
                })
            }
            BattlePhase::PartyCommandSelect(_)
            | BattlePhase::MemberCommandInput(_)
            | BattlePhase::DisplayBattleResult(_)
            | BattlePhase::Finished => {}
        }

        for enemy in self.world.state.enemies() {
            let display_state = self.enemy_display_states.state_mut(enemy.id);

            display_state.update_displayed_hp(enemy.vitals.hp.current, now);
        }
    }

    fn apply_effect(
        world: &mut World,
        party_display_state: &mut PartyDisplayState,
        enemy_display_states: &mut HashMap<EnemyId, EnemyDisplayState>,
        effect: MessageEffect,
        now: Instant,
    ) {
        let target = effect.target();

        // Effect を反映する前後の状態を保持しておき、変化が起きたらその時間を保持する
        let previous_hp = world.state.hp(target);
        world.state.apply(effect);
        let after_hp = world.state.hp(target);

        let reason = HpChangedReason::between(previous_hp.current, after_hp.current, effect);
        if let Some(reason) = reason {
            match target {
                GameUnit::Party { .. } => {
                    party_display_state.record_hp_change(reason, now);
                }
                GameUnit::Enemy { enemy_id } => {
                    let display_state = enemy_display_states.state_mut(enemy_id);
                    display_state.record_hp_change(reason, now);
                }
            }
        }
    }

    fn draw(&self, terminal: &mut DefaultTerminal) -> io::Result<()> {
        terminal.draw(|frame| frame.render_widget(self, frame.area()))?;
        Ok(())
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
        let game_input = match input {
            Input::System(SystemInput::Quit) => {
                self.should_quit = true;
                return;
            }
            Input::Game(game_input) => game_input,
        };

        // 各状態は、BattlePhase のバリアントが変わるときだけ次の状態を返す（そのままなら None）。
        // battle_phase を借りている間は代入できないので、match を抜けてから1か所で代入する
        let next_phase = match &mut self.battle_phase {
            BattlePhase::PartyCommandSelect(party_select) => party_select.handle_input(game_input),
            BattlePhase::MemberCommandInput(member_input) => {
                member_input.handle_input(&self.world, &mut self.rng, game_input)
            }
            BattlePhase::DisplayBattleMessage(display_message) => {
                display_message.handle_input(&self.world, game_input)
            }
            BattlePhase::DisplayBattleResult(display_result) => {
                display_result.handle_input(game_input)
            }
            BattlePhase::Finished => None,
        };
        if let Some(next_phase) = next_phase {
            self.battle_phase = next_phase;
        }

        // 戦闘が終わったあとにどうするかは App が決める。今は戦闘1回でゲームを終了する
        if matches!(self.battle_phase, BattlePhase::Finished) {
            self.should_quit = true;
        }
    }
}

/// 戦闘メッセージの表示
struct DisplayBattleMessage {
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
}

impl DisplayBattleMessage {
    fn new(pending_events: VecDeque<BattleEvent>) -> Self {
        Self {
            pending_events,
            messages: Vec::new(),
            last_shown_at: Instant::now(),
            show_next: false,
            blink_timer: BlinkTimer::start(),
        }
    }

    /// 時間が来ていればメッセージを1行進める
    fn advance(&mut self, now: Instant, apply_effect: impl FnOnce(MessageEffect)) {
        let is_screen_empty = self.messages.is_empty();
        let wait_time = match (self.pending_events.front(), is_screen_empty) {
            (Some(BattleEvent::Message { .. }), true) => INITIAL_MESSAGE_INTERVAL,
            (Some(BattleEvent::ClearDetails | BattleEvent::ClearAll) | None, true) => INTERVAL_NONE,
            (Some(BattleEvent::Message { .. } | BattleEvent::ClearDetails) | None, false) => {
                MESSAGE_INTERVAL
            }
            (Some(BattleEvent::ClearAll), false) => PAGE_BREAK_INTERVAL,
            (Some(BattleEvent::Effect { .. }), _) => INTERVAL_NONE,
        };
        if self.show_next || now.duration_since(self.last_shown_at) <= wait_time {
            return;
        }
        match self.pending_events.pop_front() {
            Some(BattleEvent::Message { text }) => {
                self.messages.push(text);
                self.last_shown_at = now;
            }
            Some(BattleEvent::ClearDetails) => {
                self.messages.truncate(1);
                self.last_shown_at = now;
            }
            Some(BattleEvent::ClearAll) => {
                self.messages.clear();
                self.last_shown_at = now;
            }
            Some(BattleEvent::Effect { effect }) => {
                apply_effect(effect);
            }
            None => {
                self.show_next = true;
                self.blink_timer = BlinkTimer::start();
            }
        }
    }

    fn handle_input(&self, world: &World, input: GameInput) -> Option<BattlePhase> {
        match input {
            GameInput::Confirm if self.show_next => match check_battle_result(world) {
                Some(result) => Some(BattlePhase::DisplayBattleResult(DisplayBattleResult::new(
                    result,
                ))),
                None => Some(BattlePhase::PartyCommandSelect(PartyCommandSelect::new())),
            },
            GameInput::Confirm
            | GameInput::Up
            | GameInput::Down
            | GameInput::Left
            | GameInput::Right
            | GameInput::Cancel => None,
        }
    }
}

/// 戦闘結果の表示
struct DisplayBattleResult {
    blink_timer: BlinkTimer,
    battle_result: BattleResult,
}

impl DisplayBattleResult {
    fn new(battle_result: BattleResult) -> Self {
        Self {
            blink_timer: BlinkTimer::start(),
            battle_result,
        }
    }

    fn handle_input(&self, input: GameInput) -> Option<BattlePhase> {
        match input {
            GameInput::Confirm => Some(BattlePhase::Finished),
            GameInput::Up
            | GameInput::Down
            | GameInput::Left
            | GameInput::Right
            | GameInput::Cancel => None,
        }
    }
}

enum BattlePhase {
    /// パーティーコマンド選択
    PartyCommandSelect(PartyCommandSelect),
    /// キャラコマンド選択
    MemberCommandInput(MemberCommandInput),
    /// 戦闘メッセージ表示
    DisplayBattleMessage(DisplayBattleMessage),
    /// 戦闘結果表示
    DisplayBattleResult(DisplayBattleResult),
    /// 戦闘が終わった（アプリを終了する）
    Finished,
}

#[cfg(test)]
mod tests {
    use super::input::{CommandSelect, PartyCommand};
    use super::*;
    use crate::game::battle::{GameAction, Selection};
    use crate::game::party::PartyMemberId;
    use crate::game::skill::Cost;
    use crate::game::skill::SkillId;
    use crate::game::skill::{NORMAL_ATTACK_SKILL_ID, TargetScope};
    use crate::game::test_data::{test_world, test_world_with_two_groups};

    /// テスト用の App。敵はテスト敵3体の1グループ
    fn test_app() -> App {
        app_with_world(test_world())
    }

    /// 本番のマスターで作られる World を、`world` に差し替えた App
    fn app_with_world(world: World) -> App {
        let enemy_display_states = world
            .state
            .enemies()
            .map(|e| (e.id, EnemyDisplayState::new(e.vitals.hp.current)))
            .collect();
        App {
            world,
            enemy_display_states,
            ..App::default()
        }
    }

    #[test]
    fn quit_sets_should_quit() {
        let mut app = test_app();
        app.handle_input(Some(Input::System(SystemInput::Quit)));
        assert!(app.should_quit);
    }

    // --- パーティーコマンド選択 ---

    #[test]
    fn down_moves_party_command_cursor() {
        let mut app = test_app();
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
        let mut app = test_app();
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
        let mut app = test_app();
        // 初期位置は先頭の「たたかう」
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        let (input_stack, selected_commands) = member_input(&app);
        assert_eq!(input_stack, &vec![command_select(0)]);
        assert!(selected_commands.is_empty());
        assert_eq!(current_input_member(&app), Some(member_id(&app, 0)));
    }

    // --- キャラコマンド選択 ---

    #[test]
    fn down_in_member_command_select_moves_cursor_and_keeps_stack() {
        let app = test_app();
        let stack = vec![attack_action(&app, 0)];
        let mut app = member_command_app(vec![command_select(0)], stack);
        app.handle_input(Some(Input::Game(GameInput::Down)));
        let (input_stack, selected_commands) = member_input(&app);
        // 一番上を置き換えるだけで、積み増さない
        assert_eq!(input_stack, &vec![command_select(1)]);
        assert_eq!(selected_commands.len(), 1);
    }

    #[test]
    fn confirm_attack_in_member_command_select_moves_to_enemy_select() {
        let mut app = member_command_app(vec![command_select(0)], vec![]);
        // 初期位置は先頭の「こうげき」
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        let (input_stack, _) = member_input(&app);
        // コマンド選択の上に、通常攻撃を持った敵選択が積まれる
        assert_eq!(
            input_stack,
            &vec![
                command_select(0),
                CommandSelect::Enemy {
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
        let app = test_app();
        let stack = vec![attack_action(&app, 0)];
        let mut app = member_command_app(vec![command_select(1)], stack);
        assert_eq!(current_input_member(&app), Some(member_id(&app, 1)));

        app.handle_input(Some(Input::Game(GameInput::Cancel)));

        let (input_stack, selected_commands) = member_input(&app);
        // 前のメンバーの入力はコマンド選択から作り直す
        assert_eq!(input_stack, &vec![command_select(0)]);
        assert!(selected_commands.is_empty());
        assert_eq!(current_input_member(&app), Some(member_id(&app, 0)));
    }

    // --- 敵選択 ---

    #[test]
    fn down_in_enemy_select_moves_cursor() {
        // カーソルを動かせるよう、敵を2グループにする
        let mut app = App {
            battle_phase: member_command_app(enemy_select(0), vec![]).battle_phase,
            ..app_with_world(test_world_with_two_groups())
        };

        app.handle_input(Some(Input::Game(GameInput::Down)));
        let (input_stack, _) = member_input(&app);
        // 下のコマンド選択はそのままで、一番上のカーソルだけ動く
        assert_eq!(input_stack, &enemy_select(1));
    }

    #[test]
    fn cancel_in_enemy_select_returns_to_same_member_command_select() {
        let app = test_app();
        let stack = vec![attack_action(&app, 0)];
        let mut app = member_command_app(enemy_select(1), stack);
        app.handle_input(Some(Input::Game(GameInput::Cancel)));
        let (input_stack, selected_commands) = member_input(&app);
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

        let (input_stack, selected_commands) = member_input(&app);
        // 次のメンバーはコマンド選択だけのスタックから始まる
        assert_eq!(input_stack, &vec![command_select(0)]);
        assert_eq!(selected_commands.len(), 1);
        assert_eq!(selected_commands[0].actor, GameUnit::from(first));
        assert_eq!(selected_commands[0].skill_id, NORMAL_ATTACK_SKILL_ID);
        assert!(matches!(
            selected_commands[0].selection,
            Selection::EnemyGroup(id) if id == group_id
        ));
        assert_eq!(current_input_member(&app), Some(member_id(&app, 1)));
    }

    #[test]
    fn confirm_in_enemy_select_by_last_member_moves_to_display_message() {
        let app = test_app();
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
        assert_eq!(current_input_member(&app), Some(member_id(&app, 1)));

        // 生きているのは2人目だけなので、決定したらターン解決へ進む
        app.handle_input(Some(Input::Game(GameInput::Confirm)));
        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleMessage { .. }
        ));
    }

    // --- 呪文選択 ---

    /// 「じゅもん」のカーソル位置（コマンドの2番目）
    const MAGIC_POSITION: usize = 1;

    /// index 番目のメンバーが覚えている呪文
    fn learned_spells(app: &App, index: usize) -> Vec<SkillId> {
        app.world.learned_spell_ids(member_id(app, index))
    }

    /// 2人目（テスト魔法使い）のコマンド入力中の App。1人目の行動は決定済み
    fn mage_app(selected_input_stack: Vec<CommandSelect>) -> App {
        let app = test_app();
        let selected_commands = vec![attack_action(&app, 0)];
        member_command_app(selected_input_stack, selected_commands)
    }

    /// テスト魔法使いが「じゅもん」を選んで呪文一覧を開いたところ
    fn mage_spell_select(app: &App, cursor_position: usize) -> CommandSelect {
        CommandSelect::Spell {
            cursor_position,
            spell_list: learned_spells(app, 1),
        }
    }

    #[test]
    fn confirm_magic_pushes_spell_select_with_learned_spells() {
        let mut app = mage_app(vec![command_select(MAGIC_POSITION)]);
        let spells = learned_spells(&app, 1);
        assert!(!spells.is_empty(), "テスト魔法使いは呪文を覚えている");

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        let (input_stack, _) = member_input(&app);
        assert_eq!(
            input_stack,
            &vec![
                command_select(MAGIC_POSITION),
                CommandSelect::Spell {
                    cursor_position: 0,
                    spell_list: spells,
                },
            ]
        );
    }

    #[test]
    fn empty_spell_list_ignores_down_and_confirm() {
        // いまは呪文を覚えていないメンバーがいないので、空の呪文一覧を直接積んで確かめる
        let mut app = member_command_app(
            vec![
                command_select(MAGIC_POSITION),
                CommandSelect::Spell {
                    cursor_position: 0,
                    spell_list: vec![],
                },
            ],
            vec![],
        );

        // 空の一覧で下キーを押しても panic せず、カーソルは動かない
        app.handle_input(Some(Input::Game(GameInput::Down)));
        // 選べる呪文がないので、決定しても何も起きない
        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        let (input_stack, selected_commands) = member_input(&app);
        assert_eq!(
            input_stack,
            &vec![
                command_select(MAGIC_POSITION),
                CommandSelect::Spell {
                    cursor_position: 0,
                    spell_list: vec![],
                },
            ]
        );
        assert!(selected_commands.is_empty());
    }

    #[test]
    fn confirm_single_target_spell_pushes_enemy_select_with_spell() {
        let app = test_app();
        let spell_select = mage_spell_select(&app, 0);
        let mut app = mage_app(vec![command_select(MAGIC_POSITION), spell_select.clone()]);
        let spell_id = learned_spells(&app, 1)[0];

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        let (input_stack, _) = member_input(&app);
        // 呪文一覧の上に、選んだ呪文を持った敵選択が積まれる
        assert_eq!(
            input_stack,
            &vec![
                command_select(MAGIC_POSITION),
                spell_select,
                CommandSelect::Enemy {
                    cursor_position: 0,
                    skill_id: spell_id,
                },
            ]
        );
    }

    /// 呪文一覧のカーソル位置
    fn spell_cursor(app: &App) -> usize {
        let (input_stack, _) = member_input(app);
        input_stack
            .last()
            .expect("入力スタックは空にならない")
            .cursor_position()
    }

    #[test]
    fn right_and_left_in_spell_select_move_between_columns() {
        let app = test_app();
        assert!(
            learned_spells(&app, 1).len() >= 2,
            "テスト魔法使いは呪文を2つ以上覚えている"
        );
        let mut app = mage_app(vec![
            command_select(MAGIC_POSITION),
            mage_spell_select(&app, 0),
        ]);

        app.handle_input(Some(Input::Game(GameInput::Right)));
        assert_eq!(spell_cursor(&app), 1);

        // 右端の列からは、それ以上右に動かない
        app.handle_input(Some(Input::Game(GameInput::Right)));
        assert_eq!(spell_cursor(&app), 1);

        app.handle_input(Some(Input::Game(GameInput::Left)));
        assert_eq!(spell_cursor(&app), 0);

        // 左端の列からは、それ以上左に動かない
        app.handle_input(Some(Input::Game(GameInput::Left)));
        assert_eq!(spell_cursor(&app), 0);
    }

    #[test]
    fn up_and_down_in_spell_select_move_between_rows() {
        let app = test_app();
        assert!(
            learned_spells(&app, 1).len() > SPELL_COLUMNS,
            "テスト魔法使いの呪文は2段目まである"
        );
        let mut app = mage_app(vec![
            command_select(MAGIC_POSITION),
            mage_spell_select(&app, 0),
        ]);

        // 下の段の同じ列へ動き、上で戻る
        app.handle_input(Some(Input::Game(GameInput::Down)));
        assert_eq!(spell_cursor(&app), SPELL_COLUMNS);

        app.handle_input(Some(Input::Game(GameInput::Up)));
        assert_eq!(spell_cursor(&app), 0);
    }

    #[test]
    fn up_and_down_in_spell_select_stay_when_no_row() {
        let base = test_app();
        let last = learned_spells(&base, 1)
            .len()
            .checked_sub(1)
            .expect("テスト魔法使いは呪文を覚えている");

        // 1段目の上には何もないので、上には動かない
        let mut app = mage_app(vec![
            command_select(MAGIC_POSITION),
            mage_spell_select(&base, 0),
        ]);
        app.handle_input(Some(Input::Game(GameInput::Up)));
        assert_eq!(spell_cursor(&app), 0);

        // 最後の呪文の下には何もないので、下には動かない
        let mut app = mage_app(vec![
            command_select(MAGIC_POSITION),
            mage_spell_select(&base, last),
        ]);
        app.handle_input(Some(Input::Game(GameInput::Down)));
        assert_eq!(spell_cursor(&app), last);
    }

    #[test]
    fn confirm_spell_without_enough_mp_does_nothing() {
        let app = test_app();
        let spell_select = mage_spell_select(&app, 0);
        let mut app = mage_app(vec![command_select(MAGIC_POSITION), spell_select.clone()]);
        // 一覧の先頭の呪文（テスト単体攻撃）の消費MPに1足りない
        let spell_id = learned_spells(&app, 1)[0];
        let Some(Cost::Mp(cost)) = app.world.skill(spell_id).cost else {
            panic!("先頭の呪文は MP を消費する");
        };
        app.world.state.party_members[1].vitals.mp.current = cost - 1;

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        let (input_stack, selected_commands) = member_input(&app);
        // 敵選択は積まれず、呪文一覧のまま
        assert_eq!(
            input_stack,
            &vec![command_select(MAGIC_POSITION), spell_select]
        );
        assert_eq!(selected_commands.len(), 1);
    }

    #[test]
    fn cancel_in_enemy_select_after_spell_returns_to_spell_select() {
        let app = test_app();
        let spell_select = mage_spell_select(&app, 0);
        let spell_id = learned_spells(&app, 1)[0];
        let mut app = mage_app(vec![
            command_select(MAGIC_POSITION),
            spell_select.clone(),
            CommandSelect::Enemy {
                cursor_position: 0,
                skill_id: spell_id,
            },
        ]);

        app.handle_input(Some(Input::Game(GameInput::Cancel)));

        let (input_stack, selected_commands) = member_input(&app);
        // 呪文一覧に、カーソル位置もそのままで戻る
        assert_eq!(
            input_stack,
            &vec![command_select(MAGIC_POSITION), spell_select]
        );
        assert_eq!(selected_commands.len(), 1);
    }

    #[test]
    fn cancel_in_spell_select_returns_to_command_select_keeping_cursor() {
        let app = test_app();
        let spell_select = mage_spell_select(&app, 0);
        let mut app = mage_app(vec![command_select(MAGIC_POSITION), spell_select]);

        app.handle_input(Some(Input::Game(GameInput::Cancel)));

        let (input_stack, _) = member_input(&app);
        // カーソルは「じゅもん」の位置に残る
        assert_eq!(input_stack, &vec![command_select(MAGIC_POSITION)]);
        assert_eq!(current_input_member(&app), Some(member_id(&app, 1)));
    }

    #[test]
    fn confirm_spell_target_by_last_member_moves_to_display_message() {
        let app = test_app();
        let spell_select = mage_spell_select(&app, 0);
        let spell_id = learned_spells(&app, 1)[0];
        let mut app = mage_app(vec![
            command_select(MAGIC_POSITION),
            spell_select,
            CommandSelect::Enemy {
                cursor_position: 0,
                skill_id: spell_id,
            },
        ]);

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        // テスト魔法使いは最後のメンバーなので、ターンの解決へ進む
        assert!(matches!(
            app.battle_phase,
            BattlePhase::DisplayBattleMessage { .. }
        ));
    }

    // --- 味方選択 ---

    /// index 番目のメンバーが覚えている、味方ひとりを対象にする呪文の、一覧での位置と ID
    fn single_ally_spell(app: &App, index: usize) -> (usize, SkillId) {
        learned_spells(app, index)
            .into_iter()
            .enumerate()
            .find(|&(_, id)| matches!(app.world.skill(id).target, TargetScope::SingleAlly))
            .expect("味方ひとりを対象にする呪文を覚えている")
    }

    /// index 番目のメンバーが、味方ひとりを対象にする呪文を選んで味方選択を開いたところ
    fn member_select(app: &App, index: usize, cursor_position: usize) -> Vec<CommandSelect> {
        let (spell_position, skill_id) = single_ally_spell(app, index);
        vec![
            command_select(MAGIC_POSITION),
            CommandSelect::Spell {
                cursor_position: spell_position,
                spell_list: learned_spells(app, index),
            },
            CommandSelect::PartyMember {
                cursor_position,
                skill_id,
            },
        ]
    }

    #[test]
    fn confirm_single_ally_spell_pushes_member_select_with_spell() {
        let app = test_app();
        let (spell_position, skill_id) = single_ally_spell(&app, 1);
        let spell_select = mage_spell_select(&app, spell_position);
        let mut app = mage_app(vec![command_select(MAGIC_POSITION), spell_select.clone()]);

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        let (input_stack, _) = member_input(&app);
        // 呪文一覧の上に、選んだ呪文を持った味方選択が積まれる
        assert_eq!(
            input_stack,
            &vec![
                command_select(MAGIC_POSITION),
                spell_select,
                CommandSelect::PartyMember {
                    cursor_position: 0,
                    skill_id,
                },
            ]
        );
    }

    #[test]
    fn up_and_down_in_member_select_stay_within_party() {
        let base = test_app();
        let last = base.world.state.party_members.len() - 1;
        assert!(last >= 1, "味方は2人以上いる");
        let mut app = mage_app(member_select(&base, 1, 0));

        // 先頭より上には動かない
        app.handle_input(Some(Input::Game(GameInput::Up)));
        assert_eq!(member_input(&app).0, &member_select(&base, 1, 0));

        // 1つ下へ動く
        app.handle_input(Some(Input::Game(GameInput::Down)));
        assert_eq!(member_input(&app).0, &member_select(&base, 1, 1));

        // 最後の味方より下には動かない
        for _ in 0..=last {
            app.handle_input(Some(Input::Game(GameInput::Down)));
        }
        assert_eq!(member_input(&app).0, &member_select(&base, 1, last));
    }

    #[test]
    fn confirm_in_member_select_pushes_action_with_selected_member() {
        // 1人目（テスト戦士）が、回復呪文の対象に2人目（テスト魔法使い）を選ぶ
        let app = test_app();
        let (_, skill_id) = single_ally_spell(&app, 0);
        let first = member_id(&app, 0);
        let target = member_id(&app, 1);
        let mut app = member_command_app(member_select(&app, 0, 1), vec![]);

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        let (input_stack, selected_commands) = member_input(&app);
        // 次のメンバーはコマンド選択だけのスタックから始まる
        assert_eq!(input_stack, &vec![command_select(0)]);
        assert_eq!(selected_commands.len(), 1);
        assert_eq!(selected_commands[0].actor, GameUnit::from(first));
        assert_eq!(selected_commands[0].skill_id, skill_id);
        assert!(matches!(
            selected_commands[0].selection,
            Selection::PartyMember(id) if id == target
        ));
        assert_eq!(current_input_member(&app), Some(target));
    }

    #[test]
    fn cancel_in_member_select_returns_to_spell_select() {
        let app = test_app();
        let stack = member_select(&app, 1, 1);
        let mut app = mage_app(stack.clone());

        app.handle_input(Some(Input::Game(GameInput::Cancel)));

        let (input_stack, selected_commands) = member_input(&app);
        // 味方選択だけが取り除かれ、呪文一覧にカーソル位置もそのままで戻る
        assert_eq!(input_stack, &stack[..2].to_vec());
        assert_eq!(selected_commands.len(), 1);
    }

    #[test]
    fn confirm_in_member_select_by_last_member_moves_to_display_message() {
        let app = test_app();
        let mut app = mage_app(member_select(&app, 1, 0));

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        // テスト魔法使いは最後のメンバーなので、回復を含むターンの解決へ進む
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
            BattlePhase::DisplayBattleResult(DisplayBattleResult {
                battle_result: BattleResult::Win,
                ..
            })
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
            BattlePhase::DisplayBattleResult(DisplayBattleResult {
                battle_result: BattleResult::Lose,
                ..
            })
        ));
    }

    #[test]
    fn confirm_in_display_result_finishes_battle_and_quits() {
        let mut app = App {
            battle_phase: BattlePhase::DisplayBattleResult(DisplayBattleResult::new(
                BattleResult::Win,
            )),
            ..test_app()
        };

        app.handle_input(Some(Input::Game(GameInput::Confirm)));

        assert!(matches!(app.battle_phase, BattlePhase::Finished));
        // 戦闘が終わったので、App がゲームを終了する
        assert!(app.should_quit);
    }

    /// パーティーコマンド選択中の App を作るヘルパー
    fn party_command_app(cursor_position: usize) -> App {
        App {
            battle_phase: BattlePhase::PartyCommandSelect(PartyCommandSelect {
                blink_timer: BlinkTimer::start(),
                cursor_position,
            }),
            ..test_app()
        }
    }

    /// キャラコマンド入力中の App を作るヘルパー
    fn member_command_app(
        selected_input_stack: Vec<CommandSelect>,
        selected_commands: Vec<GameAction>,
    ) -> App {
        App {
            battle_phase: BattlePhase::MemberCommandInput(MemberCommandInput {
                blink_timer: BlinkTimer::start(),
                selected_input_stack,
                selected_commands,
            }),
            ..test_app()
        }
    }

    fn command_select(cursor_position: usize) -> CommandSelect {
        CommandSelect::Command { cursor_position }
    }

    /// 「こうげき」を選んだ後の敵選択（下にコマンド選択が積まれたスタック）
    fn enemy_select(cursor_position: usize) -> Vec<CommandSelect> {
        vec![
            // 「こうげき」は先頭
            command_select(0),
            CommandSelect::Enemy {
                skill_id: NORMAL_ATTACK_SKILL_ID,
                cursor_position,
            },
        ]
    }

    /// パーティーコマンド選択のカーソル位置を取り出す
    fn party_command_cursor(app: &App) -> usize {
        match &app.battle_phase {
            BattlePhase::PartyCommandSelect(party_select) => party_select.cursor_position,
            _ => panic!("PartyCommandSelect ではない"),
        }
    }

    /// キャラコマンド入力中の入力スタックと、決定済みの行動を取り出す
    fn member_input(app: &App) -> (&Vec<CommandSelect>, &Vec<GameAction>) {
        match &app.battle_phase {
            BattlePhase::MemberCommandInput(member_input) => (
                &member_input.selected_input_stack,
                &member_input.selected_commands,
            ),
            _ => panic!("MemberCommandInput ではない"),
        }
    }

    /// コマンド入力中のメンバー。コマンド入力中でなければ None
    fn current_input_member(app: &App) -> Option<PartyMemberId> {
        match &app.battle_phase {
            BattlePhase::MemberCommandInput(member_input) => {
                Some(member_input.current_input_member(&app.world))
            }
            _ => None,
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
            battle_phase: BattlePhase::DisplayBattleMessage(DisplayBattleMessage {
                pending_events: VecDeque::from([BattleEvent::Message {
                    text: "つぎ".to_string(),
                }]),
                messages: vec!["メッセージ".to_string()],
                blink_timer: BlinkTimer::start(),
                show_next: false,
                last_shown_at: Instant::now(),
            }),
            ..test_app()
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
            battle_phase: BattlePhase::DisplayBattleMessage(DisplayBattleMessage {
                pending_events: VecDeque::default(),
                messages: vec!["メッセージ".to_string()],
                blink_timer: BlinkTimer::start(),
                show_next: true,
                last_shown_at: Instant::now(),
            }),
            ..test_app()
        }
    }

    /// メッセージ表示中の App を作るヘルパー。基準時刻 `base` を返り値でも返す
    fn display_message_app(pending: Vec<BattleEvent>, messages: Vec<&str>) -> (App, Instant) {
        let base = Instant::now();
        let app = App {
            battle_phase: BattlePhase::DisplayBattleMessage(DisplayBattleMessage {
                pending_events: VecDeque::from(pending),
                messages: messages.into_iter().map(String::from).collect(),
                blink_timer: BlinkTimer::start(),
                show_next: false,
                last_shown_at: base,
            }),
            ..test_app()
        };
        (app, base)
    }

    /// 表示済みの行と ▼ を表示するかを取り出す
    fn shown(app: &App) -> (Vec<String>, bool) {
        match &app.battle_phase {
            BattlePhase::DisplayBattleMessage(display_message) => {
                (display_message.messages.clone(), display_message.show_next)
            }
            _ => panic!("DisplayMessage ではない"),
        }
    }

    const ONE_MS: Duration = Duration::from_millis(1);

    #[test]
    fn update_waits_initial_interval_before_first_line() {
        let (mut app, base) = display_message_app(
            vec![BattleEvent::Message {
                text: "1行目".to_string(),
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
                BattleEvent::ClearAll,
                BattleEvent::Message {
                    text: "次のページ".to_string(),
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
    fn update_keeps_first_line_on_clear_details() {
        let (mut app, base) = display_message_app(
            vec![
                BattleEvent::ClearDetails,
                BattleEvent::Message {
                    text: "2体目".to_string(),
                },
            ],
            vec!["となえた！", "1体目"],
        );

        // 詳細を消すのは、ふつうの行と同じ待ち時間が過ぎてから
        app.update(base + MESSAGE_INTERVAL);
        assert_eq!(shown(&app).0, vec!["となえた！", "1体目"]);

        let cleared_at = base + MESSAGE_INTERVAL + ONE_MS;
        app.update(cleared_at);
        assert_eq!(shown(&app).0, vec!["となえた！"]);

        // 1行目が残っているので、次の行は2行目以降と同じ待ち時間で出る
        app.update(cleared_at + MESSAGE_INTERVAL);
        assert_eq!(shown(&app).0, vec!["となえた！"]);

        app.update(cleared_at + MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0, vec!["となえた！", "2体目"]);
    }

    #[test]
    fn update_clear_details_keeps_single_line() {
        // 「となえた！」の直後（最初の対象の前）は、消す詳細がまだない
        let (mut app, base) =
            display_message_app(vec![BattleEvent::ClearDetails], vec!["となえた！"]);

        app.update(base + MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0, vec!["となえた！"]);
    }

    #[test]
    fn update_applies_effect_only_event_without_waiting() {
        let (mut app, base) = display_message_app(
            vec![
                BattleEvent::Effect {
                    effect: MessageEffect::Damage {
                        unit: first_enemy(),
                        amount: 5,
                    },
                },
                BattleEvent::Message {
                    text: "2行目".to_string(),
                },
            ],
            vec!["1行目"],
        );
        let full_hp = app.world.state.hp(first_enemy()).current;

        // 待たずに効果だけが反映され、行は増えない
        app.update(base + ONE_MS);
        assert_eq!(app.world.state.hp(first_enemy()).current, full_hp - 5);
        assert_eq!(shown(&app).0, vec!["1行目"]);

        // 次の行の待ち時間は、1行目が出た時刻から数えたまま
        app.update(base + MESSAGE_INTERVAL);
        assert_eq!(shown(&app).0, vec!["1行目"]);
        app.update(base + MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0, vec!["1行目", "2行目"]);
    }

    #[test]
    fn update_applies_effect_event_just_before_its_line() {
        // TurnResolver は「効果 → メッセージ」の順に積む
        let (mut app, base) = display_message_app(
            vec![
                BattleEvent::Message {
                    text: "テスト戦士のテストこうげき！".to_string(),
                },
                BattleEvent::Effect {
                    effect: MessageEffect::Damage {
                        unit: first_enemy(),
                        amount: 5,
                    },
                },
                BattleEvent::Message {
                    text: "テスト敵Ａに5のダメージを与えた！".to_string(),
                },
            ],
            vec![],
        );
        let full_hp = app.world.state.hp(first_enemy()).current;

        // 1行目が出た時点では、まだ HP は変わらない
        let first_shown_at = base + INITIAL_MESSAGE_INTERVAL + ONE_MS;
        app.update(first_shown_at);
        assert_eq!(shown(&app).0, vec!["テスト戦士のテストこうげき！"]);
        assert_eq!(app.world.state.hp(first_enemy()).current, full_hp);

        // 効果は待ち時間なしで、次の更新で反映される（ダメージの行はまだ出ない）
        app.update(first_shown_at + ONE_MS);
        assert_eq!(app.world.state.hp(first_enemy()).current, full_hp - 5);
        assert_eq!(shown(&app).0.len(), 1);

        // ダメージの行は、1行目から数えた待ち時間のあとに出る
        app.update(first_shown_at + MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0.len(), 2);
    }

    #[test]
    fn update_clears_empty_screen_without_waiting() {
        // 画面が空のときの改ページは、待たずに処理する（ぼうぎょの効果だけが先に積まれたターンなど）
        let (mut app, base) = display_message_app(
            vec![
                BattleEvent::ClearAll,
                BattleEvent::Message {
                    text: "1行目".to_string(),
                },
            ],
            vec![],
        );

        let cleared_at = base + ONE_MS;
        app.update(cleared_at);

        // 1行目は、改ページを処理した時刻から1行目用の待ち時間で出る
        app.update(cleared_at + INITIAL_MESSAGE_INTERVAL);
        assert_eq!(shown(&app).0, Vec::<String>::new());
        app.update(cleared_at + INITIAL_MESSAGE_INTERVAL + ONE_MS);
        assert_eq!(shown(&app).0, vec!["1行目"]);
    }

    #[test]
    fn update_applies_effect_on_empty_screen_without_waiting() {
        let (mut app, base) = display_message_app(
            vec![BattleEvent::Effect {
                effect: MessageEffect::Damage {
                    unit: first_enemy(),
                    amount: 5,
                },
            }],
            vec![],
        );
        let full_hp = app.world.state.hp(first_enemy()).current;

        app.update(base + ONE_MS);

        assert_eq!(app.world.state.hp(first_enemy()).current, full_hp - 5);
        assert_eq!(shown(&app).0, Vec::<String>::new());
    }

    #[test]
    fn update_shows_next_mark_on_empty_screen_without_waiting() {
        let (mut app, base) = display_message_app(vec![], vec![]);

        app.update(base + ONE_MS);

        assert!(shown(&app).1);
    }

    /// 先頭の敵（`test_app` と同じデータの1体目）
    fn first_enemy() -> GameUnit {
        test_app()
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
