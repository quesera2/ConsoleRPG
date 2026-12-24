use super::battle::{BattleResult, GameUnit, MessageEffect};
use super::enemies::{Enemy, EnemyGroup, EnemyId};
use super::party::{PartyData, PartyMember, PartyMemberId};
use super::skill::{AttackMethod, Skill, SkillId};
use super::status::{Pool, Status, Vitals};
use std::collections::HashMap;

/// 敵や味方のデータをまとめたもの
///
/// `GameUnit`（住所）を渡して、名前や HP などを引く。
/// 戦闘中に変わらない `master` と、変わる `state` に分けている。（分割借用のため）
#[derive(Clone)]
pub(super) struct World {
    pub(super) master: MasterData,
    pub(super) state: BattleState,
}

impl World {
    pub(super) fn new(
        party_data: Vec<PartyData>,
        skill_list: Vec<Skill>,
        enemy_groups: Vec<EnemyGroup>,
    ) -> Self {
        let party_members = party_data.iter().map(PartyMember::new).collect();
        let skill_data = skill_list.into_iter().map(|s| (s.id, s)).collect();
        Self {
            master: MasterData {
                party_data,
                skill_data,
            },
            state: BattleState {
                party_members,
                enemy_groups,
            },
        }
    }

    /// 名前を引く（味方は `master`、敵は `state` から）
    pub(super) fn name(&self, unit: GameUnit) -> String {
        match unit {
            GameUnit::Party { member_id } => self.master.party_data(member_id).name.clone(),
            GameUnit::Enemy { enemy_id } => self.state.enemy(enemy_id).display_name(),
        }
    }

    /// 通常攻撃に使う攻撃手段を引く（味方は装備した武器、敵は種族のデータから）
    pub(super) fn attack_method(&self, unit: GameUnit) -> AttackMethod {
        match unit {
            GameUnit::Party { member_id } => self.master.party_data(member_id).weapon.attack_method,
            // TODO: ステップ8で MasterData に移す
            GameUnit::Enemy { enemy_id } => {
                self.state.enemy(enemy_id).enemy_type.data().attack_method
            }
        }
    }
}

/// 戦闘中に変わらないデータ
#[derive(Clone)]
pub(super) struct MasterData {
    /// パーティーメンバーのマスターデータ
    pub(super) party_data: Vec<PartyData>,
    /// スキルのマスターデータ
    skill_data: HashMap<SkillId, Skill>,
}

impl MasterData {
    /// # Panics
    /// 指定したメンバーの正本が存在しない場合
    fn party_data(&self, member_id: PartyMemberId) -> &PartyData {
        self.party_data
            .iter()
            .find(|d| d.id == member_id)
            .expect("生成したパーティーメンバーを指定するため、必ず存在する")
    }

    pub(super) fn skill(&self, skill_id: SkillId) -> &Skill {
        self.skill_data
            .get(&skill_id)
            .expect("マスターとして登録したスキルを指定するため、必ず存在する。")
    }
}

/// 戦闘中に変わるデータ
#[derive(Clone)]
pub(super) struct BattleState {
    /// 戦闘中のパーティーメンバーの状態
    pub(super) party_members: Vec<PartyMember>,
    pub(super) enemy_groups: Vec<EnemyGroup>,
}

impl BattleState {
    pub(super) fn living_members(&self) -> impl Iterator<Item = &PartyMember> {
        self.party_members.iter().filter(|m| !m.is_dead)
    }

    pub(super) fn has_critical_member(&self) -> bool {
        self.party_members.iter().any(|m| m.vitals.is_critical())
    }

    pub(super) fn has_dead_member(&self) -> bool {
        self.party_members.iter().any(|m| m.is_dead)
    }

    pub(super) fn is_dead(&self, unit: GameUnit) -> bool {
        match unit {
            GameUnit::Party { member_id } => self.party_member(member_id).is_dead,
            GameUnit::Enemy { enemy_id } => self.enemy(enemy_id).is_dead,
        }
    }

    pub(super) fn vitals(&self, unit: GameUnit) -> Vitals {
        match unit {
            GameUnit::Party { member_id } => self.party_member(member_id).vitals,
            GameUnit::Enemy { enemy_id } => self.enemy(enemy_id).vitals,
        }
    }

    pub(super) fn hp(&self, unit: GameUnit) -> Pool {
        self.vitals(unit).hp
    }

    pub(super) fn status(&self, unit: GameUnit) -> Status {
        match unit {
            GameUnit::Party { member_id } => self.party_member(member_id).status,
            GameUnit::Enemy { enemy_id } => self.enemy(enemy_id).status,
        }
    }

    /// 効果を適用する。存在しないユニットへの効果は無視する
    pub(super) fn apply(&mut self, effect: MessageEffect) {
        match effect {
            MessageEffect::Damage { unit, amount } => {
                if let Some(vitals) = self.vitals_mut(unit) {
                    vitals.hp = vitals.hp.decrease(amount);
                }
            }
            MessageEffect::Defeat { unit } => match unit {
                GameUnit::Party { member_id } => {
                    if let Some(member) = self.get_party_member_mut(member_id) {
                        member.is_dead = true;
                    }
                }
                GameUnit::Enemy { enemy_id } => {
                    if let Some(enemy) = self.get_enemy_mut(enemy_id) {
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
        } else if self.enemies().any(|e| !e.is_dead) {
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
            GameUnit::Enemy { enemy_id } => self.get_enemy_mut(enemy_id).map(|e| &mut e.vitals),
        }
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
    fn enemy(&self, enemy_id: EnemyId) -> &Enemy {
        self.enemies()
            .find(|e| e.id == enemy_id)
            .expect("生成されたモンスターを指定するため、必ず存在する")
    }

    /// 全グループの全個体
    pub(super) fn enemies(&self) -> impl Iterator<Item = &Enemy> {
        self.enemy_groups.iter().flat_map(|g| &g.enemies)
    }

    fn get_party_member_mut(&mut self, member_id: PartyMemberId) -> Option<&mut PartyMember> {
        self.party_members.iter_mut().find(|m| m.id == member_id)
    }

    fn get_enemy_mut(&mut self, enemy_id: EnemyId) -> Option<&mut Enemy> {
        self.enemy_groups
            .iter_mut()
            .flat_map(|g| &mut g.enemies)
            .find(|e| e.id == enemy_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::enemies::{EnemyGroupId, EnemyType};
    use crate::app::skill::create_skills;
    use crate::app::weapon::LONG_SWORD;

    const MEMBER_ID: PartyMemberId = PartyMemberId(1);
    // const の初期化ではトレイトのメソッド（From::from）を呼べないため、ここだけ直接生成する
    const MEMBER: GameUnit = GameUnit::Party {
        member_id: MEMBER_ID,
    };

    fn enemy(id: u8) -> GameUnit {
        EnemyId(id).into()
    }

    /// パーティー1人（HP30）、グループ0にスライム2体（ID 0, 1）、グループ1にスライム1体（ID 2）
    fn world() -> World {
        let party_data = PartyData {
            id: MEMBER_ID,
            name: "ゆうしゃ".to_string(),
            vitals: Vitals {
                hp: Pool::full(30),
                mp: Pool::full(10),
            },
            status: Status {
                strength: 16,
                agility: 11,
                vitality: 12,
                intelligence: 8,
                dexterity: 14,
                charisma: 9,
            },
            weapon: LONG_SWORD,
        };
        let enemy_groups = vec![
            EnemyGroup {
                id: EnemyGroupId(0),
                enemies: (0..2)
                    .map(|n| Enemy::new(EnemyId(n), EnemyType::Slime, Some(n)))
                    .collect(),
            },
            EnemyGroup {
                id: EnemyGroupId(1),
                enemies: vec![Enemy::new(EnemyId(2), EnemyType::Slime, Some(2))],
            },
        ];
        World::new(vec![party_data], create_skills(), enemy_groups)
    }

    /// グループごとの HP 一覧
    fn enemy_hps(world: &World) -> Vec<Vec<u32>> {
        world
            .state
            .enemy_groups
            .iter()
            .map(|g| g.enemies.iter().map(|e| e.vitals.hp.current).collect())
            .collect()
    }

    /// グループごとの撃破フラグ一覧
    fn enemy_deaths(world: &World) -> Vec<Vec<bool>> {
        world
            .state
            .enemy_groups
            .iter()
            .map(|g| g.enemies.iter().map(|e| e.is_dead).collect())
            .collect()
    }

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
    fn name_of_party_member_comes_from_party_data() {
        let world = world();

        assert_eq!(world.name(MEMBER), "ゆうしゃ");
    }

    #[test]
    fn damage_to_party_member_reduces_hp() {
        let mut world = world();
        let effect = MessageEffect::Damage {
            unit: MEMBER,
            amount: 7,
        };

        world.state.apply(effect);

        assert_eq!(world.state.hp(MEMBER).current, 23);
        assert_eq!(enemy_hps(&world), vec![vec![15, 15], vec![15]]);
    }

    #[test]
    fn damage_does_not_change_party_data() {
        let mut world = world();
        let effect = MessageEffect::Damage {
            unit: MEMBER,
            amount: 7,
        };

        world.state.apply(effect);

        assert_eq!(world.master.party_data[0].vitals.hp.current, 30);
    }

    #[test]
    fn damage_to_enemy_reduces_only_target_hp() {
        let mut world = world();
        let effect = MessageEffect::Damage {
            unit: enemy(1),
            amount: 5,
        };

        world.state.apply(effect);

        assert_eq!(enemy_hps(&world), vec![vec![15, 10], vec![15]]);
        assert_eq!(world.state.hp(MEMBER).current, 30);
    }

    #[test]
    fn damage_to_enemy_in_second_group() {
        let mut world = world();
        let effect = MessageEffect::Damage {
            unit: enemy(2),
            amount: 5,
        };

        world.state.apply(effect);

        assert_eq!(enemy_hps(&world), vec![vec![15, 15], vec![10]]);
    }

    #[test]
    fn damage_to_unknown_enemy_is_ignored() {
        let mut world = world();
        let effect = MessageEffect::Damage {
            unit: enemy(99),
            amount: 5,
        };

        world.state.apply(effect);

        assert_eq!(enemy_hps(&world), vec![vec![15, 15], vec![15]]);
        assert_eq!(world.state.hp(MEMBER).current, 30);
    }

    #[test]
    fn damage_to_unknown_party_member_is_ignored() {
        let mut world = world();
        let effect = MessageEffect::Damage {
            unit: PartyMemberId(99).into(),
            amount: 5,
        };

        world.state.apply(effect);

        assert_eq!(world.state.hp(MEMBER).current, 30);
    }

    #[test]
    fn defeat_marks_party_member_dead() {
        let mut world = world();
        let effect = MessageEffect::Defeat { unit: MEMBER };

        world.state.apply(effect);

        assert!(world.state.is_dead(MEMBER));
        assert_eq!(enemy_deaths(&world), vec![vec![false, false], vec![false]]);
    }

    #[test]
    fn defeat_marks_only_target_enemy_dead() {
        let mut world = world();
        let effect = MessageEffect::Defeat { unit: enemy(2) };

        world.state.apply(effect);

        assert_eq!(enemy_deaths(&world), vec![vec![false, false], vec![true]]);
        assert!(!world.state.is_dead(MEMBER));
    }

    #[test]
    fn defeat_unknown_enemy_is_ignored() {
        let mut world = world();
        let effect = MessageEffect::Defeat { unit: enemy(99) };

        world.state.apply(effect);

        assert_eq!(enemy_deaths(&world), vec![vec![false, false], vec![false]]);
        assert!(!world.state.is_dead(MEMBER));
    }

    #[test]
    fn battle_continues_while_both_sides_alive() {
        let world = world();

        assert!(world.state.check_battle_result().is_none());
    }

    #[test]
    fn battle_continues_while_any_enemy_alive() {
        let mut world = world();
        defeat_all_enemies(&mut world);
        world.state.enemy_groups[1].enemies[0].is_dead = false;

        assert!(world.state.check_battle_result().is_none());
    }

    #[test]
    fn battle_is_won_when_all_enemies_defeated() {
        let mut world = world();
        defeat_all_enemies(&mut world);

        assert!(matches!(
            world.state.check_battle_result(),
            Some(BattleResult::Win)
        ));
    }

    #[test]
    fn battle_is_lost_when_all_members_defeated() {
        let mut world = world();
        defeat_all_members(&mut world);

        assert!(matches!(
            world.state.check_battle_result(),
            Some(BattleResult::Lose)
        ));
    }

    #[test]
    fn lose_takes_priority_when_both_sides_defeated() {
        let mut world = world();
        defeat_all_members(&mut world);
        defeat_all_enemies(&mut world);

        assert!(matches!(
            world.state.check_battle_result(),
            Some(BattleResult::Lose)
        ));
    }
}
