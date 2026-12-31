use crate::game::battle::rule::{AttackResult, attack, choose_target, heal, initiative};
use crate::game::battle::{BattleEvent, GameAction, Selection, check_battle_result};
use crate::game::condition::{ActiveCondition, ConditionId};
use crate::game::enemies::{EnemyGroupId, EnemyId};
use crate::game::party::{PartyMember, PartyMemberId};
use crate::game::skill::{
    Check, Cost, Effect, EffectTiming, MessageTiming, Power, SkillId, TargetScope,
};
use crate::game::status::Status;
use crate::game::world::{GameUnit, MessageEffect, Side, World};
use rand::rngs::StdRng;
use rand::seq::IteratorRandom;
use std::collections::VecDeque;

/// 1ターン分の行動を解決する作業場
pub(super) struct TurnResolver<'a> {
    /// 作業用の World（App の本物とは別の写し）
    pub(super) world: World,
    pub(super) battle_event_queue: VecDeque<BattleEvent>,
    rng: &'a mut StdRng,
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) enum PhaseTiming {
    Setup,
    Main,
    Cleanup,
}

impl PartialEq<MessageTiming> for PhaseTiming {
    fn eq(&self, other: &MessageTiming) -> bool {
        matches!(
            (self, other),
            (PhaseTiming::Setup, MessageTiming::Setup)
                | (PhaseTiming::Main, MessageTiming::Main)
                | (PhaseTiming::Cleanup, MessageTiming::Cleanup)
        )
    }
}

impl PartialEq<EffectTiming> for PhaseTiming {
    fn eq(&self, other: &EffectTiming) -> bool {
        matches!(
            (self, other),
            (PhaseTiming::Setup, EffectTiming::Setup)
                | (PhaseTiming::Main, EffectTiming::Main)
                | (PhaseTiming::Cleanup, EffectTiming::Cleanup)
        )
    }
}

impl<'a> TurnResolver<'a> {
    pub(super) fn new(world: World, rng: &'a mut StdRng) -> Self {
        Self {
            world,
            battle_event_queue: VecDeque::new(),
            rng,
        }
    }

    /// セットアッププロセス
    pub(super) fn setup_process(&mut self, player_game_actions: &[GameAction]) {
        for action in player_game_actions {
            self.resolve_action(*action, PhaseTiming::Setup);
        }
    }

    /// イニシアチブプロセス
    pub(super) fn initiative_process(&mut self, game_actions: Vec<GameAction>) -> Vec<GameAction> {
        let status_with_actions: Vec<(Status, Side, GameAction)> = game_actions
            .into_iter()
            .map(|a| (self.world.state.status(a.actor), a.actor.side(), a))
            .collect();

        initiative(status_with_actions, self.rng)
    }

    /// メインプロセス
    pub(super) fn main_process(&mut self, game_actions: &[GameAction]) {
        for action in game_actions {
            if self.world.state.is_dead(action.actor) {
                continue;
            }

            if self.has_events() {
                self.push_clear_all_event();
            }

            self.resolve_action(*action, PhaseTiming::Main);

            if self.is_battle_finished() {
                break;
            }
        }
    }

    /// クリンナッププロセス
    pub(super) fn cleanup_process(&mut self) {
        if self.is_battle_finished() {
            return;
        }

        let targets: Vec<(GameUnit, ActiveCondition)> = self
            .world
            .state
            .living_units()
            .flat_map(|u| self.world.state.conditions(u).iter().map(move |c| (u, *c)))
            .collect();

        for (unit, condition) in targets {
            self.push_condition_decrement_event(
                unit,
                condition.id,
                condition.remaining_turns.saturating_sub(1),
            );
        }
    }

    fn has_events(&self) -> bool {
        !self.battle_event_queue.is_empty()
    }

    fn push_message_event(
        &mut self,
        message: String,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
    ) {
        if current_timing == message_timing {
            self.battle_event_queue
                .push_back(BattleEvent::message(message));
        }
    }

    fn push_effect_event(
        &mut self,
        effect: MessageEffect,
        current_timing: PhaseTiming,
        effect_timing: EffectTiming,
    ) {
        if current_timing == effect_timing {
            self.world.state.apply(effect);
            self.battle_event_queue
                .push_back(BattleEvent::effect(effect));
        }
    }

    fn push_message_and_effect_event(
        &mut self,
        message: String,
        effect: MessageEffect,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
        effect_timing: EffectTiming,
    ) {
        self.push_message_event(message, current_timing, message_timing);
        self.push_effect_event(effect, current_timing, effect_timing);
    }

    fn push_clear_details_event(&mut self) {
        self.battle_event_queue.push_back(BattleEvent::ClearDetails);
    }

    fn push_clear_all_event(&mut self) {
        self.battle_event_queue.push_back(BattleEvent::ClearAll);
    }

    fn is_battle_finished(&self) -> bool {
        check_battle_result(&self.world).is_some()
    }

    fn resolve_action(&mut self, action: GameAction, timing: PhaseTiming) {
        let skill = self.world.master.skill(action.skill_id);
        let effect = skill.effect;
        let scope = skill.target;
        let effect_timing = skill.effect_timing;
        let message_timing = skill.message_timing;

        // ターゲットを決める
        let target_units = self.find_targets(action);

        if !self.push_action_message(
            action.skill_id,
            action.actor,
            timing,
            effect_timing,
            message_timing,
        ) {
            return;
        }

        for target_unit in target_units {
            // スキルの対象範囲の場合はアクションメッセージ以外をクリアする
            if scope.is_multiple_target() {
                self.push_clear_details_event();
            }

            match effect {
                Effect::AttackMethod => {
                    let attack_method = self.world.attack_method(action.actor);
                    self.resolve_damage(
                        action.actor,
                        target_unit,
                        attack_method.check,
                        attack_method.power,
                        timing,
                        message_timing,
                        effect_timing,
                    );
                }
                Effect::Damage { check, power, .. } => self.resolve_damage(
                    action.actor,
                    target_unit,
                    check,
                    power,
                    timing,
                    message_timing,
                    effect_timing,
                ),
                Effect::Heal { power } => {
                    self.resolve_heal(target_unit, power, timing, message_timing, effect_timing)
                }
                Effect::Condition { condition_id } => self.resolve_condition(
                    target_unit,
                    condition_id,
                    timing,
                    message_timing,
                    effect_timing,
                ),
            }
        }
    }

    /// スキル実行時のメッセージを組み立てる
    /// スキル実行が不可能な場合は false を返却する
    #[must_use]
    fn push_action_message(
        &mut self,
        skill_id: SkillId,
        actor: GameUnit,
        current_timing: PhaseTiming,
        effect_timing: EffectTiming,
        message_timing: MessageTiming,
    ) -> bool {
        let skill = self.world.master.skill(skill_id);
        let message = skill.format_skill_message(&self.world.name(actor));
        if let Some(cost) = skill.cost {
            if self.world.can_use_skill(actor, skill_id) {
                self.push_message_and_effect_event(
                    message,
                    MessageEffect::PayCost { unit: actor, cost },
                    current_timing,
                    message_timing,
                    effect_timing,
                );
                true
            } else {
                self.push_message_event(message, current_timing, message_timing);
                let cost_string = match cost {
                    Cost::Mp(_) => "ＭＰ",
                    Cost::Hp(_) => "ＨＰ",
                };
                self.push_message_event(
                    format!("しかし{cost_string}がたりない。"),
                    current_timing,
                    message_timing,
                );
                false
            }
        } else {
            self.push_message_event(message, current_timing, message_timing);
            true
        }
    }

    fn resolve_damage(
        &mut self,
        actor_unit: GameUnit,
        target_unit: GameUnit,
        check: Check,
        power: Power,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
        effect_timing: EffectTiming,
    ) {
        let target_name = self.world.name(target_unit);

        let attack_result = attack(
            self.world.state.status(actor_unit),
            self.world.state.status(target_unit),
            &self.world.condition_modifiers(actor_unit),
            &self.world.condition_modifiers(target_unit),
            check,
            power,
            self.rng,
        );
        match attack_result {
            AttackResult::Miss => {
                self.push_miss_message(target_unit, current_timing, message_timing);
            }
            AttackResult::Hit { damage } => {
                self.push_damage_message(
                    target_unit,
                    damage,
                    current_timing,
                    message_timing,
                    effect_timing,
                );
            }
            AttackResult::CriticalHit { damage } => {
                self.push_message_event(
                    "クリティカルヒット！".to_string(),
                    current_timing,
                    message_timing,
                );
                self.push_damage_message(
                    target_unit,
                    damage,
                    current_timing,
                    message_timing,
                    effect_timing,
                );
            }
            AttackResult::Resist { damage } => {
                self.push_message_event(
                    format!("{target_name}はていこうした！"),
                    current_timing,
                    message_timing,
                );
                self.push_damage_message(
                    target_unit,
                    damage,
                    current_timing,
                    message_timing,
                    effect_timing,
                );
            }
        }

        // 死亡判定
        if self.world.state.hp(target_unit).current == 0 {
            let defeat_effect = MessageEffect::Defeat { unit: target_unit };
            let message = match target_unit {
                GameUnit::Party { .. } => format!("{target_name}はたおれた。"),
                GameUnit::Enemy { .. } => format!("{target_name}をやっつけた。"),
            };
            self.push_message_and_effect_event(
                message,
                defeat_effect,
                current_timing,
                message_timing,
                effect_timing,
            );
        }
    }

    fn resolve_heal(
        &mut self,
        target_unit: GameUnit,
        power: Power,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
        effect_timing: EffectTiming,
    ) {
        let heal_result = heal(power, self.rng);
        self.push_heal_message(
            target_unit,
            heal_result.amount,
            current_timing,
            message_timing,
            effect_timing,
        );
    }

    fn resolve_condition(
        &mut self,
        target_unit: GameUnit,
        condition_id: ConditionId,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
        effect_timing: EffectTiming,
    ) {
        self.push_condition_added_message(
            target_unit,
            condition_id,
            current_timing,
            message_timing,
            effect_timing,
        );
    }

    fn push_miss_message(
        &mut self,
        defender_unit: GameUnit,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
    ) {
        let name = self.world.name(defender_unit);
        let message = match defender_unit {
            GameUnit::Party { .. } => format!("{name}はすばやくみをかわした！"),
            GameUnit::Enemy { .. } => format!("ミス！　{name}はダメージをうけない！"),
        };
        self.push_message_event(message, current_timing, message_timing);
    }

    fn push_damage_message(
        &mut self,
        defender_unit: GameUnit,
        damage: u32,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
        effect_timing: EffectTiming,
    ) {
        let name = self.world.name(defender_unit);
        if damage == 0 {
            self.push_message_event(
                format!("{name}はダメージをうけなかった！"),
                current_timing,
                message_timing,
            );
        } else {
            let damage_effect = MessageEffect::Damage {
                unit: defender_unit,
                amount: damage,
            };
            let message = match defender_unit {
                GameUnit::Party { .. } => format!("{name}は{damage}ポイントのダメージをうけた！"),
                GameUnit::Enemy { .. } => format!("{name}に{damage}ポイントのダメージをあたえた！"),
            };
            self.push_message_and_effect_event(
                message,
                damage_effect,
                current_timing,
                message_timing,
                effect_timing,
            );
        }
    }

    fn push_heal_message(
        &mut self,
        target_unit: GameUnit,
        amount: u32,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
        effect_timing: EffectTiming,
    ) {
        let name = self.world.name(target_unit);
        let heal_effect = MessageEffect::Heal {
            unit: target_unit,
            amount,
        };
        self.push_message_and_effect_event(
            format!("{name}は{amount}ポイントかいふくした！"),
            heal_effect,
            current_timing,
            message_timing,
            effect_timing,
        );
    }

    /// 状態異常の開始イベントを積む
    fn push_condition_added_message(
        &mut self,
        unit: GameUnit,
        condition_id: ConditionId,
        current_timing: PhaseTiming,
        message_timing: MessageTiming,
        effect_timing: EffectTiming,
    ) {
        let condition = self.world.master.condition(condition_id);
        let effect = MessageEffect::UpdateCondition {
            unit,
            id: condition_id,
            remaining_turns: condition.duration,
        };
        if let Some(message) = condition.format_added_message(&self.world.name(unit)) {
            self.push_message_and_effect_event(
                message,
                effect,
                current_timing,
                message_timing,
                effect_timing,
            );
        } else {
            self.push_effect_event(effect, current_timing, effect_timing);
        }
    }

    /// 状態異常のターン数減少イベントを積む
    fn push_condition_decrement_event(
        &mut self,
        unit: GameUnit,
        condition_id: ConditionId,
        remaining_turns: u32,
    ) {
        let effect = MessageEffect::UpdateCondition {
            unit,
            id: condition_id,
            remaining_turns,
        };

        // 効果が切れたときはメッセージ表示
        if remaining_turns == 0
            && let Some(message) = self
                .world
                .master
                .condition(condition_id)
                .format_expired_message(&self.world.name(unit))
        {
            self.push_clear_all_event();
            self.push_message_and_effect_event(
                message,
                effect,
                PhaseTiming::Cleanup,
                MessageTiming::Cleanup,
                EffectTiming::Cleanup,
            );
        } else {
            self.push_effect_event(effect, PhaseTiming::Cleanup, EffectTiming::Cleanup);
        }
    }

    /// スキルの選択範囲と `action` の選択範囲の組み合わせから、実際に影響が及ぶ範囲を返す
    #[must_use]
    fn find_targets(&mut self, action: GameAction) -> Vec<GameUnit> {
        let skill = self.world.master.skill(action.skill_id);
        match (skill.target, action.selection) {
            (TargetScope::Myself, Selection::MySelf) => vec![action.actor],
            (TargetScope::SingleAlly, Selection::PartyMember(member_id)) => {
                vec![self.choose_member_or_retarget(member_id).into()]
            }
            (TargetScope::SingleAlly, Selection::Enemy(enemy_id)) => vec![enemy_id.into()],
            (TargetScope::AllAllies, Selection::PartyAll)
            | (TargetScope::OpponentGroup, Selection::PartyGroup)
            | (TargetScope::OpponentAll, Selection::PartyAll) => self
                .world
                .state
                .living_members()
                .map(|m| m.id.into())
                .collect(),
            (TargetScope::AllAllies, Selection::EnemyAll)
            | (TargetScope::OpponentAll, Selection::EnemyAll) => self
                .world
                .state
                .living_enemies()
                .map(|e| e.id.into())
                .collect(),
            (TargetScope::SingleOpponent, Selection::PartyGroup) => {
                vec![self.choose_attack_member().into()]
            }
            (TargetScope::SingleOpponent, Selection::EnemyGroup(group_id)) => {
                let target_group_id = self.choose_enemy_group_or_retarget(group_id);
                vec![self.choose_minimum_hp_enemy(target_group_id).into()]
            }
            (TargetScope::OpponentGroup, Selection::EnemyGroup(group_id)) => {
                let target_group_id = self.choose_enemy_group_or_retarget(group_id);
                self.world
                    .state
                    .living_enemies_in_group(target_group_id)
                    .map(|e| e.id.into())
                    .collect()
            }
            (_scope, _selection) => {
                unreachable!("{_scope:?} と {_selection:?} は不正な組み合わせです")
            }
        }
    }

    /// もし対象の `member_id` が死亡していた場合、他のターゲットを再選択する
    #[must_use]
    fn choose_member_or_retarget(&mut self, member_id: PartyMemberId) -> PartyMemberId {
        if self.world.state.living_members().any(|m| m.id == member_id) {
            member_id
        } else {
            self.world
                .state
                .living_members()
                .choose(self.rng)
                .expect("必ずひとり以上生き残っている")
                .id
        }
    }

    /// もし対象の `group_id` が全滅していた場合、他のターゲットを再選択する
    #[must_use]
    fn choose_enemy_group_or_retarget(&mut self, group_id: EnemyGroupId) -> EnemyGroupId {
        if self
            .world
            .state
            .active_enemy_groups()
            .any(|g| g.id == group_id)
        {
            group_id
        } else {
            self.world
                .state
                .active_enemy_groups()
                .choose(self.rng)
                .expect("必ず１グループ以上生き残っている")
                .id
        }
    }

    /// 生きている味方メンバーに対して前衛ほど狙われやすく狙う
    #[must_use]
    fn choose_attack_member(&mut self) -> PartyMemberId {
        let living_members: Vec<&PartyMember> = self.world.state.living_members().collect();
        let index = choose_target(living_members.len(), self.rng);
        living_members[index].id
    }

    #[must_use]
    fn choose_minimum_hp_enemy(&self, enemy_group_id: EnemyGroupId) -> EnemyId {
        self.world
            .state
            .living_enemies_in_group(enemy_group_id)
            .min_by_key(|e| e.vitals.hp.current)
            .expect("有効なグループには、必ず生きている敵がいる")
            .id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::battle::Selection;
    use crate::game::condition::{
        ActiveCondition, BLESSED_ARMOR_CONDITION_ID, GUARD_CONDITION_ID, HOLY_WEAPON_CONDITION_ID,
        create_conditions,
    };
    use crate::game::enemies::{create_one_enemy_group, create_two_enemy_groups};
    use crate::game::party::create_party_data;
    use crate::game::skill::{
        BLESSED_ARMOR_SKILL_ID, CURE_WOUNDS_SKILL_ID, FIRE_BOLT_SKILL_ID, HOLY_WEAPON_SKILL_ID,
        NORMAL_ATTACK_SKILL_ID, THUNDER_WAVE_SKILL_ID, create_skills,
    };
    use rand::SeedableRng;

    /// ゆうしゃ（ID 1、INT 8）とけんじゃ（ID 2、INT 17）、スライム3体（グループ 0、WIS 2）
    fn world() -> World {
        World::new(
            create_party_data(),
            create_skills(),
            create_conditions(),
            create_one_enemy_group(),
        )
    }

    const HERO: PartyMemberId = PartyMemberId(1);
    const SAGE: PartyMemberId = PartyMemberId(2);

    /// 先頭の敵グループを狙う行動
    fn action(actor: PartyMemberId, skill_id: SkillId) -> GameAction {
        GameAction {
            actor: actor.into(),
            skill_id,
            selection: Selection::EnemyGroup(EnemyGroupId(0)),
        }
    }

    /// スライム3体のグループを2つ（グループ ID 0・1、敵の ID は 0〜2 と 10〜12）
    fn two_groups_world() -> World {
        World::new(
            create_party_data(),
            create_skills(),
            create_conditions(),
            create_two_enemy_groups(),
        )
    }

    /// 指定したグループを狙う行動
    fn action_to_group(actor: PartyMemberId, skill_id: SkillId, group: u8) -> GameAction {
        GameAction {
            selection: Selection::EnemyGroup(EnemyGroupId(group)),
            ..action(actor, skill_id)
        }
    }

    fn enemy(id: u8) -> GameUnit {
        EnemyId(id).into()
    }

    /// 1つの行動だけを解決して、積まれたイベントを返す
    fn resolve_one(action: GameAction, seed: u64) -> VecDeque<BattleEvent> {
        resolve_in(world(), action, seed)
    }

    /// 指定した World で1つの行動だけを解決して、積まれたイベントを返す
    fn resolve_in(world: World, action: GameAction, seed: u64) -> VecDeque<BattleEvent> {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut resolver = TurnResolver::new(world, &mut rng);
        resolver.resolve_action(action, PhaseTiming::Main);
        resolver.battle_event_queue
    }

    /// ダメージを受けた対象の一覧（イベントの順）
    fn damaged_units(events: &VecDeque<BattleEvent>) -> Vec<GameUnit> {
        events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Effect {
                    effect: MessageEffect::Damage { unit, .. },
                } => Some(*unit),
                _ => None,
            })
            .collect()
    }

    /// 行動の中の改ページ（1行目を残して消す）の回数
    fn clear_details_count(events: &VecDeque<BattleEvent>) -> usize {
        events
            .iter()
            .filter(|e| matches!(e, BattleEvent::ClearDetails))
            .count()
    }

    /// 効果だけのイベントを除いた、表示まわりのイベントの並び
    fn without_effects(events: &VecDeque<BattleEvent>) -> Vec<&BattleEvent> {
        events
            .iter()
            .filter(|e| !matches!(e, BattleEvent::Effect { .. }))
            .collect()
    }

    fn texts(events: &VecDeque<BattleEvent>) -> Vec<&str> {
        events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Message { text, .. } => Some(text.as_str()),
                BattleEvent::Effect { .. } | BattleEvent::ClearAll | BattleEvent::ClearDetails => {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn normal_attack_message_uses_actor_name() {
        let events = resolve_one(action(HERO, NORMAL_ATTACK_SKILL_ID), 0);
        assert_eq!(texts(&events)[0], "ゆうしゃのこうげき！");
    }

    #[test]
    fn fire_bolt_message_uses_actor_and_skill_name() {
        let events = resolve_one(action(SAGE, FIRE_BOLT_SKILL_ID), 0);
        assert_eq!(texts(&events)[0], "けんじゃはファイアボルトをとなえた！");
    }

    #[test]
    fn fire_bolt_deals_spell_damage_to_target() {
        // けんじゃ（+3）からスライム（抵抗値 2）へは必ず効くので、2d6 のダメージがそのまま入る
        // 命中判定ではないので、外れやクリティカルにならない
        for seed in 0..100 {
            let events = resolve_one(action(SAGE, FIRE_BOLT_SKILL_ID), seed);
            let damages: Vec<u32> = events
                .iter()
                .filter_map(|e| match e {
                    BattleEvent::Effect {
                        effect: MessageEffect::Damage { amount, .. },
                    } => Some(*amount),
                    _ => None,
                })
                .collect();
            assert_eq!(damages.len(), 1);
            assert!((2..=12).contains(&damages[0]));
            assert!(!texts(&events).contains(&"クリティカルヒット！"));
        }
    }

    #[test]
    fn thunder_wave_hits_every_enemy_in_group() {
        let events = resolve_one(action(SAGE, THUNDER_WAVE_SKILL_ID), 0);
        assert_eq!(damaged_units(&events), vec![enemy(0), enemy(1), enemy(2)]);
    }

    #[test]
    fn thunder_wave_skips_defeated_enemy() {
        let mut world = world();
        world.state.apply(MessageEffect::Defeat { unit: enemy(1) });

        let events = resolve_in(world, action(SAGE, THUNDER_WAVE_SKILL_ID), 0);
        assert_eq!(damaged_units(&events), vec![enemy(0), enemy(2)]);
    }

    #[test]
    fn group_spell_puts_page_break_before_each_target() {
        let events = resolve_one(action(SAGE, THUNDER_WAVE_SKILL_ID), 0);
        let shown = without_effects(&events);

        // 「となえた！」の直後に詳細削除、対象3体の前に1回ずつ、最後には付かない
        assert!(matches!(shown[0], BattleEvent::Message { .. }));
        assert!(matches!(shown[1], BattleEvent::ClearDetails));
        assert_eq!(clear_details_count(&events), 3);
        assert!(matches!(shown.last(), Some(BattleEvent::Message { .. })));
    }

    #[test]
    fn single_target_spell_has_no_page_break() {
        let events = resolve_one(action(SAGE, FIRE_BOLT_SKILL_ID), 0);
        assert_eq!(clear_details_count(&events), 0);
    }

    #[test]
    fn spell_without_enough_mp_stops_before_targets() {
        let mut world = world();
        // けんじゃの MP を 22 → 2 にして、サンダーウェイブ（MP 11）を唱えられなくする
        world.state.apply(MessageEffect::PayCost {
            unit: SAGE.into(),
            cost: Cost::Mp(20),
        });

        let events = resolve_in(world, action(SAGE, THUNDER_WAVE_SKILL_ID), 0);
        assert_eq!(
            texts(&events),
            vec![
                "けんじゃはサンダーウェイブをとなえた！",
                "しかしＭＰがたりない。"
            ]
        );
        assert_eq!(clear_details_count(&events), 0);
    }

    #[test]
    fn single_target_chooses_minimum_hp_enemy() {
        let mut world = world();
        world.state.apply(MessageEffect::Damage {
            unit: enemy(1),
            amount: 5,
        });

        let events = resolve_in(world, action(SAGE, FIRE_BOLT_SKILL_ID), 0);
        assert_eq!(damaged_units(&events), vec![enemy(1)]);
    }

    #[test]
    fn single_target_retargets_when_group_is_terminated() {
        // グループ 0 が全滅していたら、生き残っているグループ 1 の敵を狙う
        for seed in 0..20 {
            let mut world = two_groups_world();
            for id in 0..3 {
                world.state.apply(MessageEffect::Defeat { unit: enemy(id) });
            }

            let events = resolve_in(world, action_to_group(SAGE, FIRE_BOLT_SKILL_ID, 0), seed);
            let damaged = damaged_units(&events);
            assert_eq!(damaged.len(), 1);
            assert!([enemy(10), enemy(11), enemy(12)].contains(&damaged[0]));
        }
    }

    #[test]
    fn group_spell_retargets_when_group_is_terminated() {
        let mut world = two_groups_world();
        for id in 0..3 {
            world.state.apply(MessageEffect::Defeat { unit: enemy(id) });
        }

        let events = resolve_in(world, action_to_group(SAGE, THUNDER_WAVE_SKILL_ID, 0), 0);
        assert_eq!(
            damaged_units(&events),
            vec![enemy(10), enemy(11), enemy(12)]
        );
    }

    #[test]
    fn group_spell_keeps_target_group_while_alive() {
        // グループ 1 が生きていれば、グループ 0 には当たらない
        let events = resolve_in(
            two_groups_world(),
            action_to_group(SAGE, THUNDER_WAVE_SKILL_ID, 1),
            0,
        );
        assert_eq!(
            damaged_units(&events),
            vec![enemy(10), enemy(11), enemy(12)]
        );
    }

    // --- 回復 ---

    /// 味方ひとりを選ぶ行動
    fn action_to_member(
        actor: PartyMemberId,
        skill_id: SkillId,
        target: PartyMemberId,
    ) -> GameAction {
        GameAction {
            selection: Selection::PartyMember(target),
            ..action(actor, skill_id)
        }
    }

    /// 回復を受けた対象と量の一覧（イベントの順）
    fn heals(events: &VecDeque<BattleEvent>) -> Vec<(GameUnit, u32)> {
        events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Effect {
                    effect: MessageEffect::Heal { unit, amount },
                } => Some((*unit, *amount)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn cure_wounds_heals_selected_member_by_rolled_amount() {
        // キュアウーンズは 5 + 1d6 なので 6〜11 回復する。
        // ゆうしゃの HP は満タンだが、表示と効果の量は最大 HP で頭打ちにしない（振った値のまま）
        for seed in 0..100 {
            let events = resolve_one(action_to_member(SAGE, CURE_WOUNDS_SKILL_ID, HERO), seed);
            let heals = heals(&events);
            assert_eq!(heals.len(), 1);
            let (unit, amount) = heals[0];
            assert_eq!(unit, GameUnit::from(HERO));
            assert!((6..=11).contains(&amount));
            let message = format!("ゆうしゃは{amount}ポイントかいふくした！");
            assert!(texts(&events).contains(&message.as_str()));
        }
    }

    #[test]
    fn cure_wounds_retargets_when_member_is_dead() {
        // 対象のゆうしゃが行動前に倒れていたら、生きている味方（けんじゃだけ）に狙い直す
        let mut world = world();
        world
            .state
            .apply(MessageEffect::Defeat { unit: HERO.into() });

        for seed in 0..20 {
            let events = resolve_in(
                world.clone(),
                action_to_member(SAGE, CURE_WOUNDS_SKILL_ID, HERO),
                seed,
            );
            let targets: Vec<GameUnit> = heals(&events).into_iter().map(|(unit, _)| unit).collect();
            assert_eq!(targets, vec![GameUnit::from(SAGE)]);
        }
    }

    // --- 状態の補正 ---

    /// ブレスドアーマー（受けるダメージ -2）が `unit` にかかっている World
    fn world_with_blessed_armor(unit: GameUnit, remaining_turns: u32) -> World {
        let mut world = world();
        world
            .state
            .conditions_mut(unit)
            .expect("存在するユニットを指定している")
            .push(ActiveCondition {
                id: BLESSED_ARMOR_CONDITION_ID,
                remaining_turns,
            });
        world
    }

    /// 与えたダメージの合計（ダメージ 0 はイベントに効果が付かないので 0 になる）
    fn total_damage(events: &VecDeque<BattleEvent>) -> u32 {
        events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Effect {
                    effect: MessageEffect::Damage { amount, .. },
                } => Some(*amount),
                _ => None,
            })
            .sum()
    }

    #[test]
    fn target_condition_reduces_damage() {
        // 同じシードなら出目も同じなので、差は対象の補正だけになる（呪文の下限は 0）
        for seed in 0..100 {
            let action = action(SAGE, FIRE_BOLT_SKILL_ID);
            let base = total_damage(&resolve_one(action, seed));
            let world = world_with_blessed_armor(enemy(0), 3);
            let reduced = total_damage(&resolve_in(world, action, seed));
            assert_eq!(reduced, base.saturating_sub(2));
        }
    }

    #[test]
    fn actor_damage_taken_condition_does_not_change_damage() {
        // 「受けるダメージ」の補正は、攻撃する側にかかっていても使わない
        for seed in 0..100 {
            let action = action(SAGE, FIRE_BOLT_SKILL_ID);
            let base = total_damage(&resolve_one(action, seed));
            let world = world_with_blessed_armor(SAGE.into(), 3);
            let with_condition = total_damage(&resolve_in(world, action, seed));
            assert_eq!(with_condition, base);
        }
    }

    // --- クリンナッププロセス ---

    /// クリンナップだけを行い、積まれたイベントを返す
    fn cleanup_in(world: World) -> VecDeque<BattleEvent> {
        let mut rng = StdRng::seed_from_u64(0);
        let mut resolver = TurnResolver::new(world, &mut rng);
        resolver.cleanup_process();
        resolver.battle_event_queue
    }

    /// イベントに付いている効果の一覧（イベントの順）
    fn effects(events: &VecDeque<BattleEvent>) -> Vec<MessageEffect> {
        events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Message { .. } => None,
                BattleEvent::Effect { effect } => Some(*effect),
                BattleEvent::ClearAll | BattleEvent::ClearDetails => None,
            })
            .collect()
    }

    #[test]
    fn cleanup_without_conditions_pushes_nothing() {
        assert!(cleanup_in(world()).is_empty());
    }

    #[test]
    fn cleanup_ticks_silently_while_condition_continues() {
        let events = cleanup_in(world_with_blessed_armor(HERO.into(), 2));

        assert_eq!(texts(&events), Vec::<&str>::new());
        assert_eq!(
            effects(&events),
            vec![MessageEffect::UpdateCondition {
                unit: HERO.into(),
                id: BLESSED_ARMOR_CONDITION_ID,
                remaining_turns: 1,
            }]
        );
    }

    #[test]
    fn cleanup_shows_message_when_condition_expires() {
        let events = cleanup_in(world_with_blessed_armor(HERO.into(), 1));

        assert_eq!(
            texts(&events),
            vec!["ゆうしゃのぼうぐからしゅくふくのひかりがきえた！"]
        );
        assert_eq!(
            effects(&events),
            vec![MessageEffect::UpdateCondition {
                unit: HERO.into(),
                id: BLESSED_ARMOR_CONDITION_ID,
                remaining_turns: 0,
            }]
        );
    }

    #[test]
    fn cleanup_skips_dead_unit() {
        let mut world = world_with_blessed_armor(enemy(0), 1);
        world.state.apply(MessageEffect::Defeat { unit: enemy(0) });

        assert!(cleanup_in(world).is_empty());
    }

    #[test]
    fn condition_expires_after_its_duration_through_events() {
        // App と同じように、イベントの効果だけを本物の World に適用して3ターン進める
        let mut world = world_with_blessed_armor(enemy(0), 3);
        let mut message_counts = vec![];
        for _ in 0..3 {
            let events = cleanup_in(world.clone());
            message_counts.push(texts(&events).len());
            for effect in effects(&events) {
                world.state.apply(effect);
            }
        }

        // メッセージが出るのは、切れる3ターン目だけ
        assert_eq!(message_counts, vec![0, 0, 1]);
        assert!(world.state.conditions(enemy(0)).is_empty());
    }

    #[test]
    fn cleanup_puts_page_break_before_each_expired_message() {
        // 2人同時に切れても、1人ずつ改ページして表示する
        let mut world = world_with_blessed_armor(HERO.into(), 1);
        world
            .state
            .conditions_mut(SAGE.into())
            .expect("存在するユニットを指定している")
            .push(ActiveCondition {
                id: BLESSED_ARMOR_CONDITION_ID,
                remaining_turns: 1,
            });

        let events = cleanup_in(world);
        let shown = without_effects(&events);

        assert_eq!(shown.len(), 4);
        assert!(matches!(shown[0], BattleEvent::ClearAll));
        assert!(matches!(shown[1], BattleEvent::Message { .. }));
        assert!(matches!(shown[2], BattleEvent::ClearAll));
        assert!(matches!(shown[3], BattleEvent::Message { .. }));
    }

    #[test]
    fn cleanup_expires_condition_without_message_silently() {
        // ぼうぎょは切れたときのメッセージがないので、改ページもせずに効果だけを積む
        let mut world = world();
        world
            .state
            .conditions_mut(HERO.into())
            .expect("存在するユニットを指定している")
            .push(ActiveCondition::new(GUARD_CONDITION_ID, 1));

        let events = cleanup_in(world);

        assert_eq!(texts(&events), Vec::<&str>::new());
        assert!(!events.iter().any(|e| matches!(e, BattleEvent::ClearAll)));
        assert_eq!(
            effects(&events),
            vec![MessageEffect::UpdateCondition {
                unit: HERO.into(),
                id: GUARD_CONDITION_ID,
                remaining_turns: 0,
            }]
        );
    }

    #[test]
    fn cleanup_does_not_break_page_while_condition_continues() {
        let events = cleanup_in(world_with_blessed_armor(HERO.into(), 2));

        assert!(!events.iter().any(|e| matches!(e, BattleEvent::ClearAll)));
    }

    #[test]
    fn cleanup_ticks_working_world_once() {
        // イベントを積むだけでなく、作業用の World も1ターン分だけ進む
        let mut rng = StdRng::seed_from_u64(0);
        let mut resolver = TurnResolver::new(world_with_blessed_armor(HERO.into(), 3), &mut rng);

        resolver.cleanup_process();

        let conditions = resolver.world.state.conditions(HERO.into());
        assert_eq!(conditions.len(), 1);
        assert_eq!(conditions[0].remaining_turns, 2);
    }
    // --- 状態をかける ---

    #[test]
    fn blessed_armor_adds_condition_with_message() {
        let events = resolve_one(action_to_member(SAGE, BLESSED_ARMOR_SKILL_ID, HERO), 0);

        assert_eq!(
            texts(&events),
            vec![
                "けんじゃはブレスドアーマーをとなえた！",
                "ゆうしゃのぼうぐがしゅくふくのひかりをおびた！",
            ]
        );
        assert!(effects(&events).contains(&MessageEffect::UpdateCondition {
            unit: HERO.into(),
            id: BLESSED_ARMOR_CONDITION_ID,
            remaining_turns: 3,
        }));
    }

    #[test]
    fn blessed_armor_updates_working_world() {
        // 作業用の World にもかかるので、同じターンのあとの行動に補正が反映される
        let mut rng = StdRng::seed_from_u64(0);
        let mut resolver = TurnResolver::new(world(), &mut rng);

        resolver.resolve_action(
            action_to_member(SAGE, BLESSED_ARMOR_SKILL_ID, HERO),
            PhaseTiming::Main,
        );

        assert_eq!(
            resolver.world.state.conditions(HERO.into()),
            &[ActiveCondition::new(BLESSED_ARMOR_CONDITION_ID, 3)]
        );
    }

    #[test]
    fn recasting_blessed_armor_resets_remaining_turns() {
        // かけ直すと、残りターンは継続ターン数に戻る（重ならない）
        let world = world_with_blessed_armor(HERO.into(), 1);
        let mut rng = StdRng::seed_from_u64(0);
        let mut resolver = TurnResolver::new(world, &mut rng);

        resolver.resolve_action(
            action_to_member(SAGE, BLESSED_ARMOR_SKILL_ID, HERO),
            PhaseTiming::Main,
        );

        assert_eq!(
            resolver.world.state.conditions(HERO.into()),
            &[ActiveCondition::new(BLESSED_ARMOR_CONDITION_ID, 3)]
        );
    }

    #[test]
    fn blessed_armor_reduces_damage_after_cast() {
        // ブレスドアーマー（受けるダメージ -2）をかけた World では、ゆうしゃへのダメージが 2 減る
        let enemy_attack = GameAction {
            actor: enemy(0),
            skill_id: NORMAL_ATTACK_SKILL_ID,
            selection: Selection::PartyGroup,
        };
        let mut cast_rng = StdRng::seed_from_u64(0);
        let mut caster = TurnResolver::new(world(), &mut cast_rng);
        caster.resolve_action(
            action_to_member(SAGE, BLESSED_ARMOR_SKILL_ID, HERO),
            PhaseTiming::Main,
        );
        let blessed_world = caster.world.clone();

        for seed in 0..100 {
            let base = resolve_in(world(), enemy_attack, seed);
            let reduced = resolve_in(blessed_world.clone(), enemy_attack, seed);
            // 狙われる相手も同じシードなら同じ。ゆうしゃが狙われたときだけ比べる
            let hero_damage = |events: &VecDeque<BattleEvent>| {
                events.iter().find_map(|e| match e {
                    BattleEvent::Effect {
                        effect: MessageEffect::Damage { unit, amount },
                    } if *unit == GameUnit::from(HERO) => Some(*amount),
                    _ => None,
                })
            };
            if let (Some(base), Some(reduced)) = (hero_damage(&base), hero_damage(&reduced)) {
                assert_eq!(reduced, base.saturating_sub(2).max(1));
            }
        }
    }
    // --- 味方全体にかける ---

    /// けんじゃがホーリーウエポンを味方全体に唱える行動
    fn holy_weapon_action() -> GameAction {
        GameAction {
            actor: SAGE.into(),
            skill_id: HOLY_WEAPON_SKILL_ID,
            selection: Selection::PartyAll,
        }
    }

    #[test]
    fn holy_weapon_adds_condition_to_all_living_members() {
        let events = resolve_one(holy_weapon_action(), 0);

        assert_eq!(
            texts(&events),
            vec![
                "けんじゃはホーリーウエポンをとなえた！",
                "ゆうしゃのぶきがせいなるひかりをおびた！",
                "けんじゃのぶきがせいなるひかりをおびた！",
            ]
        );
        // 複数の対象なので、対象ごとに2行目以降を入れ替える
        assert_eq!(clear_details_count(&events), 2);
    }

    #[test]
    fn holy_weapon_skips_dead_member() {
        let mut world = world();
        world
            .state
            .apply(MessageEffect::Defeat { unit: HERO.into() });

        let events = resolve_in(world, holy_weapon_action(), 0);

        assert_eq!(
            texts(&events),
            vec![
                "けんじゃはホーリーウエポンをとなえた！",
                "けんじゃのぶきがせいなるひかりをおびた！",
            ]
        );
    }

    #[test]
    fn holy_weapon_multiplies_weapon_damage() {
        // ホーリーウエポン（武器で与えるダメージ ×1.5、四捨五入）がかかったゆうしゃの通常攻撃
        let mut world_with_holy_weapon = world();
        world_with_holy_weapon
            .state
            .conditions_mut(HERO.into())
            .expect("存在するユニットを指定している")
            .push(ActiveCondition::new(HOLY_WEAPON_CONDITION_ID, 3));

        for seed in 0..100 {
            let attack = action(HERO, NORMAL_ATTACK_SKILL_ID);
            let base = total_damage(&resolve_one(attack, seed));
            let boosted = total_damage(&resolve_in(world_with_holy_weapon.clone(), attack, seed));
            if base >= 2 {
                assert_eq!(boosted, (f64::from(base) * 1.5).round() as u32);
            } else {
                // 最低保証の 1 は、元の値が 1 なのか 0 以下なのか区別できない
                assert!(boosted == base || boosted == 2);
            }
        }
    }

    #[test]
    fn holy_weapon_does_not_change_spell_damage() {
        // 武器のダメージだけが対象で、じゅもんのダメージは変わらない
        let mut world_with_holy_weapon = world();
        world_with_holy_weapon
            .state
            .conditions_mut(SAGE.into())
            .expect("存在するユニットを指定している")
            .push(ActiveCondition::new(HOLY_WEAPON_CONDITION_ID, 3));

        for seed in 0..100 {
            let fire_bolt = action(SAGE, FIRE_BOLT_SKILL_ID);
            let base = total_damage(&resolve_one(fire_bolt, seed));
            let with_condition =
                total_damage(&resolve_in(world_with_holy_weapon.clone(), fire_bolt, seed));
            assert_eq!(with_condition, base);
        }
    }
}
