//! exe のコードを命令ごとの特徴に直す。アドレスやスタックの位置など、ビルドのたびに変わる値は特徴に含めない。

use iced_x86::{Code, ConstantOffsets, Decoder, DecoderOptions, FlowControl, Instruction, OpKind, Register};

pub struct Image {
    pub exe: Vec<u8>,
    text: std::ops::Range<usize>,
    pub text_rva: usize,
    /// 例外情報の表にある関数 (.text 先頭からの範囲)。開始順
    pub fns: Vec<(u32, u32)>,
    /// PE の作成時刻 (版の見分けに使う)
    pub stamp: u32,
}

impl Image {
    pub fn new(exe: Vec<u8>) -> Option<Self> {
        let u32_at = |o: usize| Some(u32::from_le_bytes(exe.get(o..o + 4)?.try_into().unwrap()) as usize);
        let pe = u32_at(0x3c)?;
        if exe.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let first = pe + 24 + (u32_at(pe + 20)? & 0xffff);
        let count = u32_at(pe + 4)? >> 16;
        let mut sections = vec![];
        for s in (0..count).map(|i| first + 40 * i) {
            let (size, rva, raw_size, raw) = (u32_at(s + 8)?, u32_at(s + 12)?, u32_at(s + 16)?, u32_at(s + 20)?);
            sections.push((exe.get(s..s + 8)?.to_vec(), rva, raw..raw + size.min(raw_size)));
        }
        let (_, text_rva, text) = sections.iter().find(|s| s.0 == b".text\0\0\0")?.clone();
        exe.get(text.clone())?;
        let (rva, size) = (u32_at(pe + 24 + 112 + 24)?, u32_at(pe + 24 + 112 + 28)?);
        let (_, v, r) = sections.iter().find(|s| (s.1..s.1 + s.2.len()).contains(&rva))?;
        let table = exe.get(r.start + rva - v..)?.get(..size)?;
        let word = |b: &[u8]| (u32::from_le_bytes(b.try_into().unwrap()) as usize).wrapping_sub(text_rva) as u32;
        let mut fns: Vec<_> = table.chunks_exact(12).map(|e| (word(&e[..4]), word(&e[4..8]))).collect();
        fns.retain(|f| f.0 < f.1 && f.1 as usize <= text.len());
        fns.sort_unstable();
        let stamp = u32_at(pe + 8)? as u32;
        Some(Self { text, text_rva, fns, stamp, exe })
    }

    pub fn text(&self) -> &[u8] {
        &self.exe[self.text.clone()]
    }

    /// 関数の開始から次の関数の開始まで。表にない短い関数も含む
    pub fn chunk(&self, i: usize) -> (u32, u32) {
        (self.fns[i].0, self.fns.get(i + 1).map_or(self.text.len() as u32, |f| f.0))
    }

    /// 位置を含む区間の番号
    pub fn chunk_of(&self, off: usize) -> Option<usize> {
        self.fns.partition_point(|f| f.0 as usize <= off).checked_sub(1)
    }

    pub fn decode(&self, i: usize) -> Vec<Ins> {
        let (a, b) = self.chunk(i);
        decode(&self.text()[a as usize..b as usize], a)
    }
}

/// 命令1つの特徴
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Token {
    /// 命令の種類、レジスター、即値
    pub strong: u32,
    /// 命令の種類だけ
    pub weak: u16,
    /// 構造体の中の位置 (メモリの参照がスタックや固定アドレスなら 0)
    pub disp: u32,
    /// 関数の表の中の位置 (間接呼び出し) なら true
    pub indirect: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Ins {
    pub at: u32,
    pub len: u8,
    pub t: Token,
}

fn hash(parts: &[u64]) -> u32 {
    let h = parts.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, p| (h ^ p).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29));
    (h ^ h >> 32) as u32
}

fn is_stack(r: Register, frame: bool) -> bool {
    r == Register::RSP || frame && r == Register::RBP
}

/// rsp を増減する命令の即値は、スタックの大きさなので変わりやすい
fn frame_size(i: &Instruction) -> bool {
    i.op_count() > 0 && i.op0_kind() == OpKind::Register && i.op0_register() == Register::RSP
}

fn token(i: &Instruction, frame: bool) -> Token {
    let mut p = vec![i.code() as u64, i.has_lock_prefix() as u64];
    let mut disp = 0;
    for n in 0..i.op_count() {
        match i.op_kind(n) {
            OpKind::Register => p.push(1 << 32 | i.op_register(n) as u64),
            OpKind::Memory => {
                p.push(2 << 32 | (i.memory_base() as u64) << 16 | (i.memory_index() as u64) << 4 | i.memory_index_scale() as u64);
                p.push(i.segment_prefix() as u64);
                if !i.is_ip_rel_memory_operand() && !is_stack(i.memory_base(), frame) {
                    disp = i.memory_displacement32();
                }
            }
            OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64 => {}
            _ if frame_size(i) => {}
            _ => p.push(i.immediate(n)),
        }
    }
    let indirect = matches!(i.flow_control(), FlowControl::IndirectCall | FlowControl::IndirectBranch);
    Token { strong: hash(&p), weak: i.code() as u16, disp, indirect }
}

fn uses_frame(i: &Instruction) -> bool {
    (i.code() == Code::Lea_r64_m && i.op0_register() == Register::RBP && i.memory_base() == Register::RSP)
        || (matches!(i.code(), Code::Mov_r64_rm64 | Code::Mov_rm64_r64) && i.op0_register() == Register::RBP
            && i.op1_kind() == OpKind::Register && i.op1_register() == Register::RSP)
}

fn is_filler(i: &Instruction) -> bool {
    use iced_x86::Mnemonic::*;
    matches!(i.mnemonic(), Int3 | Nop | INVALID)
}

/// 区間を順に読む。詰め物 (int3, nop) は除く
pub fn decode(code: &[u8], at: u32) -> Vec<Ins> {
    let mut d = Decoder::with_ip(64, code, at as u64, DecoderOptions::NONE);
    let mut raw = Vec::with_capacity(code.len() / 4);
    let mut i = Instruction::default();
    while d.can_decode() {
        d.decode_out(&mut i);
        if !is_filler(&i) {
            raw.push(i);
        }
    }
    let frame = raw.iter().take(40).any(uses_frame);
    raw.iter().map(|i| Ins { at: i.ip() as u32, len: i.len() as u8, t: token(i, frame) }).collect()
}

/// 命令1つをパターンにする。`keep` なら構造体や関数の表の中の位置も固定する
pub fn mask(code: &[u8], keep: bool) -> Vec<Option<u8>> {
    let mut d = Decoder::with_ip(64, code, 0, DecoderOptions::NONE);
    let i = d.decode();
    let c: ConstantOffsets = d.get_constant_offsets(&i);
    let mut out: Vec<_> = code[..i.len()].iter().copied().map(Some).collect();
    let mut hide = |at: usize, n: usize| out[at..at + n].fill(None);
    if c.has_displacement() && (!keep || i.is_ip_rel_memory_operand()) {
        hide(c.displacement_offset(), c.displacement_size());
    }
    let branch = matches!(i.op0_kind(), OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64);
    if c.has_immediate() && (branch || frame_size(&i)) {
        hide(c.immediate_offset(), c.immediate_size());
    }
    out
}

/// 位置の値が書かれているバイトの範囲
pub fn disp_bytes(code: &[u8]) -> Option<std::ops::Range<usize>> {
    let mut d = Decoder::with_ip(64, code, 0, DecoderOptions::NONE);
    let i = d.decode();
    let c = d.get_constant_offsets(&i);
    c.has_displacement().then(|| c.displacement_offset()..c.displacement_offset() + c.displacement_size())
}
