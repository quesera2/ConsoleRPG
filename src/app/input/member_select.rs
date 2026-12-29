use super::{GameInput, MemberCommandInput, MenuEvent};
use crate::app::BattlePhase;
use crate::game::battle::Selection;
use crate::game::skill::SkillId;
use crate::game::world::World;
use rand::rngs::StdRng;

impl MemberCommandInput {
    /// 味方選択
    pub(super) fn handle_member_select(
        &mut self,
        world: &World,
        rng: &mut StdRng,
        cursor_position: usize,
        skill_id: SkillId,
        input: GameInput,
    ) -> Option<BattlePhase> {
        let members = &world.state.party_members;
        debug_assert!(!members.is_empty(), "味方選択時、かならず一人以上存在する");
        match MenuEvent::from_game_input(members, cursor_position, 1, input)? {
            MenuEvent::Confirm => {
                let member = members.get(cursor_position)?;
                return self.confirm_action(
                    world,
                    rng,
                    skill_id,
                    Selection::PartyMember(member.id),
                );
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
