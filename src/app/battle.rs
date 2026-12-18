use super::BattleEvent;
use super::enemies::{Enemy, EnemyGroup, EnemyGroupExt, EnemyGroupId};
use super::player::Player;
use super::status::{Pool, Status, Vitals};
use crate::app::rule::{AttackResult, attack};
use rand::rngs::StdRng;
use std::collections::VecDeque;
use std::iter::once;

/// 行動対象を示す
#[derive(Copy, Clone)]
pub(super) enum Target {
    Player,
    EnemyGroup(EnemyGroupId),
}

/// 行動内容を表す
#[derive(Copy, Clone)]
pub(super) enum ActionDetail {
    Attack(Target),
}

/// 誰がどういう行動をしたかを表す
#[derive(Copy, Clone)]
pub(super) struct GameAction {
    pub(super) actor: GameUnit,
    pub(super) action_detail: ActionDetail,
}

/// 行動の主体・対象を示す
#[derive(Copy, Clone, Hash, PartialEq, Eq)]
pub(super) enum GameUnit {
    Player,
    /// 敵のグループIDとグループ内部のインデックス
    Enemy {
        group_id: EnemyGroupId,
        index: usize,
    },
}

impl GameUnit {
    fn is_dead(self, player: &Player, enemy_groups: &[EnemyGroup]) -> bool {
        match self {
            GameUnit::Player => player.is_dead,
            GameUnit::Enemy { .. } => {
                self.enemy(enemy_groups)
                    .expect("生成されたモンスターを指定するため、必ず存在する")
                    .is_dead
            }
        }
    }

    fn name(self, player: &Player, enemy_groups: &[EnemyGroup]) -> String {
        match self {
            GameUnit::Player => player.data.name.clone(),
            GameUnit::Enemy { .. } => self
                .enemy(enemy_groups)
                .expect("生成されたモンスターを指定するため、必ず存在する")
                .display_name(),
        }
    }

    fn enemy(self, enemy_groups: &[EnemyGroup]) -> Option<&Enemy> {
        match self {
            GameUnit::Player => None,
            GameUnit::Enemy { group_id, index } => enemy_groups
                .iter()
                .find(|g| g.id == group_id)
                .and_then(|g| g.enemies.get(index)),
        }
    }

    fn enemy_mut(self, enemy_groups: &mut [EnemyGroup]) -> Option<&mut Enemy> {
        match self {
            GameUnit::Player => None,
            GameUnit::Enemy { group_id, index } => enemy_groups
                .iter_mut()
                .find(|g| g.id == group_id)
                .and_then(|g| g.enemies.get_mut(index)),
        }
    }

    fn vitals(self, player: &Player, enemy_groups: &[EnemyGroup]) -> Vitals {
        match self {
            GameUnit::Player => player.vitals,
            GameUnit::Enemy { .. } => {
                self.enemy(enemy_groups)
                    .expect("生成されたモンスターを指定するため、必ず存在する")
                    .vitals
            }
        }
    }

    pub(super) fn hp(self, player: &Player, enemy_groups: &[EnemyGroup]) -> Pool {
        self.vitals(player, enemy_groups).hp
    }

    fn vitals_mut<'a>(
        self,
        player: &'a mut Player,
        enemy_groups: &'a mut [EnemyGroup],
    ) -> Option<&'a mut Vitals> {
        match self {
            GameUnit::Player => Some(&mut player.vitals),
            GameUnit::Enemy { .. } => self.enemy_mut(enemy_groups).map(|e| &mut e.vitals),
        }
    }

    fn status(self, player: &Player, enemy_groups: &[EnemyGroup]) -> Status {
        match self {
            GameUnit::Player => player.status,
            GameUnit::Enemy { .. } => {
                self.enemy(enemy_groups)
                    .expect("生成されたモンスターを指定するため、必ず存在する")
                    .status
            }
        }
    }
}

/// 戦闘メッセージに付与する効果
pub(super) enum Effect {
    /// ダメージ
    Damage { unit: GameUnit, amount: u32 },
    /// 撃破
    Defeat { unit: GameUnit },
}

impl Effect {
    pub(super) fn target(&self) -> GameUnit {
        match self {
            Effect::Damage { unit, .. } | Effect::Defeat { unit } => *unit,
        }
    }
}

/// プレイヤーと敵に効果を適用する
pub(super) fn apply(player: &mut Player, enemy_groups: &mut [EnemyGroup], effect: &Effect) {
    match effect {
        Effect::Damage { unit, amount } => {
            if let Some(vitals) = unit.vitals_mut(player, enemy_groups) {
                vitals.hp = vitals.hp.decrease(*amount);
            }
        }
        Effect::Defeat { unit } => match unit {
            GameUnit::Player => player.is_dead = true,
            GameUnit::Enemy { .. } => {
                if let Some(enemy) = unit.enemy_mut(enemy_groups) {
                    enemy.is_dead = true;
                }
            }
        },
    }
}

pub(super) enum BattleResult {
    Win,
    Lose,
}

/// 戦闘結果を表す、戦闘継続中はNone
pub(super) fn check_battle_result(
    player: &Player,
    enemy_groups: &[EnemyGroup],
) -> Option<BattleResult> {
    if player.is_dead {
        Some(BattleResult::Lose)
    } else if enemy_groups
        .iter()
        .flat_map(|g| &g.enemies)
        .any(|e| !e.is_dead)
    {
        None
    } else {
        Some(BattleResult::Win)
    }
}

struct TurnResolver<'a> {
    player: Player,
    enemy_groups: Vec<EnemyGroup>,
    battle_event_queue: VecDeque<BattleEvent>,
    rng: &'a mut StdRng,
}

impl<'a> TurnResolver<'a> {
    fn new(player: Player, enemy_groups: Vec<EnemyGroup>, rng: &'a mut StdRng) -> Self {
        Self {
            player,
            enemy_groups,
            battle_event_queue: VecDeque::new(),
            rng,
        }
    }

    fn has_events(&self) -> bool {
        !self.battle_event_queue.is_empty()
    }

    fn push_message_event(&mut self, message: String, effect: Option<Effect>) {
        if let Some(effect) = &effect {
            apply(&mut self.player, &mut self.enemy_groups, effect);
        }
        self.battle_event_queue
            .push_back(BattleEvent::message(message, effect));
    }

    fn push_page_break_event(&mut self) {
        self.battle_event_queue.push_back(BattleEvent::PageBreak);
    }

    fn is_dead(&self, unit: GameUnit) -> bool {
        unit.is_dead(&self.player, &self.enemy_groups)
    }

    fn name(&self, unit: GameUnit) -> String {
        unit.name(&self.player, &self.enemy_groups)
    }

    fn hp(&self, unit: GameUnit) -> Pool {
        unit.hp(&self.player, &self.enemy_groups)
    }

    fn status(&self, unit: GameUnit) -> Status {
        unit.status(&self.player, &self.enemy_groups)
    }

    fn is_battle_finished(&self) -> bool {
        check_battle_result(&self.player, &self.enemy_groups).is_some()
    }
}

pub(super) fn resolve_turn(
    player: &Player,
    enemy_groups: &[EnemyGroup],
    player_game_action: GameAction,
    rng: &mut StdRng,
) -> VecDeque<BattleEvent> {
    let mut resolver = TurnResolver::new(player.clone(), enemy_groups.to_vec(), rng);

    //TODO: 敵の行動を決定する、いまはたたかうだけ
    let enemies_actions: Vec<GameAction> = enemy_groups
        .enemies_with_unit()
        .map(|(u, _)| GameAction {
            actor: u,
            action_detail: ActionDetail::Attack(Target::Player),
        })
        .collect();

    //TODO: 素早さ順に並び替える、今は単純につなぎ合わせただけ
    let actions: Vec<GameAction> = once(player_game_action).chain(enemies_actions).collect();

    // それぞれの行動を適用する
    for action in actions {
        if resolver.is_dead(action.actor) {
            continue;
        }

        if resolver.has_events() {
            resolver.push_page_break_event();
        }

        match action.action_detail {
            ActionDetail::Attack(target) => resolve_attack(&mut resolver, action.actor, target),
        }

        if resolver.is_battle_finished() {
            break;
        }
    }

    resolver.battle_event_queue
}

fn resolve_attack(resolver: &mut TurnResolver, actor: GameUnit, target: Target) {
    let message = format!(
        "{attacker_name}のこうげき！",
        attacker_name = resolver.name(actor)
    );
    resolver.push_message_event(message, None);

    // ターゲットを決める、指定したグループの中で一番体力が低い敵を狙う
    // TODO: グループ攻撃・全体攻撃をどうするか？
    // TODO: コマンド入力時点で敵グループが全滅している場合はどうするか？（PTがいないので考慮不要）
    let defender_unit = find_defender_unit(target, &resolver.enemy_groups);
    let defender_name = resolver.name(defender_unit);

    let attack_result = attack(
        resolver.status(actor),
        resolver.status(defender_unit),
        resolver.rng,
    );
    match attack_result {
        AttackResult::Miss => {
            let message = match defender_unit {
                GameUnit::Player => format!("{defender_name}はすばやくみをかわした！"),
                GameUnit::Enemy { .. } => format!("ミス！　{defender_name}はダメージをうけない！"),
            };
            resolver.push_message_event(message, None);
        }
        AttackResult::Hit { damage } | AttackResult::CriticalHit { damage } => {
            if matches!(attack_result, AttackResult::CriticalHit { .. }) {
                resolver.push_message_event("クリティカルヒット！".to_string(), None);
            }
            let damage_effect = Effect::Damage {
                unit: defender_unit,
                amount: damage,
            };
            let message = match defender_unit {
                GameUnit::Player => {
                    format!("{defender_name}は{damage}ポイントのダメージをうけた！")
                }

                GameUnit::Enemy { .. } => {
                    format!("{defender_name}に{damage}ポイントのダメージをあたえた！")
                }
            };
            resolver.push_message_event(message, Some(damage_effect));
        }
    }

    // 死亡判定
    if resolver.hp(defender_unit).current == 0 {
        let defeat_effect = Effect::Defeat {
            unit: defender_unit,
        };
        let message = match defender_unit {
            GameUnit::Player => format!("{defender_name}はたおれた。"),
            GameUnit::Enemy { .. } => format!("{defender_name}をやっつけた。"),
        };
        resolver.push_message_event(message, Some(defeat_effect));
    }
}

#[must_use]
fn find_defender_unit(target: Target, enemy_groups: &[EnemyGroup]) -> GameUnit {
    match target {
        Target::Player => GameUnit::Player,
        Target::EnemyGroup(enemy_group_id) => GameUnit::Enemy {
            group_id: enemy_group_id,
            index: find_minimum_hp_enemy(enemy_groups, enemy_group_id),
        },
    }
}

#[must_use]
fn find_minimum_hp_enemy(enemy_groups: &[EnemyGroup], enemy_group_id: EnemyGroupId) -> usize {
    enemy_groups
        .iter()
        .find(|g| g.id == enemy_group_id)
        .and_then(|g| {
            g.enemies
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.is_dead)
                .min_by_key(|(_, e)| e.vitals.hp.current)
                .map(|(idx, _)| idx)
        })
        .expect("全滅しているグループには攻撃しない")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::enemies::EnemyType;
    use crate::app::player::PlayerData;
    use crate::app::status::Status;

    fn player() -> Player {
        let test_player_data = PlayerData::new(
            "ゆうしゃ".to_string(),
            Vitals {
                hp: Pool::full(30),
                mp: Pool::full(10),
            },
            Status {
                strength: 16,
                agility: 11,
                vitality: 12,
                intelligence: 8,
                dexterity: 14,
                charisma: 9,
            },
        );
        Player::new(test_player_data)
    }

    fn group_id(id: u8) -> EnemyGroupId {
        EnemyGroupId(id)
    }

    /// グループ0にスライム2体、グループ1にスライム1体
    fn enemy_groups() -> Vec<EnemyGroup> {
        vec![
            EnemyGroup {
                id: group_id(0),
                enemies: (0..2)
                    .map(|n| Enemy::new(EnemyType::Slime, Some(n)))
                    .collect(),
            },
            EnemyGroup {
                id: group_id(1),
                enemies: vec![Enemy::new(EnemyType::Slime, Some(2))],
            },
        ]
    }

    /// グループごとの HP 一覧
    fn enemy_hps(groups: &[EnemyGroup]) -> Vec<Vec<u32>> {
        groups
            .iter()
            .map(|g| g.enemies.iter().map(|e| e.vitals.hp.current).collect())
            .collect()
    }

    /// グループごとの撃破フラグ一覧
    fn enemy_deaths(groups: &[EnemyGroup]) -> Vec<Vec<bool>> {
        groups
            .iter()
            .map(|g| g.enemies.iter().map(|e| e.is_dead).collect())
            .collect()
    }

    #[test]
    fn damage_to_player_reduces_hp() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Damage {
            unit: GameUnit::Player,
            amount: 7,
        };

        apply(&mut player, &mut groups, &effect);

        assert_eq!(player.vitals.hp.current, 23);
        assert_eq!(enemy_hps(&groups), vec![vec![15, 15], vec![15]]);
    }

    #[test]
    fn damage_to_enemy_reduces_only_target_hp() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Damage {
            unit: GameUnit::Enemy {
                group_id: group_id(0),
                index: 1,
            },
            amount: 5,
        };

        apply(&mut player, &mut groups, &effect);

        assert_eq!(enemy_hps(&groups), vec![vec![15, 10], vec![15]]);
        assert_eq!(player.vitals.hp.current, 30);
    }

    #[test]
    fn damage_to_enemy_in_second_group() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Damage {
            unit: GameUnit::Enemy {
                group_id: group_id(1),
                index: 0,
            },
            amount: 5,
        };

        apply(&mut player, &mut groups, &effect);

        assert_eq!(enemy_hps(&groups), vec![vec![15, 15], vec![10]]);
    }

    #[test]
    fn damage_to_out_of_range_enemy_is_ignored() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Damage {
            unit: GameUnit::Enemy {
                group_id: group_id(0),
                index: 99,
            },
            amount: 5,
        };

        apply(&mut player, &mut groups, &effect);

        assert_eq!(enemy_hps(&groups), vec![vec![15, 15], vec![15]]);
        assert_eq!(player.vitals.hp.current, 30);
    }

    #[test]
    fn damage_to_unknown_group_is_ignored() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Damage {
            unit: GameUnit::Enemy {
                group_id: group_id(99),
                index: 0,
            },
            amount: 5,
        };

        apply(&mut player, &mut groups, &effect);

        assert_eq!(enemy_hps(&groups), vec![vec![15, 15], vec![15]]);
        assert_eq!(player.vitals.hp.current, 30);
    }

    #[test]
    fn defeat_marks_player_dead() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Defeat {
            unit: GameUnit::Player,
        };

        apply(&mut player, &mut groups, &effect);

        assert!(player.is_dead);
        assert_eq!(enemy_deaths(&groups), vec![vec![false, false], vec![false]]);
    }

    #[test]
    fn defeat_marks_only_target_enemy_dead() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Defeat {
            unit: GameUnit::Enemy {
                group_id: group_id(1),
                index: 0,
            },
        };

        apply(&mut player, &mut groups, &effect);

        assert_eq!(enemy_deaths(&groups), vec![vec![false, false], vec![true]]);
        assert!(!player.is_dead);
    }

    #[test]
    fn defeat_out_of_range_enemy_is_ignored() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Defeat {
            unit: GameUnit::Enemy {
                group_id: group_id(0),
                index: 99,
            },
        };

        apply(&mut player, &mut groups, &effect);

        assert_eq!(enemy_deaths(&groups), vec![vec![false, false], vec![false]]);
        assert!(!player.is_dead);
    }

    #[test]
    fn defeat_unknown_group_is_ignored() {
        let mut player = player();
        let mut groups = enemy_groups();
        let effect = Effect::Defeat {
            unit: GameUnit::Enemy {
                group_id: group_id(99),
                index: 0,
            },
        };

        apply(&mut player, &mut groups, &effect);

        assert_eq!(enemy_deaths(&groups), vec![vec![false, false], vec![false]]);
        assert!(!player.is_dead);
    }

    /// すべての敵を撃破済みにする
    fn defeat_all_enemies(groups: &mut [EnemyGroup]) {
        for enemy in groups.iter_mut().flat_map(|g| &mut g.enemies) {
            enemy.is_dead = true;
        }
    }

    #[test]
    fn battle_continues_while_both_sides_alive() {
        let player = player();
        let groups = enemy_groups();

        assert!(check_battle_result(&player, &groups).is_none());
    }

    #[test]
    fn battle_continues_while_any_enemy_alive() {
        let player = player();
        let mut groups = enemy_groups();
        defeat_all_enemies(&mut groups);
        groups[1].enemies[0].is_dead = false;

        assert!(check_battle_result(&player, &groups).is_none());
    }

    #[test]
    fn battle_is_won_when_all_enemies_defeated() {
        let player = player();
        let mut groups = enemy_groups();
        defeat_all_enemies(&mut groups);

        assert!(matches!(
            check_battle_result(&player, &groups),
            Some(BattleResult::Win)
        ));
    }

    #[test]
    fn battle_is_lost_when_player_defeated() {
        let mut player = player();
        player.is_dead = true;
        let groups = enemy_groups();

        assert!(matches!(
            check_battle_result(&player, &groups),
            Some(BattleResult::Lose)
        ));
    }

    #[test]
    fn lose_takes_priority_when_both_sides_defeated() {
        let mut player = player();
        player.is_dead = true;
        let mut groups = enemy_groups();
        defeat_all_enemies(&mut groups);

        assert!(matches!(
            check_battle_result(&player, &groups),
            Some(BattleResult::Lose)
        ));
    }
}
