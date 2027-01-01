use crate::game::dice::{D6, D8};
use crate::game::skill::{AttackMethod, Check, DamageKind, Power};

// TODO: 暫定的に作成
/// 武器（装備品）。攻撃手段のほか、将来は装備した人への効果や価格を持つ
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub(super) struct Weapon {
    pub(super) name: &'static str,
    /// この武器で攻撃したときの攻撃手段
    pub(super) attack_method: AttackMethod,
}

pub(super) const LONG_SWORD: Weapon = Weapon {
    name: "ロングソード",
    attack_method: AttackMethod {
        check: Check::AttackRoll,
        power: Power {
            flat: 0,
            dice: D8,
            count: 1,
            element: Some(DamageKind::Slash),
        },
    },
};

pub(super) const QUARTERSTAFF: Weapon = Weapon {
    name: "かしのつえ",
    attack_method: AttackMethod {
        check: Check::AttackRoll,
        power: Power {
            flat: 0,
            dice: D6,
            count: 1,
            element: Some(DamageKind::Strike),
        },
    },
};
