//! 旧版の特徴 (基準) と新しい exe を照らし合わせ、書き換える場所の表を作り直す。
//!
//! 採用するのは、周りの命令がほぼ同じで、使うレジスターと構造体の中の位置が変わらず、
//! 似た場所がほかにないときだけ。1つでも外れたら採用せず、理由と候補を報告する。

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::code::{decode, disp_bytes, mask, Image, Ins, Token};
use crate::data::{Data, Spec};
use crate::engine::{call_target, New, Pattern, Site};

/// 基準に入れる、前後の命令の数
const AROUND: usize = 100;
/// 関数がこれより短ければ、隣の関数も含める
const SHORT: usize = 24;
/// 呼び出し先の関数を見分けるために見る命令の数
const CALLEE: usize = 60;
const MIN_SCORE: f32 = 0.8;
const MIN_MARGIN: f32 = 0.15;
const MIN_CALLEE: f32 = 0.75;
const SHINGLE: usize = 4;

/// 1か所の周りの特徴
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Print {
    pub tokens: Vec<Token>,
    /// パターンで位置の値を固定している命令
    pub fixed: Vec<bool>,
    /// 書き換える命令の番号
    pub site: usize,
    /// パターンに入っている命令の番号 (最初, 最後)
    pub range: (usize, usize),
    /// 行き先を使う call の番号と、その先の関数の特徴
    pub calls: Vec<(usize, Vec<Token>)>,
    /// data.txt の link で組にした場所からの距離
    pub link: i64,
    /// 基準を作った exe の中で、次によく似ていた別の場所の点数
    pub rival: f32,
}

#[derive(Clone, Default)]
pub struct Base {
    /// 作った時刻 (UNIX 秒)
    pub rev: u64,
    /// 対象の exe の作成時刻
    pub stamp: u32,
    pub prints: HashMap<String, Print>,
}

// ---- 基準の保存 ----

fn write_tokens(s: &mut String, tokens: &[Token], fixed: &[bool]) {
    for (i, t) in tokens.iter().enumerate() {
        let _ = write!(s, " {:x}.{:x}.{:x}{}{}", t.strong, t.weak, t.disp, if t.indirect { "i" } else { "" }, if fixed.get(i) == Some(&true) { "!" } else { "" });
    }
}

fn read_tokens(s: &str) -> Option<(Vec<Token>, Vec<bool>)> {
    let mut out = (vec![], vec![]);
    for w in s.split_whitespace() {
        let (w, fixed) = w.strip_suffix('!').map_or((w, false), |w| (w, true));
        let (w, indirect) = w.strip_suffix('i').map_or((w, false), |w| (w, true));
        let mut n = w.split('.').map(|x| u32::from_str_radix(x, 16).ok());
        out.0.push(Token { strong: n.next()??, weak: n.next()?? as u16, disp: n.next()??, indirect });
        out.1.push(fixed);
    }
    Some(out)
}

impl std::fmt::Display for Base {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut s = format!("rev {} {:x}\n", self.rev, self.stamp);
        let mut names: Vec<_> = self.prints.keys().collect();
        names.sort();
        for n in names {
            let p = &self.prints[n];
            let _ = write!(s, "site {n} {} {} {} {} {:.3} |", p.site, p.range.0, p.range.1, p.link, p.rival);
            write_tokens(&mut s, &p.tokens, &p.fixed);
            for (i, t) in &p.calls {
                let _ = write!(s, "\ncall {n} {i} |");
                write_tokens(&mut s, t, &[]);
            }
            s.push('\n');
        }
        f.write_str(&s)
    }
}

impl Base {
    pub fn parse(s: &str) -> Option<Self> {
        let mut b = Self::default();
        for l in s.lines() {
            let (head, body) = l.split_once('|').unwrap_or((l, ""));
            match head.split_whitespace().collect::<Vec<_>>()[..] {
                ["rev", rev, stamp] => (b.rev, b.stamp) = (b.rev.max(rev.parse().ok()?), u32::from_str_radix(stamp, 16).ok()?),
                ["site", name, site, first, last, link, rival] => {
                    let (tokens, fixed) = read_tokens(body)?;
                    let range = (first.parse().ok()?, last.parse().ok()?);
                    let p = Print { tokens, fixed, site: site.parse().ok()?, range, calls: vec![], link: link.parse().ok()?, rival: rival.parse().ok()? };
                    if p.site >= p.tokens.len() || p.range.1 >= p.tokens.len() {
                        return None;
                    }
                    b.prints.insert(name.into(), p);
                }
                ["call", name, i] => b.prints.get_mut(name)?.calls.push((i.parse().ok()?, read_tokens(body)?.0)),
                _ => return None,
            }
        }
        Some(b)
    }
}

// ---- 特徴を取る ----

fn callee(img: &Image, target: usize) -> Vec<Token> {
    let text = img.text();
    let Some(mut code) = text.get(target..) else { return vec![] };
    // 中継だけの関数なら、その先を見る
    if code.first() == Some(&0xe9) && code.len() > 5 {
        code = text.get(call_target(text, target)..).unwrap_or(&[]);
    }
    let start = text.len() - code.len();
    let end = img.chunk_of(start).filter(|&i| img.fns[i].0 as usize == start).map_or(start + 64, |i| img.fns[i].1 as usize);
    decode(&text[start..end.min(text.len()).min(start + CALLEE * 15)], 0).iter().map(|i| i.t).take(CALLEE).collect()
}

/// 見つかった場所の周りの特徴を取る
fn print(img: &Image, spec: &Spec, hit: usize, rival: f32) -> Option<Print> {
    let chunk = img.chunk_of(hit + spec.off)?;
    let ins = img.decode(chunk);
    let index = |at: usize| ins.iter().position(|i| i.at as usize == at);
    let pat: Vec<_> = spec.pat.split_whitespace().collect();
    let site = index(hit + spec.off)?;
    let first = ins.iter().position(|i| i.at as usize >= hit)?;
    let last = ins.iter().rposition(|i| (i.at as usize) < hit + pat.len())?;
    // 短い関数でなければ、同じ関数の中だけを見る
    let end = img.fns[chunk].1;
    let own = ins.partition_point(|i| i.at < end);
    let (lo, hi) = if site < own && own >= SHORT { (0, own) } else { (0, ins.len()) };
    let (a, b) = (site.saturating_sub(AROUND).max(lo).min(first), (site + AROUND).min(hi).max(last + 1));
    let fixed = ins[a..b].iter().map(|i| {
        let Some(from) = (i.at as usize).checked_sub(hit) else { return false };
        let bytes = disp_bytes(&img.text()[i.at as usize..][..i.len as usize]);
        bytes.is_some_and(|r| pat.get(from + r.start..from + r.end).is_some_and(|p| p.iter().all(|x| *x != "??")))
    }).collect();
    let calls = spec.calls.iter().map(|c| Some((index(hit + c)? - a, callee(img, call_target(img.text(), hit + c))))).collect::<Option<_>>()?;
    Some(Print { tokens: ins[a..b].iter().map(|i| i.t).collect(), fixed, site: site - a, range: (first - a, last - a), calls, link: 0, rival })
}

// ---- 照合 ----

struct Align {
    score: f32,
    /// 基準の命令ごとの、対応する命令の番号
    to: Vec<Option<usize>>,
}

/// 基準の全体を、相手の一部に対応させる (命令の追加と削除を許す)
fn align(old: &[Token], new: &[Token]) -> Align {
    const GAP: f32 = -0.1;
    let (n, m) = (old.len(), new.len());
    let w = m + 1;
    let mut prev = vec![0f32; w];
    let mut from = vec![0u8; (n + 1) * w];
    for (i, o) in old.iter().enumerate() {
        let mut row = vec![(i + 1) as f32 * GAP; w];
        from[(i + 1) * w] = 1;
        for (j, t) in new.iter().enumerate() {
            let same = if o.strong == t.strong {
                if o.disp == t.disp { 1.0 } else { 0.7 }
            } else if o.weak == t.weak {
                0.3
            } else {
                f32::MIN
            };
            let (diag, up, left) = (prev[j] + same, prev[j + 1] + GAP, row[j] + GAP);
            let (best, dir) = if diag >= up && diag >= left { (diag, 0) } else if up >= left { (up, 1) } else { (left, 2) };
            row[j + 1] = best;
            from[(i + 1) * w + j + 1] = dir;
        }
        prev = row;
    }
    let mut j = (0..w).max_by(|&a, &b| prev[a].total_cmp(&prev[b])).unwrap();
    let score = prev[j] / n.max(1) as f32;
    let (mut i, mut to) = (n, vec![None; n]);
    while i > 0 {
        match from[i * w + j] {
            0 => {
                (i, j) = (i - 1, j - 1);
                to[i] = Some(j);
            }
            1 => i -= 1,
            _ => j -= 1,
        }
    }
    Align { score, to }
}

/// 候補: 区間の番号と、対応する命令の並び
struct Candidate {
    ins: Vec<Ins>,
    align: Align,
    /// 同じ区間の中の、次に似た場所の点数
    second: f32,
}

fn tokens(ins: &[Ins]) -> Vec<Token> {
    ins.iter().map(|i| i.t).collect()
}

fn candidate(img: &Image, p: &Print, chunk: usize) -> Candidate {
    let ins = img.decode(chunk);
    let t = tokens(&ins);
    let align_all = align(&p.tokens, &t);
    let at = align_all.to[p.site];
    let second = at.map_or(0.0, |k| align(&p.tokens, &t[..k]).score.max(align(&p.tokens, &t[k + 1..]).score));
    Candidate { ins, align: align_all, second }
}

fn shingles(t: impl Iterator<Item = u32>) -> impl Iterator<Item = u64> {
    let mut last = [0u32; SHINGLE];
    t.enumerate().filter_map(move |(i, s)| {
        last.rotate_left(1);
        last[SHINGLE - 1] = s;
        (i + 1 >= SHINGLE).then(|| last.iter().fold(0u64, |h, x| (h ^ *x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23)))
    })
}

/// コード全体から、似た並びを多く含む区間を選ぶ。戻り値は `prints` と同じ順
fn search(img: &Image, prints: &[&Print]) -> Vec<Vec<usize>> {
    let mut index: HashMap<u64, Vec<usize>> = HashMap::new();
    for (k, p) in prints.iter().enumerate() {
        for h in shingles(p.tokens.iter().map(|t| t.strong)) {
            let v = index.entry(h).or_default();
            if v.last() != Some(&k) {
                v.push(k);
            }
        }
    }
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let votes: Vec<Vec<(usize, usize, usize)>> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..workers).map(|_| s.spawn(|| {
            let mut out = vec![];
            loop {
                let from = next.fetch_add(256, std::sync::atomic::Ordering::Relaxed);
                if from >= img.fns.len() {
                    return out;
                }
                for chunk in from..(from + 256).min(img.fns.len()) {
                    let mut n: HashMap<usize, usize> = HashMap::new();
                    for h in shingles(img.decode(chunk).iter().map(|i| i.t.strong)) {
                        for &k in index.get(&h).into_iter().flatten() {
                            *n.entry(k).or_default() += 1;
                        }
                    }
                    out.extend(n.into_iter().map(|(k, n)| (k, n, chunk)));
                }
            }
        })).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let mut best = vec![vec![]; prints.len()];
    for (k, n, chunk) in votes.into_iter().flatten() {
        // 長い関数がたまたま多く含むのを抑える
        best[k].push((n.min(prints[k].tokens.len()), chunk));
    }
    best.into_iter().map(|mut v| {
        v.sort_unstable_by(|a, b| b.cmp(a));
        v.truncate(12);
        v.into_iter().map(|x| x.1).collect()
    }).collect()
}

// ---- 判定 ----

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// 今のパターンのまま使える
    Same(usize),
    /// 新しいパターンで見つかった
    Updated(usize),
    /// 採用しない。(理由, 最も近い候補)
    Fail(String, Option<usize>),
}

pub struct Report {
    pub name: &'static str,
    pub outcome: Outcome,
    pub score: f32,
    /// 新しい表と基準。採用しなかったら None
    pub new: Option<(Spec, Print)>,
}

/// 追加コードは構造体の中の位置を直接使うので、周りの位置も変わっていないことを求める
fn strict(site: &Site) -> bool {
    matches!(site.new, New::Hook(_) | New::Bytes(""))
}

/// 候補の場所を調べ、使えるなら新しい表を返す
fn check(img: &Image, site: &Site, spec: &Spec, p: &Print, c: &Candidate) -> Result<(usize, Spec), String> {
    let text = img.text();
    let ins = |old: usize| c.align.to[old].map(|k| &c.ins[k]);
    if c.align.score < MIN_SCORE {
        return Err(format!("周りの命令が大きく変わっている (一致 {:.0}%)", c.align.score * 100.0));
    }
    let at = ins(p.site).filter(|i| i.t.strong == p.tokens[p.site].strong).ok_or("書き換える命令がなくなっているか、変わっている")?.at as usize;
    if !Pattern::parse(&spec.old).matches(&text[at..]) {
        return Err("書き換える命令の値が変わっている".into());
    }
    let pairs = || p.tokens.iter().enumerate().filter_map(|(k, o)| Some((k, o, &ins(k)?.t)));
    let changed = pairs().filter(|(_, o, n)| o.strong != n.strong).count();
    if changed > 0 {
        return Err(format!("使うレジスターか値が {changed} か所変わっている"));
    }
    if let Some((_, o, n)) = pairs().find(|(k, o, n)| o.disp != n.disp && (p.fixed[*k] || strict(site) && !o.indirect)) {
        return Err(format!("構造体の中の位置が変わっている (+{:x} から +{:x})", o.disp, n.disp));
    }
    // 書き換える命令のすぐ前後に、命令の追加や削除がないこと
    let near = p.site.saturating_sub(3)..(p.site + 5).min(p.tokens.len());
    let steps: Option<Vec<_>> = near.clone().map(|k| c.align.to[k]).collect();
    if !steps.is_some_and(|s| s.windows(2).all(|w| w[1] == w[0] + 1)) {
        return Err("書き換える命令のすぐ近くが変わっている".into());
    }
    let mut calls = vec![];
    for (k, old) in &p.calls {
        let call = ins(*k).ok_or("使う関数の呼び出しがなくなっている")?.at as usize;
        if text[call] != 0xe8 || align(old, &callee(img, call_target(text, call))).score < MIN_CALLEE {
            return Err("呼び出し先の関数が変わっている".into());
        }
        calls.push(call);
    }
    Ok((at, pattern(img, spec, p, c, at, &calls)?))
}

/// 新しい場所のパターンを作る。1か所だけに一致するまで前後に延ばす
fn pattern(img: &Image, spec: &Spec, p: &Print, c: &Candidate, at: usize, calls: &[usize]) -> Result<Spec, String> {
    let text = img.text();
    let keep: HashMap<usize, bool> = c.align.to.iter().enumerate().filter_map(|(k, n)| Some(((*n)?, p.fixed[k]))).collect();
    let inside = || (p.range.0..=p.range.1).filter_map(|k| c.align.to[k]);
    let (mut a, mut b) = (inside().min().unwrap(), inside().max().unwrap());
    for _ in 0..30 {
        let start = c.ins[a].at as usize;
        let mut pat: Vec<String> = vec![];
        for (k, i) in c.ins[a..=b].iter().enumerate() {
            // 間の詰め物は何でもよい
            pat.resize(i.at as usize - start, "??".into());
            let bytes = mask(&text[i.at as usize..][..i.len as usize], keep.get(&(a + k)) == Some(&true));
            pat.extend(bytes.iter().map(|b| b.map_or("??".into(), |b| format!("{b:02x}"))));
        }
        let pat = pat.join(" ");
        if Pattern::parse(&pat).find(text).len() == 1 {
            return Ok(Spec { pat, off: at - start, old: spec.old.clone(), calls: calls.iter().map(|c| c - start).collect() });
        }
        (a, b) = (a.saturating_sub(1), (b + 1).min(c.ins.len() - 1));
    }
    Err("1か所に絞れるパターンが作れない".into())
}

/// すべての場所を照合する
pub fn port(img: &Image, sites: &[&'static Site], data: &Data, base: &Base) -> Vec<Report> {
    let specs = &data.sites;
    let text = img.text();
    let mut out: Vec<Option<Report>> = std::thread::scope(|s| {
        let jobs: Vec<_> = sites.iter().map(|&site| s.spawn(move || {
            let (spec, p) = (specs.get(site.name)?, base.prints.get(site.name)?);
            let [hit] = Pattern::parse(&spec.pat).find(text)[..] else { return None };
            let at = hit + spec.off;
            let c = candidate(img, p, img.chunk_of(at)?);
            // 今のパターンで見つかっても、周りが変わっていれば改めて探す
            let ok = check(img, site, spec, p, &c).is_ok_and(|(found, _)| found == at) && Pattern::parse(&spec.old).matches(&text[at..]);
            let new = (spec.clone(), print(img, spec, hit, p.rival)?);
            ok.then(|| Report { name: site.name, outcome: Outcome::Same(at), score: c.align.score, new: Some(new) })
        })).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });

    let left: Vec<usize> = (0..sites.len()).filter(|&i| out[i].is_none() && base.prints.contains_key(sites[i].name)).collect();
    if !left.is_empty() {
        let prints: Vec<_> = left.iter().map(|&i| &base.prints[sites[i].name]).collect();
        let found = search(img, &prints);
        let made: Vec<Report> = std::thread::scope(|s| {
            let jobs: Vec<_> = left.iter().zip(found).map(|(&i, chunks)| s.spawn(move || moved(img, sites[i], specs, &base.prints[sites[i].name], &chunks))).collect();
            jobs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        for (i, r) in left.into_iter().zip(made) {
            out[i] = Some(r);
        }
    }
    let mut out: Vec<Report> = out.into_iter().zip(sites).map(|(r, s)| {
        r.unwrap_or_else(|| Report { name: s.name, outcome: Outcome::Fail("基準がない".into(), None), score: 0.0, new: None })
    }).collect();
    link(&mut out, &data.links, base);
    out
}

/// パターンで見つからなかった場所を、周りの命令の並びから探す
fn moved(img: &Image, site: &'static Site, specs: &HashMap<String, Spec>, p: &Print, chunks: &[usize]) -> Report {
    let fail = |why: String, at, score| Report { name: site.name, outcome: Outcome::Fail(why, at), score, new: None };
    let mut list: Vec<_> = chunks.iter().map(|&c| candidate(img, p, c)).collect();
    list.sort_by(|a, b| b.align.score.total_cmp(&a.align.score));
    let Some(best) = list.first() else { return fail("似た場所がない".into(), None, 0.0) };
    let score = best.align.score;
    let near = best.align.to[p.site].map(|k| best.ins[k].at as usize);
    let second = list.get(1).map_or(0.0, |c| c.align.score).max(best.second);
    // 元からよく似た別の場所がある物は、それより本物に近いことがはっきりしているときだけ採用する
    let distinct = score - second >= MIN_MARGIN || second <= p.rival + 0.02;
    if score >= MIN_SCORE && !(distinct && score >= (1.0 + p.rival) / 2.0) {
        return fail(format!("よく似た場所と区別できない (一致 {:.0}%、次点 {:.0}%)", score * 100.0, second * 100.0), near, score);
    }
    match check(img, site, &specs[site.name], p, best) {
        Ok((at, spec)) => {
            let Some(made) = print(img, &spec, at - spec.off, p.rival) else { return fail("新しい場所を記録できない".into(), near, score) };
            Report { name: site.name, outcome: Outcome::Updated(at), score, new: Some((spec, made)) }
        }
        Err(why) => fail(why, near, score),
    }
}

/// 組になる2か所の距離を確かめ、基準に記録する
fn link(out: &mut [Report], links: &[(String, String)], base: &Base) {
    let at = |out: &[Report], name: &str| {
        let i = out.iter().position(|r| r.name == name)?;
        match out[i].outcome { Outcome::Same(a) | Outcome::Updated(a) => Some((i, a as i64)), Outcome::Fail(..) => None }
    };
    for (name, to) in links {
        let Some((i, a)) = at(out, name) else { continue };
        let Some(want) = base.prints.get(name).map(|p| p.link) else { continue };
        match at(out, to) {
            Some((_, b)) if a - b == want => out[i].new.as_mut().unwrap().1.link = want,
            _ => {
                out[i].outcome = Outcome::Fail(format!("{to} との距離が変わっている"), Some(a as usize));
                out[i].new = None;
            }
        }
    }
}

/// 最初の基準を作る。すべての場所が今のパターンで見つかる exe に使う
pub fn first_base(img: &Image, sites: &[&'static Site], data: &Data) -> Result<Base, String> {
    let specs = &data.sites;
    let mut b = Base { rev: 0, stamp: img.stamp, prints: HashMap::new() };
    let mut at = HashMap::new();
    for s in sites {
        let spec = specs.get(s.name).ok_or(s.name)?;
        let [hit] = Pattern::parse(&spec.pat).find(img.text())[..] else { return Err(s.name.into()) };
        at.insert(s.name, (hit + spec.off) as i64);
        b.prints.insert(s.name.into(), print(img, spec, hit, 0.0).ok_or(s.name)?);
    }
    for (name, to) in &data.links {
        b.prints.get_mut(name).ok_or("link")?.link = at[name.as_str()] - at[to.as_str()];
    }
    let prints: Vec<_> = sites.iter().map(|s| b.prints[s.name].clone()).collect();
    for (s, chunks) in sites.iter().zip(search(img, &prints.iter().collect::<Vec<_>>())) {
        let p = b.prints.get_mut(s.name).unwrap();
        let own = img.chunk_of(at[s.name] as usize).ok_or(s.name)?;
        let others = chunks.iter().filter(|c| **c != own).map(|&c| candidate(img, p, c).align.score);
        p.rival = others.fold(candidate(img, p, own).second, f32::max);
    }
    Ok(b)
}
