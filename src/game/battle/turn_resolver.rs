use crate::game::battle::rule::{CheckResult, attack, check_roll, choose_target, heal, initiative};
use crate::game::battle::{BattleEvent, GameAction, Selection, check_battle_result};
use crate::game::condition::{ActiveCondition, ConditionId};
use crate::game::enemies::{EnemyGroupId, EnemyId};
use crate::game::party::{PartyMember, PartyMemberId};
use crate::game::skill::{
    AttackType, BaseDamage, Cost, EffectKind, EffectTrigger, Power, ResistEffect, Skill,
    SkillActivation, SkillEffect, TargetScope,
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

impl CheckResult {
    /// 判定結果の文字列を返す、何も表示しない場合は `None`
    fn result_message(&self, world: &World, target_unit: GameUnit) -> Option<String> {
        let target_name = world.name(target_unit);
        match self {
            CheckResult::Miss => match target_unit {
                GameUnit::Party { .. } => Some(format!("{target_name}はすばやくみをかわした！")),
                GameUnit::Enemy { .. } => {
                    Some(format!("ミス！　{target_name}はダメージをうけない！"))
                }
            },
            CheckResult::Hit => None,
            CheckResult::Resist { .. } => Some(format!("{target_name}はていこうした！")),
            CheckResult::CriticalHit => Some("クリティカルヒット！".to_string()),
        }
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
    pub(super) fn setup_process(&mut self, game_actions: &[GameAction]) {
        self.resolve_actions(game_actions, |skill| skill.setup.as_ref());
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
        // セットアッププロセスで終了している場合があるのでチェックを入れる
        if self.is_battle_finished() {
            return;
        }

        self.resolve_actions(game_actions, |skill| skill.main.as_ref());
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

    fn push_message_event(&mut self, message: String) {
        self.battle_event_queue
            .push_back(BattleEvent::message(message));
    }

    fn push_effect_event(&mut self, effect: MessageEffect) {
        self.world.state.apply(effect);
        self.battle_event_queue
            .push_back(BattleEvent::effect(effect));
    }

    /// メッセージと、それに続けて効果を積む
    fn push_message_and_effect_event(&mut self, message: String, effect: MessageEffect) {
        self.push_message_event(message);
        self.push_effect_event(effect);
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

    /// 行動を順に実行する。スキルのどの発動を使うかは `select` で選ぶ
    fn resolve_actions(
        &mut self,
        game_actions: &[GameAction],
        select: impl Fn(&Skill) -> Option<&SkillActivation>,
    ) {
        for action in game_actions {
            let Some(activation) = select(self.world.skill(action.skill_id)).cloned() else {
                continue;
            };

            // 倒れたキャラの行動は飛ばす
            if self.world.state.is_dead(action.actor) {
                continue;
            }

            if self.has_events() {
                self.push_clear_all_event();
            }

            self.resolve_action(*action, &activation);

            if self.is_battle_finished() {
                break;
            }
        }
    }

    /// 宣言してから効果を発動する。コストが足りなければ発動しない
    fn resolve_action(&mut self, action: GameAction, activation: &SkillActivation) {
        if self.declare_activation(action, activation) {
            self.perform_action(action, &activation.effects);
        }
    }

    /// 行動宣言メッセージを積む
    ///
    /// [`SkillActivation`] にメッセージがない場合はコスト支払いをしない
    /// また、コストが足りず発動できない場合はメッセージを積み、`false` を返す
    #[must_use]
    fn declare_activation(&mut self, action: GameAction, activation: &SkillActivation) -> bool {
        let skill = self.world.skill(action.skill_id);
        let cost = skill.cost;
        let actor_name = self.world.name(action.actor);
        let Some(message) = activation.format_message(&skill.name, &actor_name) else {
            return true;
        };
        self.push_message_event(message);

        let Some(cost) = cost else {
            return true;
        };
        if !self.world.can_use_skill(action.actor, action.skill_id) {
            let cost_string = match cost {
                Cost::Mp(_) => "ＭＰ",
                Cost::Hp(_) => "ＨＰ",
            };
            self.push_message_event(format!("しかし{cost_string}がたりない。"));
            return false;
        }
        self.push_effect_event(MessageEffect::PayCost {
            unit: action.actor,
            cost,
        });
        true
    }

    /// 対象を決めて `effects` を発動する
    fn perform_action(&mut self, action: GameAction, effects: &[SkillEffect]) {
        let scope = self.world.skill(action.skill_id).target;

        // ターゲットを決める
        let target_units = self.find_targets(action);

        for target_unit in target_units {
            // スキルの対象範囲の場合はアクションメッセージ以外をクリアする
            if scope.is_multiple_target() {
                self.push_clear_details_event();
            }

            self.perform_effects(effects, action.actor, target_unit);
        }
    }

    /// スキル効果（ひとつのスキルは複数の [`SkillEffect`] を持つ）をすべて解決する
    fn perform_effects(
        &mut self,
        effects: &[SkillEffect],
        actor_unit: GameUnit,
        target_unit: GameUnit,
    ) {
        // 最初のスキルと残りのスキルに分ける
        let Some((first, rest)) = effects.split_first() else {
            return;
        };
        let on_first_success = self.perform_effect(first, actor_unit, target_unit);
        for effect in rest {
            // すでに敵が倒れていたら追加効果は発動しない
            if self.world.state.is_dead(target_unit) {
                break;
            }
            match effect.trigger {
                EffectTrigger::Always => {
                    self.perform_effect(effect, actor_unit, target_unit);
                }
                EffectTrigger::OnFirstSuccess => {
                    if on_first_success {
                        self.perform_effect(effect, actor_unit, target_unit);
                    }
                }
            }
        }
    }

    /// 個別の [`SkillEffect`] の判定を行う、成功とみなされた場合 `true` を返す
    fn perform_effect(
        &mut self,
        effect: &SkillEffect,
        actor_unit: GameUnit,
        target_unit: GameUnit,
    ) -> bool {
        let actor_status = self.world.state.status(actor_unit);
        let target_status = self.world.state.status(target_unit);

        // 攻撃判定ロールを行う
        let check_result = check_roll(effect.check, actor_status, target_status, self.rng);
        if let Some(message) = check_result.result_message(&self.world, target_unit) {
            self.push_message_event(message);
        }

        match &effect.kind {
            EffectKind::Damage {
                attack_type,
                base_damage,
                extra,
            } => {
                let mut powers = match base_damage {
                    BaseDamage::Weapon { extra_dice } => {
                        self.world.weapon(actor_unit).with_extra_dice(*extra_dice)
                    }
                    BaseDamage::Fixed { power } => vec![*power],
                };
                powers.extend(extra);
                self.deal_damage(*attack_type, check_result, actor_unit, target_unit, &powers);
            }
            EffectKind::Heal { power } => self.restore_hp(target_unit, *power),
            EffectKind::Condition { condition_id } => {
                self.add_condition(check_result, target_unit, *condition_id);
            }
        }

        match check_result {
            CheckResult::Miss | CheckResult::Resist { .. } => false,
            CheckResult::Hit | CheckResult::CriticalHit => true,
        }
    }

    /// ダメージ判定を行い結果のメッセージを積む
    fn deal_damage(
        &mut self,
        attack_type: AttackType,
        check_result: CheckResult,
        actor_unit: GameUnit,
        target_unit: GameUnit,
        powers: &[Power],
    ) {
        // ミスの場合はダメージ表示をしない
        match check_result {
            CheckResult::Miss => return,
            CheckResult::Resist { .. } | CheckResult::Hit | CheckResult::CriticalHit => {}
        }

        let target_name = self.world.name(target_unit);
        let damage = attack(
            attack_type,
            check_result,
            self.world.state.status(actor_unit),
            &self.world.condition_modifiers(actor_unit),
            &self.world.condition_modifiers(target_unit),
            powers,
            self.rng,
        );

        if damage == 0 {
            self.push_message_event(format!("{target_name}はダメージをうけなかった！"));
        } else {
            let damage_effect = MessageEffect::Damage {
                unit: target_unit,
                amount: damage,
            };
            let message = match target_unit {
                GameUnit::Party { .. } => {
                    format!("{target_name}は{damage}ポイントのダメージをうけた！")
                }
                GameUnit::Enemy { .. } => {
                    format!("{target_name}に{damage}ポイントのダメージをあたえた！")
                }
            };
            self.push_message_and_effect_event(message, damage_effect);
        }

        // 死亡判定
        if self.world.state.hp(target_unit).current == 0 {
            let defeat_effect = MessageEffect::Defeat { unit: target_unit };
            let message = match target_unit {
                GameUnit::Party { .. } => format!("{target_name}はたおれた。"),
                GameUnit::Enemy { .. } => format!("{target_name}をやっつけた。"),
            };
            self.push_message_and_effect_event(message, defeat_effect);
        }
    }

    /// 回復量判定を行い、結果のメッセージを積む
    fn restore_hp(&mut self, target_unit: GameUnit, power: Power) {
        let amount = heal(power, self.rng);
        let name = self.world.name(target_unit);
        let heal_effect = MessageEffect::Heal {
            unit: target_unit,
            amount,
        };
        self.push_message_and_effect_event(
            format!("{name}は{amount}ポイントかいふくした！"),
            heal_effect,
        );
    }

    /// 状態異常判定を行い、結果のメッセージを積む
    fn add_condition(
        &mut self,
        check_result: CheckResult,
        target_unit: GameUnit,
        condition_id: ConditionId,
    ) {
        let condition = self.world.master.condition(condition_id);
        let remaining_turns = match check_result {
            CheckResult::Miss => 0,
            CheckResult::Hit | CheckResult::CriticalHit => condition.duration,
            CheckResult::Resist(resist_effect) => match resist_effect {
                ResistEffect::Halve => condition.duration / 2,
                ResistEffect::Shorten(turn) => condition.duration.saturating_sub(turn),
                ResistEffect::Negate => 0,
            },
        };
        // すでにかかっているかをチェック
        let current_remaining_turns = self
            .world
            .state
            .conditions(target_unit)
            .iter()
            .find(|c| c.id == condition_id)
            .map_or(0, |c| c.remaining_turns);

        // 現在の効果時間より短い場合は何もしない
        if remaining_turns <= current_remaining_turns {
            return;
        }

        let effect = MessageEffect::UpdateCondition {
            unit: target_unit,
            id: condition_id,
            remaining_turns,
        };

        // 上書きされた場合と新規にかかった場合でメッセージを出し分け
        let target_name = self.world.name(target_unit);
        let message = if current_remaining_turns > 0 {
            condition.format_reapplied_message(&target_name)
        } else {
            condition.format_added_message(&target_name)
        };

        match message {
            Some(message) => self.push_message_and_effect_event(message, effect),
            None => self.push_effect_event(effect),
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
            self.push_message_and_effect_event(message, effect);
        } else {
            self.push_effect_event(effect);
        }
    }

    /// スキルの選択範囲と `action` の選択範囲の組み合わせから、実際に影響が及ぶ範囲を返す
    #[must_use]
    fn find_targets(&mut self, action: GameAction) -> Vec<GameUnit> {
        let skill = self.world.skill(action.skill_id);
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
    use crate::game::battle::tests::{effects, texts};
    use crate::game::dice::D6;
    use crate::game::skill::{DamageKind, NORMAL_ATTACK_SKILL_ID, SkillId};
    use crate::game::test_data::{
        TEST_ATTACK_AND_CONDITION_SKILL_ID, TEST_ATTACK_SPELL_ID, TEST_FIGHTER_ID,
        TEST_FLAME_SLASH_SKILL_ID, TEST_GROUP_ATTACK_SPELL_ID, TEST_GUARD_CONDITION_ID,
        TEST_HEAL_AND_REDUCTION_SPELL_ID, TEST_HEAL_SPELL_ID, TEST_MAGE_ID,
        TEST_MAGIC_BOOST_SPELL_ID, TEST_POWER_SLASH_SKILL_ID, TEST_REDUCTION_CONDITION_ID,
        TEST_REDUCTION_SPELL_ID, TEST_SHORTEN_SPELL_ID, TEST_WEAPON_BOOST_CONDITION_ID,
        TEST_WEAPON_BOOST_SPELL_ID, test_world, test_world_with_two_groups,
    };
    use rand::SeedableRng;

    /// 先頭の敵グループを狙う行動
    fn action(actor: PartyMemberId, skill_id: SkillId) -> GameAction {
        GameAction {
            actor: actor.into(),
            skill_id,
            selection: Selection::EnemyGroup(EnemyGroupId(0)),
        }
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
        resolve_in(test_world(), action, seed)
    }

    /// 指定した World で1つの行動だけを解決して、積まれたイベントを返す
    fn resolve_in(world: World, action: GameAction, seed: u64) -> VecDeque<BattleEvent> {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut resolver = TurnResolver::new(world, &mut rng);
        resolver.main_process(&[action]);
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

    #[test]
    fn normal_attack_message_uses_actor_name() {
        let events = resolve_one(action(TEST_FIGHTER_ID, NORMAL_ATTACK_SKILL_ID), 0);
        assert_eq!(texts(&events)[0], "テスト戦士のテストこうげき！");
    }

    #[test]
    fn spell_message_uses_actor_and_skill_name() {
        let events = resolve_one(action(TEST_MAGE_ID, TEST_ATTACK_SPELL_ID), 0);
        assert_eq!(
            texts(&events)[0],
            "テスト魔法使いはテスト単体攻撃をとなえた！"
        );
    }

    #[test]
    fn attack_spell_deals_spell_damage_to_target() {
        // テスト魔法使い（+5）からテスト敵（抵抗値 6）へは必ず効くので、2d6 のダメージがそのまま入る
        // 命中判定ではないので、外れやクリティカルにならない
        for seed in 0..100 {
            let events = resolve_one(action(TEST_MAGE_ID, TEST_ATTACK_SPELL_ID), seed);
            assert_eq!(damaged_units(&events).len(), 1);
            assert!((2..=12).contains(&total_damage(&events)));
            assert!(!texts(&events).contains(&"クリティカルヒット！"));
        }
    }

    #[test]
    fn group_spell_hits_every_enemy_in_group() {
        let events = resolve_one(action(TEST_MAGE_ID, TEST_GROUP_ATTACK_SPELL_ID), 0);
        assert_eq!(damaged_units(&events), vec![enemy(0), enemy(1), enemy(2)]);
    }

    #[test]
    fn group_spell_skips_defeated_enemy() {
        let mut world = test_world();
        world.state.apply(MessageEffect::Defeat { unit: enemy(1) });

        let events = resolve_in(world, action(TEST_MAGE_ID, TEST_GROUP_ATTACK_SPELL_ID), 0);
        assert_eq!(damaged_units(&events), vec![enemy(0), enemy(2)]);
    }

    #[test]
    fn group_spell_puts_page_break_before_each_target() {
        let events = resolve_one(action(TEST_MAGE_ID, TEST_GROUP_ATTACK_SPELL_ID), 0);
        let shown = without_effects(&events);

        // 「となえた！」の直後に詳細削除、対象3体の前に1回ずつ、最後には付かない
        assert!(matches!(shown[0], BattleEvent::Message { .. }));
        assert!(matches!(shown[1], BattleEvent::ClearDetails));
        assert_eq!(clear_details_count(&events), 3);
        assert!(matches!(shown.last(), Some(BattleEvent::Message { .. })));
    }

    #[test]
    fn single_target_spell_has_no_page_break() {
        let events = resolve_one(action(TEST_MAGE_ID, TEST_ATTACK_SPELL_ID), 0);
        assert_eq!(clear_details_count(&events), 0);
    }

    #[test]
    fn spell_without_enough_mp_stops_before_targets() {
        let mut world = test_world();
        // テスト魔法使いの MP を 50 → 5 にして、テストグループ攻撃（MP 10）を唱えられなくする
        world.state.apply(MessageEffect::PayCost {
            unit: TEST_MAGE_ID.into(),
            cost: Cost::Mp(45),
        });

        let events = resolve_in(world, action(TEST_MAGE_ID, TEST_GROUP_ATTACK_SPELL_ID), 0);
        assert_eq!(
            texts(&events),
            vec![
                "テスト魔法使いはテストグループ攻撃をとなえた！",
                "しかしＭＰがたりない。"
            ]
        );
        assert_eq!(clear_details_count(&events), 0);
    }

    #[test]
    fn single_target_chooses_minimum_hp_enemy() {
        let mut world = test_world();
        world.state.apply(MessageEffect::Damage {
            unit: enemy(1),
            amount: 5,
        });

        let events = resolve_in(world, action(TEST_MAGE_ID, TEST_ATTACK_SPELL_ID), 0);
        assert_eq!(damaged_units(&events), vec![enemy(1)]);
    }

    #[test]
    fn single_target_retargets_when_group_is_terminated() {
        // グループ 0 が全滅していたら、生き残っているグループ 1 の敵を狙う
        for seed in 0..20 {
            let mut world = test_world_with_two_groups();
            for id in 0..3 {
                world.state.apply(MessageEffect::Defeat { unit: enemy(id) });
            }

            let events = resolve_in(
                world,
                action_to_group(TEST_MAGE_ID, TEST_ATTACK_SPELL_ID, 0),
                seed,
            );
            let damaged = damaged_units(&events);
            assert_eq!(damaged.len(), 1);
            assert!([enemy(10), enemy(11), enemy(12)].contains(&damaged[0]));
        }
    }

    #[test]
    fn group_spell_retargets_when_group_is_terminated() {
        let mut world = test_world_with_two_groups();
        for id in 0..3 {
            world.state.apply(MessageEffect::Defeat { unit: enemy(id) });
        }

        let events = resolve_in(
            world,
            action_to_group(TEST_MAGE_ID, TEST_GROUP_ATTACK_SPELL_ID, 0),
            0,
        );
        assert_eq!(
            damaged_units(&events),
            vec![enemy(10), enemy(11), enemy(12)]
        );
    }

    #[test]
    fn group_spell_keeps_target_group_while_alive() {
        // グループ 1 が生きていれば、グループ 0 には当たらない
        let events = resolve_in(
            test_world_with_two_groups(),
            action_to_group(TEST_MAGE_ID, TEST_GROUP_ATTACK_SPELL_ID, 1),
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
    fn heal_spell_heals_selected_member_by_rolled_amount() {
        // テスト回復は 5 + 1d6 なので 6〜11 回復する。
        // テスト戦士の HP は満タンだが、表示と効果の量は最大 HP で頭打ちにしない（振った値のまま）
        for seed in 0..100 {
            let events = resolve_one(
                action_to_member(TEST_MAGE_ID, TEST_HEAL_SPELL_ID, TEST_FIGHTER_ID),
                seed,
            );
            let heals = heals(&events);
            assert_eq!(heals.len(), 1);
            let (unit, amount) = heals[0];
            assert_eq!(unit, GameUnit::from(TEST_FIGHTER_ID));
            assert!((6..=11).contains(&amount));
            let message = format!("テスト戦士は{amount}ポイントかいふくした！");
            assert!(texts(&events).contains(&message.as_str()));
        }
    }

    #[test]
    fn heal_spell_retargets_when_member_is_dead() {
        // 対象のテスト戦士が行動前に倒れていたら、生きている味方（テスト魔法使いだけ）に狙い直す
        let mut world = test_world();
        world.state.apply(MessageEffect::Defeat {
            unit: TEST_FIGHTER_ID.into(),
        });

        for seed in 0..20 {
            let events = resolve_in(
                world.clone(),
                action_to_member(TEST_MAGE_ID, TEST_HEAL_SPELL_ID, TEST_FIGHTER_ID),
                seed,
            );
            let targets: Vec<GameUnit> = heals(&events).into_iter().map(|(unit, _)| unit).collect();
            assert_eq!(targets, vec![GameUnit::from(TEST_MAGE_ID)]);
        }
    }

    // --- 状態の補正 ---

    /// テスト軽減（受けるダメージ -2）が `unit` にかかっている World
    fn world_with_reduction(unit: GameUnit, remaining_turns: u32) -> World {
        let mut world = test_world();
        world
            .state
            .conditions_mut(unit)
            .expect("存在するユニットを指定している")
            .push(ActiveCondition {
                id: TEST_REDUCTION_CONDITION_ID,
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
            let action = action(TEST_MAGE_ID, TEST_ATTACK_SPELL_ID);
            let base = total_damage(&resolve_one(action, seed));
            let world = world_with_reduction(enemy(0), 3);
            let reduced = total_damage(&resolve_in(world, action, seed));
            assert_eq!(reduced, base.saturating_sub(2));
        }
    }

    #[test]
    fn actor_damage_reduction_does_not_change_damage() {
        // ダメージ軽減の補正は、攻撃する側にかかっていても使わない
        for seed in 0..100 {
            let action = action(TEST_MAGE_ID, TEST_ATTACK_SPELL_ID);
            let base = total_damage(&resolve_one(action, seed));
            let world = world_with_reduction(TEST_MAGE_ID.into(), 3);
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

    #[test]
    fn cleanup_without_conditions_pushes_nothing() {
        assert!(cleanup_in(test_world()).is_empty());
    }

    #[test]
    fn cleanup_ticks_silently_while_condition_continues() {
        let events = cleanup_in(world_with_reduction(TEST_FIGHTER_ID.into(), 2));

        assert_eq!(texts(&events), Vec::<&str>::new());
        assert_eq!(
            effects(&events),
            vec![MessageEffect::UpdateCondition {
                unit: TEST_FIGHTER_ID.into(),
                id: TEST_REDUCTION_CONDITION_ID,
                remaining_turns: 1,
            }]
        );
    }

    #[test]
    fn cleanup_shows_message_when_condition_expires() {
        let events = cleanup_in(world_with_reduction(TEST_FIGHTER_ID.into(), 1));

        assert_eq!(texts(&events), vec!["テスト戦士のテスト軽減がきれた！"]);
        assert_eq!(
            effects(&events),
            vec![MessageEffect::UpdateCondition {
                unit: TEST_FIGHTER_ID.into(),
                id: TEST_REDUCTION_CONDITION_ID,
                remaining_turns: 0,
            }]
        );
    }

    #[test]
    fn cleanup_skips_dead_unit() {
        let mut world = world_with_reduction(enemy(0), 1);
        world.state.apply(MessageEffect::Defeat { unit: enemy(0) });

        assert!(cleanup_in(world).is_empty());
    }

    #[test]
    fn condition_expires_after_its_duration_through_events() {
        // App と同じように、イベントの効果だけを本物の World に適用して3ターン進める
        let mut world = world_with_reduction(enemy(0), 3);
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
        let mut world = world_with_reduction(TEST_FIGHTER_ID.into(), 1);
        world
            .state
            .conditions_mut(TEST_MAGE_ID.into())
            .expect("存在するユニットを指定している")
            .push(ActiveCondition {
                id: TEST_REDUCTION_CONDITION_ID,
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
        let mut world = test_world();
        world
            .state
            .conditions_mut(TEST_FIGHTER_ID.into())
            .expect("存在するユニットを指定している")
            .push(ActiveCondition::new(TEST_GUARD_CONDITION_ID, 1));

        let events = cleanup_in(world);

        assert_eq!(texts(&events), Vec::<&str>::new());
        assert!(!events.iter().any(|e| matches!(e, BattleEvent::ClearAll)));
        assert_eq!(
            effects(&events),
            vec![MessageEffect::UpdateCondition {
                unit: TEST_FIGHTER_ID.into(),
                id: TEST_GUARD_CONDITION_ID,
                remaining_turns: 0,
            }]
        );
    }

    #[test]
    fn cleanup_does_not_break_page_while_condition_continues() {
        let events = cleanup_in(world_with_reduction(TEST_FIGHTER_ID.into(), 2));

        assert!(!events.iter().any(|e| matches!(e, BattleEvent::ClearAll)));
    }

    #[test]
    fn cleanup_ticks_working_world_once() {
        // イベントを積むだけでなく、作業用の World も1ターン分だけ進む
        let mut rng = StdRng::seed_from_u64(0);
        let mut resolver =
            TurnResolver::new(world_with_reduction(TEST_FIGHTER_ID.into(), 3), &mut rng);

        resolver.cleanup_process();

        let conditions = resolver.world.state.conditions(TEST_FIGHTER_ID.into());
        assert_eq!(conditions.len(), 1);
        assert_eq!(conditions[0].remaining_turns, 2);
    }
    // --- 状態をかける ---

    #[test]
    fn condition_spell_adds_condition_with_message() {
        let events = resolve_one(
            action_to_member(TEST_MAGE_ID, TEST_REDUCTION_SPELL_ID, TEST_FIGHTER_ID),
            0,
        );

        assert_eq!(
            texts(&events),
            vec![
                "テスト魔法使いはテスト軽減をとなえた！",
                "テスト戦士にテスト軽減がかかった！",
            ]
        );
        assert!(effects(&events).contains(&MessageEffect::UpdateCondition {
            unit: TEST_FIGHTER_ID.into(),
            id: TEST_REDUCTION_CONDITION_ID,
            remaining_turns: 3,
        }));
    }

    #[test]
    fn condition_spell_updates_working_world() {
        // 作業用の World にもかかるので、同じターンのあとの行動に補正が反映される
        let mut rng = StdRng::seed_from_u64(0);
        let mut resolver = TurnResolver::new(test_world(), &mut rng);

        resolver.main_process(&[action_to_member(
            TEST_MAGE_ID,
            TEST_REDUCTION_SPELL_ID,
            TEST_FIGHTER_ID,
        )]);

        assert_eq!(
            resolver.world.state.conditions(TEST_FIGHTER_ID.into()),
            &[ActiveCondition::new(TEST_REDUCTION_CONDITION_ID, 3)]
        );
    }

    #[test]
    fn recasting_condition_spell_resets_remaining_turns() {
        // かけ直すと、残りターンは継続ターン数に戻る（重ならない）
        let world = world_with_reduction(TEST_FIGHTER_ID.into(), 1);
        let mut rng = StdRng::seed_from_u64(0);
        let mut resolver = TurnResolver::new(world, &mut rng);

        resolver.main_process(&[action_to_member(
            TEST_MAGE_ID,
            TEST_REDUCTION_SPELL_ID,
            TEST_FIGHTER_ID,
        )]);

        assert_eq!(
            resolver.world.state.conditions(TEST_FIGHTER_ID.into()),
            &[ActiveCondition::new(TEST_REDUCTION_CONDITION_ID, 3)]
        );
    }

    #[test]
    fn reduction_spell_reduces_damage_after_cast() {
        // テスト軽減（受けるダメージ -2）をかけた World では、テスト戦士へのダメージが 2 減る
        let enemy_attack = GameAction {
            actor: enemy(0),
            skill_id: NORMAL_ATTACK_SKILL_ID,
            selection: Selection::PartyGroup,
        };
        let mut cast_rng = StdRng::seed_from_u64(0);
        let mut caster = TurnResolver::new(test_world(), &mut cast_rng);
        caster.main_process(&[action_to_member(
            TEST_MAGE_ID,
            TEST_REDUCTION_SPELL_ID,
            TEST_FIGHTER_ID,
        )]);
        let reduced_world = caster.world.clone();

        for seed in 0..100 {
            let base = resolve_in(test_world(), enemy_attack, seed);
            let reduced = resolve_in(reduced_world.clone(), enemy_attack, seed);
            // 狙われる相手も同じシードなら同じ。テスト戦士が狙われたときだけ比べる
            let fighter_damage = |events: &VecDeque<BattleEvent>| {
                events.iter().find_map(|e| match e {
                    BattleEvent::Effect {
                        effect: MessageEffect::Damage { unit, amount },
                    } if *unit == GameUnit::from(TEST_FIGHTER_ID) => Some(*amount),
                    _ => None,
                })
            };
            if let (Some(base), Some(reduced)) = (fighter_damage(&base), fighter_damage(&reduced)) {
                assert_eq!(reduced + 2, base);
            }
        }
    }
    // --- 味方全体にかける ---

    /// テスト魔法使いがテスト武器強化を味方全体に唱える行動
    fn weapon_boost_action() -> GameAction {
        GameAction {
            actor: TEST_MAGE_ID.into(),
            skill_id: TEST_WEAPON_BOOST_SPELL_ID,
            selection: Selection::PartyAll,
        }
    }

    #[test]
    fn all_allies_spell_adds_condition_to_all_living_members() {
        let events = resolve_one(weapon_boost_action(), 0);

        assert_eq!(
            texts(&events),
            vec![
                "テスト魔法使いはテスト武器強化をとなえた！",
                "テスト戦士にテスト武器強化がかかった！",
                "テスト魔法使いにテスト武器強化がかかった！",
            ]
        );
        // 複数の対象なので、対象ごとに2行目以降を入れ替える
        assert_eq!(clear_details_count(&events), 2);
    }

    #[test]
    fn all_allies_spell_skips_dead_member() {
        let mut world = test_world();
        world.state.apply(MessageEffect::Defeat {
            unit: TEST_FIGHTER_ID.into(),
        });

        let events = resolve_in(world, weapon_boost_action(), 0);

        assert_eq!(
            texts(&events),
            vec![
                "テスト魔法使いはテスト武器強化をとなえた！",
                "テスト魔法使いにテスト武器強化がかかった！",
            ]
        );
    }

    #[test]
    fn weapon_boost_adds_dice_to_weapon_damage() {
        // テスト武器強化（武器のダメージ + 2d6）がかかったテスト戦士の通常攻撃
        let mut world_with_weapon_boost = test_world();
        world_with_weapon_boost
            .state
            .conditions_mut(TEST_FIGHTER_ID.into())
            .expect("存在するユニットを指定している")
            .push(ActiveCondition::new(TEST_WEAPON_BOOST_CONDITION_ID, 3));

        for seed in 0..100 {
            let attack = action(TEST_FIGHTER_ID, NORMAL_ATTACK_SKILL_ID);
            let base = total_damage(&resolve_one(attack, seed));
            let boosted = total_damage(&resolve_in(world_with_weapon_boost.clone(), attack, seed));
            if base == 0 {
                // 外れたら追加ダメージも出ない
                assert_eq!(boosted, 0);
            } else {
                let diff = i64::from(boosted) - i64::from(base);
                assert!(
                    (2..=12).contains(&diff),
                    "seed={seed}: base={base}, boosted={boosted}"
                );
            }
        }
    }

    #[test]
    fn magic_boost_adds_extra_damage_to_spell() {
        // 必ず抵抗されない組み合わせなので、同じシードなら差は追加ダメージの 10 だけになる
        let mut cast_rng = StdRng::seed_from_u64(0);
        let mut caster = TurnResolver::new(test_world(), &mut cast_rng);
        caster.main_process(&[action_to_member(
            TEST_MAGE_ID,
            TEST_MAGIC_BOOST_SPELL_ID,
            TEST_MAGE_ID,
        )]);
        let boosted_world = caster.world.clone();

        for seed in 0..100 {
            let attack = action(TEST_MAGE_ID, TEST_ATTACK_SPELL_ID);
            let base = total_damage(&resolve_one(attack, seed));
            let boosted = total_damage(&resolve_in(boosted_world.clone(), attack, seed));
            assert_eq!(boosted, base + 10, "seed={seed}");
        }
    }

    // --- 複数の効果 ---

    #[test]
    fn every_always_effect_is_resolved_in_order() {
        let action = action_to_member(
            TEST_MAGE_ID,
            TEST_HEAL_AND_REDUCTION_SPELL_ID,
            TEST_FIGHTER_ID,
        );
        let events = resolve_one(action, 0);

        // 先頭は MP の消費。そのあとに、回復と状態異常が登録した順に並ぶ
        assert!(matches!(
            effects(&events)[1..],
            [
                MessageEffect::Heal { .. },
                MessageEffect::UpdateCondition { .. }
            ]
        ));
    }

    /// テスト戦士がテスト敵に、攻撃が当たったら抵抗判定をして状態異常をかける技を使う
    fn resolve_attack_and_condition(world: World, seed: u64) -> VecDeque<BattleEvent> {
        let action = action(TEST_FIGHTER_ID, TEST_ATTACK_AND_CONDITION_SKILL_ID);
        resolve_in(world, action, seed)
    }

    fn adds_condition(events: &VecDeque<BattleEvent>) -> bool {
        effects(events)
            .iter()
            .any(|e| matches!(e, MessageEffect::UpdateCondition { .. }))
    }

    #[test]
    fn additional_effect_depends_on_first_check_and_its_own_check() {
        let (mut miss_count, mut resist_count, mut added_count) = (0, 0, 0);
        for seed in 0..200 {
            let events = resolve_attack_and_condition(test_world(), seed);
            let is_resisted = texts(&events).contains(&"テスト敵Ａはていこうした！");

            if damaged_units(&events).is_empty() {
                // 攻撃が外れたら追加の判定もしないので、外れのメッセージだけで終わる
                miss_count += 1;
                assert_eq!(texts(&events).len(), 2, "seed={seed}");
                assert!(!adds_condition(&events), "seed={seed}");
            } else if is_resisted {
                resist_count += 1;
                assert!(!adds_condition(&events), "seed={seed}");
            } else {
                added_count += 1;
                assert!(adds_condition(&events), "seed={seed}");
            }
        }
        assert!(miss_count > 0 && resist_count > 0 && added_count > 0);
    }

    #[test]
    fn remaining_effects_are_skipped_when_target_is_defeated() {
        // どのテスト敵も残り HP 1 なので、当たれば必ず倒れる
        let mut world = test_world();
        for id in 0..3 {
            world.state.apply(MessageEffect::Damage {
                unit: enemy(id),
                amount: 29,
            });
        }

        for seed in 0..100 {
            let events = resolve_attack_and_condition(world.clone(), seed);
            assert!(!adds_condition(&events), "seed={seed}");
        }
    }

    // --- 状態異常の重ねがけと抵抗 ---

    #[test]
    fn recasting_condition_spell_shows_reapplied_message() {
        let world = world_with_reduction(TEST_FIGHTER_ID.into(), 1);
        let action = action_to_member(TEST_MAGE_ID, TEST_REDUCTION_SPELL_ID, TEST_FIGHTER_ID);

        assert_eq!(
            texts(&resolve_in(world, action, 0))[1..],
            ["テスト戦士のテスト軽減がのびた！"]
        );
    }

    /// テスト戦士が、抵抗されるとターン数が 2 減る呪文（通常 3 ターン）を唱える。
    /// 抵抗されたかどうか、唱え終わったあとの残りターン、2行目以降のメッセージを返す
    fn resolve_shorten_spell(world: World, seed: u64) -> (bool, Vec<u32>, Vec<String>) {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut resolver = TurnResolver::new(world, &mut rng);
        resolver.main_process(&[action(TEST_FIGHTER_ID, TEST_SHORTEN_SPELL_ID)]);

        let messages: Vec<String> = texts(&resolver.battle_event_queue)[1..]
            .iter()
            .map(ToString::to_string)
            .collect();
        let remaining_turns = resolver
            .world
            .state
            .conditions(enemy(0))
            .iter()
            .map(|c| c.remaining_turns)
            .collect();
        let is_resisted = messages.contains(&"テスト敵Ａはていこうした！".to_string());
        (is_resisted, remaining_turns, messages)
    }

    #[test]
    fn critical_hit_adds_condition_like_normal_hit() {
        // 命中判定で状態異常だけを与える技は、出目 20 だとクリティカルになる
        let mut rng = StdRng::seed_from_u64(0);
        let mut resolver = TurnResolver::new(test_world(), &mut rng);

        resolver.add_condition(
            CheckResult::CriticalHit,
            enemy(0),
            TEST_REDUCTION_CONDITION_ID,
        );

        assert_eq!(
            resolver.world.state.conditions(enemy(0)),
            &[ActiveCondition::new(TEST_REDUCTION_CONDITION_ID, 3)]
        );
    }

    #[test]
    fn resisted_condition_is_shortened() {
        let (mut hit_count, mut resist_count) = (0, 0);
        for seed in 0..100 {
            let (is_resisted, remaining_turns, _) = resolve_shorten_spell(test_world(), seed);
            if is_resisted {
                resist_count += 1;
                assert_eq!(remaining_turns, vec![1], "seed={seed}");
            } else {
                hit_count += 1;
                assert_eq!(remaining_turns, vec![3], "seed={seed}");
            }
        }
        assert!(hit_count > 0 && resist_count > 0);
    }

    #[test]
    fn shorter_condition_does_not_overwrite_longer_one() {
        // 残り 2 ターンの相手に、短縮されて 1 ターンになった同じ状態異常をかける
        let mut resist_count = 0;
        for seed in 0..100 {
            let world = world_with_reduction(enemy(0), 2);
            let (is_resisted, remaining_turns, messages) = resolve_shorten_spell(world, seed);
            if is_resisted {
                resist_count += 1;
                assert_eq!(remaining_turns, vec![2], "seed={seed}");
                // 何も変わっていないので、かかった・延びたとは表示しない
                for message in [
                    "テスト敵Ａにテスト軽減がかかった！",
                    "テスト敵Ａのテスト軽減がのびた！",
                ] {
                    assert!(!messages.contains(&message.to_string()), "seed={seed}");
                }
            }
        }
        assert!(resist_count > 0);
    }

    // --- 武器と技の追加ダメージ ---

    /// 通常攻撃と、同じ出目で固定値 10 の追加がある攻撃を比べて、差が `expected_diff` か確かめる
    fn assert_extra_damage(world: &World, skill_id: SkillId, expected_diff: u32) {
        let mut hit_count = 0;
        for seed in 0..100 {
            let normal = action(TEST_FIGHTER_ID, NORMAL_ATTACK_SKILL_ID);
            let base = total_damage(&resolve_one(normal, seed));
            let boosted_events = resolve_in(world.clone(), action(TEST_FIGHTER_ID, skill_id), seed);

            if base == 0 {
                // 外れたら追加ダメージも出ない
                assert_eq!(total_damage(&boosted_events), 0, "seed={seed}");
            } else {
                hit_count += 1;
                assert_eq!(
                    total_damage(&boosted_events),
                    base + expected_diff,
                    "seed={seed}"
                );
                // 属性が違っても、1回の攻撃のダメージは1つにまとめて表示する
                assert_eq!(damaged_units(&boosted_events).len(), 1, "seed={seed}");
            }
        }
        assert!(hit_count > 0);
    }

    /// テスト戦士の武器に、聖 10 の追加ダメージが付いている World
    fn world_with_holy_sword() -> World {
        let mut world = test_world();
        world.master.party_data[0].weapon.powers.push(Power {
            flat: 10,
            dice: D6,
            count: 0,
            element: Some(DamageKind::Holy),
        });
        world
    }

    #[test]
    fn weapon_can_have_extra_damage() {
        assert_extra_damage(&world_with_holy_sword(), NORMAL_ATTACK_SKILL_ID, 10);
    }

    #[test]
    fn skill_can_add_extra_damage_to_weapon() {
        assert_extra_damage(&test_world(), TEST_FLAME_SLASH_SKILL_ID, 10);
    }

    #[test]
    fn extra_damage_of_weapon_and_skill_are_added_together() {
        assert_extra_damage(&world_with_holy_sword(), TEST_FLAME_SLASH_SKILL_ID, 20);
    }

    #[test]
    fn skill_can_increase_weapon_dice() {
        // 1d6 → 3d6。命中は 3d6 + 3 = 6〜21、クリティカルは 6d6 + 3 = 9〜39
        let mut max_damage = 0;
        for seed in 0..200 {
            let events = resolve_one(action(TEST_FIGHTER_ID, TEST_POWER_SLASH_SKILL_ID), seed);
            if damaged_units(&events).is_empty() || texts(&events).contains(&"クリティカルヒット！")
            {
                continue;
            }
            let damage = total_damage(&events);
            assert!((6..=21).contains(&damage), "seed={seed}: {damage}");
            max_damage = max_damage.max(damage);
        }
        // 1d6 のままなら最大でも 9
        assert!(max_damage > 9);
    }
}
