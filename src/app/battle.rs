use super::enemies::{Enemy, EnemyGroup, EnemyGroupId};
use super::player::Player;
use super::status::Vitals;
use crate::app::BattleEvent;
use std::collections::VecDeque;

/// 行動対象を示す
pub(super) enum Target {
    EnemyGroup(EnemyGroupId),
}

/// 行動内容を表す
pub(super) enum ActionDetail {
    Attack(Target),
}

/// 誰がどういう行動をしたかを表す
pub(super) struct GameAction {
    pub(super) actor: GameUnit,
    pub(super) action_detail: ActionDetail,
}

/// 行動の主体・対象を示す
#[derive(Copy, Clone)]
pub(super) enum GameUnit {
    Player,
    /// 敵のグループIDとグループ内部のインデックス
    Enemy {
        group_id: EnemyGroupId,
        index: usize,
    },
}

impl GameUnit {
    fn name(self, player: &Player, enemy_groups: &[EnemyGroup]) -> String {
        match self {
            GameUnit::Player => player.name.clone(),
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

    fn vitals(self, player: &Player, enemy_groups: &[EnemyGroup]) -> Option<Vitals> {
        match self {
            GameUnit::Player => Some(player.vitals),
            GameUnit::Enemy { .. } => self.enemy(enemy_groups).map(|e| e.vitals),
        }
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
}

/// 戦闘メッセージに付与する効果
pub(super) enum Effect {
    /// ダメージ
    Damage { unit: GameUnit, amount: u32 },
    /// 撃破
    Defeat { unit: GameUnit },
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

pub(super) fn resolve_turn(
    player: &Player,
    enemy_groups: &[EnemyGroup],
    player_game_action: GameAction,
) -> VecDeque<BattleEvent> {
    let mut player = player.clone();
    let mut enemy_groups = enemy_groups.to_vec();

    //TODO: 敵の行動を決定する

    //TODO: 素早さ順に並び替える、今はプレイヤーのみとする
    let actions: Vec<GameAction> = vec![player_game_action];

    let mut deque: VecDeque<BattleEvent> = VecDeque::new();

    // それぞれの行動を適用する
    for action in actions {
        match action.action_detail {
            ActionDetail::Attack(target) => {
                deque.push_back(BattleEvent::message(format!(
                    "{attacker_name}のこうげき！",
                    attacker_name = action.actor.name(&player, &enemy_groups)
                )));
                // ターゲットを決める、指定したグループの中で一番体力が低い敵を狙う
                // TODO: グループ攻撃・全体攻撃をどうするか？
                // TODO: コマンド入力時点で敵グループが全滅している場合はどうするか？（PTがいないので考慮不要）
                let (enemy_group_id, enemy_index) = match target {
                    Target::EnemyGroup(enemy_group_id) => (
                        enemy_group_id,
                        find_minimum_hp_enemy(&enemy_groups, enemy_group_id),
                    ),
                };
                //TODO: ダメージ計算
                let amount = 5;
                let defender_unit = GameUnit::Enemy {
                    group_id: enemy_group_id,
                    index: enemy_index,
                };
                let damage_effect = Effect::Damage {
                    unit: defender_unit,
                    amount,
                };
                apply(&mut player, &mut enemy_groups, &damage_effect);
                deque.push_back(BattleEvent::action(
                    format!(
                        "{defender_name}に{damage}ポイントのダメージをあたえた！",
                        defender_name = defender_unit.name(&player, &enemy_groups),
                        damage = amount,
                    ),
                    damage_effect,
                ));

                // 死亡判定
                if let Some(vitals) = defender_unit.vitals(&player, &enemy_groups)
                    && vitals.hp.current == 0
                {
                    let defeat_effect = Effect::Defeat {
                        unit: defender_unit,
                    };
                    apply(&mut player, &mut enemy_groups, &defeat_effect);
                    let defeat_event = match defender_unit {
                        GameUnit::Player => BattleEvent::action(
                            format!(
                                "{defender_name}はたおれた。",
                                defender_name = defender_unit.name(&player, &enemy_groups)
                            ),
                            defeat_effect,
                        ),
                        GameUnit::Enemy { .. } => BattleEvent::action(
                            format!(
                                "{defender_name}をやっつけた。",
                                defender_name = defender_unit.name(&player, &enemy_groups)
                            ),
                            defeat_effect,
                        ),
                    };
                    deque.push_back(defeat_event);
                }

                //TODO: 全滅判定
            }
        }
    }
    deque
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

    fn player() -> Player {
        Player::new("ゆうしゃ".to_string(), 30, 10)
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
}
