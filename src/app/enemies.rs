use crate::app::rule::D6;
use crate::app::skill::{AttackMethod, Check, DamageKind, Power};
use crate::app::status::{Pool, Status, Vitals};
use ratatui::text::Line;

// 敵の見た目。各行の表示幅をそろえておく
#[rustfmt::skip]
const SLIME_ART: &[&str] = &[
    r"    _.-----._    ",
    r"  .'         `.  ",
    r" /   ●     ●   \ ",
    r"|       ▽       |",
    r"|               |",
    r" `-.._______..-' ",
];

pub(super) fn create_enemy_groups() -> Vec<EnemyGroup> {
    vec![EnemyGroup {
        id: EnemyGroupId(0),
        enemies: (0..3)
            .map(|n| Enemy::new(EnemyId(n), EnemyType::Slime, Some(n)))
            .collect(),
    }]
}

// 種族ごとに共通のデータ
pub(super) struct EnemyData {
    pub(super) name: &'static str,
    pub(super) max_hp: u32,
    pub(super) max_mp: u32,
    pub(super) status: Status,
    /// 通常攻撃に使う攻撃手段（牙や体当たりなど、生まれつきの攻撃）
    pub(super) attack_method: AttackMethod,
    pub(super) art: EnemyArt,
}

pub(super) struct EnemyArt {
    pub(super) lines: &'static [&'static str],
}

impl EnemyArt {
    pub(super) fn width(&self) -> u16 {
        self.lines
            .iter()
            .copied()
            .map(|line| Line::from(line).width())
            .max()
            .and_then(|max| u16::try_from(max).ok())
            .expect("アートは１行以上あり、幅はu16に収まる")
    }

    pub(super) fn height(&self) -> u16 {
        u16::try_from(self.lines.len()).expect("アートの高さはu16に収まる")
    }
}

const SLIME: EnemyData = EnemyData {
    name: "スライム",
    max_hp: 15,
    max_mp: 0,
    status: Status {
        strength: 12,
        agility: 4,
        vitality: 11,
        intelligence: 2,
        dexterity: 6,
        wisdom: 2,
    },
    attack_method: AttackMethod {
        check: Check::AttackRoll,
        power: Power {
            flat: 0,
            dice: D6,
            count: 1,
        },
        element: DamageKind::Strike,
    },
    art: EnemyArt { lines: SLIME_ART },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EnemyType {
    Slime,
}

impl EnemyType {
    pub(super) fn data(self) -> &'static EnemyData {
        match self {
            EnemyType::Slime => &SLIME,
        }
    }
}

// 個体ごとのデータ
#[derive(Clone, Eq, PartialEq)]
pub(super) struct Enemy {
    /// 戦闘中の敵ごとに固有の ID（グループをまたいで重複しない、並び順とは無関係）
    pub(super) id: EnemyId,
    pub(super) enemy_type: EnemyType,
    // 同じ種族が複数いるときの識別番号（0ならＡ）。1体だけならNone
    pub(super) suffix: Option<u8>,
    pub(super) vitals: Vitals,
    pub(super) status: Status,
    pub(super) is_dead: bool,
}

#[derive(Copy, Clone, Hash, Eq, PartialEq, Debug)]
pub(super) struct EnemyId(pub(super) u8);

#[derive(Copy, Clone, Hash, Eq, PartialEq, Debug)]
pub(super) struct EnemyGroupId(pub(super) u8);

#[derive(Clone, Eq, PartialEq)]
pub(super) struct EnemyGroup {
    pub(super) id: EnemyGroupId,
    pub(super) enemies: Vec<Enemy>,
}

impl EnemyGroup {
    pub(super) fn is_terminated(&self) -> bool {
        self.enemies.iter().all(|e| e.is_dead)
    }

    pub(super) fn living_enemy_count(&self) -> usize {
        self.enemies.iter().filter(|e| !e.is_dead).count()
    }

    pub(super) fn name(&self) -> &'static str {
        self.enemies
            .first()
            .expect("敵グループは必ず1体以上の敵が登録されている")
            .enemy_type
            .data()
            .name
    }
}

impl Enemy {
    pub(super) fn new(id: EnemyId, enemy_type: EnemyType, suffix: Option<u8>) -> Self {
        let data = enemy_type.data();
        Self {
            id,
            enemy_type,
            suffix,
            vitals: Vitals {
                hp: Pool::full(data.max_hp),
                mp: Pool::full(data.max_mp),
            },
            status: data.status,
            is_dead: false,
        }
    }

    // 「スライムＡ」のような表示用の名前
    pub(super) fn display_name(&self) -> String {
        let name = self.enemy_type.data().name;
        match self.suffix {
            Some(n) => {
                let suffix = char::from_u32(u32::from('Ａ') + u32::from(n))
                    .expect("同じ種族は26体までの前提なので、'Ａ'に足しても全角英字の範囲に収まる");
                format!("{name}{suffix}")
            }
            None => name.to_string(),
        }
    }

    pub(super) fn art(&self) -> &'static EnemyArt {
        &self.enemy_type.data().art
    }
}
