//! 画面の表示だけを変える機能。対象: cl185837 で、どのパターンも1か所だけに一致することを確認済み。

use crate::engine::{New::Bytes, Site};
use crate::lang::Text;
use crate::Item;

pub const NOP6: &str = "66 0f 1f 44 00 00";

pub static FOG: Item = Item {
    id: "fog",
    title: Text::Key("fog"),
    options: &[],
    sites: &[
        // 霧画像の SetVisibility(HitTestInvisible=3) を Collapsed=1 にする (霧のない場所でゲーム自身が使う値)
        Site {
            name: "fog_visibility",
            pat: "48 85 c0 0f 84 ?? ?? ?? ?? 48 8b 8e ?? ?? ?? ?? 48 89 f2 45 31 c0 e8 ?? ?? ?? ?? 48 89 86 ?? ?? ?? ?? 48 8b 8e ?? ?? ?? ?? 4c 8b 01 48 89 c2 41 ff 90 ?? ?? ?? ?? 48 8b 8e ?? ?? ?? ?? 48 8b 01 b2 03 ff 90 ?? ?? ?? ?? 48 8b 86 ?? ?? ?? ??",
            off: 64,
            old: "b2 03",
            new: Bytes("b2 01"),
            fix: &[],
        },
    ],
    effect: None,
};

pub static MAP: Item = Item {
    id: "map",
    title: Text::Key("map"),
    options: &[],
    sites: &[
        Site {
            name: "landmark_gate",
            pat: "48 83 38 00 0f 84 ?? ?? ?? ?? 48 8b 18 80 bb ?? ?? ?? ?? 00 0f 84 ?? ?? ?? ?? 80 bb ?? ?? ?? ?? 00 0f 84 ?? ?? ?? ?? 80 bb ?? ?? ?? ?? 00 8b bc 24 ?? ?? ?? ??",
            off: 33,
            old: "0f 84 ?? ?? ?? ??",
            new: Bytes(NOP6),
            fix: &[],
        },
        // アイコン種別を常に 0x13 (発見済み) にする: CMOVNE EDI,EAX -> MOV EDI,EAX; NOP
        Site {
            name: "landmark_icon",
            pat: "41 80 f5 15 80 bb ?? ?? ?? ?? 00 41 0f b6 fd b8 13 00 00 00 0f 45 f8 40 84 ed 0f 45 f8 4c 8b 6c 24 60 48 8d ac 24 ?? ?? ?? ?? 48 8d b4 24 ?? ?? ?? ?? 48 89 f1 e8 ?? ?? ?? ??",
            off: 26,
            old: "0f 45 f8",
            new: Bytes("89 c7 90"),
            fix: &[],
        },
        Site {
            name: "gather_spots",
            pat: "48 8d 8c 24 ?? ?? ?? ?? 44 89 e2 e8 ?? ?? ?? ?? 80 78 60 00 0f 84 ?? ?? ?? ?? 66 0f 1f 84 00 00 00 00 00 81 e5 ff 03 00 00 48 6b c5 38 83 7c 06 2c 01 bb 00 00 00 00 80 d3 11 41 81 e7 ff 03 00 00",
            off: 20,
            old: "0f 84 ?? ?? ?? ??",
            new: Bytes(NOP6),
            fix: &[],
        },
        Site {
            name: "critter_spots",
            pat: "41 81 e4 ff 03 00 00 41 83 7c 3e 08 01 48 8b 84 24 ?? ?? ?? ?? b9 00 00 00 00 80 d1 11 41 80 7c 3e 0c 00 48 8b 94 24 ?? ?? ?? ?? 48 8b 00 8b 7c 90 fc 0f b6 e9 b8 00 00 00 00 0f 44 e8 4c 8d b4 24 ?? ?? ?? ?? 4c 89 f1 e8 ?? ?? ?? ??",
            off: 58,
            old: "0f 44 e8",
            new: Bytes("0f 1f 00"),
            fix: &[],
        },
    ],
    effect: None,
};
