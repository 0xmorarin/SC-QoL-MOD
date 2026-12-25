//! 画面の表示だけを変える機能。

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
        Site { name: "fog_visibility", new: Bytes("b2 01"), fix: &[] },
    ],
    effect: None,
};

pub static MAP: Item = Item {
    id: "map",
    title: Text::Key("map"),
    options: &[],
    sites: &[
        Site { name: "landmark_gate", new: Bytes(NOP6), fix: &[] },
        // アイコン種別を常に 0x13 (発見済み) にする: CMOVNE EDI,EAX -> MOV EDI,EAX; NOP
        Site { name: "landmark_icon", new: Bytes("89 c7 90"), fix: &[] },
        Site { name: "gather_spots", new: Bytes(NOP6), fix: &[] },
        Site { name: "critter_spots", new: Bytes("0f 1f 00"), fix: &[] },
    ],
    effect: None,
};
