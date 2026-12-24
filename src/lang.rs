//! 画面の文言。Windows の表示言語に合わせ、対応していない言語なら英語にする。

use std::sync::OnceLock;

/// `Key` は lang/*.txt の項目名。`JaEn` は (日本語, それ以外)
#[derive(Clone, Copy)]
pub enum Text {
    Key(&'static str),
    JaEn(&'static str, &'static str),
}

pub const LANGS: &[(&str, &str)] = &[
    ("en", include_str!("lang/en.txt")),
    ("ja", include_str!("lang/ja.txt")),
    ("fr", include_str!("lang/fr.txt")),
    ("de", include_str!("lang/de.txt")),
    ("it", include_str!("lang/it.txt")),
    ("pl", include_str!("lang/pl.txt")),
    ("es", include_str!("lang/es.txt")),
    ("es-419", include_str!("lang/es-419.txt")),
    ("pt-BR", include_str!("lang/pt-BR.txt")),
    ("tr", include_str!("lang/tr.txt")),
    ("ko", include_str!("lang/ko.txt")),
    ("zh-Hans", include_str!("lang/zh-Hans.txt")),
    ("zh-Hant", include_str!("lang/zh-Hant.txt")),
];

/// Windows の言語名 (例 "pt-PT") から対応言語を選ぶ。
pub fn pick(tag: &str) -> &'static str {
    let tag = tag.to_ascii_lowercase();
    let mut parts = tag.split('-');
    match parts.next().unwrap_or("") {
        "es" => match parts.next() {
            None | Some("es") => "es",
            _ => "es-419",
        },
        "pt" => "pt-BR",
        "zh" if parts.any(|p| matches!(p, "hant" | "tw" | "hk" | "mo")) => "zh-Hant",
        "zh" => "zh-Hans",
        l => LANGS.iter().find(|(code, _)| *code == l).map_or("en", |(code, _)| code),
    }
}

pub fn lookup(lang: &str, key: &str) -> Option<&'static str> {
    let text = LANGS.iter().find(|(code, _)| *code == lang)?.1;
    text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| v)
}

static CURRENT: OnceLock<&'static str> = OnceLock::new();

pub fn init(tag: &str) {
    let _ = CURRENT.set(pick(tag));
}

pub fn current() -> &'static str {
    CURRENT.get().copied().unwrap_or("en")
}

pub fn tr(t: Text) -> &'static str {
    match t {
        Text::Key(k) => lookup(current(), k).unwrap_or(k),
        Text::JaEn(ja, _) if current() == "ja" => ja,
        Text::JaEn(_, en) => en,
    }
}

/// その言語の文字がそろっている Windows 標準のフォント
pub fn font() -> &'static str {
    match current() {
        "ja" => "Yu Gothic UI",
        "ko" => "Malgun Gothic",
        "zh-Hans" => "Microsoft YaHei UI",
        "zh-Hant" => "Microsoft JhengHei UI",
        _ => "Segoe UI",
    }
}
