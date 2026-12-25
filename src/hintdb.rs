//! ゲームの定義データ (サーバーから配信される flatbuffers) から、ヒントの種類の番号を取る。

use std::collections::HashMap;

/// 種類ごとの、使うタグとアイテム。`名前`=タグ、`名前:cnt`=残り回数で判定、`id:名前`=アイテム、`idp:名前`=名前の先頭が同じアイテム
const TYPES: &str = include_str!("hint_types.txt");
/// ツールの判定表に入る数
const MAX: usize = 127;

#[derive(Clone, Copy)]
struct Buf<'a>(&'a [u8]);

impl<'a> Buf<'a> {
    fn u32(self, o: usize) -> Option<usize> {
        Some(u32::from_le_bytes(self.0.get(o..o.checked_add(4)?)?.try_into().unwrap()) as usize)
    }
    fn u16(self, o: usize) -> Option<usize> {
        Some(u16::from_le_bytes(self.0.get(o..o.checked_add(2)?)?.try_into().unwrap()) as usize)
    }
    fn vtable(self, table: usize) -> Option<usize> {
        table.checked_add_signed(-(self.u32(table)? as i32 as isize))
    }
    fn field(self, table: usize, i: usize) -> Option<usize> {
        let vt = self.vtable(table)?;
        let o = if 4 + 2 * i < self.u16(vt)? { self.u16(vt + 4 + 2 * i)? } else { 0 };
        (o != 0).then_some(table + o)
    }
    fn follow(self, o: usize) -> Option<usize> {
        o.checked_add(self.u32(o)?)
    }
    /// 配列の要素の位置 (要素は4バイトの相対位置)
    fn list(self, table: usize, i: usize) -> Option<impl Iterator<Item = usize>> {
        let v = self.follow(self.field(table, i)?)?;
        let n = self.u32(v)?;
        (n < 1 << 20 && v + 4 + 4 * n <= self.0.len()).then(|| (0..n).map(move |k| v + 4 + 4 * k))
    }
    fn text(self, o: usize) -> Option<&'a str> {
        let s = self.follow(o)?;
        std::str::from_utf8(self.0.get(s + 4..s.checked_add(4)?.checked_add(self.u32(s)?)?)?).ok()
    }
}

/// 先頭だけを見て、定義データらしければ、タグとアイテムの数が書かれた位置を返す
pub fn probe(b: &[u8]) -> Option<[usize; 2]> {
    let b = Buf(b);
    // ほとんどの場所は、目次の位置だけで除ける
    let root = b.u32(0).filter(|r| (8..0x1000).contains(r) && r % 4 == 0)?;
    let vt = b.vtable(root).filter(|v| (4..root).contains(v))?;
    let size = b.u16(vt).filter(|s| (16..0x400).contains(s) && s % 2 == 0)?;
    if vt + size > root {
        return None;
    }
    Some([b.follow(b.field(root, 0)?)?, b.follow(b.field(root, 3)?)?])
}

/// 数が定義データらしいか (今はタグが約 1300、アイテムが約 13000)
pub fn plausible([tags, items]: [u32; 2]) -> bool {
    (300..20_000).contains(&tags) && (3_000..200_000).contains(&items)
}

struct Db<'a> {
    tags: HashMap<&'a str, usize>,
    items: Vec<(&'a str, usize)>,
}

fn load(b: &[u8]) -> Option<Db<'_>> {
    let b = Buf(b);
    let root = b.u32(0)?;
    let tags = b.list(root, 0)?.enumerate().map(|(i, o)| Some((b.text(o)?, i))).collect::<Option<_>>()?;
    let mut items = vec![];
    for o in b.list(root, 3)? {
        let t = b.follow(o)?;
        if let (Some(id), Some(name)) = (b.field(t, 0), b.field(t, 1)) {
            items.push((b.text(name)?, b.u32(id)?));
        }
    }
    items.sort_unstable_by_key(|i| i.1);
    Some(Db { tags, items })
}

/// 定義データから作った番号
#[derive(Clone, Debug, PartialEq)]
pub struct Hints {
    /// タグとアイテムの数。どちらも更新で増えていくので、新しさの目安になる
    pub size: (usize, usize),
    /// data.txt の db と hint の行
    pub lines: String,
    /// 見つからなかった種類
    pub missing: Vec<String>,
}

pub fn hints(b: &[u8]) -> Result<Hints, &'static str> {
    let db = load(b).ok_or("定義データを読めない")?;
    let size = (db.tags.len(), db.items.len());
    let (mut lines, mut missing, mut count, mut wanted) = (format!("db {} {}\n", size.0, size.1), vec![], 0, 0);
    for (i, l) in TYPES.lines().enumerate() {
        let (title, specs) = l.split_once(" | ").expect("hint_types.txt");
        for spec in specs.split_whitespace() {
            let (kind, name) = spec.split_once(':').unwrap_or((spec, ""));
            let (how, found): (_, Vec<usize>) = match (kind, name) {
                ("idp", p) => ("id", db.items.iter().filter(|x| x.0.starts_with(p)).map(|x| x.1).collect()),
                ("id", n) => ("id", db.items.iter().filter(|x| x.0 == n).map(|x| x.1).collect()),
                (tag, how) => (if how == "cnt" { "count" } else { "tag" }, db.tags.get(tag).copied().into_iter().collect()),
            };
            wanted += 1;
            if found.is_empty() {
                missing.push(format!("{title}: {spec}"));
            }
            for v in found {
                if v > 0xffff {
                    return Err("番号が大きすぎる");
                }
                count += 1;
                lines += &format!("hint {i} {v} {how} # {title}: {spec}\n");
            }
        }
    }
    if count > MAX {
        return Err("ヒントの種類が多すぎる");
    }
    if missing.len() * 10 > wanted {
        return Err("ヒントの種類が足りない");
    }
    Ok(Hints { size, lines, missing })
}

/// 同じゲームの中に、exe に付属の古い定義と配信された新しい定義が両方あることがある。
/// 今の番号の元より古くない物のうち、最も新しい物を選ぶ。同じ大きさで中身が違えば選ばない
pub fn newest(found: Vec<Hints>, now: (usize, usize)) -> Option<Hints> {
    let best = found.iter().map(|h| h.size).max()?;
    let mut list = found.into_iter().filter(|h| h.size == best);
    let first = list.next()?;
    (best.0 >= now.0 && best.1 >= now.1 && list.all(|h| h == first)).then_some(first)
}
