use super::BattleEvent;
use super::enemies::{EnemyGroupId, EnemyId};
use super::party::{PartyMember, PartyMemberId};
use super::rule::{AttackResult, Side, attack, choose_target, initiative};
use super::skill::{Check, Effect, NORMAL_ATTACK_SKILL_ID, Power, SkillId};
use super::status::Status;
use super::world::World;
use rand::rngs::StdRng;
use std::collections::VecDeque;

/// 選択した対象を示す
#[derive(Copy, Clone)]
pub(super) enum Selection {
    /// 味方グループ（味方全体は１グループとして扱う）
    PartyGroup,
    /// 敵グループ
    EnemyGroup(EnemyGroupId),
}

/// 誰がどういう行動をしたかを表す
#[derive(Copy, Clone)]
pub(super) struct GameAction {
    pub(super) actor: GameUnit,
    pub(super) skill_id: SkillId,
    pub(super) selection: Selection,
}

/// 行動の主体・対象を示す（World から情報を引くための住所）
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum GameUnit {
    Party { member_id: PartyMemberId },
    Enemy { enemy_id: EnemyId },
}

impl GameUnit {
    fn side(self) -> Side {
        match self {
            GameUnit::Party { .. } => Side::Party,
            GameUnit::Enemy { .. } => Side::Enemy,
        }
    }
}

impl From<PartyMemberId> for GameUnit {
    fn from(value: PartyMemberId) -> Self {
        Self::Party { member_id: value }
    }
}

impl From<EnemyId> for GameUnit {
    fn from(value: EnemyId) -> Self {
        Self::Enemy { enemy_id: value }
    }
}

/// 戦闘メッセージに付与する効果
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum MessageEffect {
    /// ダメージ
    Damage { unit: GameUnit, amount: u32 },
    /// 撃破
    Defeat { unit: GameUnit },
}

impl MessageEffect {
    pub(super) fn target(&self) -> GameUnit {
        match self {
            MessageEffect::Damage { unit, .. } | MessageEffect::Defeat { unit } => *unit,
        }
    }
}

pub(super) enum BattleResult {
    Win,
    Lose,
}

struct TurnResolver<'a> {
    /// 作業用の World（App の本物とは別の写し）
    world: World,
    battle_event_queue: VecDeque<BattleEvent>,
    rng: &'a mut StdRng,
}

impl<'a> TurnResolver<'a> {
    fn new(world: World, rng: &'a mut StdRng) -> Self {
        Self {
            world,
            battle_event_queue: VecDeque::new(),
            rng,
        }
    }

    fn has_events(&self) -> bool {
        !self.battle_event_queue.is_empty()
    }

    fn push_message_event(&mut self, message: String, effect: Option<MessageEffect>) {
        if let Some(effect) = effect {
            self.world.state.apply(effect);
        }
        self.battle_event_queue
            .push_back(BattleEvent::message(message, effect));
    }

    fn push_page_break_event(&mut self) {
        self.battle_event_queue.push_back(BattleEvent::PageBreak);
    }

    fn is_battle_finished(&self) -> bool {
        self.world.state.check_battle_result().is_some()
    }

    fn order_by_initiative(&mut self, game_actions: Vec<GameAction>) -> Vec<GameAction> {
        let status_with_actions: Vec<(Status, Side, GameAction)> = game_actions
            .into_iter()
            .map(|a| (self.world.state.status(a.actor), a.actor.side(), a))
            .collect();

        initiative(status_with_actions, self.rng)
    }

    fn resolve_action(&mut self, action: GameAction) {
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

pub(super) fn resolve_turn(
    world: &World,
    party_game_actions: &[GameAction],
    rng: &mut StdRng,
) -> VecDeque<BattleEvent> {
    let mut resolver = TurnResolver::new(world.clone(), rng);

    //TODO: 敵の行動を決定する、いまはたたかうだけ
    let enemies_actions: Vec<GameAction> = world
        .state
        .enemies()
        .map(|e| GameAction {
            actor: e.id.into(),
            selection: Selection::PartyGroup,
            skill_id: NORMAL_ATTACK_SKILL_ID,
        })
        .collect();

    // イニシアチブ判定で行動順を並び替え
    let actions: Vec<GameAction> = resolver.order_by_initiative(
        party_game_actions
            .iter()
            .copied()
            .chain(enemies_actions)
            .collect(),
    );

    // それぞれの行動を適用する
    for action in actions {
        if resolver.world.state.is_dead(action.actor) {
            continue;
        }

        if resolver.has_events() {
            resolver.push_page_break_event();
        }

        resolver.resolve_action(action);

        if resolver.is_battle_finished() {
            break;
        }
    }

    resolver.battle_event_queue
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::enemies::create_enemy_groups;
    use crate::app::party::create_party_data;
    use crate::app::skill::{FIRE_BOLT_SKILL_ID, create_skills};
    use rand::SeedableRng;

    /// ゆうしゃ（ID 1、INT 8）とけんじゃ（ID 2、INT 17）、スライム3体（グループ 0、WIS 2）
    fn world() -> World {
        World::new(create_party_data(), create_skills(), create_enemy_groups())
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
