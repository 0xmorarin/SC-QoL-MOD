//! ゲームの更新で変わりうる値の表 (data.txt)。書き換える場所の探し方と、ヒントの種類の番号。
//!
//! ```text
//! site 名前 パターン先頭からの位置 callの位置(,区切り) | パターン | 本来の命令
//! link 名前 名前    2か所の距離が変わったら、前の方は使わない
//! db タグの数 アイテムの数    番号の元になった定義データ
//! hint 種類番号 値 tag(タグの番号)・count(タグの番号、残り回数で判定)・id(アイテムの番号)
//! ```
//! パターンの `??` は、更新で変わりやすい値 (分岐先、スタックの位置など)。

use std::collections::HashMap;

use crate::hints::{CNT, IDM};

#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub pat: String,
    /// パターン先頭から書き換え位置まで
    pub off: usize,
    /// 本来の命令 (`??` 可)。一致しなければ書き換えない
    pub old: String,
    /// パターン先頭から、行き先を使う call 命令まで
    pub calls: Vec<usize>,
}

/// ヒントの種類 1 件: (種類番号, 値, 印)
pub type Hint = (u8, u16, u32);

#[derive(Default)]
pub struct Data {
    pub sites: HashMap<String, Spec>,
    pub links: Vec<(String, String)>,
    pub db: (usize, usize),
    pub hints: Vec<Hint>,
}

impl Data {
    pub fn parse(text: &str) -> Option<Self> {
        let mut d = Self::default();
        for l in text.lines().map(|l| l.split('#').next().unwrap().trim()).filter(|l| !l.is_empty()) {
            let mut part = l.split('|').map(str::trim);
            let head: Vec<_> = part.next()?.split_whitespace().collect();
            match head[..] {
                ["site", name, off, calls] => {
                    let calls = calls.split(',').filter(|c| *c != "-").map(|c| c.parse().ok()).collect::<Option<_>>()?;
                    let spec = Spec { pat: part.next()?.into(), off: off.parse().ok()?, old: part.next()?.into(), calls };
                    d.sites.insert(name.into(), spec);
                }
                ["link", name, to] => d.links.push((name.into(), to.into())),
                ["db", tags, items] => d.db = (tags.parse().ok()?, items.parse().ok()?),
                ["hint", kind, value, how] => {
                    let flag = match how { "tag" => 0, "count" => CNT, "id" => IDM, _ => return None };
                    d.hints.push((kind.parse().ok()?, value.parse().ok()?, flag));
                }
                _ => return None,
            }
        }
        Some(d)
    }
}

impl std::fmt::Display for Spec {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let calls: Vec<_> = self.calls.iter().map(usize::to_string).collect();
        write!(f, "{} {} | {} | {}", self.off, if calls.is_empty() { "-".into() } else { calls.join(",") }, self.pat, self.old)
    }
}
