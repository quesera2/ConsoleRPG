use crate::app::display_state::{EnemyDisplayState, EnemyDisplayStatesExt, MAX_SHAKE_OFFSET};
use crate::app::{App, BattlePhase, MemberCommand, MemberCommandInputPhase, PartyCommand};
use crate::game::battle::BattleResult;
use crate::game::enemies::{EnemyArt, EnemyGroup, EnemyId};
use crate::game::world::World;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Flex, Layout, Margin, Rect, Spacing};
use ratatui::style::{Color, Style};
use ratatui::symbols::merge::MergeStrategy;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, LineGauge, Padding, Paragraph, Widget};
use std::collections::HashMap;
use std::time::Instant;

const CRITICAL_COLOR: Color = Color::Indexed(221);
const DEAD_COLOR: Color = Color::Indexed(203);

/// ステータス欄の1人あたりの列幅（名前は全角4文字 = 8マスまで）
const STATUS_COLUMN_WIDTH: u16 = 8;
/// ステータス欄の列と列の間隔
const STATUS_COLUMN_SPACING: u16 = 1;

impl Widget for &App {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let now = Instant::now();

        // 最初に領域全体を黒く塗りつぶす
        let style = Style::default().fg(Color::White).bg(Color::Black);
        buf.set_style(area, style);

        // 揺れたときにはみ出さないよう、揺れ幅の分だけ外周に余白を取る
        let (margin_x, margin_y) = MAX_SHAKE_OFFSET;
        let area = area.inner(Margin::new(margin_x, margin_y));

        let [status_area, enemy_area, bottom_area] = Layout::vertical([
            // 枠線3本（上・区切り・下） + 名前1行 + HP/MP 2行
            Constraint::Length(6),
            Constraint::Fill(1),
            Constraint::Length(6),
        ])
        .areas(area);

        // 味方がダメージを受けたら、敵以外のウィンドウを揺らす
        let shake = self.party_display_state.shake_offset(now);
        let status_area = status_area.offset(shake);
        let bottom_area = bottom_area.offset(shake);

        // ステータスに応じて文字色を変更する
        let fg_color = if self.world.state.has_dead_member() {
            DEAD_COLOR
        } else if self.world.state.has_critical_member() {
            CRITICAL_COLOR
        } else {
            Color::White
        };
        let window_style = style.fg(fg_color);
        for window_area in [status_area, bottom_area] {
            buf.set_style(window_area, window_style);
        }
        render_status(&self.world, status_area, buf);
        render_enemies(
            &self.world,
            &self.enemy_display_states,
            now,
            enemy_area,
            buf,
        );
        match &self.battle_phase {
            BattlePhase::PartyCommandSelect {
                blink_timer,
                cursor_position,
            } => {
                render_party_command(
                    blink_timer.is_on().then_some(*cursor_position),
                    bottom_area,
                    buf,
                );
            }
            BattlePhase::MemberCommandInput {
                blink_timer,
                selected_phase,
                ..
            } => {
                let name = self
                    .current_input_member()
                    .map(|member_id| self.world.name(member_id.into()))
                    .unwrap_or_default();
                match selected_phase {
                    MemberCommandInputPhase::CommandSelect { cursor_position } => {
                        render_member_command(
                            &name,
                            blink_timer.is_on().then_some(*cursor_position),
                            window_style,
                            bottom_area,
                            buf,
                        );
                    }
                    MemberCommandInputPhase::AttackEnemySelect {
                        selected_command,
                        cursor_position,
                    } => {
                        // 選んだコマンドの位置には、点滅しないカーソルを残す
                        let selected_position = MemberCommand::ALL
                            .iter()
                            .position(|c| c == selected_command);
                        let member_command_width = render_member_command(
                            &name,
                            selected_position,
                            window_style,
                            bottom_area,
                            buf,
                        );
                        render_enemy_list(
                            &self.active_enemy_groups(),
                            blink_timer.is_on().then_some(*cursor_position),
                            member_command_width,
                            bottom_area,
                            buf,
                        );
                    }
                }
            }
            BattlePhase::DisplayBattleMessage {
                messages,
                show_next,
                blink_timer,
                ..
            } => {
                render_message(
                    messages,
                    *show_next && blink_timer.is_on(),
                    bottom_area,
                    buf,
                );
            }
            BattlePhase::DisplayBattleResult {
                battle_result,
                blink_timer,
            } => {
                let message = match battle_result {
                    BattleResult::Win => "まもののむれをやっつけた！".to_string(),
                    BattleResult::Lose => "ぜんめつした…".to_string(),
                };

                render_message(&[message], blink_timer.is_on(), bottom_area, buf);
            }
        }
    }
}

/// パーティー全員のステータスを、名前の枠と HP/MP の枠に分けて描く
///
/// ```text
/// ┌──────────────────┐
/// │ ゆうしゃ そうりょ │
/// ├──────────────────┤
/// │ HP: 30   HP: 24  │
/// │ MP: 10   MP: 20  │
/// └──────────────────┘
/// ```
fn render_status(world: &World, area: Rect, buf: &mut Buffer) {
    let members = &world.state.party_members;
    let member_count = u16::try_from(members.len()).expect("パーティーの人数は u16 に収まる");

    // 枠の幅：列 × 人数 + 列の間隔 + 左右の余白 + 左右の枠線
    let columns_width =
        STATUS_COLUMN_WIDTH * member_count + STATUS_COLUMN_SPACING * member_count.saturating_sub(1);
    let width = (columns_width + 4).min(area.width);
    let area = Rect { width, ..area };

    // 名前の枠（中身1行）と HP/MP の枠（中身2行）を、境目の枠線1行を重ねて並べる
    let [name_area, vitals_area] = Layout::vertical([Constraint::Length(3), Constraint::Length(4)])
        .spacing(Spacing::Overlap(1))
        .areas(area);

    // 重なった枠線を ├ ┤ につなげる
    let block = Block::bordered()
        .merge_borders(MergeStrategy::Exact)
        .padding(Padding::horizontal(1));
    let name_inner = block.inner(name_area);
    let vitals_inner = block.inner(vitals_area);
    block.clone().render(name_area, buf);
    block.render(vitals_area, buf);

    // 1人あたり固定幅の列。はみ出した名前は列の幅で切れる
    let columns = Layout::horizontal(
        members
            .iter()
            .map(|_| Constraint::Length(STATUS_COLUMN_WIDTH)),
    )
    .spacing(STATUS_COLUMN_SPACING);
    let name_columns = columns.split(name_inner);
    let vitals_columns = columns.split(vitals_inner);

    for ((member, &name_column), &vitals_column) in members
        .iter()
        .zip(name_columns.iter())
        .zip(vitals_columns.iter())
    {
        let name = world.name(member.id.into());
        Line::from(name).render(name_column, buf);

        let hp = Line::from(format!("HP: {hp}", hp = member.vitals.hp.current));
        let mp = Line::from(format!("MP: {mp}", mp = member.vitals.mp.current));
        Paragraph::new(vec![hp, mp]).render(vitals_column, buf);
    }
}

fn render_enemies(
    world: &World,
    enemy_display_states: &HashMap<EnemyId, EnemyDisplayState>,
    now: Instant,
    area: Rect,
    buf: &mut Buffer,
) {
    // ゲージ1行 + 隙間1行 + 本体（一番大きい敵サイズをサーチ）
    let height = world
        .state
        .enemies()
        .map(|e| art_height(e.art()))
        .max()
        .unwrap_or(0)
        + 2;
    let [row] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(area);
    // 個体ごとに1スロット
    let slots = Layout::horizontal(
        world
            .state
            .enemies()
            .map(|e| Constraint::Length(art_width(e.art()))),
    )
    .flex(Flex::Center)
    .spacing(4)
    .split(row);

    for (&slot, enemy) in slots.iter().zip(world.state.enemies()) {
        let enemy_display_state = enemy_display_states.state(enemy.id);

        if !enemy_display_state.is_visible() {
            continue;
        }

        let [gauge_area, _, body_area] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(slot);

        LineGauge::default()
            .ratio(enemy_display_state.displayed_hp_ratio(enemy.vitals.hp.max))
            .label("")
            .filled_style(Style::new().fg(Color::Green))
            .unfilled_style(Style::new().fg(Color::DarkGray))
            .render(gauge_area, buf);

        // 背の低い敵も足元が揃うように、アートを下端に寄せる
        if enemy_display_state.is_art_visible(now) {
            let art = enemy.art();
            let [art_area] = Layout::vertical([Constraint::Length(art_height(art))])
                .flex(Flex::End)
                .areas(body_area);
            Paragraph::new(art.lines).render(art_area, buf);
        }
    }
}

/// 敵のアートの表示幅（一番長い行の幅）
fn art_width(art: &EnemyArt) -> u16 {
    art.lines
        .iter()
        .copied()
        .map(|line| Line::from(line).width())
        .max()
        .and_then(|max| u16::try_from(max).ok())
        .expect("アートは１行以上あり、幅はu16に収まる")
}

/// 敵のアートの高さ（行数）
fn art_height(art: &EnemyArt) -> u16 {
    u16::try_from(art.lines.len()).expect("アートの高さはu16に収まる")
}

/// パーティーコマンド（たたかう・にげる）の枠を、下部の領域の左端に描く
fn render_party_command(cursor_position: Option<usize>, area: Rect, buf: &mut Buffer) {
    let lines = command_lines(PartyCommand::ALL.iter().map(PartyCommand::display_name));
    let width = lines_width(&lines) + 2;
    let [command_area] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Start)
        .areas(area);
    render_command_list(
        Block::bordered().title("コマンド"),
        lines,
        cursor_position,
        command_area,
        buf,
    );
}

/// 入力中のメンバーの名前とキャラコマンドを、区切り線でつないだ1つの枠として描く
///
/// 下端を下部の領域にそろえ、収まらない分は上（戦闘エリア）にはみ出す。
/// 描いた枠の幅を返す
///
/// ```text
/// ┌────────┐
/// │ゆうしゃ│
/// ├────────┤
/// │▶こうげき│
/// │  じゅもん│
/// │  ぼうぎょ│
/// │  どうぐ  │
/// └────────┘
/// ```
fn render_member_command(
    name: &str,
    cursor_position: Option<usize>,
    window_style: Style,
    area: Rect,
    buf: &mut Buffer,
) -> u16 {
    let lines = command_lines(MemberCommand::ALL.iter().map(MemberCommand::display_name));
    let name_line = Line::from(name).centered();

    // 枠線2本 + 中身（コマンドと名前の長い方）
    let width = (lines_width(&lines).max(lines_width(std::slice::from_ref(&name_line))) + 2)
        .min(area.width);
    let commands_height = u16::try_from(lines.len()).expect("コマンドの数は u16 に収まる") + 2;
    // 名前の枠（中身1行）とコマンドの枠を、境目の枠線1行を重ねて並べる
    let height = 3 + commands_height - 1;

    // 下端をそろえて、はみ出す分は上に伸ばす。画面の外には出さない
    let window_area = Rect {
        x: area.x,
        y: area.bottom().saturating_sub(height),
        width,
        height,
    }
    .intersection(*buf.area());

    // 下にある敵の絵が透けないように、塗りつぶしてから描く
    Clear.render(window_area, buf);
    buf.set_style(window_area, window_style);

    let [name_area, commands_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Length(commands_height)])
            .spacing(Spacing::Overlap(1))
            .areas(window_area);

    // 重なった枠線を ├ ┤ につなげる
    let block = Block::bordered().merge_borders(MergeStrategy::Exact);
    let name_inner = block.inner(name_area);
    block.clone().render(name_area, buf);
    name_line.render(name_inner, buf);
    render_command_list(block, lines, cursor_position, commands_area, buf);

    width
}

/// 枠付きのコマンド一覧を描き、カーソル位置の行に ▶ を出す
fn render_command_list(
    block: Block,
    lines: Vec<Line<'static>>,
    cursor_position: Option<usize>,
    area: Rect,
    buf: &mut Buffer,
) {
    let inner = block.inner(area);
    block.render(area, buf);
    Paragraph::new(lines).render(inner, buf);
    if let Some(cursor_position) = cursor_position
        && let Some(cursor_row) = inner.rows().nth(cursor_position)
    {
        Line::from("▶").render(cursor_row, buf)
    }
}

/// 敵グループの一覧を、左側のコマンドの枠（幅 `command_width`）の右隣に描く
fn render_enemy_list(
    enemy_groups: &[&EnemyGroup],
    cursor_position: Option<usize>,
    command_width: u16,
    area: Rect,
    buf: &mut Buffer,
) {
    let [_, enemy_list_area] =
        Layout::horizontal([Constraint::Length(command_width + 2), Constraint::Fill(1)])
            .areas(area);

    let enemy_list_area = Rect {
        // 元の確保した高さより大きくならないようにする
        height: enemy_list_area.height.min(
            u16::try_from(enemy_groups.len()).expect("同時に存在する敵の数は u16 に収まる") + 2,
        ),
        ..enemy_list_area
    };
    let enemy_list = Block::bordered();
    let enemy_inner = enemy_list.inner(enemy_list_area);

    enemy_list.render(enemy_list_area, buf);

    let diff = u32::from('０') - u32::from('0');
    for (row, group) in enemy_inner.rows().zip(enemy_groups) {
        // 同じ行に左寄せと右寄せで重ねて描く
        Line::from(format!("  {name}", name = group.name()))
            .left_aligned()
            .render(row, buf);
        let count = group
            .living_enemy_count()
            .to_string()
            .chars()
            .map(|c| char::from_u32(u32::from(c) + diff).expect("０〜９の範囲に必ず収まる"))
            .collect::<String>();
        Line::from(format!("ー　{count}ひき "))
            .right_aligned()
            .render(row, buf);
    }

    if let Some(cursor_position) = cursor_position
        && let Some(cursor_row) = enemy_inner.rows().nth(cursor_position)
    {
        Line::from("▶").render(cursor_row, buf)
    }
}

fn render_message(lines: &[String], show_next: bool, area: Rect, buf: &mut Buffer) {
    let area = area.inner(Margin::new(4, 0));
    let text: Vec<Line> = lines.iter().map(|line| Line::from(line.as_str())).collect();
    Paragraph::new(text)
        .block(Block::bordered().padding(Padding::horizontal(2)))
        .render(area, buf);

    // ▼は本文と重ならないように、右側の余白の最下行に描く
    let next_area = area.inner(Margin::new(2, 1));
    if show_next && let Some(row) = next_area.rows().next_back() {
        Line::from("▼").right_aligned().render(row, buf);
    }
}

/// カーソルの ▶ を置く余白をつけたコマンドの行
fn command_lines(names: impl Iterator<Item = &'static str>) -> Vec<Line<'static>> {
    names.map(|name| Line::from(format!("  {name}"))).collect()
}

/// 行の表示幅の最大
fn lines_width(lines: &[Line]) -> u16 {
    let width = lines.iter().map(Line::width).max().unwrap_or(0);
    u16::try_from(width).unwrap_or(u16::MAX)
}
