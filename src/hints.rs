//! 採取ヒントを種類ごとに表示する。
//!
//! ゲームは、サーバーから届いた「ヒントを出すか」の値を見て、画面上の目印を作る。
//! 追加コードはその値を読む所に入り、選んだ種類で採取できる物なら「出す」に読み替える。
//! 変えるのは目印を作る関数への引数だけで、受信したデータ自体は書き換えない。

use crate::engine::{Cave, Fix, Label, New, Site};
pub use crate::hint_table::ENTRIES;

/// 採取可否ではなく、残り回数で判定する
pub const CNT: u32 = 1 << 24;
/// タグではなく、アイテムIDで判定する
pub const IDM: u32 = 1 << 25;

pub const TYPES: usize = 49;
/// 分類ごとの種類番号の範囲。最後の種類 (クエスト用) は単独で並べる
pub const GROUPS: [std::ops::Range<usize>; 7] = [0..6, 6..16, 16..20, 20..23, 23..27, 27..37, 37..48];

std::arch::global_asm!(
    r#"
    .text
    .balign 16
hint_cave_start:

# 目印の同期。rbx = 採取データ, rsi = アクター, rax = エンティティ, r14 = 目印の管理
hint_sync:
    mov  r10, rbx
    cmp  qword ptr [rsi + 0x178], 0
    jne  1f
    # 初期化中はまだ種類が分からない。種類が決まった直後 (hint_init) にやり直すため控える
    mov  [rip + hint_actor], rsi
    mov  [rip + hint_data], rbx
    mov  [rip + hint_mgr], r14
    mov  ecx, [rax + 4]
    mov  [rip + hint_id], ecx
1:  call hint_flag
    jmp  [rip + hint_sync_back]

# アクターの初期化で種類の定義が決まった所。rax = 定義, rsi = アクター
hint_init:
    mov  [rsi + 0x178], rax
    push rax
    sub  rsp, 0x28
    cmp  [rip + hint_actor], rsi
    jne  2f
    mov  qword ptr [rip + hint_actor], 0
    test rax, rax
    jz   2f
    mov  r10, [rip + hint_data]
    call hint_flag
    mov  rcx, [rip + hint_mgr]
    mov  rdx, [rsi + 0xa0]
    mov  r8d, [rip + hint_id]
    call [rip + hint_marker]
2:  add  rsp, 0x28
    pop  rax
    jmp  [rip + hint_init_back]

# r10 = 採取データ, rsi = アクター -> r9d = 表示するか。rax と非揮発レジスタは保つ
    .globl hint_flag
hint_flag:
    movzx r9d, byte ptr [r10 + 0x34]
    and  r9d, 1
    cmp  byte ptr [rip + hint_all], 0
    je   1f
    cmp  byte ptr [r10 + 8], 0
    jne  8f
1:  mov  r8, [rsi + 0x178]
    test r8, r8
    jz   9f
    push rax
    push rdi
    mov  rdi, [r8 + 0x48]
    mov  r11, [rip + hint_table]
2:  mov  ecx, [r11]
    add  r11, 4
    test ecx, ecx
    jz   7f
    movzx edx, cx
    test ecx, 0x2000000
    jz   3f
    cmp  edx, [r8]
    jne  2b
    jmp  5f
3:  movsxd rax, dword ptr [r8 + 0x50]
4:  sub  rax, 1
    js   2b
    cmp  edx, [rdi + rax*4]
    jne  4b
5:  test ecx, 0x1000000
    jz   6f
    cmp  dword ptr [r10 + 0x2c], 0
    jle  2b
    mov  r9d, 1
    jmp  7f
6:  cmp  byte ptr [r10 + 8], 0
    je   2b
    mov  r9d, 1
7:  pop  rdi
    pop  rax
    ret
8:  mov  r9d, 1
9:  ret

    .balign 8
hint_sync_back: .quad 0
hint_init_back: .quad 0
hint_marker:    .quad 0
hint_actor:     .quad 0
hint_data:      .quad 0
hint_mgr:       .quad 0
hint_id:        .quad 0
hint_all:       .quad 0
hint_table:     .quad 0
hint_table_a:   .space 512
hint_table_b:   .space 512
hint_cave_end:
"#
);

extern "C" {
    fn hint_cave_start();
    fn hint_cave_end();
    fn hint_sync();
    fn hint_init();
    fn hint_sync_back();
    fn hint_init_back();
    fn hint_marker();
    pub fn hint_all();
    pub fn hint_table();
    pub fn hint_table_a();
    pub fn hint_table_b();
}

pub const CAVE: Cave = Cave { start: hint_cave_start, end: hint_cave_end };

pub static SITES: &[Site] = &[
    Site {
        name: "hint_sync",
        pat: "48 8b 96 a0 00 00 00 48 89 c1 e8 ?? ?? ?? ?? 48 85 c0 74 ?? 44 0f b6 4b 34 44 8b 40 04 48 8b 96 a0 00 00 00 4c 89 f1 e8 ?? ?? ?? ?? 48 8b 86 78 01 00 00",
        off: 20,
        old: "44 0f b6 4b 34",
        new: New::Hook(hint_sync),
        fix: &[Fix::Back(hint_sync_back), Fix::Call(hint_marker, 39)],
    },
    Site {
        name: "hint_init",
        pat: "48 89 86 78 01 00 00 48 85 c0 0f 84 ?? ?? ?? ?? 80 b8 60 17 00 00 00 0f 84 ?? ?? ?? ?? 48 83 b8 c8 16 00 00 00",
        off: 0,
        old: "48 89 86 78 01 00 00",
        new: New::Hook(hint_init),
        fix: &[Fix::Back(hint_init_back)],
    },
];

/// 選んだ種類 (ビット = 種類番号) の判定表。末尾は 0
pub fn table(mask: u64) -> Vec<u8> {
    let picked = ENTRIES.iter().filter(|e| mask >> e.0 & 1 != 0);
    let words = picked.map(|&(_, value, flags)| value as u32 | flags).chain([0]);
    words.flat_map(u32::to_le_bytes).collect()
}

/// 書き込み先の表。読み取り中の表を書き換えないよう、2つを交互に使う
pub fn table_slot(second: bool) -> Label {
    if second { hint_table_b } else { hint_table_a }
}
