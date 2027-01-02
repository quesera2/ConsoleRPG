use crate::game::condition::ActiveCondition;
use crate::game::dice::D6;
use crate::game::skill::{DamageKind, Power};
use crate::game::status::{Pool, Status, Vitals};
use crate::game::weapon::Weapon;
use std::sync::LazyLock;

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

pub(crate) fn create_enemy_groups() -> Vec<EnemyGroup> {
    vec![
        EnemyGroup {
            id: EnemyGroupId(0),
            enemies: (0..2)
                .map(|n| Enemy::new(EnemyId(n), EnemyType::Slime, Some(n)))
                .collect(),
        },
        EnemyGroup {
            id: EnemyGroupId(1),
            enemies: (0..1)
                .map(|n| Enemy::new(EnemyId(n + 2), EnemyType::Slime, Some(n + 2)))
                .collect(),
        },
    ]
}

// 種族ごとに共通のデータ
pub(super) struct EnemyData {
    pub(super) name: &'static str,
    pub(super) max_hp: u32,
    pub(super) max_mp: u32,
    pub(super) status: Status,
    /// 生まれつきの武器（牙や体当たりなど）
    pub(super) weapon: Weapon,
    pub(super) art: EnemyArt,
}

pub(crate) struct EnemyArt {
    pub(crate) lines: &'static [&'static str],
}

// `Vec` は `const` の中で作れないので、最初に使うときに1回だけ作る
static SLIME: LazyLock<EnemyData> = LazyLock::new(|| EnemyData {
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
    weapon: Weapon {
        name: "たいあたり",
        powers: vec![Power {
            flat: 0,
            dice: D6,
            count: 1,
            element: Some(DamageKind::Strike),
        }],
    },
    art: EnemyArt { lines: SLIME_ART },
});

/// テスト専用の敵。命中・回避・抵抗を計算しやすいよう、能力値の修正値はすべて 0 にしている
#[cfg(test)]
static TEST_DUMMY: LazyLock<EnemyData> = LazyLock::new(|| EnemyData {
    name: "テスト敵",
    max_hp: 30,
    max_mp: 0,
    status: Status {
        strength: 10,
        agility: 10,
        vitality: 10,
        intelligence: 10,
        dexterity: 10,
        wisdom: 10,
    },
    weapon: Weapon {
        name: "テスト体当たり",
        // 固定値を足して、軽減しても最低保証の 1 にかからないようにする
        powers: vec![Power {
            flat: 5,
            dice: D6,
            count: 1,
            element: Some(DamageKind::Strike),
        }],
    },
    art: EnemyArt { lines: &[] },
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EnemyType {
    Slime,
    /// テスト専用（本番のビルドには存在しない）
    #[cfg(test)]
    TestDummy,
}

impl EnemyType {
    pub(super) fn data(self) -> &'static EnemyData {
        match self {
            EnemyType::Slime => &SLIME,
            #[cfg(test)]
            EnemyType::TestDummy => &TEST_DUMMY,
        }
    }
}

// 個体ごとのデータ
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Enemy {
    /// 戦闘中の敵ごとに固有の ID（グループをまたいで重複しない、並び順とは無関係）
    pub(crate) id: EnemyId,
    pub(super) enemy_type: EnemyType,
    // 同じ種族が複数いるときの識別番号（0ならＡ）。1体だけならNone
    pub(super) suffix: Option<u8>,
    pub(crate) vitals: Vitals,
    pub(super) status: Status,
    pub(super) is_dead: bool,
    pub(super) conditions: Vec<ActiveCondition>,
}

#[derive(Copy, Clone, Hash, Eq, PartialEq, Debug)]
pub(crate) struct EnemyId(pub(super) u8);

#[derive(Copy, Clone, Hash, Eq, PartialEq, Debug)]
pub(crate) struct EnemyGroupId(pub(super) u8);

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct EnemyGroup {
    pub(crate) id: EnemyGroupId,
    pub(super) enemies: Vec<Enemy>,
}

impl EnemyGroup {
    pub(crate) fn is_terminated(&self) -> bool {
        self.enemies.iter().all(|e| e.is_dead)
    }

    pub(crate) fn living_enemy_count(&self) -> usize {
        self.enemies.iter().filter(|e| !e.is_dead).count()
    }

    pub(crate) fn name(&self) -> &'static str {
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
            conditions: vec![],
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

    pub(crate) fn art(&self) -> &'static EnemyArt {
        &self.enemy_type.data().art
    }
}
