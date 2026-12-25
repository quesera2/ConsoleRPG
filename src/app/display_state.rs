use crate::game::enemies::EnemyId;
use crate::game::world::HpChangedReason;
use ratatui::layout::Offset;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const GAUGE_ANIMATION_DURATION: Duration = Duration::from_millis(500);

/// ダメージ点滅タイマー
const DAMAGE_BLINK_ANIMATION: FrameAnimation<bool> = FrameAnimation {
    frame_table: &[false, true, false],
    // 2フレームごとに点滅
    frame_duration: Duration::from_millis(66),
};

/// 揺れ幅の最大値 (x, y)。描画側はこの分だけ画面の外周に余白を取る
pub(super) const MAX_SHAKE_OFFSET: (u16, u16) = (2, 1);
/// ダメージを受けたときのゆれの区間ごとのずれ量のタイマー
/// 各値は [`MAX_SHAKE_OFFSET`] 以内にすること。範囲を過ぎたら [`NO_SHAKE_OFFSET`]
const SHAKE_ANIMATION: FrameAnimation<Offset> = FrameAnimation {
    frame_table: &[
        Offset::new(2, 1),
        Offset::new(2, 1),
        Offset::new(-2, -1),
        Offset::new(-2, -1),
        Offset::new(2, 0),
        Offset::new(2, 0),
        Offset::new(-2, 1),
        Offset::new(1, -1),
        Offset::new(1, -1),
        Offset::new(-1, 0),
        Offset::new(-1, 0),
        Offset::new(1, 0),
        Offset::new(-1, 0),
    ],
    // 約1フレームごとに揺らす
    frame_duration: Duration::from_millis(33),
};
/// 揺れが発生していない場合のずれ量
const NO_SHAKE_OFFSET: Offset = Offset::ZERO;

pub(super) struct PartyDisplayState {
    last_hp_changed_at: Option<Instant>,
    hp_changed_reason: Option<HpChangedReason>,
}

impl PartyDisplayState {
    pub(super) fn new() -> Self {
        Self {
            last_hp_changed_at: None,
            hp_changed_reason: None,
        }
    }

    pub(super) fn record_hp_change(
        &mut self,
        hp_changed_reason: HpChangedReason,
        changed_at: Instant,
    ) {
        self.hp_changed_reason = Some(hp_changed_reason);
        self.last_hp_changed_at = Some(changed_at);
    }

    /// ダメージを受けたときに画面をずらす量を返す
    pub(super) fn shake_offset(&self, now: Instant) -> Offset {
        let (Some(HpChangedReason::Damage), Some(last_hp_changed_at)) =
            (self.hp_changed_reason, self.last_hp_changed_at)
        else {
            return NO_SHAKE_OFFSET;
        };

        let elapsed = now.duration_since(last_hp_changed_at);
        SHAKE_ANIMATION.frame_at(elapsed).unwrap_or(NO_SHAKE_OFFSET)
    }
}

pub(super) struct EnemyDisplayState {
    from_hp: u32,
    displayed_hp: u32,
    last_hp_changed_at: Option<Instant>,
    hp_changed_reason: Option<HpChangedReason>,
}

impl EnemyDisplayState {
    pub(super) fn new(hp: u32) -> Self {
        Self {
            from_hp: hp,
            displayed_hp: hp,
            last_hp_changed_at: None,
            hp_changed_reason: None,
        }
    }

    pub(super) fn record_hp_change(
        &mut self,
        hp_changed_reason: HpChangedReason,
        changed_at: Instant,
    ) {
        self.from_hp = self.displayed_hp;
        self.hp_changed_reason = Some(hp_changed_reason);
        self.last_hp_changed_at = Some(changed_at);
    }

    pub(super) fn update_displayed_hp(&mut self, to_hp: u32, now: Instant) {
        if self.displayed_hp == to_hp {
            return;
        }
        let Some(last_hp_changed_at) = self.last_hp_changed_at else {
            return;
        };
        let progress = now
            .duration_since(last_hp_changed_at)
            .div_duration_f64(GAUGE_ANIMATION_DURATION)
            .min(1.0);

        self.displayed_hp = lerp(self.from_hp, to_hp, progress);
    }

    pub(super) fn displayed_hp_ratio(&self, max_hp: u32) -> f64 {
        if max_hp == 0 {
            0.0
        } else {
            (f64::from(self.displayed_hp) / f64::from(max_hp)).clamp(0.0, 1.0)
        }
    }

    pub(super) fn is_visible(&self) -> bool {
        // 敵のHPが0になるまでは削除しない
        self.displayed_hp != 0
    }

    /// 敵アートを表示するかどうか（ダメージ時の点滅などで消える）
    pub(super) fn is_art_visible(&self, now: Instant) -> bool {
        match self.hp_changed_reason {
            Some(HpChangedReason::Damage) => {
                let Some(last_hp_changed_at) = self.last_hp_changed_at else {
                    return true;
                };

                let elapsed = now.duration_since(last_hp_changed_at);
                DAMAGE_BLINK_ANIMATION.frame_at(elapsed).unwrap_or(true)
            }
            Some(HpChangedReason::Heal) | Some(HpChangedReason::PayCost) | None => true,
        }
    }
}

pub(super) trait EnemyDisplayStatesExt {
    /// 敵に対応する表示状態を返す
    ///
    /// # Panics
    ///
    /// `id` に対応する表示状態が存在しない場合
    fn state(&self, id: EnemyId) -> &EnemyDisplayState;

    /// 敵に対応する可変の表示状態を返す
    ///
    /// # Panics
    ///
    /// `id` に対応する表示状態が存在しない場合
    fn state_mut(&mut self, id: EnemyId) -> &mut EnemyDisplayState;
}

impl EnemyDisplayStatesExt for HashMap<EnemyId, EnemyDisplayState> {
    fn state(&self, id: EnemyId) -> &EnemyDisplayState {
        self.get(&id)
            .expect("敵と同時に表示用状態を作成しているため必ず存在する")
    }

    fn state_mut(&mut self, id: EnemyId) -> &mut EnemyDisplayState {
        self.get_mut(&id)
            .expect("敵と同時に表示用状態を作成しているため必ず存在する")
    }
}

fn lerp(from: u32, to: u32, t: f64) -> u32 {
    let from_f64 = f64::from(from);
    let to_f64 = f64::from(to);
    let result = from_f64 + (to_f64 - from_f64) * t;
    result.round() as u32
}

struct FrameAnimation<T: 'static> {
    frame_table: &'static [T],
    frame_duration: Duration,
}

impl<T: Copy> FrameAnimation<T> {
    fn frame_at(&self, elapsed: Duration) -> Option<T> {
        let index = elapsed.div_duration_f64(self.frame_duration) as usize;
        self.frame_table.get(index).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DAMAGE_BLINK_ANIMATION, EnemyDisplayState, FrameAnimation, GAUGE_ANIMATION_DURATION,
        HpChangedReason,
    };
    use std::time::{Duration, Instant};

    const HALF: Duration = Duration::from_millis(250);

    /// HP が `from_hp` の状態から、`changed_at` に `reason` の変動が起きたことを記録した見た目の状態を作る
    fn changed_state(
        from_hp: u32,
        reason: HpChangedReason,
        changed_at: Instant,
    ) -> EnemyDisplayState {
        let mut state = EnemyDisplayState::new(from_hp);
        state.record_hp_change(reason, changed_at);
        state
    }

    #[test]
    fn half_duration_matches_test_constant() {
        // HALF がアニメーション時間のちょうど半分であることを前提にしたテストがあるため
        assert_eq!(GAUGE_ANIMATION_DURATION, HALF * 2);
    }

    #[test]
    fn displayed_hp_stays_without_any_change() {
        let now = Instant::now();
        let mut state = EnemyDisplayState::new(30);

        state.update_displayed_hp(20, now);

        assert_eq!(state.displayed_hp, 30);
    }

    #[test]
    fn damage_starts_from_previous_hp() {
        let start = Instant::now();
        let mut state = changed_state(30, HpChangedReason::Damage, start);

        state.update_displayed_hp(20, start);

        assert_eq!(state.displayed_hp, 30);
    }

    #[test]
    fn damage_moves_halfway_at_half_duration() {
        let start = Instant::now();
        let mut state = changed_state(30, HpChangedReason::Damage, start);

        state.update_displayed_hp(20, start + HALF);

        assert_eq!(state.displayed_hp, 25);
    }

    #[test]
    fn damage_reaches_target_after_duration() {
        let start = Instant::now();
        let mut state = changed_state(30, HpChangedReason::Damage, start);

        state.update_displayed_hp(20, start + GAUGE_ANIMATION_DURATION);

        assert_eq!(state.displayed_hp, 20);
    }

    #[test]
    fn damage_stays_at_target_long_after_duration() {
        let start = Instant::now();
        let mut state = changed_state(30, HpChangedReason::Damage, start);

        state.update_displayed_hp(20, start + GAUGE_ANIMATION_DURATION * 10);

        assert_eq!(state.displayed_hp, 20);
    }

    #[test]
    fn damage_to_zero_reaches_zero() {
        let start = Instant::now();
        let mut state = changed_state(15, HpChangedReason::Damage, start);

        state.update_displayed_hp(0, start + GAUGE_ANIMATION_DURATION);

        assert_eq!(state.displayed_hp, 0);
    }

    #[test]
    fn heal_moves_halfway_at_half_duration() {
        let start = Instant::now();
        let mut state = changed_state(10, HpChangedReason::Heal, start);

        state.update_displayed_hp(20, start + HALF);

        assert_eq!(state.displayed_hp, 15);
    }

    #[test]
    fn heal_reaches_target_after_duration() {
        let start = Instant::now();
        let mut state = changed_state(10, HpChangedReason::Heal, start);

        state.update_displayed_hp(20, start + GAUGE_ANIMATION_DURATION);

        assert_eq!(state.displayed_hp, 20);
    }

    #[test]
    fn second_change_starts_from_currently_displayed_hp() {
        // 30 → 20 のアニメーション途中（表示 25）で、さらに 10 へ下がる
        let start = Instant::now();
        let mut state = changed_state(30, HpChangedReason::Damage, start);
        state.update_displayed_hp(20, start + HALF);

        let second_changed_at = start + HALF;
        state.record_hp_change(HpChangedReason::Damage, second_changed_at);
        state.update_displayed_hp(10, second_changed_at);
        assert_eq!(state.displayed_hp, 25, "2回目の起点は表示中の HP");

        state.update_displayed_hp(10, second_changed_at + GAUGE_ANIMATION_DURATION);
        assert_eq!(state.displayed_hp, 10);
    }

    #[test]
    fn heal_during_damage_animation_turns_around_from_displayed_hp() {
        // 30 → 20 のアニメーション途中（表示 25）で、28 まで回復する
        let start = Instant::now();
        let mut state = changed_state(30, HpChangedReason::Damage, start);
        state.update_displayed_hp(20, start + HALF);

        let healed_at = start + HALF;
        state.record_hp_change(HpChangedReason::Heal, healed_at);
        state.update_displayed_hp(28, healed_at + HALF);

        assert_eq!(
            state.displayed_hp, 27,
            "25 から 28 へ半分進んで 26.5 → 四捨五入で 27"
        );
    }

    #[test]
    fn alive_enemy_is_visible() {
        let state = EnemyDisplayState::new(15);

        assert!(state.is_visible());
    }

    #[test]
    fn defeated_enemy_is_visible_while_gauge_is_decreasing() {
        // 15 → 0 のアニメーション途中（表示 8）
        let start = Instant::now();
        let mut state = changed_state(15, HpChangedReason::Damage, start);
        state.update_displayed_hp(0, start + HALF);

        assert!(state.is_visible(), "ゲージが残っている間は表示する");
    }

    #[test]
    fn defeated_enemy_is_invisible_after_gauge_reaches_zero() {
        let start = Instant::now();
        let mut state = changed_state(15, HpChangedReason::Damage, start);
        state.update_displayed_hp(0, start + GAUGE_ANIMATION_DURATION);

        assert!(!state.is_visible(), "ゲージが 0 になったら表示しない");
    }

    #[test]
    fn art_is_visible_without_any_change() {
        let state = EnemyDisplayState::new(30);

        assert!(state.is_art_visible(Instant::now()));
    }

    #[test]
    fn art_is_hidden_right_after_damage() {
        let start = Instant::now();
        let state = changed_state(30, HpChangedReason::Damage, start);

        assert!(!state.is_art_visible(start), "点滅は消えるところから始まる");
    }

    #[test]
    fn art_is_visible_in_second_blink_phase() {
        let start = Instant::now();
        let state = changed_state(30, HpChangedReason::Damage, start);

        assert!(state.is_art_visible(start + DAMAGE_BLINK_ANIMATION.frame_duration));
    }

    #[test]
    fn art_is_hidden_in_third_blink_phase() {
        let start = Instant::now();
        let state = changed_state(30, HpChangedReason::Damage, start);

        assert!(!state.is_art_visible(start + DAMAGE_BLINK_ANIMATION.frame_duration * 2));
    }

    #[test]
    fn art_is_visible_after_blink_ends() {
        let start = Instant::now();
        let state = changed_state(30, HpChangedReason::Damage, start);

        // テーブルの要素数 × 1コマの長さ = 点滅期間の終わり
        let frame_count = u32::try_from(DAMAGE_BLINK_ANIMATION.frame_table.len())
            .expect("点滅のコマ数は u32 に収まる");
        let blink_end = DAMAGE_BLINK_ANIMATION.frame_duration * frame_count;

        assert!(
            state.is_art_visible(start + blink_end),
            "点滅期間がちょうど終わった瞬間から表示する"
        );
    }

    /// `frame_at` のテスト用のコマ表（1コマ 10ms、3コマ）
    const TEST_ANIMATION: FrameAnimation<u8> = FrameAnimation {
        frame_table: &[10, 20, 30],
        frame_duration: Duration::from_millis(10),
    };

    #[test]
    fn frame_at_returns_first_frame_at_start() {
        assert_eq!(TEST_ANIMATION.frame_at(Duration::ZERO), Some(10));
    }

    #[test]
    fn frame_at_keeps_frame_until_its_duration_ends() {
        assert_eq!(
            TEST_ANIMATION.frame_at(Duration::from_millis(9)),
            Some(10),
            "1コマの長さに達するまでは同じコマ"
        );
    }

    #[test]
    fn frame_at_advances_exactly_at_frame_boundary() {
        assert_eq!(TEST_ANIMATION.frame_at(Duration::from_millis(10)), Some(20));
        assert_eq!(TEST_ANIMATION.frame_at(Duration::from_millis(20)), Some(30));
    }

    #[test]
    fn frame_at_returns_last_frame_just_before_end() {
        assert_eq!(TEST_ANIMATION.frame_at(Duration::from_millis(29)), Some(30));
    }

    #[test]
    fn frame_at_returns_none_after_table_ends() {
        assert_eq!(
            TEST_ANIMATION.frame_at(Duration::from_millis(30)),
            None,
            "全コマを再生し終えた瞬間から None"
        );
        assert_eq!(TEST_ANIMATION.frame_at(Duration::from_secs(60)), None);
    }

    #[test]
    fn art_is_visible_right_after_heal() {
        let start = Instant::now();
        let state = changed_state(10, HpChangedReason::Heal, start);

        assert!(state.is_art_visible(start), "回復では点滅しない");
    }
}
