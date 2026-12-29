use super::{GameInput, MemberCommandInput, MenuEvent};
use crate::app::BattlePhase;
use crate::game::battle::Selection;
use crate::game::enemies::EnemyGroup;
use crate::game::skill::SkillId;
use crate::game::world::World;
use rand::rngs::StdRng;

/// 敵選択の入力
impl MemberCommandInput {
    pub(super) fn handle_enemy_select(
        &mut self,
        world: &World,
        rng: &mut StdRng,
        cursor_position: usize,
        skill_id: SkillId,
        input: GameInput,
    ) -> Option<BattlePhase> {
        let groups: Vec<&EnemyGroup> = world.state.active_enemy_groups().collect();
        debug_assert!(!groups.is_empty(), "敵選択時、必ず１グループ以上存在する");
        match MenuEvent::from_game_input(&groups, cursor_position, 1, input)? {
            MenuEvent::Confirm => {
                let group = groups.get(cursor_position)?;
                return self.confirm_action(world, rng, skill_id, Selection::EnemyGroup(group.id));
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
