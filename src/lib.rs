//! 実行中のゲームのメモリだけを書き換える小さなメニュー。ファイルは変更しない。

pub mod code;
pub mod data;
pub mod engine;
pub mod features;
pub mod hintdb;
pub mod hints;
pub mod lang;
pub mod port;
pub mod table;
#[cfg(windows)]
mod win;

use engine::{Cave, Label, Site};
use lang::Text;

/// メニューの1項目。`options` が空なら ON / OFF、あれば OFF と各値を順に切り替える
pub struct Item {
    pub id: &'static str,
    pub title: Text,
    pub options: &'static [Text],
    pub sites: &'static [Site],
    pub effect: Option<Effect>,
}

/// 追加コードを使う項目
pub struct Effect {
    pub cave: &'static Cave,
    /// (選択中の値。0 = OFF, 押されているキー) -> 追加コードの枠に入れる値
    pub cells: fn(u8, u32) -> Vec<(Label, Vec<u8>)>,
    /// この値のとき、キーの状態で動きが変わるか
    pub uses_keys: fn(u8) -> bool,
}

pub enum Row {
    Item(&'static Item),
    Page(Text, Vec<Row>),
    HintAll,
    /// (名前, 中の種類, 種類のビット)
    HintGroup(Text, Vec<Row>, u64),
    HintType(usize),
}

pub struct App {
    /// 画面の題名と設定の保存先
    pub name: &'static str,
    pub menu: Vec<Row>,
    /// 書き換える場所などの、組み込みの表
    pub table: table::Table,
    /// 押されているキーを読む関数 (使う項目がある場合だけ)
    pub read_keys: Option<fn() -> u32>,
}

const GROUP_KEYS: [&str; 7] = ["g0", "g1", "g2", "g3", "g4", "g5", "g6"];

pub fn hint_page() -> Row {
    let mut rows = vec![Row::HintAll];
    for (key, range) in GROUP_KEYS.iter().zip(&hints::GROUPS) {
        let mask = range.clone().fold(0, |m, t| m | 1 << t);
        rows.push(Row::HintGroup(Text::Key(key), range.clone().map(Row::HintType).collect(), mask));
    }
    rows.push(Row::HintType(hints::TYPES - 1));
    Row::Page(Text::Key("hints"), rows)
}

pub fn run(app: App) {
    #[cfg(windows)]
    win::run(app);
    #[cfg(not(windows))]
    let _ = app;
}
