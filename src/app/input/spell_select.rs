use super::{CommandSelect, GameInput, MemberCommandInput, MenuEvent};
use crate::app::{BattlePhase, SPELL_COLUMNS};
use crate::game::battle::Selection;
use crate::game::skill::{SkillId, TargetScope};
use crate::game::world::World;
use rand::rngs::StdRng;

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
                match spell.target {
                    TargetScope::Myself | TargetScope::AllAllies => {
                        todo!("この辺も未実装")
                    }
                    TargetScope::SingleAlly => self.push_command(CommandSelect::PartyMember {
                        cursor_position: 0,
                        skill_id: spell.id,
                    }),
                    TargetScope::SingleOpponent | TargetScope::OpponentGroup => {
                        self.push_command(CommandSelect::Enemy {
                            cursor_position: 0,
                            skill_id: spell.id,
                        });
                    }
                    TargetScope::OpponentAll => {
                        return self.confirm_action(world, rng, spell.id, Selection::EnemyAll);
                    }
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
