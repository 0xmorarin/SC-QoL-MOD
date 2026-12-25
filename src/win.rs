//! Windows 側の処理: 起動、メモリの読み書き、ホットキーとメニュー。

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Diagnostics::Debug::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::engine::{locate, Cave, Found, Label, Site};
use crate::lang::{self, tr, Text};
use crate::code::Image;
use crate::data::{Data, Hint};
use crate::table::Table;
use crate::{hintdb, hints, App, Item, Row};

const GAME_EXE: &str = "SpiritCrossingClient-Win64-Shipping.exe";
const STEAM_URL: &str = "steam://rungameid/2321960";
const WAIT_GAME: Duration = Duration::from_secs(300);
/// キーの状態で動きが変わる項目が ON の間だけ、この間隔で確認する
const KEY_POLL_MS: u32 = 8;
/// 模擬環境での確認用。Steam の起動と前面ウィンドウの確認を省く
const TESTING: bool = cfg!(feature = "wine-test");

#[link(name = "ntdll")]
extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn from_w(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
}

// ---- ゲームのプロセス ----

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn snapshot(flags: u32, pid: u32) -> Option<Handle> {
    let h = unsafe { CreateToolhelp32Snapshot(flags, pid) };
    (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
}

fn find_game() -> Option<u32> {
    let snap = snapshot(TH32CS_SNAPPROCESS, 0)?;
    unsafe {
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap.0, &mut e);
        while ok != 0 {
            if from_w(&e.szExeFile).eq_ignore_ascii_case(GAME_EXE) {
                return Some(e.th32ProcessID);
            }
            ok = Process32NextW(snap.0, &mut e);
        }
    }
    None
}

fn module_base(pid: u32) -> Option<u64> {
    let snap = snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid)?;
    unsafe {
        let mut e: MODULEENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<MODULEENTRY32W>() as u32;
        let mut ok = Module32FirstW(snap.0, &mut e);
        while ok != 0 {
            if from_w(&e.szModule).eq_ignore_ascii_case(GAME_EXE) {
                return Some(e.modBaseAddr as u64);
            }
            ok = Module32NextW(snap.0, &mut e);
        }
    }
    None
}

#[repr(align(16))]
struct AlignedContext(CONTEXT);

struct Game {
    pid: u32,
    h: HANDLE,
    text: u64,
    /// exe の作成時刻 (版の見分けに使う)
    stamp: u32,
}

type Res<T> = Result<T, String>;

fn os_err(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

impl Game {
    fn read(&self, a: u64, b: &mut [u8]) -> Res<()> {
        let mut n = 0;
        let ok = unsafe { ReadProcessMemory(self.h, a as _, b.as_mut_ptr() as _, b.len(), &mut n) };
        if ok == 0 || n != b.len() { Err(os_err("read")) } else { Ok(()) }
    }

    /// 書き込める領域 (追加コード) への書き込み
    fn write(&self, a: u64, b: &[u8]) -> Res<()> {
        let mut n = 0;
        let ok = unsafe { WriteProcessMemory(self.h, a as _, b.as_ptr() as _, b.len(), &mut n) };
        if ok == 0 || n != b.len() { Err(os_err("write")) } else { Ok(()) }
    }

    fn write_code(&self, a: u64, b: &[u8]) -> Res<()> {
        let (mut old, mut tmp) = (0, 0);
        unsafe {
            if VirtualProtectEx(self.h, a as _, b.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
                return Err(os_err("protect"));
            }
            let r = self.write(a, b);
            VirtualProtectEx(self.h, a as _, b.len(), old, &mut tmp);
            FlushInstructionCache(self.h, a as _, b.len());
            r
        }
    }

    /// ゲームの exe。メモリの中のコードは書き換え済みのことがあるので、照合にはファイルを使う
    fn image(&self) -> Option<Image> {
        let (mut buf, mut n) = ([0u16; 1024], 1024);
        unsafe { QueryFullProcessImageNameW(self.h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) };
        let img = Image::new(std::fs::read(from_w(&buf)).ok()?)?;
        (img.stamp == self.stamp).then_some(img)
    }

    fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.h, 0) == WAIT_TIMEOUT }
    }

    /// 起動中のゲームのコード領域をコピーする。
    fn read_text(&mut self, base: u64) -> Res<Vec<u8>> {
        let mut hd = vec![0; 0x1000];
        self.read(base, &mut hd)?;
        let u32_at = |o: usize| u32::from_le_bytes(hd[o..o + 4].try_into().unwrap()) as usize;
        let u16_at = |o: usize| u16::from_le_bytes(hd[o..o + 2].try_into().unwrap()) as usize;
        let pe = u32_at(0x3c);
        if pe > 0xc00 || &hd[pe..pe + 4] != b"PE\0\0" {
            return Err("bad PE header".into());
        }
        self.stamp = u32_at(pe + 8) as u32;
        let first = pe + 24 + u16_at(pe + 20);
        let sections = (0..u16_at(pe + 6)).map(|i| first + i * 40).take_while(|s| s + 40 <= hd.len());
        let s = sections.into_iter().find(|&s| &hd[s..s + 6] == b".text\0").ok_or("no .text")?;
        self.text = base + u32_at(s + 12) as u64;
        let mut text = vec![0; u32_at(s + 8)];
        let step = text.len().div_ceil(4);
        let this = &*self as *const Game as usize;
        std::thread::scope(|sc| {
            let jobs: Vec<_> = text.chunks_mut(step).enumerate().map(|(i, part)| {
                // SAFETY: スレッドはこの関数の中で終わり、読むだけ
                sc.spawn(move || unsafe { &*(this as *const Game) }.read(unsafe { &*(this as *const Game) }.text + (i * step) as u64, part))
            }).collect();
            jobs.into_iter().try_for_each(|j| j.join().unwrap())
        })?;
        Ok(text)
    }

    /// どれかのスレッドが範囲の途中 (先頭を除く) を実行中か
    fn running_inside(&self, ranges: &[(u64, usize)]) -> bool {
        let Some(snap) = snapshot(TH32CS_SNAPTHREAD, 0) else { return false };
        unsafe {
            let mut e: THREADENTRY32 = std::mem::zeroed();
            e.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut ok = Thread32First(snap.0, &mut e);
            while ok != 0 {
                if e.th32OwnerProcessID == self.pid {
                    let t = Handle(OpenThread(THREAD_GET_CONTEXT, 0, e.th32ThreadID));
                    let mut c: AlignedContext = std::mem::zeroed();
                    c.0.ContextFlags = CONTEXT_CONTROL_AMD64;
                    if !t.0.is_null() && GetThreadContext(t.0, &mut c.0) != 0
                        && ranges.iter().any(|&(a, n)| c.0.Rip > a && c.0.Rip < a + n as u64)
                    {
                        return true;
                    }
                }
                ok = Thread32Next(snap.0, &mut e);
            }
        }
        false
    }

    /// 命令を書き換える。途中の状態を実行させないよう、ゲームを一瞬止めてまとめて書く。
    /// 1か所でも想定と違えば何も変えない。
    fn patch(&self, list: &[(u64, &[u8], Vec<u8>)]) -> Res<()> {
        let ranges: Vec<_> = list.iter().map(|(a, from, _)| (*a, from.len())).collect();
        for _ in 0..50 {
            unsafe { NtSuspendProcess(self.h) };
            let busy = self.running_inside(&ranges);
            let r = if busy { Ok(()) } else { self.patch_stopped(list) };
            unsafe { NtResumeProcess(self.h) };
            if !busy {
                return r;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Err("code is busy".into())
    }

    fn patch_stopped(&self, list: &[(u64, &[u8], Vec<u8>)]) -> Res<()> {
        for (a, from, _) in list {
            let mut cur = vec![0; from.len()];
            self.read(*a, &mut cur)?;
            if cur != *from {
                return Err(format!("{a:x}: unexpected code"));
            }
        }
        for (i, (a, _, to)) in list.iter().enumerate() {
            if let Err(e) = self.write_code(*a, to) {
                for (a, from, _) in &list[..=i] {
                    let _ = self.write_code(*a, from);
                }
                return Err(e);
            }
        }
        Ok(())
    }

    /// 5バイトの jmp が届く範囲にメモリを確保する。
    fn alloc_near(&self, size: usize) -> Res<u64> {
        const GRAN: u64 = 0x10000;
        let mut a = self.text & !(GRAN - 1);
        let low = self.text.saturating_sub(0x6000_0000);
        while a > low.max(GRAN) {
            let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            if unsafe { VirtualQueryEx(self.h, a as _, &mut m, size_of_val(&m)) } == 0 {
                break;
            }
            if m.State == MEM_FREE && a + size as u64 <= m.BaseAddress as u64 + m.RegionSize as u64 {
                let p = unsafe { VirtualAllocEx(self.h, a as _, size, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
                if !p.is_null() {
                    return Ok(p as u64);
                }
            }
            a = if m.State == MEM_FREE { a } else { m.AllocationBase as u64 }.saturating_sub(GRAN) & !(GRAN - 1);
        }
        Err("no free memory near the game code".into())
    }
}

// ---- 機能の切り替え ----

struct Slot {
    item: &'static Item,
    found: Option<Vec<Found>>,
    /// 適用中の値 (0 = OFF)
    on: u8,
    keys: u32,
    want: u8,
}

/// 全種類を選ぶと、分類のない物も含めてすべて表示する
const ALL_TYPES: u64 = (1 << hints::TYPES) - 1;

struct Hints {
    found: Option<Vec<Found>>,
    on: bool,
    mask: u64,
    second_table: bool,
    /// 種類ごとの番号
    entries: Vec<Hint>,
}

struct State {
    app: App,
    table: Table,
    game: Game,
    slots: Vec<Slot>,
    hints: Hints,
    /// 追加コードの置き場所: (start の位置, ゲーム側のアドレス)
    caves: Vec<(usize, u64)>,
    failed: Option<Text>,
    dir: PathBuf,
    log: String,
    // メニュー
    hwnd: HWND,
    visible: bool,
    hotkey: bool,
    path: Vec<usize>,
    sel: usize,
    scale: f64,
    width: i32,
    badge: i32,
    font: HFONT,
    small: HFONT,
}

fn all_items(rows: &[Row], out: &mut Vec<&'static Item>) {
    for r in rows {
        match r {
            Row::Item(i) => out.push(i),
            Row::Page(_, rows) => all_items(rows, out),
            _ => {}
        }
    }
}

impl State {
    fn logf(&mut self, s: impl AsRef<str>) {
        let _ = writeln!(self.log, "{}\r", s.as_ref());
        let _ = std::fs::write(self.dir.join("log.txt"), &self.log);
    }

    fn cave_addr(&self, cave: &Cave, at: Label) -> Option<u64> {
        let start = cave.start as usize;
        let base = self.caves.iter().find(|c| c.0 == start)?.1;
        Some(base + (at as usize - start) as u64)
    }

    /// 追加コードをゲームのメモリに置く (最初に使うときに1回だけ)。
    fn install(&mut self, cave: &'static Cave) -> Res<()> {
        let start = cave.start as usize;
        if self.caves.iter().any(|c| c.0 == start) {
            return Ok(());
        }
        let mut code = cave.bytes().to_vec();
        let founds = self.slots.iter().filter_map(|s| s.found.as_ref()).chain(self.hints.found.as_ref());
        for (cell, off) in founds.flatten().flat_map(|f| &f.fix) {
            let at = (*cell as usize).wrapping_sub(start);
            if at < code.len() {
                code[at..at + 8].copy_from_slice(&(self.game.text + *off as u64).to_le_bytes());
            }
        }
        let base = self.game.alloc_near(code.len())?;
        self.game.write(base, &code)?;
        self.caves.push((start, base));
        self.logf(format!("cave {base:x} ({} bytes)", code.len()));
        Ok(())
    }

    fn write_cells(&self, cave: &Cave, cells: &[(Label, Vec<u8>)]) -> Res<()> {
        cells.iter().try_for_each(|(l, v)| self.game.write(self.cave_addr(cave, *l).ok_or("no cave")?, v))
    }

    fn switch(&self, found: &[Found], cave: Option<&Cave>, on: bool) -> Res<()> {
        let list: Vec<_> = found.iter().filter(|f| !f.old.is_empty()).map(|f| {
            let new = f.patch(self.game.text, |l| self.cave_addr(cave.unwrap(), l).unwrap());
            (self.game.text + f.off as u64, f.old.clone(), new)
        }).collect();
        let list: Vec<_> = list.iter().map(|(a, old, new)| {
            if on { (*a, &old[..], new.clone()) } else { (*a, &new[..], old.clone()) }
        }).collect();
        self.game.patch(&list)
    }

    fn apply(&mut self, i: usize, value: u8, keys: u32) {
        let s = &self.slots[i];
        if s.found.is_none() || (s.on == value && s.keys == keys) {
            return;
        }
        let (item, was) = (s.item, s.on);
        let effect = item.effect.as_ref();
        let r = (|| {
            if value != 0 {
                if let Some(e) = effect {
                    self.install(e.cave)?;
                    self.write_cells(e.cave, &(e.cells)(value, keys))?;
                }
            }
            if (value != 0) != (was != 0) {
                let found = self.slots[i].found.as_ref().unwrap();
                self.switch(found, effect.map(|e| e.cave), value != 0)?;
            }
            if let (0, Some(e)) = (value, effect) {
                // 他の項目も読む枠があるので、既定値に戻しておく
                self.write_cells(e.cave, &(e.cells)(0, 0))?;
            }
            Ok(())
        })();
        match r {
            Ok(()) => {
                self.slots[i].on = value;
                self.slots[i].keys = keys;
                if value != was {
                    self.logf(format!("{}: {value}", item.id));
                }
            }
            Err::<_, String>(e) => {
                self.failed = Some(item.title);
                self.logf(format!("{}: {e}", item.id));
            }
        }
    }

    fn apply_hints(&mut self) {
        if self.hints.found.is_none() {
            return;
        }
        let on = self.hints.mask != 0;
        HINTS_USED.store(on, Relaxed);
        let r = (|| {
            if on {
                self.install(&hints::CAVE)?;
                self.hints.second_table ^= true;
                let table = hints::table_slot(self.hints.second_table);
                let ptr = self.cave_addr(&hints::CAVE, table).unwrap();
                self.write_cells(&hints::CAVE, &[
                    (table, hints::table(&self.hints.entries, self.hints.mask)),
                    (hints::hint_table, ptr.to_le_bytes().to_vec()),
                    (hints::hint_all, vec![(self.hints.mask == ALL_TYPES) as u8]),
                ])?;
            }
            if on != self.hints.on {
                self.switch(self.hints.found.as_ref().unwrap(), Some(&hints::CAVE), on)?;
                self.hints.on = on;
            }
            Ok(())
        })();
        match r {
            Ok(()) => self.logf(format!("hints: {:x}", self.hints.mask)),
            Err::<_, String>(e) => {
                self.failed = Some(Text::Key("hints"));
                self.logf(format!("hints: {e}"));
            }
        }
    }

    /// ゲームの中で見つかった、新しいヒントの番号を使う
    fn new_hints(&mut self, new: hintdb::Hints) {
        self.hints.entries = self.table.set_hints(&new);
        self.logf(format!("hint data: {:?}, missing {:?}", new.size, new.missing));
        save_table(&self.dir, &self.table);
        if self.hints.on {
            self.apply_hints();
        }
    }

    // ---- 設定 ----

    fn load(&mut self) {
        let Ok(s) = std::fs::read_to_string(self.dir.join("config.txt")) else { return };
        let c: BTreeMap<_, _> = s.lines().filter_map(|l| l.split_once('=')).collect();
        for s in &mut self.slots {
            let v = c.get(s.item.id).and_then(|v| v.parse().ok()).unwrap_or(0);
            s.want = if v as usize <= s.item.options.len().max(1) { v } else { 0 };
        }
        let mask = c.get("hints").and_then(|v| u64::from_str_radix(v, 16).ok()).unwrap_or(0);
        self.hints.mask = if c.get("hints_all") == Some(&"1") { ALL_TYPES } else { mask & ALL_TYPES };
    }

    fn save(&self) {
        let mut s = String::new();
        for x in &self.slots {
            let _ = writeln!(s, "{}={}", x.item.id, x.want);
        }
        let _ = writeln!(s, "hints={:x}", self.hints.mask);
        let _ = std::fs::write(self.dir.join("config.txt"), s);
    }

    // ---- メニュー ----

    fn page(&self) -> (Option<Text>, &[Row]) {
        let (mut title, mut rows) = (None, &self.app.menu[..]);
        for &i in &self.path {
            if let Row::Page(t, r) | Row::HintGroup(t, r, _) = &rows[i] {
                (title, rows) = (Some(*t), r);
            }
        }
        (title, rows)
    }

    /// 一番下の説明
    fn note(&self) -> &'static str {
        if self.page().1.iter().any(|r| matches!(r, Row::HintGroup(..))) {
            tr(Text::Key("note_group"))
        } else if self.path.is_empty() {
            tr(Text::Key("note_map"))
        } else {
            ""
        }
    }

    fn slot(&self, item: &Item) -> usize {
        self.slots.iter().position(|s| std::ptr::eq(s.item, item)).unwrap()
    }

    /// 行の文言と、右側に出す状態 (文言, ON か)。状態が None なら灰色の「未対応」
    fn describe(&self, r: &Row) -> (&'static str, Option<(Cow<'static, str>, bool)>) {
        let hint = |m: u64| self.hints.found.as_ref().map(|_| match (self.hints.mask & m).count_ones() {
            0 => ("OFF".into(), false),
            n if n == m.count_ones() => ("ON".into(), true),
            n => (format!("{n} / {}", m.count_ones()).into(), true),
        });
        match r {
            Row::Item(item) => {
                let s = &self.slots[self.slot(item)];
                let label = match s.on {
                    0 => "OFF",
                    v => item.options.get(v as usize - 1).map_or("ON", |t| tr(*t)),
                };
                (tr(item.title), s.found.as_ref().map(|_| (label.into(), s.on != 0)))
            }
            Row::Page(t, rows) => {
                let on = rows.iter().any(|r| self.describe(r).1.is_some_and(|s| s.1));
                (tr(*t), Some((">".into(), on)))
            }
            Row::HintAll => (tr(Text::Key("hints_all")), hint(ALL_TYPES)),
            Row::HintGroup(t, _, m) => (tr(*t), hint(*m)),
            Row::HintType(t) => (hint_name(*t), hint(1 << t)),
        }
    }

    fn activate(&mut self) {
        enum Act { Item(&'static Item), Open, Mask(u64) }
        let act = match &self.page().1[self.sel] {
            Row::Item(i) => Act::Item(i),
            Row::Page(..) => Act::Open,
            Row::HintAll => Act::Mask(ALL_TYPES),
            Row::HintGroup(_, _, m) => Act::Mask(*m),
            Row::HintType(t) => Act::Mask(1 << t),
        };
        self.failed = None;
        match act {
            Act::Item(item) => {
                let i = self.slot(item);
                let n = item.options.len().max(1) as u8 + 1;
                let keys = self.slots[i].keys;
                self.apply(i, (self.slots[i].on + 1) % n, keys);
                if self.slots[i].found.is_some() {
                    self.slots[i].want = self.slots[i].on;
                    self.save();
                }
            }
            Act::Open => return self.open(),
            Act::Mask(_) if self.hints.found.is_none() => {}
            Act::Mask(m) => {
                if self.hints.mask & m == m { self.hints.mask &= !m } else { self.hints.mask |= m }
                self.apply_hints();
                self.save();
            }
        }
        self.redraw();
    }

    /// 中の一覧を開く (ヒントのグループは → キーだけで開き、Enter ではまとめて切り替える)
    fn open(&mut self) {
        if let Row::Page(..) | Row::HintGroup(..) = self.page().1[self.sel] {
            self.path.push(self.sel);
            self.sel = 0;
            self.layout();
            self.redraw();
        }
    }

    fn back(&mut self) {
        match self.path.pop() {
            Some(i) => {
                self.sel = i;
                self.layout();
                self.redraw();
            }
            None => self.show(false),
        }
    }

    fn step(&mut self, d: isize) {
        let n = self.page().1.len() as isize;
        self.sel = (self.sel as isize + d).rem_euclid(n) as usize;
        self.redraw();
    }

    fn redraw(&self) {
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    fn px(&self, v: i32) -> i32 {
        (v as f64 * self.scale).round() as i32
    }

    fn height(&self) -> i32 {
        self.px(HEAD + ROW * self.page().1.len() as i32 + FOOT)
    }

    /// 文字の長さに合わせて画面の大きさを決める。
    fn layout(&mut self) {
        unsafe {
            let dc = GetDC(self.hwnd);
            let measure = |font: HFONT, s: &str| {
                let s = w(s);
                let mut z = SIZE { cx: 0, cy: 0 };
                SelectObject(dc, font as _);
                GetTextExtentPoint32W(dc, s.as_ptr(), s.len() as i32 - 1, &mut z);
                z.cx
            };
            let (mut label, mut badge) = (0, self.px(56));
            for r in self.page().1 {
                let (name, state) = self.describe(r);
                label = label.max(measure(self.font, name));
                let mut texts = vec![state.map_or(tr(Text::Key("unsupported")).into(), |s| s.0)];
                if let Row::Item(i) = r {
                    texts.extend(i.options.iter().map(|t| tr(*t).into()));
                }
                for t in texts {
                    badge = badge.max(measure(self.small, &t) + self.px(20));
                }
            }
            let help = measure(self.small, tr(Text::Key("help"))).max(measure(self.small, self.note()));
            ReleaseDC(self.hwnd, dc);
            self.badge = badge;
            self.width = (label + badge + self.px(64)).max(help + self.px(40)).max(self.px(380));
            SetWindowPos(self.hwnd, null_mut(), 0, 0, self.width, self.height(), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn show(&mut self, on: bool) {
        if on == self.visible {
            return;
        }
        self.visible = on;
        unsafe {
            if !on {
                ShowWindow(self.hwnd, SW_HIDE);
                for (id, _) in MENU_KEYS {
                    UnregisterHotKey(self.hwnd, id);
                }
                return;
            }
            (self.path, self.sel) = (vec![], 0);
            self.layout();
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if !TESTING {
                GetWindowRect(GetForegroundWindow(), &mut r);
            }
            SetWindowPos(self.hwnd, HWND_TOPMOST, r.left + self.px(60), r.top + self.px(60), 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            // メニュー表示中だけ矢印・Enter・Esc を受け取り、ゲームには渡さない
            for (id, vk) in MENU_KEYS {
                RegisterHotKey(self.hwnd, id, 0, vk as u32);
            }
        }
        self.redraw();
    }

    fn game_front(&self) -> bool {
        let (fg, mut pid) = (unsafe { GetForegroundWindow() }, 0);
        unsafe { GetWindowThreadProcessId(fg, &mut pid) };
        TESTING || pid == self.game.pid || fg == self.hwnd
    }

    /// 前面のウィンドウが変わったとき。Insert はゲームが前面の間だけ受け取る。
    fn focus_changed(&mut self) {
        let front = self.game_front();
        if front == self.hotkey {
            return;
        }
        unsafe {
            if front {
                self.hotkey = RegisterHotKey(self.hwnd, HK_MENU, MOD_NOREPEAT, VK_INSERT as u32) != 0;
                if !self.hotkey {
                    self.logf(os_err("Insert key"));
                }
            } else {
                UnregisterHotKey(self.hwnd, HK_MENU);
                self.hotkey = false;
                self.show(false);
            }
        }
    }

    fn polling(&self) -> bool {
        self.app.read_keys.is_some() && self.slots.iter().any(|s| s.on != 0 && s.item.effect.as_ref().is_some_and(|e| (e.uses_keys)(s.on)))
    }

    fn poll_keys(&mut self) {
        let keys = if self.game_front() { self.app.read_keys.map_or(0, |f| f()) } else { 0 };
        for i in 0..self.slots.len() {
            let s = &self.slots[i];
            if s.on != 0 && s.keys != keys && s.item.effect.as_ref().is_some_and(|e| (e.uses_keys)(s.on)) {
                self.apply(i, s.on, keys);
            }
        }
    }

    unsafe fn paint(&self) {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let screen = BeginPaint(self.hwnd, &mut ps);
        let (wd, ht) = (self.width, self.height());
        // ちらつかないよう、裏で描いてから写す
        let dc = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, wd, ht);
        let old = SelectObject(dc, bmp as _);
        SetBkMode(dc, TRANSPARENT as i32);
        let fill = |r: RECT, c: u32| {
            let b = CreateSolidBrush(c);
            FillRect(dc, &r, b);
            DeleteObject(b as _);
        };
        let text = |s: &str, mut r: RECT, font: HFONT, color: u32, flags: u32| {
            SelectObject(dc, font as _);
            SetTextColor(dc, color);
            DrawTextW(dc, w(s).as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
        };
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        let (title, rows) = self.page();
        fill(rect(0, 0, wd, ht), 0x2a2420);
        let m = self.px(20);
        text(title.map_or(self.app.name, tr), rect(m, 0, wd - m, self.px(HEAD)), self.font, 0xffffff, DT_LEFT);
        for (i, r) in rows.iter().enumerate() {
            let y = self.px(HEAD + ROW * i as i32);
            let y2 = y + self.px(ROW);
            if i == self.sel {
                fill(rect(self.px(8), y, wd - self.px(8), y2), 0x5a4a3c);
            }
            if let Row::HintGroup(..) = r {
                text(">", rect(wd - m, y, wd - self.px(8), y2), self.small, 0xffffff, DT_CENTER);
            }
            let (name, state) = self.describe(r);
            let b = rect(wd - m - self.badge, y + self.px(7), wd - m, y2 - self.px(7));
            text(name, rect(m, y, b.left - self.px(12), y2), self.font, if state.is_some() { 0xffffff } else { 0x909090 }, DT_LEFT);
            match (r, state) {
                (Row::Page(..), Some((s, on))) => {
                    text(&s, b, self.small, if on { 0x80e060 } else { 0xb8b8b8 }, DT_RIGHT);
                }
                (_, Some((s, on))) => {
                    fill(b, if on { 0x5a9a3c } else { 0x504840 });
                    text(&s, b, self.small, if on { 0xffffff } else { 0xd0d0d0 }, DT_CENTER);
                }
                (_, None) => text(tr(Text::Key("unsupported")), b, self.small, 0x909090, DT_CENTER),
            }
        }
        let y = self.px(HEAD + ROW * rows.len() as i32);
        let line = |n: i32| rect(m, y + self.px(6 + 22 * n), wd - m, y + self.px(28 + 22 * n));
        text(tr(Text::Key("help")), line(0), self.small, 0xb8b8b8, DT_LEFT);
        let note = match self.failed {
            Some(t) => {
                let f = tr(Text::Key("failed"));
                format!("{}{}{f}", tr(t), if f.starts_with(':') { "" } else { " " })
            }
            None => self.note().into(),
        };
        text(&note, line(1), self.small, if self.failed.is_some() { 0x80a0ff } else { 0xb8b8b8 }, DT_LEFT);
        BitBlt(screen, 0, 0, wd, ht, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bmp as _);
        DeleteDC(dc);
        EndPaint(self.hwnd, &ps);
    }
}

fn hint_name(t: usize) -> &'static str {
    let key = format!("t{:02}", t + 1);
    lang::lookup(lang::current(), &key).unwrap_or("?")
}

const HEAD: i32 = 46;
const ROW: i32 = 36;
const FOOT: i32 = 58;
const HK_MENU: i32 = 1;
const MENU_KEYS: [(i32, VIRTUAL_KEY); 7] =
    [(2, VK_UP), (3, VK_DOWN), (4, VK_RETURN), (5, VK_ESCAPE), (6, VK_LEFT), (7, VK_RIGHT), (8, VK_BACK)];

static mut STATE: *mut State = null_mut();

/// メニューのスレッドだけから使う
unsafe fn state() -> Option<&'static mut State> {
    STATE.as_mut()
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    if let Some(s) = state() {
        s.focus_changed();
    }
}

unsafe extern "system" fn wnd_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(s) = state() else { return DefWindowProcW(h, m, wp, lp) };
    match m {
        WM_PAINT => s.paint(),
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE | WM_LBUTTONDOWN => {
            let y = (lp >> 16) as i16 as i32 - s.px(HEAD);
            let i = (y / s.px(ROW).max(1)) as usize;
            if y >= 0 && i < s.page().1.len() {
                if i != s.sel {
                    s.sel = i;
                    s.redraw();
                }
                if m == WM_LBUTTONDOWN {
                    // グループの行は、右端の印を押すと中の一覧を開く
                    let arrow = lp as i16 as i32 >= s.width - s.px(24);
                    if arrow && matches!(s.page().1[i], Row::HintGroup(..)) { s.open() } else { s.activate() }
                }
            }
        }
        // SAFETY: watch_hints が渡した Box
        WM_NEW_HINTS => s.new_hints(*Box::from_raw(lp as *mut hintdb::Hints)),
        WM_RBUTTONDOWN => s.back(),
        WM_HOTKEY => match wp as i32 {
            HK_MENU => s.show(!s.visible),
            2 => s.step(-1),
            3 => s.step(1),
            4 => s.activate(),
            7 => s.open(),
            6 if s.path.is_empty() => {}
            5 | 6 | 8 => s.back(),
            _ => {}
        },
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

unsafe fn create_menu(s: &mut State) -> Res<()> {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
    s.scale = GetDpiForSystem().max(96) as f64 / 96.0;
    let face = w(lang::font());
    let font = |size: i32, weight: u32| CreateFontW(-size, 0, 0, 0, weight as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr());
    s.font = font(s.px(17), FW_SEMIBOLD);
    s.small = font(s.px(14), FW_NORMAL);
    let class = w("ScQolMenu");
    let title = w(s.app.name);
    let inst = GetModuleHandleW(null());
    let mut c: WNDCLASSW = std::mem::zeroed();
    c.lpfnWndProc = Some(wnd_proc);
    c.hInstance = inst;
    c.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    c.lpszClassName = class.as_ptr();
    RegisterClassW(&c);
    let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
    s.hwnd = CreateWindowExW(ex, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), inst, null());
    if s.hwnd.is_null() {
        return Err(os_err("window"));
    }
    SetLayeredWindowAttributes(s.hwnd, 0, 238, LWA_ALPHA);
    SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
    Ok(())
}

// ---- 起動 ----

fn message(name: &str, key: &'static str, icon: MESSAGEBOX_STYLE) {
    unsafe { MessageBoxW(null_mut(), w(tr(Text::Key(key))).as_ptr(), w(name).as_ptr(), icon | MB_SETFOREGROUND) };
}

fn ui_language() -> String {
    let (mut n, mut len, mut buf) = (0, 256u32, [0u16; 256]);
    let ok = unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, buf.as_mut_ptr(), &mut len) };
    if ok == 0 { String::new() } else { from_w(&buf) }
}

fn start_game() -> Result<u32, &'static str> {
    if let Some(pid) = find_game() {
        return Ok(pid);
    }
    if !TESTING {
        let r = unsafe { ShellExecuteW(null_mut(), w("open").as_ptr(), w(STEAM_URL).as_ptr(), null(), null(), SW_SHOWNORMAL) };
        if r as usize <= 32 {
            return Err("err_steam");
        }
    }
    let start = Instant::now();
    while start.elapsed() < WAIT_GAME {
        std::thread::sleep(Duration::from_millis(250));
        if let Some(pid) = find_game() {
            return Ok(pid);
        }
    }
    Err("err_timeout")
}

fn open_game(pid: u32) -> Result<(Game, Vec<u8>), (&'static str, String)> {
    let access = PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_SUSPEND_RESUME | PROCESS_SYNCHRONIZE;
    let h = unsafe { OpenProcess(access, 0, pid) };
    if h.is_null() {
        return Err(("err_open", os_err("open")));
    }
    let mut game = Game { pid, h, text: 0, stamp: 0 };
    for _ in 0..300 {
        if let Some(base) = module_base(pid) {
            let text = game.read_text(base).map_err(|e| ("err_load", e))?;
            return Ok((game, text));
        }
        if !game.alive() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(("err_load", "module not found".into()))
}

/// 全項目の書き換え位置を並列に探す。1か所でも見つからない項目は使えない扱いにする。
const TABLE_FILE: &str = "update.txt";

fn save_table(dir: &Path, table: &Table) {
    let _ = std::fs::write(dir.join(TABLE_FILE), table.to_string());
}

// ---- ヒントの番号の更新 ----

const WM_NEW_HINTS: u32 = WM_APP + 1;
static HINTS_USED: AtomicBool = AtomicBool::new(false);
/// 定義データを探すまでの待ち時間 (起動後、2回目)。配信された定義は、起動して少したってから読み込まれる
const HINT_WAITS: [Duration; 2] = if TESTING { [Duration::from_secs(4); 2] } else { [Duration::from_secs(60), Duration::from_secs(240)] };

/// ヒントを使っている間だけ、ゲームのメモリから定義データを探し、今より新しければ知らせる。読むだけで書き込まない。
fn watch_hints(game: HANDLE, window: HWND, mut now: (usize, usize)) {
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
    for wait in HINT_WAITS {
        std::thread::sleep(wait);
        while !HINTS_USED.load(Relaxed) {
            std::thread::sleep(Duration::from_secs(5));
        }
        if let Some(new) = hintdb::newest(find_configs(game), now) {
            if new.size == now {
                return;
            }
            now = new.size;
            unsafe { PostMessageW(window, WM_NEW_HINTS, 0, Box::into_raw(Box::new(new)) as LPARAM) };
        }
    }
}

fn find_configs(game: HANDLE) -> Vec<hintdb::Hints> {
    /// 一度に読む大きさと、定義データの先頭の目次が収まる大きさ
    const CHUNK: usize = 16 << 20;
    const HEAD: usize = 0x2000;
    /// 定義データの大きさの範囲 (今は約 20 MB)
    const SIZE: std::ops::Range<usize> = 8 << 20..128 << 20;
    let read = |at: usize, b: &mut Vec<u8>, n: usize| {
        let mut got = 0;
        b.resize(n, 0);
        unsafe { ReadProcessMemory(game, at as _, b.as_mut_ptr() as _, n, &mut got) };
        b.truncate(got);
    };
    let (mut out, mut at, mut b, mut db) = (vec![], 0usize, vec![], vec![]);
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    while unsafe { VirtualQueryEx(game, at as _, &mut m, size_of_val(&m)) } != 0 {
        let (start, size) = (m.BaseAddress as usize, m.RegionSize);
        at = start + size;
        if m.State != MEM_COMMIT || m.Type != MEM_PRIVATE || m.Protect != PAGE_READWRITE || size < SIZE.start {
            continue;
        }
        for from in (0..size - SIZE.start).step_by(CHUNK) {
            read(start + from, &mut b, (CHUNK + HEAD).min(size - from));
            for o in (0..b.len().min(CHUNK)).step_by(16) {
                let Some(counts) = hintdb::probe(&b[o..]) else { continue };
                let counts = counts.map(|c| {
                    read(start + from + o + c, &mut db, 4);
                    db[..].try_into().map_or(0, u32::from_le_bytes)
                });
                if hintdb::plausible(counts) {
                    read(start + from + o, &mut db, SIZE.end.min(size - from - o));
                    out.extend(hintdb::hints(&db));
                }
            }
        }
    }
    out
}

fn locate_all(sets: &[&'static [Site]], data: &Data, text: &[u8]) -> Vec<Result<Vec<Found>, String>> {
    std::thread::scope(|sc| {
        let jobs: Vec<Vec<_>> = sets.iter().map(|sites| sites.iter().map(|s| sc.spawn(move || locate(s, data.sites.get(s.name), text))).collect()).collect();
        jobs.into_iter().map(|j| j.into_iter().map(|t| t.join().unwrap()).collect()).collect()
    })
}

pub fn run(app: App) {
    lang::init(&ui_language());
    let name = app.name;
    let dir = std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join(name);
    let _ = std::fs::create_dir_all(&dir);
    unsafe {
        CreateMutexW(null(), 0, w(&format!("Local\\{name}")).as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return message(name, "running", MB_ICONINFORMATION);
        }
    }
    let fail = |key, detail: String| {
        let _ = std::fs::write(dir.join("log.txt"), format!("{key}: {detail}\r\n"));
        message(name, key, MB_ICONERROR);
    };
    let pid = match start_game() {
        Ok(pid) => pid,
        Err(key) => return fail(key, os_err("start")),
    };
    let t0 = Instant::now();
    let (game, text) = match open_game(pid) {
        Ok(x) => x,
        Err((key, e)) => return fail(key, e),
    };
    let t1 = t0.elapsed();
    let mut items = vec![];
    all_items(&app.menu, &mut items);
    let sets: Vec<_> = items.iter().map(|i| i.sites).chain([hints::SITES]).collect();
    let mut table = app.table.clone().or_saved(std::fs::read_to_string(dir.join(TABLE_FILE)).ok());
    let mut report = String::new();
    if table.base.stamp != game.stamp {
        // ゲームが更新された。exe を読めなければ、今の表のまま探す
        if let Some(img) = game.image() {
            report = table.update(&img, &sets.iter().copied().flatten().collect::<Vec<_>>()).replace('\n', "\r\n");
            save_table(&dir, &table);
        }
    }
    let data = table.usable();
    let mut found = locate_all(&sets, &data, &text);
    let size = text.len();
    drop(text);

    let mut log = format!("lang={} game={:08x} code={size} bytes, read {t1:?}, search {:?}\r\n{report}", lang::current(), game.stamp, t0.elapsed() - t1);
    let names = items.iter().map(|i| i.id).chain(["hints"]);
    let mut found: Vec<_> = names.zip(found.drain(..)).map(|(id, r)| match r {
        Ok(f) => {
            for x in &f {
                let _ = write!(log, "{id}/{}: .text+{:x}\r\n", x.name, x.off);
            }
            Some(f)
        }
        Err(e) => {
            let _ = write!(log, "{id}: {e}\r\n");
            None
        }
    }).collect();
    let hint_found = found.pop().unwrap();
    let slots = items.into_iter().zip(found).map(|(item, found)| Slot { item, found, on: 0, keys: 0, want: 0 }).collect();
    let state = Box::leak(Box::new(State {
        app, table, game, slots,
        hints: Hints { found: hint_found, on: false, mask: 0, second_table: false, entries: data.hints },
        caves: vec![], failed: None, dir, log,
        hwnd: null_mut(), visible: false, hotkey: false, path: vec![], sel: 0,
        scale: 1.0, width: 0, badge: 0, font: null_mut(), small: null_mut(),
    }));
    state.logf("ready");
    state.load();
    for i in 0..state.slots.len() {
        state.apply(i, state.slots[i].want, 0);
    }
    if state.hints.mask != 0 {
        state.apply_hints();
    }
    unsafe {
        STATE = state;
        if let Err(e) = create_menu(state) {
            return state.logf(e);
        }
        state.focus_changed();
        let process = state.game.h as *mut c_void;
        let (game, window, now) = (process as usize, state.hwnd as usize, data.db);
        std::thread::spawn(move || watch_hints(game as _, window as _, now));
        loop {
            let wait = if state.polling() { KEY_POLL_MS } else { INFINITE };
            if MsgWaitForMultipleObjects(1, &process, 0, wait, QS_ALLINPUT) == WAIT_OBJECT_0 {
                return state.logf("game closed");
            }
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if m.message == WM_QUIT {
                    return;
                }
                DispatchMessageW(&m);
            }
            if state.polling() {
                state.poll_keys();
            }
        }
    }
}
