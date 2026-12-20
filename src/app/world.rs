use super::battle::{BattleResult, Effect, GameUnit};
use super::enemies::{Enemy, EnemyGroup, EnemyGroupId};
use super::party::{PartyData, PartyMember, PartyMemberId};
use super::status::{Pool, Status, Vitals};

/// 敵や味方のデータをまとめたもの
///
/// `GameUnit`（住所）を渡して、名前や HP などを引く
#[derive(Clone)]
pub(super) struct World {
    /// パーティーメンバーのマスターデータ
    pub(super) party_data: Vec<PartyData>,
    /// 戦闘中のパーティーメンバーの状態
    pub(super) party_members: Vec<PartyMember>,
    pub(super) enemy_groups: Vec<EnemyGroup>,
}

impl World {
    pub(super) fn new(party_data: Vec<PartyData>, enemy_groups: Vec<EnemyGroup>) -> Self {
        let party_members = party_data.iter().map(PartyMember::new).collect();
        Self {
            party_data,
            party_members,
            enemy_groups,
        }
    }

    pub(super) fn living_members(&self) -> impl Iterator<Item = &PartyMember> {
        self.party_members.iter().filter(|m| !m.is_dead)
    }

    pub(super) fn has_critical_member(&self) -> bool {
        self.party_members.iter().any(|m| m.vitals.is_critical())
    }

    pub(super) fn has_dead_member(&self) -> bool {
        self.party_members.iter().any(|m| m.is_dead)
    }

    pub(super) fn name(&self, unit: GameUnit) -> String {
        match unit {
            GameUnit::Party { member_id } => self.party_data(member_id).name.clone(),
            GameUnit::Enemy { group_id, index } => self.enemy(group_id, index).display_name(),
        }
    }

    pub(super) fn is_dead(&self, unit: GameUnit) -> bool {
        match unit {
            GameUnit::Party { member_id } => self.party_member(member_id).is_dead,
            GameUnit::Enemy { group_id, index } => self.enemy(group_id, index).is_dead,
        }
    }

    pub(super) fn vitals(&self, unit: GameUnit) -> Vitals {
        match unit {
            GameUnit::Party { member_id } => self.party_member(member_id).vitals,
            GameUnit::Enemy { group_id, index } => self.enemy(group_id, index).vitals,
        }
    }

    pub(super) fn hp(&self, unit: GameUnit) -> Pool {
        self.vitals(unit).hp
    }

    pub(super) fn status(&self, unit: GameUnit) -> Status {
        match unit {
            GameUnit::Party { member_id } => self.party_member(member_id).status,
            GameUnit::Enemy { group_id, index } => self.enemy(group_id, index).status,
        }
    }

    /// 効果を適用する。存在しないユニットへの効果は無視する
    pub(super) fn apply(&mut self, effect: Effect) {
        match effect {
            Effect::Damage { unit, amount } => {
                if let Some(vitals) = self.vitals_mut(unit) {
                    vitals.hp = vitals.hp.decrease(amount);
                }
            }
            Effect::Defeat { unit } => match unit {
                GameUnit::Party { member_id } => {
                    if let Some(member) = self.get_party_member_mut(member_id) {
                        member.is_dead = true;
                    }
                }
                GameUnit::Enemy { group_id, index } => {
                    if let Some(enemy) = self.get_enemy_mut(group_id, index) {
                        enemy.is_dead = true;
                    }
                }
            },
        }
    }

    /// 戦闘結果を表す、戦闘継続中は None
    pub(super) fn check_battle_result(&self) -> Option<BattleResult> {
        if self.party_members.iter().all(|m| m.is_dead) {
            Some(BattleResult::Lose)
        } else if self
            .enemy_groups
            .iter()
            .flat_map(|g| &g.enemies)
            .any(|e| !e.is_dead)
        {
            None
        } else {
            Some(BattleResult::Win)
        }
    }

    fn vitals_mut(&mut self, unit: GameUnit) -> Option<&mut Vitals> {
        match unit {
            GameUnit::Party { member_id } => {
                self.get_party_member_mut(member_id).map(|m| &mut m.vitals)
            }
            GameUnit::Enemy { group_id, index } => {
                self.get_enemy_mut(group_id, index).map(|e| &mut e.vitals)
            }
        }
    }

    /// # Panics
    /// 指定したメンバーの正本が存在しない場合
    fn party_data(&self, member_id: PartyMemberId) -> &PartyData {
        self.party_data
            .iter()
            .find(|d| d.id == member_id)
            .expect("生成したパーティーメンバーを指定するため、必ず存在する")
    }

    /// # Panics
    /// 指定したメンバーが存在しない場合
    fn party_member(&self, member_id: PartyMemberId) -> &PartyMember {
        self.party_members
            .iter()
            .find(|m| m.id == member_id)
            .expect("生成したパーティーメンバーを指定するため、必ず存在する")
    }

    /// # Panics
    /// 指定した敵が存在しない場合
    fn enemy(&self, group_id: EnemyGroupId, index: usize) -> &Enemy {
        self.enemy_groups
            .iter()
            .find(|g| g.id == group_id)
            .and_then(|g| g.enemies.get(index))
            .expect("生成されたモンスターを指定するため、必ず存在する")
    }

    fn get_party_member_mut(&mut self, member_id: PartyMemberId) -> Option<&mut PartyMember> {
        self.party_members.iter_mut().find(|m| m.id == member_id)
    }

    fn get_enemy_mut(&mut self, group_id: EnemyGroupId, index: usize) -> Option<&mut Enemy> {
        self.enemy_groups
            .iter_mut()
            .find(|g| g.id == group_id)
            .and_then(|g| g.enemies.get_mut(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::enemies::EnemyType;

    const MEMBER_ID: PartyMemberId = PartyMemberId(1);
    const MEMBER: GameUnit = GameUnit::Party {
        member_id: MEMBER_ID,
    };

    fn group_id(id: u8) -> EnemyGroupId {
        EnemyGroupId(id)
    }

    /// パーティー1人（HP30）、グループ0にスライム2体、グループ1にスライム1体
    fn world() -> World {
        let party_data = PartyData::new(
            MEMBER_ID,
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
        let enemy_groups = vec![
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
        ];
        World::new(vec![party_data], enemy_groups)
    }

    /// グループごとの HP 一覧
    fn enemy_hps(world: &World) -> Vec<Vec<u32>> {
        world
            .enemy_groups
            .iter()
            .map(|g| g.enemies.iter().map(|e| e.vitals.hp.current).collect())
            .collect()
    }

    /// グループごとの撃破フラグ一覧
    fn enemy_deaths(world: &World) -> Vec<Vec<bool>> {
        world
            .enemy_groups
            .iter()
            .map(|g| g.enemies.iter().map(|e| e.is_dead).collect())
            .collect()
    }

    /// すべての敵を撃破済みにする
    fn defeat_all_enemies(world: &mut World) {
        for enemy in world.enemy_groups.iter_mut().flat_map(|g| &mut g.enemies) {
            enemy.is_dead = true;
        }
    }

    /// パーティー全員を撃破済みにする
    fn defeat_all_members(world: &mut World) {
        for member in &mut world.party_members {
            member.is_dead = true;
        }
    }

    #[test]
    fn name_of_party_member_comes_from_party_data() {
        let world = world();

        assert_eq!(world.name(MEMBER), "ゆうしゃ");
    }

    #[test]
    fn damage_to_party_member_reduces_hp() {
        let mut world = world();
        let effect = Effect::Damage {
            unit: MEMBER,
            amount: 7,
        };

        world.apply(effect);

        assert_eq!(world.hp(MEMBER).current, 23);
        assert_eq!(enemy_hps(&world), vec![vec![15, 15], vec![15]]);
    }

    #[test]
    fn damage_does_not_change_party_data() {
        let mut world = world();
        let effect = Effect::Damage {
            unit: MEMBER,
            amount: 7,
        };

        world.apply(effect);

        assert_eq!(world.party_data[0].vitals.hp.current, 30);
    }

    #[test]
    fn damage_to_enemy_reduces_only_target_hp() {
        let mut world = world();
        let effect = Effect::Damage {
            unit: GameUnit::Enemy {
                group_id: group_id(0),
                index: 1,
            },
            amount: 5,
        };

        world.apply(effect);

        assert_eq!(enemy_hps(&world), vec![vec![15, 10], vec![15]]);
        assert_eq!(world.hp(MEMBER).current, 30);
    }

    #[test]
    fn damage_to_enemy_in_second_group() {
        let mut world = world();
        let effect = Effect::Damage {
            unit: GameUnit::Enemy {
                group_id: group_id(1),
                index: 0,
            },
            amount: 5,
        };

        world.apply(effect);

        assert_eq!(enemy_hps(&world), vec![vec![15, 15], vec![10]]);
    }

    #[test]
    fn damage_to_out_of_range_enemy_is_ignored() {
        let mut world = world();
        let effect = Effect::Damage {
            unit: GameUnit::Enemy {
                group_id: group_id(0),
                index: 99,
            },
            amount: 5,
        };

        world.apply(effect);

        assert_eq!(enemy_hps(&world), vec![vec![15, 15], vec![15]]);
        assert_eq!(world.hp(MEMBER).current, 30);
    }

    #[test]
    fn damage_to_unknown_group_is_ignored() {
        let mut world = world();
        let effect = Effect::Damage {
            unit: GameUnit::Enemy {
                group_id: group_id(99),
                index: 0,
            },
            amount: 5,
        };

        world.apply(effect);

        assert_eq!(enemy_hps(&world), vec![vec![15, 15], vec![15]]);
        assert_eq!(world.hp(MEMBER).current, 30);
    }

    #[test]
    fn damage_to_unknown_party_member_is_ignored() {
        let mut world = world();
        let effect = Effect::Damage {
            unit: GameUnit::Party {
                member_id: PartyMemberId(99),
            },
            amount: 5,
        };

        world.apply(effect);

        assert_eq!(world.hp(MEMBER).current, 30);
    }

    #[test]
    fn defeat_marks_party_member_dead() {
        let mut world = world();
        let effect = Effect::Defeat { unit: MEMBER };

        world.apply(effect);

        assert!(world.is_dead(MEMBER));
        assert_eq!(enemy_deaths(&world), vec![vec![false, false], vec![false]]);
    }

    #[test]
    fn defeat_marks_only_target_enemy_dead() {
        let mut world = world();
        let effect = Effect::Defeat {
            unit: GameUnit::Enemy {
                group_id: group_id(1),
                index: 0,
            },
        };

        world.apply(effect);

        assert_eq!(enemy_deaths(&world), vec![vec![false, false], vec![true]]);
        assert!(!world.is_dead(MEMBER));
    }

    #[test]
    fn defeat_out_of_range_enemy_is_ignored() {
        let mut world = world();
        let effect = Effect::Defeat {
            unit: GameUnit::Enemy {
                group_id: group_id(0),
                index: 99,
            },
        };

        world.apply(effect);

        assert_eq!(enemy_deaths(&world), vec![vec![false, false], vec![false]]);
        assert!(!world.is_dead(MEMBER));
    }

    #[test]
    fn defeat_unknown_group_is_ignored() {
        let mut world = world();
        let effect = Effect::Defeat {
            unit: GameUnit::Enemy {
                group_id: group_id(99),
                index: 0,
            },
        };

        world.apply(effect);

        assert_eq!(enemy_deaths(&world), vec![vec![false, false], vec![false]]);
        assert!(!world.is_dead(MEMBER));
    }

    #[test]
    fn battle_continues_while_both_sides_alive() {
        let world = world();

        assert!(world.check_battle_result().is_none());
    }

    #[test]
    fn battle_continues_while_any_enemy_alive() {
        let mut world = world();
        defeat_all_enemies(&mut world);
        world.enemy_groups[1].enemies[0].is_dead = false;

        assert!(world.check_battle_result().is_none());
    }

    #[test]
    fn battle_is_won_when_all_enemies_defeated() {
        let mut world = world();
        defeat_all_enemies(&mut world);

        assert!(matches!(
            world.check_battle_result(),
            Some(BattleResult::Win)
        ));
    }

    #[test]
    fn battle_is_lost_when_all_members_defeated() {
        let mut world = world();
        defeat_all_members(&mut world);

        assert!(matches!(
            world.check_battle_result(),
            Some(BattleResult::Lose)
        ));
    }

    #[test]
    fn lose_takes_priority_when_both_sides_defeated() {
        let mut world = world();
        defeat_all_members(&mut world);
        defeat_all_enemies(&mut world);

        assert!(matches!(
            world.check_battle_result(),
            Some(BattleResult::Lose)
        ));
    }
}
