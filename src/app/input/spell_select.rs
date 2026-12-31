use super::{CommandSelect, GameInput, MemberCommandInput, MenuEvent};
use crate::app::{BattlePhase, SPELL_COLUMNS};
use crate::game::battle::Selection;
use crate::game::skill::{SkillId, TargetScope};
use crate::game::world::World;
use rand::rngs::StdRng;

/// 呪文の対象をどう決めるか
enum TargetDecision {
    /// 対象が決まっているので、すぐに行動を確定する
    Decided(Selection),
    /// プレイヤーに対象を選ばせるウインドウを開く
    Ask(CommandSelect),
}

impl MemberCommandInput {
    /// 呪文選択
    pub(super) fn handle_spell_select(
        &mut self,
        world: &World,
        rng: &mut StdRng,
        cursor_position: usize,
        spell_list: &[SkillId],
        input: GameInput,
    ) -> Option<BattlePhase> {
        match MenuEvent::from_game_input(spell_list, cursor_position, SPELL_COLUMNS, input)? {
            MenuEvent::Confirm => {
                let spell_id = spell_list.get(cursor_position)?;
                let unit = self.current_input_member(world);
                if !world.can_use_skill(unit.into(), *spell_id) {
                    // 呪文が使用不可能な場合は何もしない
                    return None;
                }
                let spell = world.skill(*spell_id);
                let decision = match spell.target {
                    TargetScope::Myself => TargetDecision::Decided(Selection::MySelf),
                    TargetScope::AllAllies => TargetDecision::Decided(Selection::PartyAll),
                    TargetScope::OpponentAll => TargetDecision::Decided(Selection::EnemyAll),
                    TargetScope::SingleAlly => TargetDecision::Ask(CommandSelect::PartyMember {
                        cursor_position: 0,
                        skill_id: spell.id,
                    }),
                    TargetScope::SingleOpponent | TargetScope::OpponentGroup => {
                        TargetDecision::Ask(CommandSelect::Enemy {
                            cursor_position: 0,
                            skill_id: spell.id,
                        })
                    }
                };
                match decision {
                    TargetDecision::Decided(selection) => {
                        return self.confirm_action(world, rng, spell.id, selection);
                    }
                    TargetDecision::Ask(command) => self.push_command(command),
                }
            }
            MenuEvent::Cancel => {
                self.pop_command();
            }
            MenuEvent::UpdateCursorPosition(new_cursor_position) => {
                self.update_cursor_position(new_cursor_position);
            }
        }
        None
    }
}
