use crate::game::battle::rule::{AttackResult, attack, choose_target, initiative};
use crate::game::battle::{BattleEvent, GameAction, Selection, check_battle_result};
use crate::game::enemies::{EnemyGroupId, EnemyId};
use crate::game::party::{PartyMember, PartyMemberId};
use crate::game::skill::{Check, Effect, Power, SkillId};
use crate::game::status::Status;
use crate::game::world::{GameUnit, MessageEffect, Side, World};
use rand::rngs::StdRng;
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
        match skill.effect {
            Effect::AttackMethod => {
                let attack_method = self.world.attack_method(action.actor);
                self.resolve_damage(action, attack_method.check, attack_method.power);
            }
            Effect::Damage { check, power, .. } => self.resolve_damage(action, check, power),
            Effect::Heal { .. } => todo!("回復は未実装"),
        }
    }

    fn push_action_message(&mut self, skill_id: SkillId, actor_name: &str, target_name: &str) {
        let skill = self.world.master.skill(skill_id);
        let message = skill.format_skill_message(actor_name, target_name);
        self.push_message_event(message, None);
    }

    fn resolve_damage(&mut self, action: GameAction, check: Check, power: Power) {
        let actor_unit = action.actor;
        let actor_name = self.world.name(actor_unit);

        // ターゲットを決める、指定したグループの中で一番体力が低い敵を狙う
        // TODO: グループ攻撃・全体攻撃をどうするか？（skill.targetを使って判定するように修正する）
        // TODO: コマンド入力時点で敵グループが全滅している場合はどうするか？（PTがいないので考慮不要）
        let target_unit = self.find_defender_unit(action.selection);
        let target_name = self.world.name(target_unit);

        // TODO: ターゲットの仕組みを直したら、これをresolve_actionに移動する
        self.push_action_message(action.skill_id, &actor_name, &target_name);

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

    #[must_use]
    fn find_defender_unit(&mut self, selection: Selection) -> GameUnit {
        match selection {
            Selection::PartyGroup => self.choose_living_member().into(),
            Selection::EnemyGroup(enemy_group_id) => {
                self.choose_minimum_hp_enemy(enemy_group_id).into()
            }
            Selection::EnemyAll => todo!("敵全体選択は未実装"),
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
