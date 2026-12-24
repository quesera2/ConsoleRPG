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

    fn resolve_damage(&mut self, action: GameAction, check: Check, power: Power) {
        // TODO: スキルによって文章を変える
        let attacker_unit = action.actor;
        let message = format!(
            "{attacker_name}のこうげき！",
            attacker_name = self.world.name(attacker_unit)
        );
        self.push_message_event(message, None);

        // ターゲットを決める、指定したグループの中で一番体力が低い敵を狙う
        // TODO: グループ攻撃・全体攻撃をどうするか？（skill.targetを使って判定するように修正する）
        // TODO: コマンド入力時点で敵グループが全滅している場合はどうするか？（PTがいないので考慮不要）
        let defender_unit = self.find_defender_unit(action.selection);
        let defender_name = self.world.name(defender_unit);

        let attack_result = attack(
            self.world.state.status(attacker_unit),
            self.world.state.status(defender_unit),
            check,
            power,
            self.rng,
        );
        match attack_result {
            AttackResult::Miss => self.push_miss_message(defender_unit),
            AttackResult::Hit { damage } => self.push_damage_message(defender_unit, damage),
            AttackResult::CriticalHit { damage } => {
                self.push_message_event("クリティカルヒット！".to_string(), None);
                self.push_damage_message(defender_unit, damage);
            }
            AttackResult::Resist { damage } => {
                self.push_message_event(format!("{defender_name}はていこうした！"), None);
                self.push_damage_message(defender_unit, damage);
            }
        }

        // 死亡判定
        if self.world.state.hp(defender_unit).current == 0 {
            let defeat_effect = MessageEffect::Defeat {
                unit: defender_unit,
            };
            let message = match defender_unit {
                GameUnit::Party { .. } => format!("{defender_name}はたおれた。"),
                GameUnit::Enemy { .. } => format!("{defender_name}をやっつけた。"),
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
