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
    /// 自分自身
    MySelf,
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

    // セットアッププロセス
    resolver.setup_process(party_game_actions);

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

    // イニシアチブプロセス
    let actions: Vec<GameAction> = resolver.initiative_process(
        party_game_actions
            .iter()
            .copied()
            .chain(enemies_actions)
            .collect(),
    );

    // メインプロセス
    resolver.main_process(&actions);

    // クリンナッププロセス
    resolver.cleanup_process();

    resolver.battle_event_queue
}

/// 戦闘の解決で積まれ、App が1つずつ表示するイベント
pub(crate) enum BattleEvent {
    /// 戦闘メッセージ
    Message { text: String },
    /// 戦闘効果
    Effect { effect: MessageEffect },
    /// 詳細メッセージ（２行目以降だけ）をクリア
    ClearDetails,
    /// メッセージをクリア
    ClearAll,
}

impl BattleEvent {
    fn message(text: String) -> Self {
        BattleEvent::Message { text }
    }

    fn effect(effect: MessageEffect) -> Self {
        BattleEvent::Effect { effect }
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
    use crate::game::condition::ActiveCondition;
    use crate::game::skill::{Cost, GUARD_SKILL_ID};
    use crate::game::test_data::{
        TEST_ATTACK_SPELL_ID, TEST_FIGHTER_ID, TEST_GUARD_CONDITION_ID, TEST_MAGE_ID,
        TEST_PREEMPTIVE_SPELL_ID, TEST_QUICK_HEAL_SPELL_ID, TEST_REDUCTION_CONDITION_ID,
        TEST_TWO_ACTIVATIONS_SKILL_ID, test_world,
    };
    use rand::SeedableRng;

    // --- turn_resolver のテストと共通のヘルパー ---

    /// 表示するメッセージの一覧（イベントの順）
    pub(super) fn texts(events: &VecDeque<BattleEvent>) -> Vec<&str> {
        events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Message { text } => Some(text.as_str()),
                BattleEvent::Effect { .. } | BattleEvent::ClearAll | BattleEvent::ClearDetails => {
                    None
                }
            })
            .collect()
    }

    /// 効果の一覧（イベントの順）
    pub(super) fn effects(events: &VecDeque<BattleEvent>) -> Vec<MessageEffect> {
        events
            .iter()
            .filter_map(|e| match e {
                BattleEvent::Effect { effect } => Some(*effect),
                BattleEvent::Message { .. } | BattleEvent::ClearAll | BattleEvent::ClearDetails => {
                    None
                }
            })
            .collect()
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
        let world = test_world();

        assert!(check_battle_result(&world).is_none());
    }

    #[test]
    fn battle_continues_while_any_enemy_alive() {
        // 先頭以外の敵が1体だけ生きていても続行する
        let mut world = test_world();
        defeat_all_enemies(&mut world);
        world.state.enemy_groups[0].enemies[2].is_dead = false;

        assert!(check_battle_result(&world).is_none());
    }

    #[test]
    fn battle_continues_while_any_member_alive() {
        let mut world = test_world();
        defeat_all_members(&mut world);
        world.state.party_members[1].is_dead = false;

        assert!(check_battle_result(&world).is_none());
    }

    #[test]
    fn battle_is_won_when_all_enemies_defeated() {
        let mut world = test_world();
        defeat_all_enemies(&mut world);

        assert!(matches!(
            check_battle_result(&world),
            Some(BattleResult::Win)
        ));
    }

    #[test]
    fn battle_is_lost_when_all_members_defeated() {
        let mut world = test_world();
        defeat_all_members(&mut world);

        assert!(matches!(
            check_battle_result(&world),
            Some(BattleResult::Lose)
        ));
    }

    #[test]
    fn lose_takes_priority_when_both_sides_defeated() {
        let mut world = test_world();
        defeat_all_members(&mut world);
        defeat_all_enemies(&mut world);

        assert!(matches!(
            check_battle_result(&world),
            Some(BattleResult::Lose)
        ));
    }

    // --- ターンの解決とクリンナップ ---

    /// テスト戦士に、このターンで切れるテスト軽減がかかっている World
    fn world_with_expiring_condition() -> World {
        let mut world = test_world();
        world
            .state
            .conditions_mut(TEST_FIGHTER_ID.into())
            .expect("存在するユニットを指定している")
            .push(ActiveCondition {
                id: TEST_REDUCTION_CONDITION_ID,
                remaining_turns: 1,
            });
        world
    }

    /// テスト魔法使いがテスト単体攻撃（必ず 2〜12 のダメージ）を唱えるターンを解決する
    fn resolve_attack_spell_turn(world: &World, seed: u64) -> VecDeque<BattleEvent> {
        let action = GameAction {
            actor: TEST_MAGE_ID.into(),
            skill_id: TEST_ATTACK_SPELL_ID,
            selection: Selection::EnemyGroup(EnemyGroupId(0)),
        };
        resolve_turn(world, &[action], &mut StdRng::seed_from_u64(seed))
    }

    /// 最後に積まれた効果
    fn last_effect(events: &VecDeque<BattleEvent>) -> Option<&MessageEffect> {
        events.iter().rev().find_map(|e| match e {
            BattleEvent::Effect { effect } => Some(effect),
            _ => None,
        })
    }

    fn is_tick_condition(event: &BattleEvent) -> bool {
        matches!(
            event,
            BattleEvent::Effect {
                effect: MessageEffect::UpdateCondition { .. },
            }
        )
    }

    #[test]
    fn turn_ends_with_cleanup_while_battle_continues() {
        // テスト敵の HP は 30 なので、呪文1発では決着しない
        for seed in 0..20 {
            let events = resolve_attack_spell_turn(&world_with_expiring_condition(), seed);

            assert!(matches!(
                last_effect(&events),
                Some(MessageEffect::UpdateCondition { .. })
            ));
            assert_eq!(events.iter().filter(|e| is_tick_condition(e)).count(), 1);
        }
    }

    #[test]
    fn cleanup_is_skipped_when_battle_is_finished() {
        // 残り1体の HP を 1 にして、呪文で必ず決着させる
        let mut world = world_with_expiring_condition();
        for id in [1, 2] {
            world.state.apply(MessageEffect::Defeat {
                unit: EnemyId(id).into(),
            });
        }
        world.state.apply(MessageEffect::Damage {
            unit: EnemyId(0).into(),
            amount: 29,
        });

        for seed in 0..20 {
            let events = resolve_attack_spell_turn(&world, seed);

            assert!(matches!(
                last_effect(&events),
                Some(MessageEffect::Defeat { .. })
            ));
            assert!(!events.iter().any(is_tick_condition));
        }
    }
    // --- ぼうぎょ ---

    /// 味方2人がぼうぎょするターンを解決する
    fn resolve_guard_turn(seed: u64) -> VecDeque<BattleEvent> {
        let guard = |member: PartyMemberId| GameAction {
            actor: member.into(),
            skill_id: GUARD_SKILL_ID,
            selection: Selection::MySelf,
        };
        resolve_turn(
            &test_world(),
            &[guard(TEST_FIGHTER_ID), guard(TEST_MAGE_ID)],
            &mut StdRng::seed_from_u64(seed),
        )
    }

    fn guard_update(member: PartyMemberId, remaining_turns: u32) -> MessageEffect {
        MessageEffect::UpdateCondition {
            unit: member.into(),
            id: TEST_GUARD_CONDITION_ID,
            remaining_turns,
        }
    }

    #[test]
    fn guard_message_appears_once() {
        for seed in 0..20 {
            let events = resolve_guard_turn(seed);
            let texts = texts(&events);

            for message in [
                "テスト戦士はテストぼうぎょをした！",
                "テスト魔法使いはテストぼうぎょをした！",
            ] {
                assert_eq!(texts.iter().filter(|t| **t == message).count(), 1);
            }
            // かかったとき・切れたときのメッセージがないので、空の行は出ない
            assert!(!texts.contains(&""));
        }
    }

    #[test]
    fn guard_works_from_turn_start_and_shows_message_on_own_turn() {
        let mut attacked_first_count = 0;
        for seed in 0..20 {
            let events = resolve_guard_turn(seed);

            // 防御状態は、誰の番よりも先に全員に付く
            assert_eq!(
                effects(&events)[..2],
                [
                    guard_update(TEST_FIGHTER_ID, 1),
                    guard_update(TEST_MAGE_ID, 1)
                ],
                "seed={seed}"
            );

            // メッセージは行動順に出るので、敵のほうが先に動くこともある
            if texts(&events)[0].starts_with("テスト敵") {
                attacked_first_count += 1;
            }

            // 先に攻撃されても防げている：1d6 + 5 の半分で最大 5、クリティカルは 2d6 + 5 の半分で最大 8
            let mut max_damage = 5;
            for event in &events {
                match event {
                    BattleEvent::Message { text } if text == "クリティカルヒット！" => {
                        max_damage = 8;
                    }
                    BattleEvent::Effect {
                        effect: MessageEffect::Damage { amount, .. },
                    } => {
                        assert!(*amount <= max_damage, "seed={seed}: {amount}");
                        max_damage = 5;
                    }
                    _ => {}
                }
            }
        }
        assert!(attacked_first_count > 0);
    }

    // --- ターンの最初に発動するスキル ---

    /// テスト魔法使いだけが、テスト戦士に `skill_id` を使うターンを解決する
    fn resolve_mage_turn(world: &World, skill_id: SkillId, seed: u64) -> VecDeque<BattleEvent> {
        let action = GameAction {
            actor: TEST_MAGE_ID.into(),
            skill_id,
            selection: Selection::PartyMember(TEST_FIGHTER_ID),
        };
        resolve_turn(world, &[action], &mut StdRng::seed_from_u64(seed))
    }

    /// テスト魔法使いの MP がなくなっている World
    fn world_without_mp() -> World {
        let mut world = test_world();
        world.state.apply(MessageEffect::PayCost {
            unit: TEST_MAGE_ID.into(),
            cost: Cost::Mp(50),
        });
        world
    }

    /// テスト魔法使いが主語のメッセージと、コスト不足のメッセージ
    fn mage_texts(events: &VecDeque<BattleEvent>) -> Vec<&str> {
        texts(events)
            .into_iter()
            .filter(|t| {
                ["テスト即時回復", "テスト二段階", "ＭＰがたりない"]
                    .iter()
                    .any(|word| t.contains(word))
            })
            .collect()
    }

    fn count_effects(
        events: &VecDeque<BattleEvent>,
        predicate: impl Fn(&MessageEffect) -> bool,
    ) -> usize {
        effects(events).iter().filter(|e| predicate(e)).count()
    }

    #[test]
    fn setup_only_skill_is_cast_first_and_skips_own_turn() {
        for seed in 0..20 {
            let events = resolve_mage_turn(&test_world(), TEST_QUICK_HEAL_SPELL_ID, seed);

            // 誰よりも先に唱えて回復し、自分の番は回ってこない
            let message = "テスト魔法使いはテスト即時回復をとなえた！";
            assert_eq!(texts(&events)[0], message, "seed={seed}");
            assert!(matches!(
                effects(&events)[..2],
                [MessageEffect::PayCost { .. }, MessageEffect::Heal { .. }]
            ));
            assert_eq!(mage_texts(&events), vec![message], "seed={seed}");

            // 回ってこない番のために画面を消して、最後に空の画面が残ることはない
            let last_shown = events
                .iter()
                .rfind(|e| !matches!(e, BattleEvent::Effect { .. }));
            assert!(
                matches!(last_shown, Some(BattleEvent::Message { .. })),
                "seed={seed}"
            );
        }
    }

    #[test]
    fn nobody_acts_after_battle_is_finished_in_setup() {
        // 残り1体の HP を 1 にして、先制攻撃で必ず決着させる
        let mut world = test_world();
        for id in [1, 2] {
            world.state.apply(MessageEffect::Defeat {
                unit: EnemyId(id).into(),
            });
        }
        world.state.apply(MessageEffect::Damage {
            unit: EnemyId(0).into(),
            amount: 29,
        });
        let action = |actor: PartyMemberId, skill_id| GameAction {
            actor: actor.into(),
            skill_id,
            selection: Selection::EnemyGroup(EnemyGroupId(0)),
        };

        let events = resolve_turn(
            &world,
            &[
                action(TEST_MAGE_ID, TEST_PREEMPTIVE_SPELL_ID),
                action(TEST_FIGHTER_ID, NORMAL_ATTACK_SKILL_ID),
            ],
            &mut StdRng::seed_from_u64(0),
        );

        // 倒したところで終わり、テスト戦士は狙う相手がいないので動かない
        assert_eq!(
            texts(&events).last(),
            Some(&"テスト敵Ａをやっつけた。"),
            "{:?}",
            texts(&events)
        );
    }

    #[test]
    fn cost_is_paid_when_message_is_shown() {
        for seed in 0..20 {
            let events = resolve_mage_turn(&test_world(), TEST_TWO_ACTIVATIONS_SKILL_ID, seed);

            // ターンの最初の効果はメッセージがないので、支払わずに発動する
            assert!(
                matches!(effects(&events)[0], MessageEffect::UpdateCondition { .. }),
                "seed={seed}"
            );
            // 支払うのは、自分の番にメッセージを出すときの1回だけ
            let pay_count = count_effects(&events, |e| matches!(e, MessageEffect::PayCost { .. }));
            assert_eq!(pay_count, 1, "seed={seed}");
            assert_eq!(
                mage_texts(&events),
                vec!["テスト魔法使いのテスト二段階！"],
                "seed={seed}"
            );
        }
    }

    #[test]
    fn activation_fails_after_message_when_cost_is_short() {
        // ターンの最初に支払うスキルでも、自分の番に支払うスキルでも同じ
        let cases = [
            (
                TEST_QUICK_HEAL_SPELL_ID,
                "テスト魔法使いはテスト即時回復をとなえた！",
            ),
            (
                TEST_TWO_ACTIVATIONS_SKILL_ID,
                "テスト魔法使いのテスト二段階！",
            ),
        ];
        for (skill_id, message) in cases {
            let events = resolve_mage_turn(&world_without_mp(), skill_id, 0);

            assert_eq!(mage_texts(&events), vec![message, "しかしＭＰがたりない。"]);
            let heal_count = count_effects(&events, |e| matches!(e, MessageEffect::Heal { .. }));
            assert_eq!(heal_count, 0, "{message}");
        }
    }

    #[test]
    fn guard_expires_silently_at_end_of_turn() {
        for seed in 0..20 {
            let effects = effects(&resolve_guard_turn(seed));

            // 倒れていなければ、クリンナップで外れる
            for member in [TEST_FIGHTER_ID, TEST_MAGE_ID] {
                let expired = effects.contains(&guard_update(member, 0));
                let defeated = effects.contains(&MessageEffect::Defeat {
                    unit: member.into(),
                });
                assert!(expired || defeated);
            }
        }
    }
}
