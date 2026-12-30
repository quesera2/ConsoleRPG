mod rule;
mod turn_resolver;

use crate::game::enemies::{EnemyGroupId, EnemyId};
use crate::game::party::PartyMemberId;
use crate::game::skill::{NORMAL_ATTACK_SKILL_ID, SkillId};
use crate::game::world::{GameUnit, MessageEffect, World};
use rand::rngs::StdRng;
use std::collections::VecDeque;
use turn_resolver::TurnResolver;

/// 選択した対象を示す
#[derive(Copy, Clone, Debug)]
pub(crate) enum Selection {
    /// 味方ひとり（味方専用）
    PartyMember(PartyMemberId),
    /// 味方グループ（敵専用：味方全体は１グループとして扱う）
    PartyGroup,
    /// 味方全体
    PartyAll,
    /// 敵ひとり（敵専用）
    Enemy(EnemyId),
    /// 敵グループ
    EnemyGroup(EnemyGroupId),
    /// 敵全体
    EnemyAll,
}

/// 誰がどういう行動をしたかを表す
#[derive(Copy, Clone)]
pub(crate) struct GameAction {
    pub(crate) actor: GameUnit,
    pub(crate) skill_id: SkillId,
    pub(crate) selection: Selection,
}

pub(crate) fn resolve_turn(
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
            resolver.push_clear_all_event();
        }

        resolver.resolve_action(action);

        if resolver.is_battle_finished() {
            break;
        }
    }

    resolver.battle_event_queue
}

/// 戦闘の解決で積まれ、App が1つずつ表示するイベント
pub(crate) enum BattleEvent {
    /// 戦闘メッセージ
    Message {
        text: String,
        effect: Option<MessageEffect>,
    },
    /// 詳細メッセージ（２行目以降だけ）をクリア
    ClearDetails,
    /// メッセージをクリア
    ClearAll,
}

impl BattleEvent {
    fn message(text: String, effect: Option<MessageEffect>) -> Self {
        BattleEvent::Message { text, effect }
    }
}

pub(crate) enum BattleResult {
    Win,
    Lose,
}

/// 戦闘結果を表す、戦闘継続中は None
pub(crate) fn check_battle_result(world: &World) -> Option<BattleResult> {
    if world.state.party_members.iter().all(|m| m.is_dead) {
        Some(BattleResult::Lose)
    } else if world.state.enemies().all(|e| e.is_dead) {
        Some(BattleResult::Win)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::condition::create_conditions;
    use crate::game::enemies::create_one_enemy_group;
    use crate::game::party::create_party_data;
    use crate::game::skill::create_skills;

    fn world() -> World {
        World::new(
            create_party_data(),
            create_skills(),
            create_conditions(),
            create_one_enemy_group(),
        )
    }

    // --- 勝敗判定 ---

    /// すべての敵を撃破済みにする
    fn defeat_all_enemies(world: &mut World) {
        for enemy in world
            .state
            .enemy_groups
            .iter_mut()
            .flat_map(|g| &mut g.enemies)
        {
            enemy.is_dead = true;
        }
    }

    /// パーティー全員を撃破済みにする
    fn defeat_all_members(world: &mut World) {
        for member in &mut world.state.party_members {
            member.is_dead = true;
        }
    }

    #[test]
    fn battle_continues_while_both_sides_alive() {
        let world = world();

        assert!(check_battle_result(&world).is_none());
    }

    #[test]
    fn battle_continues_while_any_enemy_alive() {
        // 先頭以外の敵が1体だけ生きていても続行する
        let mut world = world();
        defeat_all_enemies(&mut world);
        world.state.enemy_groups[0].enemies[2].is_dead = false;

        assert!(check_battle_result(&world).is_none());
    }

    #[test]
    fn battle_continues_while_any_member_alive() {
        let mut world = world();
        defeat_all_members(&mut world);
        world.state.party_members[1].is_dead = false;

        assert!(check_battle_result(&world).is_none());
    }

    #[test]
    fn battle_is_won_when_all_enemies_defeated() {
        let mut world = world();
        defeat_all_enemies(&mut world);

        assert!(matches!(
            check_battle_result(&world),
            Some(BattleResult::Win)
        ));
    }

    #[test]
    fn battle_is_lost_when_all_members_defeated() {
        let mut world = world();
        defeat_all_members(&mut world);

        assert!(matches!(
            check_battle_result(&world),
            Some(BattleResult::Lose)
        ));
    }

    #[test]
    fn lose_takes_priority_when_both_sides_defeated() {
        let mut world = world();
        defeat_all_members(&mut world);
        defeat_all_enemies(&mut world);

        assert!(matches!(
            check_battle_result(&world),
            Some(BattleResult::Lose)
        ));
    }
}
