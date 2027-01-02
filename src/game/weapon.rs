use crate::game::dice::{D6, D8};
use crate::game::skill::{DamageKind, Power};

// TODO: 暫定的に作成
/// 武器（装備品）。将来は装備した人への効果や価格を持つ
///
/// 敵の牙や体当たりなど、生まれつきの攻撃も武器として扱う
#[derive(Clone, Eq, PartialEq, Debug)]
pub(super) struct Weapon {
    pub(super) name: &'static str,
    /// 武器で攻撃したときの威力、先頭が本体で残りは追加ダメージ
    pub(super) powers: Vec<Power>,
}

impl Weapon {
    /// 最初のダイスを追加で回す
    pub(super) fn with_extra_dice(&self, extra_dice: u32) -> Vec<Power> {
        let mut result = self.powers.clone();
        if let Some(first_power) = result.first_mut() {
            first_power.count += extra_dice;
        }
        result
    }
}

pub(super) fn long_sword() -> Weapon {
    Weapon {
        name: "ロングソード",
        powers: vec![Power {
            flat: 0,
            dice: D8,
            count: 1,
            element: Some(DamageKind::Slash),
        }],
    }
}

pub(super) fn quarterstaff() -> Weapon {
    Weapon {
        name: "かしのつえ",
        powers: vec![Power {
            flat: 0,
            dice: D6,
            count: 1,
            element: Some(DamageKind::Strike),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_dice_are_added_only_to_first_power() {
        let mut weapon = long_sword();
        weapon.powers.push(Power {
            flat: 0,
            dice: D6,
            count: 1,
            element: Some(DamageKind::Holy),
        });
        let base_count = weapon.powers[0].count;

        let counts: Vec<u32> = weapon.with_extra_dice(2).iter().map(|p| p.count).collect();

        assert_eq!(counts, vec![base_count + 2, 1]);
        // 武器そのものは変わらない
        assert_eq!(weapon.powers[0].count, base_count);
    }
}
