use super::enemies::Enemy;
use super::player::Player;
use super::status::Vitals;

/// 行動の対象を示す
pub(super) enum Target {
    Player,
    /// 敵のインデックス
    Enemy {
        index: usize,
    },
}

impl Target {
    fn vitals<'a>(
        &self,
        player: &'a mut Player,
        enemies: &'a mut [Enemy],
    ) -> Option<&'a mut Vitals> {
        match self {
            Target::Player => Some(&mut player.vitals),
            Target::Enemy { index } => enemies.get_mut(*index).map(|e| &mut e.vitals),
        }
    }
}

/// 戦闘メッセージに付与する効果
pub(super) enum Effect {
    /// ダメージ
    Damage { target: Target, amount: u32 },
    /// 撃破
    Defeat { target: Target },
}

/// プレイヤーと敵に効果を適用する
pub(super) fn apply(player: &mut Player, enemies: &mut [Enemy], effect: &Effect) {
    match effect {
        Effect::Damage { target, amount } => {
            if let Some(vitals) = target.vitals(player, enemies) {
                vitals.hp = vitals.hp.decrease(*amount);
            }
        }
        Effect::Defeat { target } => match target {
            Target::Player => player.is_dead = true,
            Target::Enemy { index } => {
                if let Some(enemy) = enemies.get_mut(*index) {
                    enemy.is_dead = true;
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::enemies::EnemyType;

    fn player() -> Player {
        Player::new("ゆうしゃ".to_string(), 30, 10)
    }

    fn enemies() -> Vec<Enemy> {
        (0..3)
            .map(|n| Enemy::new(EnemyType::Slime, Some(n)))
            .collect()
    }

    fn enemy_hps(enemies: &[Enemy]) -> Vec<u32> {
        enemies.iter().map(|e| e.vitals.hp.current).collect()
    }

    fn enemy_deaths(enemies: &[Enemy]) -> Vec<bool> {
        enemies.iter().map(|e| e.is_dead).collect()
    }

    #[test]
    fn damage_to_player_reduces_hp() {
        let mut player = player();
        let mut enemies = enemies();
        let effect = Effect::Damage {
            target: Target::Player,
            amount: 7,
        };

        apply(&mut player, &mut enemies, &effect);

        assert_eq!(player.vitals.hp.current, 23);
    }

    #[test]
    fn damage_to_enemy_reduces_only_target_hp() {
        let mut player = player();
        let mut enemies = enemies();
        let effect = Effect::Damage {
            target: Target::Enemy { index: 1 },
            amount: 5,
        };

        apply(&mut player, &mut enemies, &effect);

        assert_eq!(enemy_hps(&enemies), vec![15, 10, 15]);
        assert_eq!(player.vitals.hp.current, 30);
    }

    #[test]
    fn damage_to_out_of_range_enemy_is_ignored() {
        let mut player = player();
        let mut enemies = enemies();
        let effect = Effect::Damage {
            target: Target::Enemy { index: 99 },
            amount: 5,
        };

        apply(&mut player, &mut enemies, &effect);

        assert_eq!(enemy_hps(&enemies), vec![15, 15, 15]);
        assert_eq!(player.vitals.hp.current, 30);
    }

    #[test]
    fn defeat_marks_player_dead() {
        let mut player = player();
        let mut enemies = enemies();
        let effect = Effect::Defeat {
            target: Target::Player,
        };

        apply(&mut player, &mut enemies, &effect);

        assert!(player.is_dead);
        assert_eq!(enemy_deaths(&enemies), vec![false, false, false]);
    }

    #[test]
    fn defeat_marks_only_target_enemy_dead() {
        let mut player = player();
        let mut enemies = enemies();
        let effect = Effect::Defeat {
            target: Target::Enemy { index: 2 },
        };

        apply(&mut player, &mut enemies, &effect);

        assert_eq!(enemy_deaths(&enemies), vec![false, false, true]);
        assert!(!player.is_dead);
    }

    #[test]
    fn defeat_out_of_range_enemy_is_ignored() {
        let mut player = player();
        let mut enemies = enemies();
        let effect = Effect::Defeat {
            target: Target::Enemy { index: 99 },
        };

        apply(&mut player, &mut enemies, &effect);

        assert_eq!(enemy_deaths(&enemies), vec![false, false, false]);
        assert!(!player.is_dead);
    }
}
