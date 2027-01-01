use crate::game::condition::{ActiveCondition, Condition, ConditionId, ConditionModifier};
use crate::game::enemies::{Enemy, EnemyGroup, EnemyGroupId, EnemyId};
use crate::game::party::{PartyData, PartyMember, PartyMemberId};
use crate::game::skill::{AttackMethod, Cost, Skill, SkillId};
use crate::game::status::{Pool, Status, Vitals};
use std::collections::HashMap;

/// 陣営（敵または味方）
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Side {
    Party,
    Enemy,
}

/// 行動の主体・対象を示す（World から情報を引くための住所）
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) enum GameUnit {
    Party { member_id: PartyMemberId },
    Enemy { enemy_id: EnemyId },
}

impl GameUnit {
    pub(super) fn side(self) -> Side {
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
pub(crate) enum MessageEffect {
    /// ダメージ
    Damage { unit: GameUnit, amount: u32 },
    /// 回復
    Heal { unit: GameUnit, amount: u32 },
    /// 撃破
    Defeat { unit: GameUnit },
    /// コストの支払い
    PayCost { unit: GameUnit, cost: Cost },
    /// 状態異常の更新
    UpdateCondition {
        unit: GameUnit,
        id: ConditionId,
        remaining_turns: u32,
    },
}

impl MessageEffect {
    pub(crate) fn target(&self) -> GameUnit {
        match self {
            MessageEffect::Damage { unit, .. }
            | MessageEffect::Heal { unit, .. }
            | MessageEffect::Defeat { unit }
            | MessageEffect::PayCost { unit, .. }
            | MessageEffect::UpdateCondition { unit, .. } => *unit,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum HpChangedReason {
    Heal,
    Damage,
    PayCost,
}

impl HpChangedReason {
    pub(crate) fn between(
        previous: u32,
        after: u32,
        effect: MessageEffect,
    ) -> Option<HpChangedReason> {
        match effect {
            MessageEffect::Damage { .. } | MessageEffect::Heal { .. } => {
                if after < previous {
                    Some(HpChangedReason::Damage)
                } else if after > previous {
                    Some(HpChangedReason::Heal)
                } else {
                    None
                }
            }
            MessageEffect::PayCost { .. } => {
                if after < previous {
                    Some(HpChangedReason::PayCost)
                } else {
                    None
                }
            }
            MessageEffect::Defeat { .. } | MessageEffect::UpdateCondition { .. } => None,
        }
    }
}

/// 敵や味方のデータをまとめたもの
///
/// `GameUnit`（住所）を渡して、名前や HP などを引く。
/// 戦闘中に変わらない `master` と、変わる `state` に分けている。（分割借用のため）
#[derive(Clone)]
pub(crate) struct World {
    pub(super) master: MasterData,
    pub(crate) state: BattleState,
}

impl World {
    pub(crate) fn new(
        party_data: Vec<PartyData>,
        skill_list: Vec<Skill>,
        condition_list: Vec<Condition>,
        enemy_groups: Vec<EnemyGroup>,
    ) -> Self {
        let party_members = party_data.iter().map(PartyMember::new).collect();
        let skill_data = skill_list.into_iter().map(|s| (s.id, s)).collect();
        let condition_data = condition_list.into_iter().map(|c| (c.id, c)).collect();
        Self {
            master: MasterData {
                party_data,
                skill_data,
                condition_data,
            },
            state: BattleState {
                party_members,
                enemy_groups,
            },
        }
    }

    /// 名前を引く（味方は `master`、敵は `state` から）
    pub(crate) fn name(&self, unit: GameUnit) -> String {
        match unit {
            GameUnit::Party { member_id } => self.master.party_data(member_id).name.clone(),
            GameUnit::Enemy { enemy_id } => self.state.enemy(enemy_id).display_name(),
        }
    }

    /// `member_id` が習得済みの呪文の一覧を返す
    pub(crate) fn learned_spell_ids(&self, member_id: PartyMemberId) -> Vec<SkillId> {
        self.master
            .party_data(member_id)
            .learned_spells
            .iter()
            .copied()
            .collect()
    }

    /// `skill_id` に対応する `Skill` を返す
    pub(crate) fn skill(&self, skill_id: SkillId) -> &Skill {
        self.master.skill(skill_id)
    }

    /// スキルが使用可能かどうか判定する
    pub(crate) fn can_use_skill(&self, unit: GameUnit, skill_id: SkillId) -> bool {
        let skill = self.skill(skill_id);
        let vitals = self.state.vitals(unit);
        match skill.cost {
            Some(Cost::Hp(v)) => vitals.hp.current >= v,
            Some(Cost::Mp(v)) => vitals.mp.current >= v,
            None => true,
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

    pub(super) fn condition_modifiers(&self, unit: GameUnit) -> Vec<ConditionModifier> {
        self.state
            .conditions(unit)
            .iter()
            .map(|c| self.master.condition(c.id))
            .flat_map(|c| &c.modifiers)
            .copied()
            .collect()
    }
}

/// 戦闘中に変わらないデータ
#[derive(Clone)]
pub(super) struct MasterData {
    /// パーティーメンバーのマスターデータ
    pub(super) party_data: Vec<PartyData>,
    /// スキルのマスターデータ
    skill_data: HashMap<SkillId, Skill>,
    /// 状態異常のマスターデータ
    condition_data: HashMap<ConditionId, Condition>,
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

    pub(super) fn condition(&self, condition_id: ConditionId) -> &Condition {
        self.condition_data
            .get(&condition_id)
            .expect("マスターとして登録した状態異常を指定するため、必ず存在する。")
    }
}

/// 戦闘中に変わるデータ
#[derive(Clone)]
pub(crate) struct BattleState {
    /// 戦闘中のパーティーメンバーの状態
    pub(crate) party_members: Vec<PartyMember>,
    pub(crate) enemy_groups: Vec<EnemyGroup>,
}

impl BattleState {
    /// 生存しているすべての敵味方を返す
    pub(super) fn living_units(&self) -> impl Iterator<Item = GameUnit> {
        self.living_members()
            .map(|m| GameUnit::from(m.id))
            .chain(self.living_enemies().map(|e| GameUnit::from(e.id)))
    }

    pub(crate) fn active_enemy_groups(&self) -> impl Iterator<Item = &EnemyGroup> {
        self.enemy_groups.iter().filter(|g| !g.is_terminated())
    }

    pub(crate) fn living_members(&self) -> impl Iterator<Item = &PartyMember> {
        self.party_members.iter().filter(|m| !m.is_dead)
    }

    pub(crate) fn living_enemies(&self) -> impl Iterator<Item = &Enemy> {
        self.enemies().filter(|m| !m.is_dead)
    }

    /// `enemy_group_id` に指定した敵グループのうち生きている敵を返す
    ///
    /// # Panics
    ///
    /// 生きている敵が存在しないグループ ID を指定した場合
    /// 先に [BattleState::active_enemy_groups] でチェックすること
    pub(crate) fn living_enemies_in_group(
        &self,
        enemy_group_id: EnemyGroupId,
    ) -> impl Iterator<Item = &Enemy> {
        debug_assert!(
            self.active_enemy_groups().any(|g| g.id == enemy_group_id),
            "生きている敵がいるグループの ID を指定すること"
        );

        self.active_enemy_groups()
            .filter(move |g| g.id == enemy_group_id)
            .flat_map(|g| g.enemies.iter().filter(|e| !e.is_dead))
    }

    pub(crate) fn has_critical_member(&self) -> bool {
        self.party_members.iter().any(|m| m.vitals.is_critical())
    }

    pub(crate) fn has_dead_member(&self) -> bool {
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

    pub(crate) fn hp(&self, unit: GameUnit) -> Pool {
        self.vitals(unit).hp
    }

    pub(super) fn status(&self, unit: GameUnit) -> Status {
        match unit {
            GameUnit::Party { member_id } => self.party_member(member_id).status,
            GameUnit::Enemy { enemy_id } => self.enemy(enemy_id).status,
        }
    }

    /// 現在のステータス異常一覧を取得する
    ///
    /// # Panics
    /// 指定した `unit` が存在しない場合
    pub(super) fn conditions(&self, unit: GameUnit) -> &[ActiveCondition] {
        match unit {
            GameUnit::Party { member_id } => &self.party_member(member_id).conditions,
            GameUnit::Enemy { enemy_id } => &self.enemy(enemy_id).conditions,
        }
    }

    /// 現在のステータス異常一覧を変更可能な状態で取得する
    pub(super) fn conditions_mut(&mut self, unit: GameUnit) -> Option<&mut Vec<ActiveCondition>> {
        match unit {
            GameUnit::Party { member_id } => self
                .get_party_member_mut(member_id)
                .map(|m| &mut m.conditions),
            GameUnit::Enemy { enemy_id } => self.get_enemy_mut(enemy_id).map(|e| &mut e.conditions),
        }
    }

    /// 効果を適用する。存在しないユニットへの効果は無視する
    pub(crate) fn apply(&mut self, effect: MessageEffect) {
        match effect {
            MessageEffect::Damage { unit, amount } => {
                if let Some(vitals) = self.vitals_mut(unit) {
                    vitals.hp = vitals.hp.decrease(amount);
                }
            }
            MessageEffect::Heal { unit, amount } => {
                if let Some(vitals) = self.vitals_mut(unit) {
                    vitals.hp = vitals.hp.increase(amount);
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
            MessageEffect::PayCost { unit, cost } => {
                if let Some(vitals) = self.vitals_mut(unit) {
                    match cost {
                        Cost::Mp(mp_cost) => {
                            vitals.mp = vitals.mp.decrease(mp_cost);
                        }
                        Cost::Hp(hp_cost) => {
                            vitals.hp = vitals.hp.decrease(hp_cost);
                        }
                    }
                }
            }
            MessageEffect::UpdateCondition {
                unit,
                id,
                remaining_turns,
            } => {
                if let Some(conditions) = self.conditions_mut(unit) {
                    let position = conditions.iter().position(|c| c.id == id);
                    match (position, remaining_turns) {
                        (Some(position), 0) => {
                            conditions.remove(position);
                        }
                        (Some(position), remaining_turns) => {
                            conditions[position].remaining_turns = remaining_turns
                        }
                        (None, 0) => {
                            debug_assert!(false, "残り0ターンの状態を新しく付けようとした：{id:?}")
                        }
                        (None, remaining_turns) => {
                            conditions.push(ActiveCondition::new(id, remaining_turns))
                        }
                    }
                }
            }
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
    pub(crate) fn enemies(&self) -> impl Iterator<Item = &Enemy> {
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
    use crate::game::condition::{AttackType, BLESSED_ARMOR_CONDITION_ID, create_conditions};
    use crate::game::dice::D6;
    use crate::game::enemies::{EnemyGroupId, EnemyType};
    use crate::game::skill::{FIRE_BOLT_SKILL_ID, NORMAL_ATTACK_SKILL_ID, Power, create_skills};
    use crate::game::weapon::LONG_SWORD;
    use std::collections::BTreeSet;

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
                wisdom: 9,
            },
            learned_spells: BTreeSet::default(),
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
        World::new(
            vec![party_data],
            create_skills(),
            create_conditions(),
            enemy_groups,
        )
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
    fn heal_to_party_member_increases_hp() {
        let mut world = world();
        world.state.apply(MessageEffect::Damage {
            unit: MEMBER,
            amount: 10,
        });

        world.state.apply(MessageEffect::Heal {
            unit: MEMBER,
            amount: 4,
        });

        assert_eq!(world.state.hp(MEMBER).current, 24);
    }

    #[test]
    fn heal_stops_at_max_hp() {
        let mut world = world();
        world.state.apply(MessageEffect::Damage {
            unit: MEMBER,
            amount: 3,
        });

        world.state.apply(MessageEffect::Heal {
            unit: MEMBER,
            amount: 10,
        });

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

    // --- スキルの使用可否 ---

    /// メンバーの今の MP を書き換える
    fn set_mp(world: &mut World, mp: u32) {
        world.state.party_members[0].vitals.mp.current = mp;
    }

    #[test]
    fn skill_without_cost_is_always_usable() {
        let mut world = world();
        set_mp(&mut world, 0);
        assert!(world.can_use_skill(MEMBER, NORMAL_ATTACK_SKILL_ID));
    }

    /// ファイアボルトの消費MP（マスタの値を変えてもテストが壊れないよう、決め打ちしない）
    fn fire_bolt_cost(world: &World) -> u32 {
        let Some(Cost::Mp(cost)) = world.skill(FIRE_BOLT_SKILL_ID).cost else {
            panic!("ファイアボルトは MP を消費する");
        };
        cost
    }

    #[test]
    fn mp_skill_is_usable_when_mp_is_enough() {
        let mut world = world();
        let cost = fire_bolt_cost(&world);
        set_mp(&mut world, cost + 1);
        assert!(world.can_use_skill(MEMBER, FIRE_BOLT_SKILL_ID));
    }

    #[test]
    fn mp_skill_is_usable_when_mp_equals_cost() {
        // ちょうど0になる場合も使える
        let mut world = world();
        let cost = fire_bolt_cost(&world);
        set_mp(&mut world, cost);
        assert!(world.can_use_skill(MEMBER, FIRE_BOLT_SKILL_ID));
    }

    #[test]
    fn mp_skill_is_not_usable_when_mp_is_short() {
        let mut world = world();
        let cost = fire_bolt_cost(&world);
        set_mp(&mut world, cost - 1);
        assert!(!world.can_use_skill(MEMBER, FIRE_BOLT_SKILL_ID));
    }

    // --- HP が変わった理由 ---

    fn damage() -> MessageEffect {
        MessageEffect::Damage {
            unit: MEMBER,
            amount: 10,
        }
    }

    #[test]
    fn decreased_hp_by_damage_is_damage() {
        assert_eq!(
            HpChangedReason::between(20, 10, damage()),
            Some(HpChangedReason::Damage)
        );
    }

    #[test]
    fn increased_hp_by_damage_is_heal() {
        assert_eq!(
            HpChangedReason::between(10, 20, damage()),
            Some(HpChangedReason::Heal)
        );
    }

    #[test]
    fn unchanged_hp_is_none() {
        assert_eq!(HpChangedReason::between(10, 10, damage()), None);
    }

    #[test]
    fn decrease_to_zero_by_damage_is_damage() {
        assert_eq!(
            HpChangedReason::between(10, 0, damage()),
            Some(HpChangedReason::Damage)
        );
    }

    fn heal() -> MessageEffect {
        MessageEffect::Heal {
            unit: MEMBER,
            amount: 10,
        }
    }

    #[test]
    fn increased_hp_by_heal_is_heal() {
        assert_eq!(
            HpChangedReason::between(10, 20, heal()),
            Some(HpChangedReason::Heal)
        );
    }

    #[test]
    fn heal_at_full_hp_is_none() {
        // 満タンのときは HP が変わらないので、ゲージのアニメーションも起きない
        assert_eq!(HpChangedReason::between(30, 30, heal()), None);
    }

    /// 生きている敵の ID 一覧（グループの並び順）
    fn ids<'a>(enemies: impl Iterator<Item = &'a Enemy>) -> Vec<EnemyId> {
        enemies.map(|e| e.id).collect()
    }

    #[test]
    fn living_enemies_skip_dead_enemies_in_every_group() {
        let mut world = world();
        world.state.apply(MessageEffect::Defeat { unit: enemy(1) });

        assert_eq!(
            ids(world.state.living_enemies()),
            vec![EnemyId(0), EnemyId(2)]
        );
    }

    #[test]
    fn living_enemies_in_group_returns_only_that_group() {
        let world = world();

        assert_eq!(
            ids(world.state.living_enemies_in_group(EnemyGroupId(0))),
            vec![EnemyId(0), EnemyId(1)]
        );
        assert_eq!(
            ids(world.state.living_enemies_in_group(EnemyGroupId(1))),
            vec![EnemyId(2)]
        );
    }

    #[test]
    fn living_enemies_in_group_skips_dead_enemies() {
        let mut world = world();
        world.state.apply(MessageEffect::Defeat { unit: enemy(0) });

        assert_eq!(
            ids(world.state.living_enemies_in_group(EnemyGroupId(0))),
            vec![EnemyId(1)]
        );
    }

    #[test]
    #[should_panic(expected = "生きている敵がいるグループの ID を指定すること")]
    fn living_enemies_in_group_panics_for_terminated_group() {
        let mut world = world();
        world.state.apply(MessageEffect::Defeat { unit: enemy(2) });

        let _ = world.state.living_enemies_in_group(EnemyGroupId(1));
    }

    #[test]
    fn active_enemy_groups_skip_terminated_group() {
        let mut world = world();
        world.state.apply(MessageEffect::Defeat { unit: enemy(0) });
        world.state.apply(MessageEffect::Defeat { unit: enemy(1) });

        let group_ids: Vec<EnemyGroupId> =
            world.state.active_enemy_groups().map(|g| g.id).collect();
        assert_eq!(group_ids, vec![EnemyGroupId(1)]);
    }

    // --- 状態の補正 ---

    fn blessed_armor() -> ActiveCondition {
        ActiveCondition {
            id: BLESSED_ARMOR_CONDITION_ID,
            remaining_turns: 3,
        }
    }

    #[test]
    fn condition_modifiers_are_empty_without_conditions() {
        let world = world();

        assert_eq!(world.condition_modifiers(MEMBER), vec![]);
        assert_eq!(world.condition_modifiers(enemy(0)), vec![]);
    }

    #[test]
    fn condition_modifiers_come_from_master_data() {
        // ブレスドアーマーは「受けるダメージ -2」。味方でも敵でも、かかっている本人だけに付く
        for (unit, other) in [(MEMBER, enemy(1)), (enemy(1), enemy(0))] {
            let mut world = world();
            world
                .state
                .conditions_mut(unit)
                .expect("存在するユニットを指定している")
                .push(blessed_armor());

            assert_eq!(
                world.condition_modifiers(unit),
                vec![ConditionModifier::DamageReduction {
                    attack_type: AttackType::All,
                    power: Power {
                        flat: 2,
                        dice: D6,
                        count: 0,
                        element: None,
                    },
                }]
            );
            assert_eq!(world.condition_modifiers(other), vec![]);
        }
    }

    #[test]
    fn conditions_mut_of_unknown_unit_is_none() {
        let mut world = world();
        let unknown_member = PartyMemberId(99).into();

        assert!(world.state.conditions_mut(enemy(99)).is_none());
        assert!(world.state.conditions_mut(unknown_member).is_none());
    }

    // --- 状態のターン減少 ---

    /// 敵 0 にかかっている状態の残りターン
    fn remaining_turns(world: &World) -> Vec<u32> {
        world
            .state
            .conditions(enemy(0))
            .iter()
            .map(|c| c.remaining_turns)
            .collect()
    }

    fn add_condition(world: &mut World, condition: ActiveCondition) {
        world
            .state
            .conditions_mut(enemy(0))
            .expect("存在するユニットを指定している")
            .push(condition);
    }

    fn update_blessed_armor(unit: GameUnit, remaining_turns: u32) -> MessageEffect {
        MessageEffect::UpdateCondition {
            unit,
            id: BLESSED_ARMOR_CONDITION_ID,
            remaining_turns,
        }
    }

    #[test]
    fn update_condition_adds_new_condition() {
        let mut world = world();

        world.state.apply(update_blessed_armor(enemy(0), 3));

        assert_eq!(remaining_turns(&world), vec![3]);
    }

    #[test]
    fn update_condition_overwrites_remaining_turns_until_removed() {
        let mut world = world();
        add_condition(&mut world, blessed_armor());

        world.state.apply(update_blessed_armor(enemy(0), 2));
        assert_eq!(remaining_turns(&world), vec![2]);

        // 増やす方向にも上書きできる（かけ直し）
        world.state.apply(update_blessed_armor(enemy(0), 3));
        assert_eq!(remaining_turns(&world), vec![3]);

        world.state.apply(update_blessed_armor(enemy(0), 0));
        assert_eq!(remaining_turns(&world), Vec::<u32>::new());
    }

    #[test]
    fn update_condition_keeps_other_conditions() {
        // 別の状態は、上書きしても外しても残る
        let mut world = world();
        let other = ActiveCondition {
            id: ConditionId(99),
            remaining_turns: 1,
        };
        add_condition(&mut world, other);
        add_condition(&mut world, blessed_armor());

        world.state.apply(update_blessed_armor(enemy(0), 2));
        assert_eq!(remaining_turns(&world), vec![1, 2]);

        world.state.apply(update_blessed_armor(enemy(0), 0));
        assert_eq!(remaining_turns(&world), vec![1]);
    }

    #[test]
    fn update_condition_does_not_touch_unknown_or_other_unit() {
        // 存在しないユニットへの更新は無視され、別のユニットへの更新は敵 0 に影響しない
        let mut world = world();
        add_condition(&mut world, blessed_armor());

        world.state.apply(update_blessed_armor(enemy(99), 1));
        world.state.apply(update_blessed_armor(enemy(1), 1));

        assert_eq!(remaining_turns(&world), vec![3]);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "残り0ターンの状態を新しく付けようとした")]
    fn adding_condition_with_zero_turns_panics_in_debug() {
        let mut world = world();

        world.state.apply(update_blessed_armor(enemy(0), 0));
    }
}
