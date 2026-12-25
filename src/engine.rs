//! 命令パターンの検索。アドレスは持たず、起動中のゲームのコードから毎回探す。

use memchr::memmem;

use crate::data::Spec;

/// 書き換える1か所。探し方は data.txt にある
pub struct Site {
    pub name: &'static str,
    pub new: New,
    pub fix: &'static [Fix],
}

/// 追加コードの中の位置 (global_asm のラベル)
pub type Label = unsafe extern "C" fn();

pub enum New {
    Bytes(&'static str),
    /// 追加コードへ飛ばす。old の残りは NOP で埋める
    Hook(Label),
}

/// 追加コードの中の8バイトの枠に、ゲーム側のアドレスを入れる
pub enum Fix {
    /// 書き換えた命令の次
    Back(Label),
    /// パターンの中の call の行き先 (data.txt に書いた順)
    Call(Label),
}

/// ゲームのメモリに置く追加コード1つ分 (start から end まで)
pub struct Cave {
    pub start: Label,
    pub end: Label,
}

impl Cave {
    pub fn bytes(&self) -> &'static [u8] {
        let (s, e) = (self.start as usize, self.end as usize);
        // SAFETY: 同じ global_asm の中の連続した範囲
        unsafe { std::slice::from_raw_parts(s as *const u8, e - s) }
    }
}

pub struct Pattern {
    b: Vec<u8>,
    m: Vec<u8>,
}

impl Pattern {
    pub fn parse(s: &str) -> Self {
        let (mut b, mut m) = (vec![], vec![]);
        for t in s.split_whitespace() {
            let v = if t == "??" { None } else { Some(u8::from_str_radix(t, 16).expect("pattern")) };
            b.push(v.unwrap_or(0));
            m.push(if v.is_some() { 0xff } else { 0 });
        }
        Self { b, m }
    }

    pub fn len(&self) -> usize {
        self.b.len()
    }

    pub fn matches(&self, d: &[u8]) -> bool {
        d.len() >= self.b.len() && self.b.iter().zip(&self.m).zip(d).all(|((b, m), d)| d & m == *b)
    }

    /// 最長の固定部分を手がかりに探す。見つけるのは最大2件 (一意かどうかが分かればよい)。
    pub fn find(&self, d: &[u8]) -> Vec<usize> {
        let (mut start, mut len, mut i) = (0, 0, 0);
        while i < self.m.len() {
            let j = i + self.m[i..].iter().take_while(|m| **m != 0).count();
            if j - i > len {
                (start, len) = (i, j - i);
            }
            i = j + 1;
        }
        memmem::find_iter(d, &self.b[start..start + len])
            .filter_map(|k| k.checked_sub(start))
            .filter(|&s| self.matches(&d[s..]))
            .take(2)
            .collect()
    }
}

pub struct Found {
    pub name: &'static str,
    /// 追加コードに入れる値: (枠, .text 先頭からの位置)
    pub fix: Vec<(Label, usize)>,
    /// .text 先頭からの位置
    pub off: usize,
    pub old: Vec<u8>,
    pub new: &'static New,
}

pub fn locate(s: &'static Site, spec: Option<&Spec>, text: &[u8]) -> Result<Found, String> {
    let spec = spec.ok_or_else(|| format!("{}: not available for this version", s.name))?;
    let hits = Pattern::parse(&spec.pat).find(text);
    let [hit] = hits[..] else {
        return Err(format!("{}: {}", s.name, if hits.is_empty() { "not found" } else { "ambiguous" }));
    };
    let (off, old) = (hit + spec.off, Pattern::parse(&spec.old));
    if !old.matches(&text[off..]) {
        return Err(format!("{}: unexpected original code", s.name));
    }
    let mut calls = spec.calls.iter();
    let fix = s.fix.iter().map(|f| match *f {
        Fix::Back(cell) => (cell, off + old.len()),
        Fix::Call(cell) => {
            let at = hit + calls.next().expect("data.txt: call");
            (cell, call_target(text, at))
        }
    });
    let fix = fix.collect();
    Ok(Found { fix, name: s.name, off, old: text[off..off + old.len()].to_vec(), new: &s.new })
}

impl Found {
    /// 書き込む命令を作る。`text` は .text の実アドレス、`cave` は追加コードの入口の実アドレス。
    pub fn patch(&self, text: u64, cave: impl Fn(Label) -> u64) -> Vec<u8> {
        match self.new {
            New::Bytes(s) => Pattern::parse(s).b,
            New::Hook(label) => {
                let rel = cave(*label).wrapping_sub(text + self.off as u64 + 5) as i64;
                let rel = i32::try_from(rel).expect("cave is too far");
                let mut v = vec![0xe9];
                v.extend(rel.to_le_bytes());
                v.resize(self.old.len(), 0x90);
                v
            }
        }
    }
}

pub fn call_target(text: &[u8], at: usize) -> usize {
    let rel = i32::from_le_bytes(text[at + 1..at + 5].try_into().unwrap());
    (at + 5).wrapping_add_signed(rel as isize)
}

/// exe ファイルの中の .text (更新時の確認用)
pub fn text_section(exe: &[u8]) -> &[u8] {
    let at = |o: usize| u32::from_le_bytes(exe[o..o + 4].try_into().unwrap()) as usize;
    let pe = at(0x3c);
    let s = pe + 24 + (at(pe + 20) & 0xffff);
    assert_eq!(&exe[s..s + 6], b".text\0");
    &exe[at(s + 20)..][..at(s + 8)]
}
