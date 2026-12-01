use super::enemies::{Enemy, EnemyGroup, EnemyGroupId};
use super::player::Player;
use super::status::Vitals;
use crate::app::BattleEvent;
use std::collections::VecDeque;

/// 攻撃対象を示す
pub(super) enum Target {
    EnemyGroup {},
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
    fn enemy(self, enemy_groups: &mut [EnemyGroup]) -> Option<&mut Enemy> {
        match self {
            GameUnit::Player => None,
            GameUnit::Enemy { group_id, index } => enemy_groups
                .iter_mut()
                .find(|g| g.id == group_id)
                .and_then(|g| g.enemies.get_mut(index)),
        }
    }

    fn vitals<'a>(
        self,
        player: &'a mut Player,
        enemy_groups: &'a mut [EnemyGroup],
    ) -> Option<&'a mut Vitals> {
        match self {
            GameUnit::Player => Some(&mut player.vitals),
            GameUnit::Enemy { .. } => self.enemy(enemy_groups).map(|e| &mut e.vitals),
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
            if let Some(vitals) = unit.vitals(player, enemy_groups) {
                vitals.hp = vitals.hp.decrease(*amount);
            }
        }
        Effect::Defeat { unit } => match unit {
            GameUnit::Player => player.is_dead = true,
            GameUnit::Enemy { .. } => {
                if let Some(enemy) = unit.enemy(enemy_groups) {
                    enemy.is_dead = true;
                }
            }
        },
    }
}

pub(super) fn resolve(player: &mut Player, enemies: &mut [Enemy]) -> VecDeque<BattleEvent> {
    let mut deque = VecDeque::new();

    //TODO: 素早さ順に並び替える

    return deque;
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
