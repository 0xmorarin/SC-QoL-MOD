//! ゲームの版ごとの表。ゲームが更新されていたら場所を探し直し、次に起動したときのために保存する。

use std::fmt::Write as _;
use std::time::UNIX_EPOCH;

use crate::code::Image;
use crate::data::{Data, Hint};
use crate::engine::Site;
use crate::hintdb;
use crate::port::{port, Base, Outcome};

pub const PUBLIC: (&str, &str) = (include_str!("data.txt"), include_str!("baseline.txt"));
const SPLIT: &str = "\n---\n";

#[derive(Clone)]
pub struct Table {
    /// data.txt の形式
    pub data: String,
    /// 今の版では採用しなかった場所と、その理由。`data` と `base` には、次に探すときのために前の版の物が残っている
    pub failed: Vec<(String, String)>,
    pub base: Base,
}

impl Table {
    /// 組み込みの表。(data.txt, baseline.txt) を合わせる
    pub fn built_in(parts: &[(&str, &str)]) -> Self {
        let join = |f: fn(&(&str, &str)) -> String| parts.iter().map(f).collect::<String>();
        let base = Base::parse(&join(|p| p.1.into())).expect("baseline.txt");
        Self { data: join(|p| p.0.into()), failed: vec![], base }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let mut part = s.split(SPLIT);
        let data = part.next()?.to_string() + "\n";
        let failed = part.next()?.lines().filter_map(|l| l.split_once(' ')).map(|(a, b)| (a.into(), b.into())).collect();
        Data::parse(&data)?;
        Some(Self { data, failed, base: Base::parse(part.next()?)? })
    }

    /// 保存した表が新しければ、組み込みの物の代わりに使う
    pub fn or_saved(self, saved: Option<String>) -> Self {
        let has_all = |s: &Self| self.base.prints.keys().all(|k| s.base.prints.contains_key(k));
        saved.and_then(|s| Self::parse(&s)).filter(|s| s.base.rev > self.base.rev && has_all(s)).unwrap_or(self)
    }

    /// 今の版で使える物だけ
    pub fn usable(&self) -> Data {
        let mut d = Data::parse(&self.data).expect("data.txt");
        for (name, _) in &self.failed {
            d.sites.remove(name);
        }
        d
    }

    fn touch(&mut self) {
        self.base.rev = UNIX_EPOCH.elapsed().map_or(0, |t| t.as_secs()).max(self.base.rev + 1);
    }

    /// 新しい版の exe に合わせる。戻り値は1か所1行の報告
    pub fn update(&mut self, img: &Image, sites: &[&'static Site]) -> String {
        let data = Data::parse(&self.data).expect("data.txt");
        let (mut log, mut failed) = (String::new(), vec![]);
        let mut lines: Vec<String> = self.data.lines().map(Into::into).collect();
        for r in port(img, sites, &data, &self.base) {
            let rva = |a: usize| a + img.text_rva;
            let _ = match &r.outcome {
                Outcome::Same(a) => writeln!(log, "OK      {} {:x}", r.name, rva(*a)),
                Outcome::Updated(a) => writeln!(log, "UPDATED {} {:x} ({:.0}%)", r.name, rva(*a), r.score * 100.0),
                Outcome::Fail(why, near) => {
                    let why = format!("{why}{}", near.map_or(String::new(), |a| format!(" [{:x}]", rva(a))));
                    failed.push((r.name.to_string(), why.clone()));
                    writeln!(log, "FAIL    {} {why}", r.name)
                }
            };
            if let Some((spec, print)) = r.new {
                let head = format!("site {} ", r.name);
                if let Some(l) = lines.iter_mut().find(|l| l.starts_with(&head)) {
                    *l = (head + &spec.to_string()).trim_end().into();
                }
                self.base.prints.insert(r.name.into(), print);
            }
        }
        self.data = lines.join("\n") + "\n";
        self.failed = failed;
        self.base.stamp = img.stamp;
        self.touch();
        log
    }

    /// ヒントの番号を差し替える
    pub fn set_hints(&mut self, db: &hintdb::Hints) -> Vec<Hint> {
        let keep = self.data.lines().filter(|l| !l.starts_with("hint ") && !l.starts_with("db "));
        self.data = keep.map(|l| format!("{l}\n")).collect::<String>() + &db.lines;
        self.touch();
        self.usable().hints
    }
}

impl std::fmt::Display for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let failed: Vec<_> = self.failed.iter().map(|(a, b)| format!("{a} {b}")).collect();
        write!(f, "{}{SPLIT}{}{SPLIT}{}", self.data.trim_end(), failed.join("\n"), self.base)
    }
}
