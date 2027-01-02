//! ゲームのルールとデータ
//!
//! 画面・入力・時間（ratatui、crossterm、Instant）を知らない。
//! `app` から使うものだけを `pub(crate)` にして、外に見せる窓口にする。
pub(crate) mod battle;
pub(crate) mod condition;
mod dice;
pub(crate) mod enemies;
pub(crate) mod party;
pub(crate) mod skill;
pub(crate) mod status;
#[cfg(test)]
pub(crate) mod test_data;
mod weapon;
pub(crate) mod world;
