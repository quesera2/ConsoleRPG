use crate::game::battle::rule::{AttackResult, attack, choose_target, initiative};
use crate::game::battle::{BattleEvent, GameAction, Selection, check_battle_result};
use crate::game::enemies::{EnemyGroupId, EnemyId};
use crate::game::party::{PartyMember, PartyMemberId};
use crate::game::skill::{Check, Cost, Effect, Power, SkillId, TargetScope};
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

impl<'a> TurnResolver<'a> {
    pub(super) fn new(world: World, rng: &'a mut StdRng) -> Self {
        Self {
            world,
            battle_event_queue: VecDeque::new(),
            rng,
        }
    }

    pub(super) fn has_events(&self) -> bool {
        !self.battle_event_queue.is_empty()
    }

    fn push_message_event(&mut self, message: String, effect: Option<MessageEffect>) {
        if let Some(effect) = effect {
            self.world.state.apply(effect);
        }
        self.battle_event_queue
            .push_back(BattleEvent::message(message, effect));
    }

    pub(super) fn push_page_break_event(&mut self) {
        self.battle_event_queue.push_back(BattleEvent::PageBreak);
    }

    pub(super) fn is_battle_finished(&self) -> bool {
        check_battle_result(&self.world).is_some()
    }

    pub(super) fn order_by_initiative(&mut self, game_actions: Vec<GameAction>) -> Vec<GameAction> {
        let status_with_actions: Vec<(Status, Side, GameAction)> = game_actions
            .into_iter()
            .map(|a| (self.world.state.status(a.actor), a.actor.side(), a))
            .collect();

        initiative(status_with_actions, self.rng)
    }

    pub(super) fn resolve_action(&mut self, action: GameAction) {
        let skill = self.world.master.skill(action.skill_id);
        let effect = skill.effect;
        let scope = skill.target;

        // ターゲットを決める
        let target_units = self.find_targets(action);

        if !self.push_action_message(action.skill_id, action.actor) {
            return;
        }

        for target_unit in target_units {
            // スキルの対象範囲の場合は改行を入れる
            if scope.is_multiple_taget() {
                self.push_page_break_event();
            }

            match effect {
                Effect::AttackMethod => {
                    let attack_method = self.world.attack_method(action.actor);
                    self.resolve_damage(
                        action,
                        target_unit,
                        attack_method.check,
                        attack_method.power,
                    );
                }
                Effect::Damage { check, power, .. } => {
                    self.resolve_damage(action, target_unit, check, power)
                }
                Effect::Heal { .. } => todo!("回復は未実装"),
            }
        }
    }

    /// スキル実行時のメッセージを組み立てる
    /// スキル実行が不可能な場合は false を返却する
    #[must_use]
    fn push_action_message(&mut self, skill_id: SkillId, actor: GameUnit) -> bool {
        let skill = self.world.master.skill(skill_id);
        let message = skill.format_skill_message(&self.world.name(actor));
        if let Some(cost) = skill.cost {
            if self.world.can_use_skill(actor, skill_id) {
                self.push_message_event(
                    message,
                    Some(MessageEffect::PayCost { unit: actor, cost }),
                );
                true
            } else {
                self.push_message_event(message, None);
                let cost_string = match cost {
                    Cost::Mp(_) => "ＭＰ",
                    Cost::Hp(_) => "ＨＰ",
                };
                self.push_message_event(format!("しかし{cost_string}がたりない。"), None);
                false
            }
        } else {
            self.push_message_event(message, None);
            true
        }
    }

    fn resolve_damage(
        &mut self,
        action: GameAction,
        target_unit: GameUnit,
        check: Check,
        power: Power,
    ) {
        let actor_unit = action.actor;
        let target_name = self.world.name(target_unit);

        let attack_result = attack(
            self.world.state.status(actor_unit),
            self.world.state.status(target_unit),
            check,
            power,
            self.rng,
        );
        match attack_result {
            AttackResult::Miss => self.push_miss_message(target_unit),
            AttackResult::Hit { damage } => self.push_damage_message(target_unit, damage),
            AttackResult::CriticalHit { damage } => {
                self.push_message_event("クリティカルヒット！".to_string(), None);
                self.push_damage_message(target_unit, damage);
            }
            AttackResult::Resist { damage } => {
                self.push_message_event(format!("{target_name}はていこうした！"), None);
                self.push_damage_message(target_unit, damage);
            }
        }

        // 死亡判定
        if self.world.state.hp(target_unit).current == 0 {
            let defeat_effect = MessageEffect::Defeat { unit: target_unit };
            let message = match target_unit {
                GameUnit::Party { .. } => format!("{target_name}はたおれた。"),
                GameUnit::Enemy { .. } => format!("{target_name}をやっつけた。"),
            };
            self.push_message_event(message, Some(defeat_effect));
        }
    }

    fn push_miss_message(&mut self, defender_unit: GameUnit) {
        let name = self.world.name(defender_unit);
        let message = match defender_unit {
            GameUnit::Party { .. } => format!("{name}はすばやくみをかわした！"),
            GameUnit::Enemy { .. } => format!("ミス！　{name}はダメージをうけない！"),
        };
        self.push_message_event(message, None);
    }

    fn push_damage_message(&mut self, defender_unit: GameUnit, damage: u32) {
        let name = self.world.name(defender_unit);
        if damage == 0 {
            self.push_message_event(format!("{name}はダメージをうけなかった！"), None);
        } else {
            let damage_effect = MessageEffect::Damage {
                unit: defender_unit,
                amount: damage,
            };
            let message = match defender_unit {
                GameUnit::Party { .. } => format!("{name}は{damage}ポイントのダメージをうけた！"),
                GameUnit::Enemy { .. } => format!("{name}に{damage}ポイントのダメージをあたえた！"),
            };
            self.push_message_event(message, Some(damage_effect));
        }
    }

    /// スキルの選択範囲と `action` の選択範囲の組み合わせから、実際に影響が及ぶ範囲を返す
    #[must_use]
    fn find_targets(&mut self, action: GameAction) -> Vec<GameUnit> {
        let skill = self.world.master.skill(action.skill_id);
        match (skill.target, action.selection) {
            (TargetScope::Myself, _) => vec![action.actor],
            (TargetScope::SingleAlly, Selection::PartyMember(member_id)) => vec![member_id.into()],
            (TargetScope::SingleAlly, Selection::Enemy(enemy_id)) => vec![enemy_id.into()],
            (TargetScope::AllAllies, Selection::PartyAll)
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
                vec![self.choose_living_member().into()]
            }
            (TargetScope::SingleOpponent, Selection::EnemyGroup(group_id)) => {
                let target_group_id = self.choose_enemy_group_or_retarget(group_id);
                vec![self.choose_minimum_hp_enemy(target_group_id).into()]
            }
            (TargetScope::OpponentGroup, Selection::PartyGroup) => self
                .world
                .state
                .living_members()
                .map(|m| m.id.into())
                .collect(),
            (TargetScope::OpponentGroup, Selection::EnemyGroup(group_id)) => {
                let target_group_id = self.choose_enemy_group_or_retarget(group_id);
                self.world
                    .state
                    .living_enemies_in_group(target_group_id)
                    .map(|e| e.id.into())
                    .collect()
            }
            (scope, selection) => unreachable!("{scope:?} と {selection:?} は不正な組み合わせです"),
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

    #[must_use]
    fn choose_living_member(&mut self) -> PartyMemberId {
        let living_members: Vec<&PartyMember> = self.world.state.living_members().collect();
        let index = choose_target(living_members.len(), self.rng);
        living_members[index].id
    }

    #[must_use]
    fn choose_minimum_hp_enemy(&self, enemy_group_id: EnemyGroupId) -> EnemyId {
        self.world
            .state
            .enemy_groups
            .iter()
            .find(|g| g.id == enemy_group_id)
            .and_then(|g| {
                g.enemies
                    .iter()
                    .filter(|e| !e.is_dead)
                    .min_by_key(|e| e.vitals.hp.current)
                    .map(|e| e.id)
            })
            .expect("全滅しているグループには攻撃しない")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::battle::Selection;
    use crate::game::enemies::create_one_enemy_group;
    use crate::game::party::create_party_data;
    use crate::game::skill::{FIRE_BOLT_SKILL_ID, NORMAL_ATTACK_SKILL_ID, create_skills};
    use rand::SeedableRng;

    /// ゆうしゃ（ID 1、INT 8）とけんじゃ（ID 2、INT 17）、スライム3体（グループ 0、WIS 2）
    fn world() -> World {
        World::new(
            create_party_data(),
            create_skills(),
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

    /// 1つの行動だけを解決して、積まれたイベントを返す
    fn resolve_one(action: GameAction, seed: u64) -> VecDeque<BattleEvent> {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut resolver = TurnResolver::new(world(), &mut rng);
        resolver.resolve_action(action);
        resolver.battle_event_queue
    }

    fn texts(events: &VecDeque<BattleEvent>) -> Vec<&str> {
        events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Message { text, .. } => Some(text.as_str()),
                BattleEvent::PageBreak => None,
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
                    BattleEvent::Message {
                        effect: Some(MessageEffect::Damage { amount, .. }),
                        ..
                    } => Some(*amount),
                    _ => None,
                })
                .collect();
            assert_eq!(damages.len(), 1);
            assert!((2..=12).contains(&damages[0]));
            assert!(!texts(&events).contains(&"クリティカルヒット！"));
        }
    }
}
