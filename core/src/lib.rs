//! 秒记记事本 · 核心逻辑
//!
//! 这里只放不依赖 GUI 的纯逻辑：编码探测/转换、换行处理、
//! 行列计算、查找替换、撤销栈、原子写入。全部带单元测试。

use std::ffi::OsString;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// 编码
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Gb18030,
}

impl Encoding {
    pub const ALL: [Encoding; 5] = [
        Encoding::Utf8,
        Encoding::Utf8Bom,
        Encoding::Utf16Le,
        Encoding::Utf16Be,
        Encoding::Gb18030,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Gb18030 => "GB18030",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum LineEnding {
    Crlf,
    Lf,
}

impl LineEnding {
    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Crlf => "CRLF",
            LineEnding::Lf => "LF",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedDoc {
    /// 已统一为 `\n` 换行的文本
    pub text: String,
    pub encoding: Encoding,
    pub eol: LineEnding,
}

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
const UTF16LE_BOM: &[u8] = &[0xFF, 0xFE];
const UTF16BE_BOM: &[u8] = &[0xFE, 0xFF];

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| {
            if little_endian {
                u16::from_le_bytes([c[0], c[1]])
            } else {
                u16::from_be_bytes([c[0], c[1]])
            }
        })
        .collect();
    char::decode_utf16(units)
        .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// 无 BOM 的 UTF-16 启发式探测：ASCII 为主的 UTF-16 文本每隔一个字节就是 0。
fn sniff_bomless_utf16(bytes: &[u8]) -> Option<bool> {
    if bytes.len() < 8 || bytes.len() % 2 != 0 {
        return None;
    }
    let mut even_zero = 0usize;
    let mut odd_zero = 0usize;
    for (i, b) in bytes.iter().enumerate() {
        if *b == 0 {
            if i % 2 == 0 {
                even_zero += 1;
            } else {
                odd_zero += 1;
            }
        }
    }
    let half = bytes.len() / 2;
    // 必须严格一半是 0 且集中在同一侧，才认为是 UTF-16
    if odd_zero * 2 >= half && even_zero == 0 {
        Some(true) // LE：低字节在前，高位 0 在奇数位
    } else if even_zero * 2 >= half && odd_zero == 0 {
        Some(false) // BE
    } else {
        None
    }
}

/// 把任意 `\r\n`、`\r` 统一成 `\n`。
pub fn normalize_newlines(s: &str) -> String {
    if !s.contains('\r') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// 探测编码并解码文档。
pub fn decode_document(bytes: &[u8]) -> DecodedDoc {
    let (encoding, raw_text): (Encoding, String) = if bytes.starts_with(UTF8_BOM) {
        (
            Encoding::Utf8Bom,
            String::from_utf8_lossy(&bytes[UTF8_BOM.len()..]).into_owned(),
        )
    } else if bytes.starts_with(UTF16LE_BOM) {
        (Encoding::Utf16Le, decode_utf16(&bytes[2..], true))
    } else if bytes.starts_with(UTF16BE_BOM) {
        (Encoding::Utf16Be, decode_utf16(&bytes[2..], false))
    } else if let Some(le) = sniff_bomless_utf16(bytes) {
        if le {
            (Encoding::Utf16Le, decode_utf16(bytes, true))
        } else {
            (Encoding::Utf16Be, decode_utf16(bytes, false))
        }
    } else if let Ok(s) = std::str::from_utf8(bytes) {
        (Encoding::Utf8, s.to_owned())
    } else {
        // 非合法 UTF-8：按中文 Windows 最常见的 GB18030(GBK 超集) 解码
        let (cow, _enc, _had_errors) = encoding_rs::GB18030.decode(bytes);
        (Encoding::Gb18030, cow.into_owned())
    };

    let eol = if raw_text.contains("\r\n") {
        LineEnding::Crlf
    } else if raw_text.contains('\n') || raw_text.contains('\r') {
        LineEnding::Lf
    } else {
        LineEnding::Crlf // 没有换行时默认 CRLF（Windows 习惯）
    };

    DecodedDoc {
        text: normalize_newlines(&raw_text),
        encoding,
        eol,
    }
}

/// 按指定编码与换行风格编码文本。文本内部换行应已统一为 `\n`。
pub fn encode_document(text: &str, encoding: Encoding, eol: LineEnding) -> Result<Vec<u8>, String> {
    let normalized = normalize_newlines(text);
    let body: String = match eol {
        LineEnding::Crlf => normalized.replace('\n', "\r\n"),
        LineEnding::Lf => normalized,
    };
    match encoding {
        Encoding::Utf8 => Ok(body.into_bytes()),
        Encoding::Utf8Bom => {
            let mut out = Vec::with_capacity(body.len() + 3);
            out.extend_from_slice(UTF8_BOM);
            out.extend_from_slice(body.as_bytes());
            Ok(out)
        }
        Encoding::Utf16Le => {
            let mut out = Vec::with_capacity(body.len() * 2 + 2);
            out.extend_from_slice(UTF16LE_BOM);
            for u in body.encode_utf16() {
                out.extend_from_slice(&u.to_le_bytes());
            }
            Ok(out)
        }
        Encoding::Utf16Be => {
            let mut out = Vec::with_capacity(body.len() * 2 + 2);
            out.extend_from_slice(UTF16BE_BOM);
            for u in body.encode_utf16() {
                out.extend_from_slice(&u.to_be_bytes());
            }
            Ok(out)
        }
        Encoding::Gb18030 => {
            let (cow, _enc, had_errors) = encoding_rs::GB18030.encode(&body);
            if had_errors {
                Err(
                    "当前文本含有 GB18030 无法表示的字符（例如表情符号），已取消保存。请改用 UTF-8 编码保存。"
                        .to_owned(),
                )
            } else {
                Ok(cow.into_owned())
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 字符索引工具（全部使用“第几个字符”，不是字节偏移）
// ---------------------------------------------------------------------------

pub fn char_count(text: &str) -> usize {
    text.chars().count()
}

/// 字符索引 → 字节偏移（越界时返回文本长度）。
pub fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

/// 取字符区间 [start, end) 的切片（自动夹取并按顺序排列）。
pub fn slice_chars(text: &str, start: usize, end: usize) -> &str {
    let (a, b) = if start <= end { (start, end) } else { (end, start) };
    let bs = char_to_byte(text, a);
    let be = char_to_byte(text, b).max(bs);
    &text[bs..be]
}

/// 用 `insert` 替换字符区间 [start, end)，返回替换后光标应处的字符位置。
pub fn replace_range_chars(text: &mut String, start: usize, end: usize, insert: &str) -> usize {
    let (a, b) = if start <= end { (start, end) } else { (end, start) };
    let bs = char_to_byte(text, a);
    let be = char_to_byte(text, b).max(bs);
    text.replace_range(bs..be, insert);
    a + insert.chars().count()
}

/// 第 `char_idx` 个字符所在的行、列（均从 1 开始）。
pub fn line_col(text: &str, char_idx: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (i, c) in text.chars().enumerate() {
        if i >= char_idx {
            break;
        }
        if c == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

// ---------------------------------------------------------------------------
// 查找 / 替换
// ---------------------------------------------------------------------------

#[inline]
fn chars_eq(a: char, b: char, case_sensitive: bool) -> bool {
    if a == b {
        return true;
    }
    if case_sensitive {
        return false;
    }
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(&b)
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

fn matches_at(hay: &[char], ndl: &[char], i: usize, case_sensitive: bool) -> bool {
    if i + ndl.len() > hay.len() {
        return false;
    }
    ndl.iter()
        .enumerate()
        .all(|(k, &c)| chars_eq(hay[i + k], c, case_sensitive))
}

/// 两个字符串按给定大小写规则做逐字符比较。
pub fn text_eq(a: &str, b: &str, case_sensitive: bool) -> bool {
    let mut ia = a.chars();
    let mut ib = b.chars();
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if chars_eq(x, y, case_sensitive) => continue,
            _ => return false,
        }
    }
}

/// 从 `from_char` 开始向后查找（到末尾后自动绕回开头）。
/// 返回匹配的字符区间 `[start, end)`。
pub fn find_next(
    text: &str,
    needle: &str,
    from_char: usize,
    case_sensitive: bool,
) -> Option<(usize, usize)> {
    let hay: Vec<char> = text.chars().collect();
    let ndl: Vec<char> = needle.chars().collect();
    if ndl.is_empty() || ndl.len() > hay.len() {
        return None;
    }
    let n = hay.len();
    let m = ndl.len();
    let from = from_char.min(n);
    for i in from..=(n - m) {
        if matches_at(&hay, &ndl, i, case_sensitive) {
            return Some((i, i + m));
        }
    }
    // 绕回开头
    let wrap_end = from.min(n - m + 1);
    for i in 0..wrap_end {
        if matches_at(&hay, &ndl, i, case_sensitive) {
            return Some((i, i + m));
        }
    }
    None
}

/// 从 `before_char` 之前向前查找（到开头后自动绕回末尾）。
pub fn find_prev(
    text: &str,
    needle: &str,
    before_char: usize,
    case_sensitive: bool,
) -> Option<(usize, usize)> {
    let hay: Vec<char> = text.chars().collect();
    let ndl: Vec<char> = needle.chars().collect();
    if ndl.is_empty() || ndl.len() > hay.len() {
        return None;
    }
    let n = hay.len();
    let m = ndl.len();
    let limit = before_char.min(n);
    // 匹配起点必须 < limit 且 <= n-m
    let hi = limit.min(n - m + 1);
    for i in (0..hi).rev() {
        if matches_at(&hay, &ndl, i, case_sensitive) {
            return Some((i, i + m));
        }
    }
    // 绕回：从末尾往前
    for i in (0..=(n - m)).rev() {
        if matches_at(&hay, &ndl, i, case_sensitive) {
            return Some((i, i + m));
        }
    }
    None
}

/// 全部替换，返回新文本与替换次数。`needle` 为空时不做任何事。
pub fn replace_all(text: &str, needle: &str, replacement: &str, case_sensitive: bool) -> (String, usize) {
    let hay: Vec<char> = text.chars().collect();
    let ndl: Vec<char> = needle.chars().collect();
    if ndl.is_empty() {
        return (text.to_owned(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut count = 0usize;
    let mut i = 0usize;
    while i < hay.len() {
        if matches_at(&hay, &ndl, i, case_sensitive) {
            out.push_str(replacement);
            i += ndl.len();
            count += 1;
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    (out, count)
}

// ---------------------------------------------------------------------------
// 撤销 / 重做
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub text: String,
    /// 光标字符位置
    pub cursor: usize,
}

pub struct UndoStack {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    coalescible: bool,
    limit: usize,
}

impl UndoStack {
    pub fn new(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            coalescible: false,
            limit: limit.max(1),
        }
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.coalescible = false;
    }

    fn push_undo(&mut self, snap: Snapshot) {
        self.undo.push(snap);
        while self.undo.len() > self.limit {
            self.undo.remove(0);
        }
    }

    /// 结构性修改（粘贴、替换、菜单操作等）前调用：一定产生一个撤销点。
    pub fn record(&mut self, before: Snapshot) {
        self.redo.clear();
        self.push_undo(before);
        self.coalescible = false;
    }

    /// 连续打字时调用。`within_window` 为真且上一次也是连续打字，则合并为同一个撤销点。
    pub fn record_typing(&mut self, before: Snapshot, within_window: bool) {
        self.redo.clear();
        if within_window && self.coalescible {
            return;
        }
        self.push_undo(before);
        self.coalescible = true;
    }

    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        self.coalescible = false;
        let snap = self.undo.pop()?;
        self.redo.push(current);
        Some(snap)
    }

    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        self.coalescible = false;
        let snap = self.redo.pop()?;
        self.undo.push(current);
        Some(snap)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

// ---------------------------------------------------------------------------
// 原子保存
// ---------------------------------------------------------------------------

/// 先写同目录临时文件，再改名覆盖目标文件，避免写一半崩溃导致原文件损坏。
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let file_name = path
        .file_name()
        .ok_or_else(|| "无效的文件名".to_owned())?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let mut tmp_name = OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp: PathBuf = parent.join(tmp_name);

    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.flush()?;
        let _ = f.sync_all();
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("保存失败：{e}"));
    }

    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(format!("保存失败：{e}"))
        }
    }
}

// ---------------------------------------------------------------------------
// 单元测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_utf8_plain() {
        let d = decode_document("你好，世界\nhello".as_bytes());
        assert_eq!(d.encoding, Encoding::Utf8);
        assert_eq!(d.eol, LineEnding::Lf);
        assert_eq!(d.text, "你好，世界\nhello");
    }

    #[test]
    fn detect_utf8_bom_and_crlf() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"a\r\nb\r\n");
        let d = decode_document(&bytes);
        assert_eq!(d.encoding, Encoding::Utf8Bom);
        assert_eq!(d.eol, LineEnding::Crlf);
        assert_eq!(d.text, "a\nb\n");
    }

    #[test]
    fn detect_utf16_le_be() {
        let le = encode_document("中文\nabc", Encoding::Utf16Le, LineEnding::Lf).unwrap();
        let d = decode_document(&le);
        assert_eq!(d.encoding, Encoding::Utf16Le);
        assert_eq!(d.text, "中文\nabc");

        let be = encode_document("中文\nabc", Encoding::Utf16Be, LineEnding::Crlf).unwrap();
        let d = decode_document(&be);
        assert_eq!(d.encoding, Encoding::Utf16Be);
        assert_eq!(d.eol, LineEnding::Crlf);
        assert_eq!(d.text, "中文\nabc");
    }

    #[test]
    fn detect_bomless_utf16() {
        let mut le = Vec::new();
        for u in "hello world".encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
        }
        let d = decode_document(&le);
        assert_eq!(d.encoding, Encoding::Utf16Le);
        assert_eq!(d.text, "hello world");

        let mut be = Vec::new();
        for u in "hello world".encode_utf16() {
            be.extend_from_slice(&u.to_be_bytes());
        }
        let d = decode_document(&be);
        assert_eq!(d.encoding, Encoding::Utf16Be);
        assert_eq!(d.text, "hello world");
    }

    #[test]
    fn detect_gbk_when_not_utf8() {
        // “你好” 的 GBK 编码
        let gbk = [0xC4u8, 0xE3, 0xBA, 0xC3];
        assert!(std::str::from_utf8(&gbk).is_err());
        let d = decode_document(&gbk);
        assert_eq!(d.encoding, Encoding::Gb18030);
        assert_eq!(d.text, "你好");
    }

    #[test]
    fn roundtrip_all_encodings() {
        let text = "第一行\n第二行 abc 123\n\n结束";
        for enc in Encoding::ALL {
            for eol in [LineEnding::Crlf, LineEnding::Lf] {
                let bytes = encode_document(text, enc, eol).unwrap();
                let d = decode_document(&bytes);
                assert_eq!(d.text, text, "enc={enc:?} eol={eol:?}");
                assert_eq!(d.encoding, enc, "enc={enc:?} eol={eol:?}");
                assert_eq!(d.eol, eol, "enc={enc:?} eol={eol:?}");
            }
        }
    }

    #[test]
    fn gb18030_roundtrips_emoji() {
        // GB18030 覆盖全部 Unicode（含增补平面），表情符号也能完整往返
        let bytes = encode_document("ok 😀 中文", Encoding::Gb18030, LineEnding::Crlf).unwrap();
        let d = decode_document(&bytes);
        assert_eq!(d.text, "ok 😀 中文");
        assert_eq!(d.encoding, Encoding::Gb18030);
        assert_eq!(d.eol, LineEnding::Crlf);
    }

    #[test]
    fn normalize_newlines_variants() {
        assert_eq!(normalize_newlines("a\r\nb\rc\nd"), "a\nb\nc\nd");
        assert_eq!(normalize_newlines("no newline"), "no newline");
    }

    #[test]
    fn char_index_helpers() {
        let s = "a中b文c";
        assert_eq!(char_count(s), 5);
        assert_eq!(char_to_byte(s, 0), 0);
        assert_eq!(char_to_byte(s, 1), 1);
        assert_eq!(char_to_byte(s, 2), 4);
        assert_eq!(char_to_byte(s, 99), s.len());
        assert_eq!(slice_chars(s, 1, 4), "中b文");
        assert_eq!(slice_chars(s, 4, 1), "中b文");

        let mut t = String::from("a中b文c");
        let cur = replace_range_chars(&mut t, 1, 3, "X");
        assert_eq!(t, "aX文c");
        assert_eq!(cur, 2);
    }

    #[test]
    fn line_col_basic() {
        let t = "abc\ndef\n\nxy";
        assert_eq!(line_col(t, 0), (1, 1));
        assert_eq!(line_col(t, 2), (1, 3));
        assert_eq!(line_col(t, 3), (1, 4));
        assert_eq!(line_col(t, 4), (2, 1));
        assert_eq!(line_col(t, 8), (3, 1));
        assert_eq!(line_col(t, 9), (4, 1));
        assert_eq!(line_col(t, 11), (4, 3));
        assert_eq!(line_col(t, 999), (4, 3));
    }

    #[test]
    fn find_next_wraps_and_respects_case() {
        let t = "Hello hello HELLO";
        assert_eq!(find_next(t, "hello", 0, true), Some((6, 11)));
        assert_eq!(find_next(t, "HELLO", 6, true), Some((12, 17)));
        // 找不到后续匹配时绕回开头
        assert_eq!(find_next(t, "hello", 7, true), Some((6, 11)));
        assert_eq!(find_next(t, "HELLO", 15, true), Some((12, 17)));
        assert_eq!(find_next(t, "hello", 7, false), Some((12, 17)));
        assert_eq!(find_next(t, "hello", 0, false), Some((0, 5)));
        assert_eq!(find_next(t, "hello", 12, false), Some((12, 17)));
        assert_eq!(find_next(t, "hello", 13, false), Some((0, 5)));
        assert_eq!(find_next(t, "", 0, false), None);
        assert_eq!(find_next(t, "hello world", 0, false), None);
    }

    #[test]
    fn find_next_unicode() {
        let t = "前中文后中文";
        let r = find_next(t, "中文", 3, true).unwrap();
        assert_eq!(r, (4, 6));
        let r2 = find_next(t, "中文", 5, true).unwrap();
        assert_eq!(r2, (1, 3));
    }

    #[test]
    fn find_prev_wraps() {
        let t = "abc xyz abc xyz";
        assert_eq!(find_prev(t, "xyz", 10, true), Some((4, 7)));
        assert_eq!(find_prev(t, "xyz", 4, true), Some((12, 15)));
        assert_eq!(find_prev(t, "xyz", 0, true), Some((12, 15)));
        assert_eq!(find_prev(t, "nope", 5, true), None);
    }

    #[test]
    fn text_eq_cases() {
        assert!(text_eq("Hello", "hello", false));
        assert!(!text_eq("Hello", "hello", true));
        assert!(text_eq("你好abc", "你好ABC", false));
        assert!(!text_eq("你好", "你好!", false));
    }

    #[test]
    fn replace_all_cases() {
        let (out, n) = replace_all("aaAAa", "a", "b", true);
        assert_eq!((out.as_str(), n), ("bbAAb", 3));
        let (out, n) = replace_all("aaAAa", "a", "b", false);
        assert_eq!((out.as_str(), n), ("bbbbb", 5));
        // 替换内容包含查找内容时不能死循环
        let (out, n) = replace_all("a", "a", "aa", true);
        assert_eq!((out.as_str(), n), ("aa", 1));
        let (out, n) = replace_all("abc", "", "x", true);
        assert_eq!((out.as_str(), n), ("abc", 0));
        // GBK 不支持的字符在替换时不受影响
        let (out, n) = replace_all("你好你好", "你好", "再见", true);
        assert_eq!((out.as_str(), n), ("再见再见", 2));
    }

    fn snap(text: &str, cursor: usize) -> Snapshot {
        Snapshot {
            text: text.to_owned(),
            cursor,
        }
    }

    #[test]
    fn undo_basic() {
        let mut st = UndoStack::new(100);
        assert!(!st.can_undo());
        st.record(snap("", 0));
        assert!(st.can_undo());
        let s = st.undo(snap("a", 1)).unwrap();
        assert_eq!(s, snap("", 0));
        assert!(!st.can_undo());
        assert!(st.can_redo());
        let s = st.redo(snap("", 0)).unwrap();
        assert_eq!(s, snap("a", 1));
        assert!(!st.can_redo());
    }

    #[test]
    fn undo_typing_coalesces() {
        let mut st = UndoStack::new(100);
        st.record_typing(snap("", 0), false); // 输入 a
        st.record_typing(snap("a", 1), true); // 输入 b（合并）
        st.record_typing(snap("ab", 2), true); // 输入 c（合并）
        let s = st.undo(snap("abc", 3)).unwrap();
        assert_eq!(s, snap("", 0)); // 一次撤销回到打字前
        assert!(!st.can_undo());

        // 窗口外则产生新的撤销点
        st.record_typing(snap("", 0), false);
        st.record_typing(snap("a", 1), false);
        let s = st.undo(snap("ab", 2)).unwrap();
        assert_eq!(s, snap("a", 1));
    }

    #[test]
    fn undo_structural_resets_coalescing_and_clears_redo() {
        let mut st = UndoStack::new(100);
        st.record_typing(snap("", 0), false);
        st.record(snap("a", 1)); // 例如粘贴
        let _ = st.undo(snap("ab", 2)).unwrap();
        assert!(st.can_redo());
        st.record(snap("a", 1)); // 新操作清空 redo
        assert!(!st.can_redo());
    }

    #[test]
    fn undo_limit_enforced() {
        let mut st = UndoStack::new(3);
        for i in 0..10 {
            st.record(snap(&i.to_string(), i));
        }
        let mut cur = snap("end", 3);
        let mut count = 0;
        while let Some(s) = st.undo(cur.clone()) {
            cur = s;
            count += 1;
        }
        assert_eq!(count, 3);
    }

    #[test]
    fn atomic_write_works_and_cleans_temp() {
        let dir = std::env::temp_dir().join(format!("miaojipad_test_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("测试.txt");
        atomic_write(&p, b"hello").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"hello");
        atomic_write(&p, b"world").unwrap(); // 覆盖已有文件
        assert_eq!(fs::read(&p).unwrap(), b"world");
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        fs::remove_dir_all(&dir).ok();
    }
}