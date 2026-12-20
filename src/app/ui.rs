use super::battle::{BattleResult, GameUnit};
use super::display_state::{EnemyDisplayStatesExt, MAX_SHAKE_OFFSET};
use super::enemies::{Enemy, EnemyGroup, EnemyGroupExt};
use super::party::PartyMember;
use super::{App, BattlePhase, Command};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Flex, Layout, Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, LineGauge, Padding, Paragraph, Widget};
use std::time::Instant;

const CRITICAL_COLOR: Color = Color::Indexed(221);
const DEAD_COLOR: Color = Color::Indexed(203);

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
            Constraint::Length(4),
            Constraint::Fill(1),
            Constraint::Length(6),
        ])
        .areas(area);

        // 味方がダメージを受けたら、敵以外のウィンドウを揺らす
        let shake = self.party_display_state.shake_offset(now);
        let status_area = status_area.offset(shake);
        let bottom_area = bottom_area.offset(shake);

        // ステータスに応じて文字色を変更する
        // TODO: パーティー全員分の表示。今は先頭の1人だけ
        let leader = self.leader();
        let fg_color = if leader.is_dead {
            DEAD_COLOR
        } else if leader.vitals.is_critical() {
            CRITICAL_COLOR
        } else {
            Color::White
        };
        for window_area in [status_area, bottom_area] {
            buf.set_style(window_area, style.fg(fg_color));
        }
        self.render_status(status_area, buf);
        self.render_enemies(enemy_area, now, buf);
        match &self.battle_phase {
            BattlePhase::CommandSelect { blink_timer } => {
                render_command(
                    blink_timer
                        .is_on()
                        .then_some(self.cursor_position.command_position),
                    bottom_area,
                    buf,
                );
            }
            BattlePhase::AttackEnemySelect { blink_timer } => {
                render_command(
                    Some(self.cursor_position.command_position),
                    bottom_area,
                    buf,
                );
                render_enemy_list(
                    &self.active_enemy_groups(),
                    blink_timer
                        .is_on()
                        .then_some(self.cursor_position.enemy_group_position),
                    bottom_area,
                    buf,
                );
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

// TODO: Appから切り出す
impl App {
    /// パーティーの先頭
    fn leader(&self) -> &PartyMember {
        self.world
            .party_members
            .first()
            .expect("パーティーは必ず1人以上いる")
    }

    fn render_status(&self, area: Rect, buf: &mut Buffer) {
        let leader = self.leader();
        let name = Line::from(self.world.name(GameUnit::Party {
            member_id: leader.id,
        }));
        let hp = Line::from(format!("HP: {hp}", hp = leader.vitals.hp.current));
        let mp = Line::from(format!("MP: {mp}", mp = leader.vitals.mp.current));

        let content_width = [&name, &hp, &mp]
            .into_iter()
            .map(Line::width)
            .max()
            .unwrap_or(0);
        let width = u16::try_from(content_width + 2).unwrap_or(u16::MAX);
        Paragraph::new(vec![hp, mp])
            .block(Block::bordered().title(name))
            .render(Rect { width, ..area }, buf);
    }

    fn render_enemies(&self, area: Rect, now: Instant, buf: &mut Buffer) {
        let enemies_and_unit: Vec<(GameUnit, &Enemy)> =
            self.world.enemy_groups.enemies_with_unit().collect();

        // ゲージ1行 + 隙間1行 + 本体（一番大きい敵サイズをサーチ）
        let height = enemies_and_unit
            .iter()
            .map(|(_, e)| e.art().height())
            .max()
            .unwrap_or(0)
            + 2;
        let [row] = Layout::vertical([Constraint::Length(height)])
            .flex(Flex::Center)
            .areas(area);
        // 個体ごとに1スロット
        let slots = Layout::horizontal(
            enemies_and_unit
                .iter()
                .map(|(_, e)| Constraint::Length(e.art().width())),
        )
        .flex(Flex::Center)
        .spacing(4)
        .split(row);

        for (&slot, (unit, enemy)) in slots.iter().zip(enemies_and_unit) {
            let enemy_display_state = self.enemy_display_states.state(unit);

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
                let [art_area] = Layout::vertical([Constraint::Length(art.height())])
                    .flex(Flex::End)
                    .areas(body_area);
                Paragraph::new(art.lines).render(art_area, buf);
            }
        }
    }
}

fn render_command(cursor_position: Option<usize>, area: Rect, buf: &mut Buffer) {
    let command_width = compute_commands_width();
    let [command_area] = Layout::horizontal([Constraint::Length(command_width)])
        .flex(Flex::Start)
        .areas(area);
    let command_list = Block::bordered().title("コマンド");
    let command_inner = command_list.inner(command_area);

    command_list.render(command_area, buf);
    Paragraph::new(create_commands()).render(command_inner, buf);
    if let Some(cursor_position) = cursor_position
        && let Some(cursor_row) = command_inner.rows().nth(cursor_position)
    {
        Line::from("▶").render(cursor_row, buf)
    }
}

fn render_enemy_list(
    enemy_groups: &[&EnemyGroup],
    cursor_position: Option<usize>,
    area: Rect,
    buf: &mut Buffer,
) {
    // 敵一覧はコマンド描画しない場合も、同じ位置に出すためコマンド幅を計算する
    let [_, enemy_list_area] = Layout::horizontal([
        Constraint::Length(compute_commands_width() + 2),
        Constraint::Fill(1),
    ])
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

fn compute_commands_width() -> u16 {
    let commands = create_commands();
    let content_width = commands.iter().map(Line::width).max().unwrap_or(0);
    u16::try_from(content_width + 2).unwrap_or(u16::MAX)
}

fn create_commands() -> Vec<Line<'static>> {
    Command::ALL
        .iter()
        .map(|c| format!("  {display_name}", display_name = c.display_name()))
        .map(Line::from)
        .collect()
}
