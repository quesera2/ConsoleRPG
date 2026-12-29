use crate::app::display_state::{EnemyDisplayState, EnemyDisplayStatesExt, MAX_SHAKE_OFFSET};
use crate::app::input::{CommandSelect, MemberCommand, PartyCommand};
use crate::app::{App, BattlePhase, SPELL_COLUMNS};
use crate::game::battle::BattleResult;
use crate::game::enemies::{EnemyArt, EnemyGroup, EnemyId};
use crate::game::skill::{Cost, Skill};
use crate::game::world::World;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Flex, Layout, Margin, Rect, Spacing};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::merge::MergeStrategy;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, LineGauge, Padding, Paragraph, Widget};
use std::collections::HashMap;
use std::time::Instant;

const CRITICAL_COLOR: Color = Color::Indexed(221);
const DEAD_COLOR: Color = Color::Indexed(203);

// 操作中ではないウィンドウや、使えない項目の色（256色パレット）。
// ANSI の White と Gray は端末の配色テーマによってほぼ同じ色に見えるので、パレットの番号で指定する
/// 通常の白を暗くした色（232〜255 は黒から白への灰色の段階。数字が小さいほど暗い）
const DIMMED_COLOR: Color = Color::Indexed(243);
/// 瀕死の黄を暗くした色
const DIMMED_CRITICAL_COLOR: Color = Color::Indexed(136);
/// 死亡の赤を暗くした色
const DIMMED_DEAD_COLOR: Color = Color::Indexed(131);

/// ステータス欄の1人あたりの列幅（名前は全角4文字 = 8マスまで）
const STATUS_COLUMN_WIDTH: u16 = 8;
/// ステータス欄の列と列の間隔
const STATUS_COLUMN_SPACING: u16 = 1;
/// ステータス欄の HP/MP を、全角何文字の幅で右寄せするか
const STATUS_DIGITS: usize = 3;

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
            BattlePhase::PartyCommandSelect(party_select) => {
                render_party_command(
                    party_select
                        .blink_timer
                        .is_on()
                        .then_some(party_select.cursor_position),
                    bottom_area,
                    buf,
                );
            }
            BattlePhase::MemberCommandInput(member_input) => {
                let blink_timer = &member_input.blink_timer;
                let selected_input_stack = &member_input.selected_input_stack;
                let member_id = member_input.current_input_member(&self.world);
                let name = self.world.name(member_id.into());
                // 下に積まれた画面から順に重ねて描く。
                // 一番上だけが操作中なので、カーソルを点滅させ、それ以外は点滅しないカーソルと一段暗い色で描く
                let top_index = selected_input_stack.len().saturating_sub(1);
                // 直前に描いた枠の右端。次の枠はその右隣に描く
                let mut left_width = 0;
                for (index, phase) in selected_input_stack.iter().enumerate() {
                    let is_top = index == top_index;
                    let style = if is_top {
                        window_style
                    } else {
                        background_window_style(window_style)
                    };
                    let cursor_position = phase.cursor_position();
                    // ▶ を出す位置。一番上だけ点滅させ、消えている間は None
                    let cursor = if is_top {
                        blink_timer.is_on().then_some(cursor_position)
                    } else {
                        Some(cursor_position)
                    };
                    match phase {
                        CommandSelect::Command { .. } => {
                            left_width =
                                render_member_command(&name, cursor, style, bottom_area, buf);
                        }
                        CommandSelect::Enemy { .. } => {
                            render_enemy_list(
                                &self.world.state.active_enemy_groups().collect::<Vec<_>>(),
                                cursor,
                                left_width,
                                style,
                                bottom_area,
                                buf,
                            );
                        }
                        CommandSelect::PartyMember { .. } => {
                            let names: Vec<String> = self
                                .world
                                .state
                                .party_members
                                .iter()
                                .map(|member| self.world.name(member.id.into()))
                                .collect();
                            render_ally_list(&names, cursor, style, bottom_area, buf);
                        }
                        CommandSelect::Spell { spell_list, .. } => {
                            let current_mp = self
                                .world
                                .state
                                .party_members
                                .iter()
                                .find(|member| member.id == member_id)
                                .map_or(0, |member| member.vitals.mp.current);
                            // 使えるかどうかの判定は World に任せ、描画には結果だけを渡す
                            let entries: Vec<SkillEntry> = spell_list
                                .iter()
                                .map(|&spell_id| SkillEntry {
                                    skill: self.world.skill(spell_id),
                                    enabled: self.world.can_use_skill(member_id.into(), spell_id),
                                })
                                .collect();
                            left_width = render_spell_list(
                                &entries,
                                cursor_position,
                                cursor,
                                current_mp,
                                style,
                                bottom_area,
                                buf,
                            );
                        }
                    }
                }
            }
            BattlePhase::DisplayBattleMessage(display_message) => {
                render_message(
                    &display_message.messages,
                    display_message.show_next && display_message.blink_timer.is_on(),
                    bottom_area,
                    buf,
                );
            }
            BattlePhase::DisplayBattleResult(display_result) => {
                let message = match display_result.battle_result {
                    BattleResult::Win => "まもののむれをやっつけた！".to_string(),
                    BattleResult::Lose => "ぜんめつした…".to_string(),
                };

                render_message(
                    &[message],
                    display_result.blink_timer.is_on(),
                    bottom_area,
                    buf,
                );
            }
            // 戦闘が終わったら、すぐにゲームを終了するので下部には何も描かない
            BattlePhase::Finished => {}
        }
    }
}

/// パーティー全員のステータスを、名前の枠と HP/MP の枠に分けて描く
///
/// ```text
/// ┌──────────────────┐
/// │ ゆうしゃ そうりょ │
/// ├──────────────────┤
/// │ Ｈ　３０ Ｈ　２４ │
/// │ Ｍ　１０ Ｍ　２０ │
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

        // 「Ｈ」「Ｍ」と、全角3文字に右寄せした数値で、列の幅（全角4文字）にちょうど収める
        let hp = Line::from(format!(
            "Ｈ{hp}",
            hp = to_fullwidth_digits(member.vitals.hp.current, STATUS_DIGITS)
        ));
        let mp = Line::from(format!(
            "Ｍ{mp}",
            mp = to_fullwidth_digits(member.vitals.mp.current, STATUS_DIGITS)
        ));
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
        Block::bordered(),
        lines,
        cursor_position,
        Rect {
            height: u16::try_from(PartyCommand::ALL.len() + 2)
                .expect("パーティーコマンドはu16に収まる"),
            ..command_area
        },
        buf,
    );
}

/// 操作中ではない（下に積まれた）ウィンドウや、使えない項目のスタイル
///
/// 白・瀕死・死亡の色を、それぞれパレットの暗い色に置き換える。
/// それ以外の色は対応する暗い色がないので、端末の DIM（薄く表示）に任せる
fn background_window_style(window_style: Style) -> Style {
    match window_style.fg {
        Some(Color::White) => window_style.fg(DIMMED_COLOR),
        Some(CRITICAL_COLOR) => window_style.fg(DIMMED_CRITICAL_COLOR),
        Some(DEAD_COLOR) => window_style.fg(DIMMED_DEAD_COLOR),
        _ => window_style.add_modifier(Modifier::DIM),
    }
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

/// スキルとそれが使用可能かどうかの組
#[derive(Clone, Copy)]
struct SkillEntry<'a> {
    skill: &'a Skill,
    enabled: bool,
}

/// 呪文ウィンドウの中身の行数（説明4行 + 区切り線1行 + 消費MP1行）
const SPELL_WINDOW_INNER_HEIGHT: u16 = 6;
/// 呪文の説明の最大行数
const SPELL_DESCRIPTION_HEIGHT: u16 = 4;
/// 呪文ウィンドウを、下部の領域の左右から内側に寄せる幅
const SPELL_WINDOW_INSET: u16 = 4;
/// 呪文ウィンドウ右側（説明と消費MP）の中身の幅（全角7文字）
const SPELL_DETAIL_WIDTH: u16 = 14;
/// 消費MPと現在MPを、それぞれ全角何文字の幅で右寄せするか
const MP_DIGITS: usize = 3;
/// 呪文一覧の列と列の間の余白
const SPELL_COLUMN_SPACING: u16 = 2;

/// 呪文の一覧と、カーソル位置の呪文の説明・消費MPを、下部の領域の左右から少し内側に寄せて、
/// コマンドの枠の上に重ねて描く
///
/// 呪文は `SPELL_COLUMNS` 列で横に並べる（左上 → 右上 → 左の2段目 …）。
/// 下端を下部の領域にそろえ、収まらない分は上（戦闘エリア）にはみ出す。
/// 次のウィンドウ（対象の選択）は呪文名の右隣から重ねて描けるよう、左端から呪文名の右端までの幅を返す
///
/// ```text
/// ┌───┌──────────────────────────────────────┬──────────────┐
/// │ け│▶ファイアボルト    サンダーウェイブ     │てきひとりに  │
/// ├───│                                      │ひのやをとばす│
/// │  こ│                                      │              │
/// │▶じ│                                      │              │
/// │  ぼ│                                      ├──────────────┤
/// │  ど│                                      │　　４／　２２│
/// └───└──────────────────────────────────────┴──────────────┘
/// ```
fn render_spell_list(
    spells: &[SkillEntry],
    selected: usize,
    cursor_position: Option<usize>,
    current_mp: u32,
    window_style: Style,
    area: Rect,
    buf: &mut Buffer,
) -> u16 {
    let lines: Vec<Line<'static>> = spells
        .iter()
        .map(|entry| {
            let line = Line::from(format!("  {name}", name = entry.skill.name));
            // 使えない呪文は、下に積まれたウィンドウと同じく一段暗く描く
            if entry.enabled {
                line
            } else {
                line.style(background_window_style(window_style))
            }
        })
        .collect();

    let names_width = lines_width(&lines);
    // 枠線2本 + 中身
    let detail_width = SPELL_DETAIL_WIDTH + 2;
    let height = SPELL_WINDOW_INNER_HEIGHT + 2;
    // 左右を内側に寄せる。下にあるコマンドの枠の上に重なる
    let x = area.x + SPELL_WINDOW_INSET;
    let window_area = Rect {
        x,
        y: area.bottom().saturating_sub(height),
        width: area.width.saturating_sub(SPELL_WINDOW_INSET * 2),
        height,
    }
    .intersection(*buf.area());

    // 下にあるウィンドウや敵の絵が透けないように、塗りつぶしてから描く
    clear_wide_chars_left_of(window_area, buf);
    Clear.render(window_area, buf);
    buf.set_style(window_area, window_style);

    // 呪文名の枠は残りの幅をすべて使い、説明の枠は右端に固定幅で置く。境目の枠線1列を重ねる
    let [list_area, detail_area] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(detail_width)])
            .spacing(Spacing::Overlap(1))
            .areas(window_area);
    // 説明の枠（中身4行）と消費MPの枠（中身1行）を、境目の枠線1行を重ねて並べる
    let [description_area, mp_area] = Layout::vertical([
        Constraint::Length(SPELL_DESCRIPTION_HEIGHT + 2),
        Constraint::Length(3),
    ])
    .spacing(Spacing::Overlap(1))
    .areas(detail_area);

    // 重なった枠線を ┬ ├ ┤ ┴ につなげる
    let block = Block::bordered().merge_borders(MergeStrategy::Exact);
    let list_inner = block.inner(list_area);
    block.clone().render(list_area, buf);

    // 1列の幅は「▶ の2桁 + 一番長い呪文名」に、列の間の余白を足したもの
    let column_width = names_width + SPELL_COLUMN_SPACING;
    let cell_area = |index: usize| {
        let row = u16::try_from(index / SPELL_COLUMNS).expect("呪文の行数は u16 に収まる");
        let column = u16::try_from(index % SPELL_COLUMNS).expect("列の数は u16 に収まる");
        Rect {
            x: list_inner.x + column * column_width,
            y: list_inner.y + row,
            width: column_width,
            height: 1,
        }
        .intersection(list_inner)
    };
    for (index, line) in lines.into_iter().enumerate() {
        line.render(cell_area(index), buf);
    }
    // 呪文を覚えていないときは空の枠だけを出し、選べるものがないので ▶ も出さない
    if let Some(cursor_position) = cursor_position.filter(|_| !spells.is_empty()) {
        Line::from("▶").render(cell_area(cursor_position), buf);
    }

    let description_inner = block.inner(description_area);
    block.clone().render(description_area, buf);
    let mp_inner = block.inner(mp_area);
    block.render(mp_area, buf);

    if let Some(entry) = spells.get(selected) {
        let description: Vec<Line> = entry.skill.description.lines().map(Line::from).collect();
        Paragraph::new(description).render(description_inner, buf);

        // 消費MPは今のところMPだけ。HPを消費する呪文やコストなしは0と表示する
        let cost = match entry.skill.cost {
            Some(Cost::Mp(mp)) => mp,
            Some(Cost::Hp(_)) | None => 0,
        };
        Line::from(format!(
            "{cost}／{current}",
            cost = to_fullwidth_digits(cost, MP_DIGITS),
            current = to_fullwidth_digits(current_mp, MP_DIGITS),
        ))
        .right_aligned()
        .render(mp_inner, buf);
    }

    // 左の枠線1列 + 呪文名を並べた列（呪文が1つなら1列ぶん）
    let used_columns =
        u16::try_from(spells.len().clamp(1, SPELL_COLUMNS)).expect("列の数は u16 に収まる");
    x - area.x + 1 + column_width * used_columns - SPELL_COLUMN_SPACING
}

/// 枠を重ねて描く前に、枠のすぐ左の列にある全角文字を消す
///
/// 全角文字は2マスを使うので、右半分が枠の左端の列にかかっていると、
/// 枠線を描いても端末上では全角文字のほうが表示され、枠線が消えてしまう
fn clear_wide_chars_left_of(area: Rect, buf: &mut Buffer) {
    let Some(x) = area.x.checked_sub(1) else {
        return;
    };
    for y in area.top()..area.bottom() {
        if let Some(cell) = buf.cell_mut((x, y))
            && Span::raw(cell.symbol()).width() > 1
        {
            cell.set_symbol(" ");
        }
    }
}

/// 数値を全角数字にし、全角スペースで `width` 文字に右寄せする（`width` 以上の桁はそのまま）
fn to_fullwidth_digits(value: impl std::fmt::Display, width: usize) -> String {
    let diff = u32::from('０') - u32::from('0');
    let digits: String = value
        .to_string()
        .chars()
        .map(|c| char::from_u32(u32::from(c) + diff).expect("０〜９の範囲に必ず収まる"))
        .collect();
    let padding = "　".repeat(width.saturating_sub(digits.chars().count()));
    format!("{padding}{digits}")
}

/// 敵グループの一覧を、左側のコマンドの枠（幅 `command_width`）の右隣に描く
fn render_enemy_list(
    enemy_groups: &[&EnemyGroup],
    cursor_position: Option<usize>,
    command_width: u16,
    window_style: Style,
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

    // 下に積まれたウィンドウの上に重ねて描くので、塗りつぶしてから描く
    clear_wide_chars_left_of(enemy_list_area, buf);
    Clear.render(enemy_list_area, buf);
    buf.set_style(enemy_list_area, window_style);
    enemy_list.render(enemy_list_area, buf);

    for (row, group) in enemy_inner.rows().zip(enemy_groups) {
        // 同じ行に左寄せと右寄せで重ねて描く
        Line::from(format!("  {name}", name = group.name()))
            .left_aligned()
            .render(row, buf);
        let count = to_fullwidth_digits(group.living_enemy_count(), 0);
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

/// 「だれに？」の見出しと味方の名前の一覧を、区切り線でつないだ1つの枠として、
/// 呪文ウィンドウの説明欄の上に重ねて描く
///
/// 説明欄と同じ高さで右端をそろえ、左に1列広げて呪文名の枠に食い込ませる。
/// 説明欄をすべて覆うので、下の説明の文字は残らない
///
/// ```text
/// ┌───┌──────────────────────────────────────────────┌───────────────┐
/// │ け│  ファイアボルト      サンダーウェイブ        │   だれに？    │
/// ├───│▶ キュアウーンズ                              ├───────────────┤
/// │   │                                              │▶ ゆうしゃ     │
/// │▶  │                                              │  けんじゃ     │
/// │   │                                              │               │
/// │   │                                              │               │
/// └───└──────────────────────────────────────────────└───────────────┘
/// ```
fn render_ally_list(
    names: &[String],
    cursor_position: Option<usize>,
    window_style: Style,
    area: Rect,
    buf: &mut Buffer,
) {
    let title_line = Line::from("だれに？").centered();
    let lines: Vec<Line<'static>> = names
        .iter()
        .map(|name| Line::from(format!("  {name}")))
        .collect();

    // 説明欄（枠線込み）より1列広く、呪文ウィンドウと同じ高さ
    let width = SPELL_DETAIL_WIDTH + 2 + 1;
    let height = SPELL_WINDOW_INNER_HEIGHT + 2;
    // 右端と下端を呪文ウィンドウにそろえる（呪文ウィンドウは左右を SPELL_WINDOW_INSET だけ内側に寄せている）
    let right = area.right().saturating_sub(SPELL_WINDOW_INSET);
    let window_area = Rect {
        x: right.saturating_sub(width),
        y: area.bottom().saturating_sub(height),
        width,
        height,
    }
    .intersection(*buf.area());

    // 下に積まれたウィンドウの上に重ねて描くので、塗りつぶしてから描く
    clear_wide_chars_left_of(window_area, buf);
    Clear.render(window_area, buf);
    buf.set_style(window_area, window_style);

    // 見出しの枠（中身1行）と名前の枠を、境目の枠線1行を重ねて並べる。名前の枠は残りの高さをすべて使う
    let [title_area, list_area] = Layout::vertical([Constraint::Length(3), Constraint::Fill(1)])
        .spacing(Spacing::Overlap(1))
        .areas(window_area);

    // 重なった枠線を ├ ┤ につなげる
    let block = Block::bordered().merge_borders(MergeStrategy::Exact);
    let title_inner = block.inner(title_area);
    block.clone().render(title_area, buf);
    title_line.render(title_inner, buf);
    render_command_list(block, lines, cursor_position, list_area, buf);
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
