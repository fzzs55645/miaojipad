//! 秒记记事本 · 界面与交互

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontId, Key, Modifiers, RichText, Stroke, TextStyle};
use miaojipad_core as core;

pub const APP_NAME: &str = "秒记";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const UNDO_LIMIT: usize = 300;
const MIN_FONT: f32 = 10.0;
const MAX_FONT: f32 = 40.0;
const DEFAULT_FONT: f32 = 16.0;
const TYPING_COALESCE_MS: u64 = 700;
const TOAST_SECS: f32 = 3.0;

#[derive(Debug, Clone)]
enum PendingAction {
    New,
    Open,
    Exit,
    OpenPath(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    New,
    Open,
    Save,
    SaveAs,
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    Replace,
    FindNext,
    FindPrev,
    CloseFind,
    ReplaceOne,
    ReplaceAll,
    TimeDate,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleWrap,
    ToggleTheme,
    SetEncoding(core::Encoding),
    SetEol(core::LineEnding),
    About,
}

pub struct MiaojiApp {
    // 文档
    text: String,
    /// 与 `text` 同步的副本，用于检测“本帧文字被用户改了”
    synced_text: String,
    file_path: Option<PathBuf>,
    encoding: core::Encoding,
    eol: core::LineEnding,
    modified: bool,
    undo: core::UndoStack,
    last_edit_at: Option<Instant>,

    // 光标 / 选区（字符索引）
    editor_id: egui::Id,
    last_primary: usize,
    selection: Option<(usize, usize)>,

    // 显示设置
    dark: bool,
    theme_applied: Option<bool>,
    font_size: f32,
    wrap: bool,
    reset_scroll: bool,
    /// 下一次绘制编辑器时，把选区/光标滚动到可见区域
    scroll_to_sel: bool,
    focus_editor: bool,

    // 查找替换
    find_open: bool,
    find_query: String,
    replace_text: String,
    case_sensitive: bool,
    find_message: String,
    focus_find: bool,
    /// 从查找/替换栏触发的跳转：选区交给编辑器显示，但键盘焦点留在查找栏（可连按回车循环）
    keep_find_focus_once: bool,

    // 弹窗 / 提示
    pending: Option<PendingAction>,
    allow_close: bool,
    error_message: Option<String>,
    about_open: bool,
    toast: Option<(String, Instant)>,
    last_title: String,
    // 状态栏缓存（避免大文件每帧全量扫描）
    status_dirty: bool,
    status_line: usize,
    status_col: usize,
    status_chars: usize,
}

impl MiaojiApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        crate::fonts::setup_fonts(ctx);
        crate::log::write("字体与界面初始化完成");
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        ctx.all_styles_mut(|s| {
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(14.0));
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(14.0));
            s.text_styles
                .insert(TextStyle::Small, FontId::proportional(12.0));
            s.spacing.item_spacing = egui::vec2(6.0, 4.0);
            s.spacing.button_padding = egui::vec2(8.0, 3.0);
            s.spacing.menu_margin = egui::Margin::same(6);
        });

        let mut app = Self {
            text: String::new(),
            synced_text: String::new(),
            file_path: None,
            encoding: core::Encoding::Utf8,
            eol: core::LineEnding::Crlf,
            modified: false,
            undo: core::UndoStack::new(UNDO_LIMIT),
            last_edit_at: None,
            editor_id: egui::Id::unique("miaojipad_editor"),
            last_primary: 0,
            selection: Some((0, 0)),
            dark: false,
            theme_applied: None,
            font_size: DEFAULT_FONT,
            wrap: true,
            reset_scroll: false,
            scroll_to_sel: false,
            focus_editor: true,
            find_open: false,
            find_query: String::new(),
            replace_text: String::new(),
            case_sensitive: false,
            find_message: String::new(),
            focus_find: false,
            keep_find_focus_once: false,
            pending: None,
            allow_close: false,
            error_message: None,
            about_open: false,
            toast: None,
            last_title: String::new(),
            status_dirty: true,
            status_line: 1,
            status_col: 1,
            status_chars: 0,
        };

        // 命令行参数 / “打开方式”传入的文件
        if let Some(arg) = std::env::args_os().nth(1) {
            let path = PathBuf::from(&arg);
            if path.is_file() {
                if let Err(e) = app.load_file(&path) {
                    app.error_message = Some(e);
                }
            }
        }
        app
    }

    // ---------------------------------------------------------------------
    // 配色
    // ---------------------------------------------------------------------

    fn accent(&self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x8A, 0xB4, 0xFF)
        } else {
            Color32::from_rgb(0x2F, 0x6F, 0xED)
        }
    }

    fn editor_bg(&self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x17, 0x18, 0x1A)
        } else {
            Color32::WHITE
        }
    }

    fn text_color(&self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0xE6, 0xE8, 0xEB)
        } else {
            Color32::from_rgb(0x1F, 0x23, 0x28)
        }
    }

    fn bar_bg(&self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x20, 0x21, 0x24)
        } else {
            Color32::from_rgb(0xF3, 0xF4, 0xF6)
        }
    }

    fn muted_color(&self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x9A, 0xA0, 0xA6)
        } else {
            Color32::from_rgb(0x5F, 0x66, 0x6D)
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.theme_applied == Some(self.dark) {
            return;
        }
        self.theme_applied = Some(self.dark);
        let mut v = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        if self.dark {
            v.panel_fill = Color32::from_rgb(0x20, 0x21, 0x24);
            v.window_fill = Color32::from_rgb(0x27, 0x29, 0x2D);
            v.extreme_bg_color = Color32::from_rgb(0x2A, 0x2C, 0x31);
            v.faint_bg_color = Color32::from_rgb(0x26, 0x28, 0x2C);
            v.override_text_color = Some(Color32::from_rgb(0xE6, 0xE8, 0xEB));
            v.selection.bg_fill = Color32::from_rgb(0x2F, 0x5F, 0xB8);
            v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
            v.widgets.noninteractive.bg_stroke =
                Stroke::new(1.0, Color32::from_rgb(0x33, 0x36, 0x3B));
            v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x3A, 0x3D, 0x42));
            v.hyperlink_color = Color32::from_rgb(0x8A, 0xB4, 0xFF);
        } else {
            v.panel_fill = Color32::from_rgb(0xF3, 0xF4, 0xF6);
            v.window_fill = Color32::from_rgb(0xFF, 0xFF, 0xFF);
            v.extreme_bg_color = Color32::WHITE;
            v.faint_bg_color = Color32::from_rgb(0xF5, 0xF6, 0xF8);
            v.override_text_color = Some(Color32::from_rgb(0x1F, 0x23, 0x28));
            v.selection.bg_fill = Color32::from_rgb(0xB4, 0xD5, 0xFE);
            v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(0x1F, 0x23, 0x28));
            v.widgets.noninteractive.bg_stroke =
                Stroke::new(1.0, Color32::from_rgb(0xE1, 0xE4, 0xE8));
            v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0xD0, 0xD7, 0xDE));
            v.hyperlink_color = Color32::from_rgb(0x2F, 0x6F, 0xED);
        }
        ctx.set_visuals(v);
    }

    // ---------------------------------------------------------------------
    // 提示
    // ---------------------------------------------------------------------

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn current_selection(&self) -> (usize, usize) {
        match self.selection {
            Some((a, b)) if b >= a => (a, b),
            Some((a, b)) => (b, a),
            None => (self.last_primary, self.last_primary),
        }
    }

    fn cursor_or(&self) -> usize {
        self.last_primary.min(core::char_count(&self.text))
    }

    fn display_name(&self) -> String {
        self.file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未命名".to_owned())
    }

    // ---------------------------------------------------------------------
    // 文件读写
    // ---------------------------------------------------------------------

    fn load_file(&mut self, path: &Path) -> Result<(), String> {
        let bytes = std::fs::read(path).map_err(|e| {
            format!(
                "无法打开文件：\n{}\n\n{}",
                path.display(),
                friendly_io_error(&e)
            )
        })?;
        let doc = core::decode_document(&bytes);
        crate::log::write(&format!("load {} ({} bytes, {:?}, {:?})", path.display(), bytes.len(), doc.encoding, doc.eol));
        self.text = doc.text;
        self.synced_text = self.text.clone();
        self.encoding = doc.encoding;
        self.eol = doc.eol;
        self.file_path = Some(path.to_path_buf());
        self.modified = false;
        self.undo.clear();
        self.last_edit_at = None;
        self.last_primary = 0;
        self.selection = Some((0, 0));
        self.find_message.clear();
        self.reset_scroll = true;
        self.scroll_to_sel = false;
        self.status_dirty = true;
        self.focus_editor = true;
        Ok(())
    }

    fn write_path(&self, path: &Path) -> Result<(), String> {
        let bytes = core::encode_document(&self.text, self.encoding, self.eol)?;
        let r = core::atomic_write(path, &bytes);
        crate::log::write(&format!("save {} -> {:?}", path.display(), r));
        r
    }

    fn do_save(&mut self, _ctx: &egui::Context, save_as: bool) -> bool {
        let target: Option<PathBuf> = if save_as || self.file_path.is_none() {
            let default_name = self
                .file_path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "未命名.txt".to_owned());
            let mut dlg = rfd::FileDialog::new()
                .set_title("另存为")
                .set_file_name(&default_name)
                .add_filter("文本文档 (*.txt)", &["txt"])
                .add_filter("所有文件 (*.*)", &["*"]);
            if let Some(dir) = self.file_path.as_ref().and_then(|p| p.parent()) {
                if dir.is_dir() {
                    dlg = dlg.set_directory(dir);
                }
            }
            dlg.save_file()
        } else {
            self.file_path.clone()
        };

        match target {
            None => false, // 用户取消
            Some(path) => match self.write_path(&path) {
                Ok(()) => {
                    self.file_path = Some(path);
                    self.modified = false;
                    self.toast("已保存");
                    true
                }
                Err(e) => {
                    self.error_message = Some(e);
                    false
                }
            },
        }
    }

    fn do_open_dialog(&mut self, _ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .set_title("打开")
            .add_filter("文本文档 (*.txt)", &["txt"])
            .add_filter("所有文件 (*.*)", &["*"])
            .pick_file();
        if let Some(path) = picked {
            if let Err(e) = self.load_file(&path) {
                self.error_message = Some(e);
            }
        }
    }

    // ---------------------------------------------------------------------
    // 未保存确认流程
    // ---------------------------------------------------------------------

    fn request_pending(&mut self, ctx: &egui::Context, action: PendingAction) {
        if self.modified {
            self.pending = Some(action);
        } else {
            self.execute_pending(ctx, action);
        }
    }

    fn execute_pending(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::New => {
                self.text.clear();
                self.synced_text.clear();
                self.file_path = None;
                self.encoding = core::Encoding::Utf8;
                self.eol = core::LineEnding::Crlf;
                self.modified = false;
                self.undo.clear();
                self.last_edit_at = None;
                self.last_primary = 0;
                self.selection = Some((0, 0));
                self.find_message.clear();
                self.reset_scroll = true;
                self.scroll_to_sel = false;
                self.status_dirty = true;
                self.focus_editor = true;
            }
            PendingAction::Open => self.do_open_dialog(ctx),
            PendingAction::OpenPath(path) => {
                if let Err(e) = self.load_file(&path) {
                    self.error_message = Some(e);
                }
            }
            PendingAction::Exit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.modified && !self.allow_close {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending = Some(PendingAction::Exit);
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(first) = dropped.first() {
            if dropped.len() > 1 {
                self.toast("一次只能打开一个文件，已打开第一个");
            }
            let path = first.path().to_path_buf();
            self.request_pending(ctx, PendingAction::OpenPath(path));
        }
    }

    // ---------------------------------------------------------------------
    // 撤销 / 重做
    // ---------------------------------------------------------------------

    /// 结构性修改之前调用：把当前状态压入撤销栈。
    fn structural_begin(&mut self) {
        let snap = core::Snapshot {
            text: self.text.clone(),
            cursor: self.last_primary,
        };
        self.undo.record(snap);
    }

    /// 结构性修改之后调用：同步副本，避免被误判为“打字”。
    fn structural_commit(&mut self) {
        self.synced_text = self.text.clone();
        self.last_edit_at = None;
        self.modified = true;
        self.status_dirty = true;
    }

    fn apply_snapshot(&mut self, ctx: &egui::Context, snap: core::Snapshot) {
        self.text = snap.text;
        self.synced_text = self.text.clone();
        self.last_edit_at = None;
        self.modified = true;
        self.status_dirty = true;
        let c = snap.cursor.min(core::char_count(&self.text));
        self.select_range(ctx, c, c);
    }

    fn do_undo(&mut self, ctx: &egui::Context) {
        let cur = core::Snapshot {
            text: self.text.clone(),
            cursor: self.cursor_or(),
        };
        match self.undo.undo(cur) {
            Some(snap) => {
                self.apply_snapshot(ctx, snap);
                self.toast("已撤销");
            }
            None => self.toast("没有可撤销的操作"),
        }
    }

    fn do_redo(&mut self, ctx: &egui::Context) {
        let cur = core::Snapshot {
            text: self.text.clone(),
            cursor: self.cursor_or(),
        };
        match self.undo.redo(cur) {
            Some(snap) => {
                self.apply_snapshot(ctx, snap);
                self.toast("已重做");
            }
            None => self.toast("没有可重做的操作"),
        }
    }

    // ---------------------------------------------------------------------
    // 选区 / 剪贴板 / 时间
    // ---------------------------------------------------------------------

    /// 设置选区（字符索引），并把键盘焦点交还编辑器。
    fn select_range(&mut self, ctx: &egui::Context, start: usize, end: usize) {
        let n = core::char_count(&self.text);
        let a = start.min(end).min(n);
        let b = start.max(end).min(n);
        self.selection = Some((a, b));
        self.last_primary = b;
        let mut state =
            egui::widgets::text_edit::TextEditState::load(ctx, self.editor_id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text_selection::CCursorRange {
            primary: egui::text::CCursor::new(b),
            secondary: egui::text::CCursor::new(a),
            h_pos: None,
        }));
        state.store(ctx, self.editor_id);
        self.scroll_to_sel = true;
        self.status_dirty = true;
        ctx.request_repaint();
        if self.keep_find_focus_once {
            self.keep_find_focus_once = false;
            self.focus_find = true;
        } else {
            ctx.memory_mut(|m| m.request_focus(self.editor_id));
        }
    }

    fn do_copy(&mut self, ctx: &egui::Context) {
        let (s, e) = self.current_selection();
        if e > s {
            ctx.copy_text(core::slice_chars(&self.text, s, e).to_owned());
            self.toast("已复制");
        } else {
            self.toast("没有选中内容");
        }
    }

    fn do_cut(&mut self, ctx: &egui::Context) {
        let (s, e) = self.current_selection();
        if e > s {
            ctx.copy_text(core::slice_chars(&self.text, s, e).to_owned());
            self.structural_begin();
            let cur = core::replace_range_chars(&mut self.text, s, e, "");
            self.structural_commit();
            self.select_range(ctx, cur, cur);
            self.toast("已剪切");
        } else {
            self.toast("没有选中内容");
        }
    }

    fn do_paste(&mut self, ctx: &egui::Context) {
        let clip: Result<String, arboard::Error> =
            arboard::Clipboard::new().and_then(|mut c| c.get_text());
        match clip {
            Ok(raw) => {
                let ins = core::normalize_newlines(&raw);
                let (s, e) = self.current_selection();
                self.structural_begin();
                let cur = core::replace_range_chars(&mut self.text, s, e, &ins);
                self.structural_commit();
                self.select_range(ctx, cur, cur);
            }
            Err(err) => self.toast(format!("粘贴失败：{err}")),
        }
    }

    fn do_select_all(&mut self, ctx: &egui::Context) {
        let n = core::char_count(&self.text);
        self.select_range(ctx, 0, n);
    }

    fn do_time_date(&mut self, ctx: &egui::Context) {
        let stamp = local_time_stamp();
        let (s, e) = self.current_selection();
        self.structural_begin();
        let cur = core::replace_range_chars(&mut self.text, s, e, &stamp);
        self.structural_commit();
        self.select_range(ctx, cur, cur);
    }

    // ---------------------------------------------------------------------
    // 查找 / 替换
    // ---------------------------------------------------------------------

    fn do_find_next(&mut self, ctx: &egui::Context) {
        let q = self.find_query.clone();
        if q.is_empty() {
            self.find_open = true;
            self.focus_find = true;
            return;
        }
        let from = match self.selection {
            Some((s, e)) if e > s => e,
            _ => self.last_primary,
        };
        match core::find_next(&self.text, &q, from, self.case_sensitive) {
            Some((s, e)) => {
                self.select_range(ctx, s, e);
                self.find_message = format!("第 {} 行", core::line_col(&self.text, s).0);
            }
            None => {
                self.find_message = format!("找不到“{}”", q);
            }
        }
    }

    fn do_find_prev(&mut self, ctx: &egui::Context) {
        let q = self.find_query.clone();
        if q.is_empty() {
            self.find_open = true;
            self.focus_find = true;
            return;
        }
        let from = match self.selection {
            Some((s, e)) if e > s => s,
            _ => self.last_primary,
        };
        match core::find_prev(&self.text, &q, from, self.case_sensitive) {
            Some((s, e)) => {
                self.select_range(ctx, s, e);
                self.find_message = format!("第 {} 行", core::line_col(&self.text, s).0);
            }
            None => {
                self.find_message = format!("找不到“{}”", q);
            }
        }
    }

    fn do_replace_one(&mut self, ctx: &egui::Context) {
        let q = self.find_query.clone();
        if q.is_empty() {
            self.find_open = true;
            self.focus_find = true;
            self.toast("请先输入要查找的内容");
            return;
        }
        let (s, e) = self.current_selection();
        let selected = core::slice_chars(&self.text, s, e);
        if e > s && core::text_eq(selected, &q, self.case_sensitive) {
            let repl = self.replace_text.clone();
            self.structural_begin();
            let cur = core::replace_range_chars(&mut self.text, s, e, &repl);
            self.structural_commit();
            match core::find_next(&self.text, &q, cur, self.case_sensitive) {
                Some((ns, ne)) => {
                    self.select_range(ctx, ns, ne);
                    self.find_message = format!("已替换，下一个在第 {} 行", core::line_col(&self.text, ns).0);
                }
                None => {
                    self.select_range(ctx, cur, cur);
                    self.find_message = "已替换 1 处，没有更多匹配".to_owned();
                }
            }
        } else {
            self.do_find_next(ctx);
        }
    }

    fn do_replace_all(&mut self, ctx: &egui::Context) {
        let q = self.find_query.clone();
        if q.is_empty() {
            self.find_open = true;
            self.focus_find = true;
            self.toast("请先输入要查找的内容");
            return;
        }
        let repl = self.replace_text.clone();
        let (new_text, n) = core::replace_all(&self.text, &q, &repl, self.case_sensitive);
        if n == 0 {
            self.find_message = format!("找不到“{}”", q);
            self.toast("未找到匹配项");
            return;
        }
        let cur = self.cursor_or().min(core::char_count(&new_text));
        self.structural_begin();
        self.text = new_text;
        self.structural_commit();
        self.select_range(ctx, cur, cur);
        self.find_message = format!("已替换 {} 处", n);
        self.toast(format!("已替换 {} 处", n));
    }

    // ---------------------------------------------------------------------
    // 动作分发
    // ---------------------------------------------------------------------

    fn set_font_size(&mut self, size: f32) {
        self.font_size = size.clamp(MIN_FONT, MAX_FONT);
        self.toast(format!(
            "字号 {:.0}（{:.0}%）",
            self.font_size,
            self.font_size / DEFAULT_FONT * 100.0
        ));
    }

    fn run_action(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::New => self.request_pending(ctx, PendingAction::New),
            Action::Open => self.request_pending(ctx, PendingAction::Open),
            Action::Exit => self.request_pending(ctx, PendingAction::Exit),
            Action::Save => {
                self.do_save(ctx, false);
            }
            Action::SaveAs => {
                self.do_save(ctx, true);
            }
            Action::Undo => self.do_undo(ctx),
            Action::Redo => self.do_redo(ctx),
            Action::Cut => self.do_cut(ctx),
            Action::Copy => self.do_copy(ctx),
            Action::Paste => self.do_paste(ctx),
            Action::SelectAll => self.do_select_all(ctx),
            Action::Find => {
                self.find_open = true;
                self.focus_find = true;
            }
            Action::Replace => {
                self.find_open = true;
                self.focus_find = true;
            }
            Action::FindNext => self.do_find_next(ctx),
            Action::FindPrev => self.do_find_prev(ctx),
            Action::CloseFind => {
                self.find_open = false;
                self.find_message.clear();
                self.focus_editor = true;
            }
            Action::ReplaceOne => self.do_replace_one(ctx),
            Action::ReplaceAll => self.do_replace_all(ctx),
            Action::TimeDate => self.do_time_date(ctx),
            Action::ZoomIn => {
                let s = self.font_size + 1.0;
                self.set_font_size(s);
            }
            Action::ZoomOut => {
                let s = self.font_size - 1.0;
                self.set_font_size(s);
            }
            Action::ZoomReset => self.set_font_size(DEFAULT_FONT),
            Action::ToggleWrap => {
                self.wrap = !self.wrap;
                self.reset_scroll = true;
                self.toast(if self.wrap { "自动换行：开" } else { "自动换行：关" });
            }
            Action::ToggleTheme => {
                self.dark = !self.dark;
            }
            Action::SetEncoding(enc) => {
                if self.encoding != enc {
                    self.encoding = enc;
                    self.modified = true;
                    self.toast(format!("保存编码：{}", enc.label()));
                }
            }
            Action::SetEol(eol) => {
                if self.eol != eol {
                    self.eol = eol;
                    self.modified = true;
                    self.toast(format!("换行符：{}", eol.label()));
                }
            }
            Action::About => {
                self.about_open = true;
            }
        }
    }

    // ---------------------------------------------------------------------
    // 快捷键
    // ---------------------------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &egui::Context) -> Option<Action> {
        if self.pending.is_some()
            || self.error_message.is_some()
            || self.about_open
            || ctx.any_popup_open()
        {
            return None;
        }
        let editor_focused = ctx.memory(|m| m.has_focus(self.editor_id));
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let mut act: Option<Action> = None;
        let mut refocus = false;

        ctx.input_mut(|i| {
            // 注意：egui 的 consume_key 采用 matches_logically，会忽略“多余的”Shift，
            // 所以必须先匹配带 Shift 的具体快捷键，再匹配不带 Shift 的。
            if i.consume_key(cmd_shift, Key::S) {
                act = Some(Action::SaveAs);
            } else if i.consume_key(cmd, Key::S) {
                act = Some(Action::Save);
            }
            if i.consume_key(cmd, Key::N) {
                act = Some(Action::New);
            }
            if i.consume_key(cmd, Key::O) {
                act = Some(Action::Open);
            }
            if i.consume_key(cmd, Key::F) {
                act = Some(Action::Find);
            }
            if i.consume_key(cmd, Key::H) {
                act = Some(Action::Replace);
            }
            if i.consume_key(Modifiers::SHIFT, Key::F3) {
                act = Some(Action::FindPrev);
            } else if i.consume_key(Modifiers::NONE, Key::F3) {
                act = Some(Action::FindNext);
            }
            if i.consume_key(Modifiers::NONE, Key::F5) {
                act = Some(Action::TimeDate);
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                if self.find_open {
                    act = Some(Action::CloseFind);
                } else {
                    // 消耗 Esc，避免 egui 的 TextEdit 自行放弃焦点；若焦点已丢失则找回
                    refocus = true;
                }
            }
            // 字号缩放：Ctrl+= / Ctrl+- / Ctrl+0
            if i.consume_key(cmd, Key::Equals) || i.consume_key(cmd, Key::Plus) {
                act = Some(Action::ZoomIn);
            }
            if i.consume_key(cmd, Key::Minus) {
                act = Some(Action::ZoomOut);
            }
            if i.consume_key(cmd, Key::Num0) {
                act = Some(Action::ZoomReset);
            }
            // 仅在编辑器聚焦时接管撤销/重做/全选（查找框内保留它自己的行为）
            if editor_focused {
                if i.consume_key(cmd_shift, Key::Z) || i.consume_key(cmd, Key::Y) {
                    act = Some(Action::Redo);
                }
                if i.consume_key(cmd, Key::Z) {
                    act = Some(Action::Undo);
                }
                if i.consume_key(cmd, Key::A) {
                    act = Some(Action::SelectAll);
                }
            }
        });
        if refocus && !ctx.memory(|m| m.has_focus(self.editor_id)) {
            ctx.memory_mut(|m| m.request_focus(self.editor_id));
        }
        act
    }

    // ---------------------------------------------------------------------
    // 菜单栏
    // ---------------------------------------------------------------------

    fn menu_bar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action: Option<Action> = None;
        let bar_bg = self.bar_bg();
        let can_undo = self.undo.can_undo();
        let can_redo = self.undo.can_redo();
        let wrap = self.wrap;
        let dark = self.dark;
        let encoding = self.encoding;
        let eol = self.eol;
        let frame = egui::Frame::NONE.fill(bar_bg).inner_margin(egui::Margin {
            left: 8,
            right: 8,
            top: 4,
            bottom: 4,
        });

        egui::Panel::top("menu_bar")
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button("文件", |ui| {
                        if menu_item(ui, "新建", "Ctrl+N") {
                            action = Some(Action::New);
                            ui.close();
                        }
                        if menu_item(ui, "打开…", "Ctrl+O") {
                            action = Some(Action::Open);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "保存", "Ctrl+S") {
                            action = Some(Action::Save);
                            ui.close();
                        }
                        if menu_item(ui, "另存为…", "Ctrl+Shift+S") {
                            action = Some(Action::SaveAs);
                            ui.close();
                        }
                        ui.separator();
                        ui.menu_button("编码", |ui| {
                            for e in core::Encoding::ALL {
                                let selected = encoding == e;
                                if ui
                                    .add(egui::Button::new(e.label()).selected(selected))
                                    .clicked()
                                {
                                    action = Some(Action::SetEncoding(e));
                                    ui.close();
                                }
                            }
                        });
                        ui.menu_button("换行符", |ui| {
                            for (e, name) in [
                                (core::LineEnding::Crlf, "Windows (CRLF)"),
                                (core::LineEnding::Lf, "Unix (LF)"),
                            ] {
                                let selected = eol == e;
                                if ui
                                    .add(egui::Button::new(name).selected(selected))
                                    .clicked()
                                {
                                    action = Some(Action::SetEol(e));
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        if menu_item(ui, "退出", "Alt+F4") {
                            action = Some(Action::Exit);
                            ui.close();
                        }
                    });

                    ui.menu_button("编辑", |ui| {
                        if ui
                            .add_enabled(
                                can_undo,
                                egui::Button::new("撤销").shortcut_text("Ctrl+Z"),
                            )
                            .clicked()
                        {
                            action = Some(Action::Undo);
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                can_redo,
                                egui::Button::new("重做").shortcut_text("Ctrl+Y"),
                            )
                            .clicked()
                        {
                            action = Some(Action::Redo);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "剪切", "Ctrl+X") {
                            action = Some(Action::Cut);
                            ui.close();
                        }
                        if menu_item(ui, "复制", "Ctrl+C") {
                            action = Some(Action::Copy);
                            ui.close();
                        }
                        if menu_item(ui, "粘贴", "Ctrl+V") {
                            action = Some(Action::Paste);
                            ui.close();
                        }
                        if menu_item(ui, "全选", "Ctrl+A") {
                            action = Some(Action::SelectAll);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "查找…", "Ctrl+F") {
                            action = Some(Action::Find);
                            ui.close();
                        }
                        if menu_item(ui, "替换…", "Ctrl+H") {
                            action = Some(Action::Replace);
                            ui.close();
                        }
                        if menu_item(ui, "查找下一个", "F3") {
                            action = Some(Action::FindNext);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "时间/日期", "F5") {
                            action = Some(Action::TimeDate);
                            ui.close();
                        }
                    });

                    ui.menu_button("格式", |ui| {
                        if ui
                            .add(egui::Button::new("自动换行").selected(wrap))
                            .clicked()
                        {
                            action = Some(Action::ToggleWrap);
                            ui.close();
                        }
                        ui.separator();
                        if menu_item(ui, "放大", "Ctrl+=") {
                            action = Some(Action::ZoomIn);
                            ui.close();
                        }
                        if menu_item(ui, "缩小", "Ctrl+-") {
                            action = Some(Action::ZoomOut);
                            ui.close();
                        }
                        if menu_item(ui, "恢复默认字号", "Ctrl+0") {
                            action = Some(Action::ZoomReset);
                            ui.close();
                        }
                    });

                    ui.menu_button("视图", |ui| {
                        if ui
                            .add(egui::Button::new("深色模式").selected(dark))
                            .clicked()
                        {
                            action = Some(Action::ToggleTheme);
                            ui.close();
                        }
                    });

                    ui.menu_button("帮助", |ui| {
                        if menu_item(ui, "关于秒记", "") {
                            action = Some(Action::About);
                            ui.close();
                        }
                    });
                });
            });

        action
    }

    // ---------------------------------------------------------------------
    // 查找 / 替换面板
    // ---------------------------------------------------------------------

    fn find_panel(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action: Option<Action> = None;
        let bar_bg = self.bar_bg();
        let accent = self.accent();
        let frame = egui::Frame::NONE.fill(bar_bg).inner_margin(egui::Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 8,
        });

        let mut query_resp = None;
        let mut replace_resp = None;

        egui::Panel::bottom("find_panel")
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("查找");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.find_query)
                            .id(egui::Id::unique("miaojipad_find_query"))
                            .hint_text("要查找的内容")
                            .desired_width(170.0),
                    );
                    ui.label("替换为");
                    let r2 = ui.add(
                        egui::TextEdit::singleline(&mut self.replace_text)
                            .id(egui::Id::unique("miaojipad_replace_text"))
                            .hint_text("替换成…")
                            .desired_width(170.0),
                    );
                    if ui.button("查找下一个").clicked() {
                        action = Some(Action::FindNext);
                        self.keep_find_focus_once = true;
                    }
                    if ui.button("查找上一个").clicked() {
                        action = Some(Action::FindPrev);
                        self.keep_find_focus_once = true;
                    }
                    if ui.button("替换").clicked() {
                        action = Some(Action::ReplaceOne);
                        self.keep_find_focus_once = true;
                    }
                    if ui.button("全部替换").clicked() {
                        action = Some(Action::ReplaceAll);
                        self.keep_find_focus_once = true;
                    }
                    ui.checkbox(&mut self.case_sensitive, "区分大小写");
                    if ui.button("关闭").clicked() {
                        action = Some(Action::CloseFind);
                    }
                    query_resp = Some(r);
                    replace_resp = Some(r2);
                });
                if !self.find_message.is_empty() {
                    ui.add_space(2.0);
                    ui.label(RichText::new(&self.find_message).color(accent));
                }
            });

        if self.focus_find {
            self.focus_find = false;
            if let Some(r) = &query_resp {
                r.request_focus();
            }
        }
        let mut submit_next = false;
        let mut submit_replace = false;
        if let Some(r) = &query_resp {
            if r.lost_focus() && ui.ctx().input(|i| i.key_pressed(Key::Enter)) {
                action = Some(Action::FindNext);
                submit_next = true;
                self.keep_find_focus_once = true;
            }
        }
        if let Some(r) = &replace_resp {
            if r.lost_focus() && ui.ctx().input(|i| i.key_pressed(Key::Enter)) {
                action = Some(Action::ReplaceOne);
                submit_replace = true;
                self.keep_find_focus_once = true;
            }
        }
        // 关键：Enter 触发的“回车键/换行文本”事件必须清掉，
        // 否则同帧内焦点交还编辑器后，编辑器会把残留的换行事件当成一次输入，
        // 把刚选中的匹配项替换成空行。
        if submit_next || submit_replace {
            ui.ctx().input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Key {
                            key: Key::Enter,
                            ..
                        }
                    ) && !matches!(e, egui::Event::Text(t) if t == "\n" || t == "\r" || t == "\r\n")
                });
            });
        }
        action
    }

    // ---------------------------------------------------------------------
    // 状态栏
    // ---------------------------------------------------------------------

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let bar_bg = self.bar_bg();
        let muted = self.muted_color();
        let accent = self.accent();
        if self.status_dirty {
            let (line, col) = core::line_col(&self.text, self.cursor_or());
            self.status_line = line;
            self.status_col = col;
            self.status_chars = core::char_count(&self.text);
            self.status_dirty = false;
        }
        let (line, col, chars) = (self.status_line, self.status_col, self.status_chars);
        let zoom = (self.font_size / DEFAULT_FONT * 100.0).round();
        let frame = egui::Frame::NONE.fill(bar_bg).inner_margin(egui::Margin {
            left: 12,
            right: 12,
            top: 4,
            bottom: 4,
        });

        egui::Panel::bottom("status_bar")
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let small = TextStyle::Small.resolve(ui.style());
                    ui.label(RichText::new(format!("行 {}，列 {}", line, col)).font(small.clone()).color(muted));
                    ui.label(RichText::new("|").color(muted));
                    ui.label(RichText::new(format!("字符 {}", chars)).font(small.clone()).color(muted));
                    ui.label(RichText::new("|").color(muted));
                    ui.label(RichText::new(self.encoding.label()).font(small.clone()).color(muted));
                    ui.label(RichText::new("|").color(muted));
                    ui.label(RichText::new(self.eol.label()).font(small.clone()).color(muted));
                    ui.label(RichText::new("|").color(muted));
                    ui.label(RichText::new(format!("{:.0}%", zoom)).font(small.clone()).color(muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some((msg, at)) = &self.toast {
                            if at.elapsed() < Duration::from_secs_f32(TOAST_SECS) {
                                ui.label(RichText::new(msg).font(small.clone()).color(accent));
                            }
                        }
                        if self.modified {
                            ui.label(RichText::new("● 已修改").font(small.clone()).color(muted));
                        }
                    });
                });
            });
    }

    // ---------------------------------------------------------------------
    // 编辑器
    // ---------------------------------------------------------------------

    fn editor(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let editor_bg = self.editor_bg();
        let text_color = self.text_color();
        let font_size = self.font_size;
        let wrap = self.wrap;
        let editor_id = self.editor_id;
        let cursor_before = self.last_primary;
        let find_hl: Option<(usize, usize)> = if self.find_open {
            let (a, b) = self.current_selection();
            if b > a { Some((a, b)) } else { None }
        } else {
            None
        };
        let reset_scroll = std::mem::take(&mut self.reset_scroll);
        let scroll_target: Option<usize> = if std::mem::take(&mut self.scroll_to_sel) {
            self.selection.map(|(_, b)| b)
        } else {
            None
        };

        let mut text = std::mem::take(&mut self.text);

        let out = {
            let panel = egui::CentralPanel::default().frame(egui::Frame::NONE.fill(editor_bg));
            let inner = panel.show(ui, |ui| {
                let pad = egui::Frame::NONE.inner_margin(egui::Margin {
                    left: 16,
                    right: 16,
                    top: 10,
                    bottom: 10,
                });
                pad.show(ui, |ui| {
                    let avail = ui.available_size();
                    let mut area = if wrap {
                        egui::ScrollArea::vertical()
                    } else {
                        egui::ScrollArea::both()
                    };
                    area = area
                        .id_salt(if wrap {
                            "editor_scroll_wrap"
                        } else {
                            "editor_scroll_nowrap"
                        })
                        .auto_shrink([false, false]);
                    if reset_scroll {
                        area = area.vertical_scroll_offset(0.0);
                    }
                    area.show(ui, |ui| {
                        let desired_width = if wrap { avail.x.max(1.0) } else { f32::INFINITY };
                        let font = FontId::new(font_size, crate::fonts::editor_family());
                        // 自定义排版：关闭自动换行时强制无限宽（不折行），由横向滚动条负责滚动
                        let mut layouter =
                            |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                                let job = egui::text::LayoutJob::simple(
                                    buf.as_str().to_owned(),
                                    font.clone(),
                                    text_color,
                                    if wrap { wrap_width } else { f32::INFINITY },
                                );
                                ui.fonts_mut(|f| f.layout_job(job))
                            };
                        let out = egui::TextEdit::multiline(&mut text)
                            .id(editor_id)
                            .font(font.clone())
                            .text_color(text_color)
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .layouter(&mut layouter)
                            .desired_width(desired_width)
                            .min_size(egui::vec2(avail.x.max(1.0), avail.y.max(font_size * 1.8)))
                            .lock_focus(true)
                            .background_color(editor_bg)
                            .show(ui);
                        // egui 只在编辑器自身有焦点时才画选区；从查找栏跳转时焦点留在查找栏，
                        // 这里自行把命中范围高亮出来，让用户看清找到了哪里。
                        // （注意：未聚焦时 out.cursor_range 为 None，所以用我们自己记录的选区）
                        if let (true, Some((a, b))) =
                            (!ui.memory(|m| m.has_focus(editor_id)), find_hl)
                        {
                            if b > a {
                                let p0 =
                                    out.galley.pos_from_cursor(egui::text::CCursor::new(a));
                                let p1 =
                                    out.galley.pos_from_cursor(egui::text::CCursor::new(b));
                                let off = out.galley_pos.to_vec2();
                                let rect = egui::Rect::from_min_max(
                                    p0.left_top() + off,
                                    p1.right_bottom() + off,
                                );
                                // 用半透明色覆盖在文字上方，文字依然清晰可读
                                let c = ui.visuals().selection.bg_fill;
                                let hl = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 110);
                                ui.painter().with_clip_rect(out.text_clip_rect).rect_filled(
                                    rect.expand2(egui::vec2(1.0, 1.0)),
                                    2.0,
                                    hl,
                                );
                            }
                        }
                        // 把光标/选区滚动到可见区域（查找跳转、撤销恢复光标等）
                        if let Some(c) = scroll_target {
                            let p = out.galley.pos_from_cursor(egui::text::CCursor::new(c));
                            let rect = egui::Rect::from_min_size(
                                out.galley_pos + p.min.to_vec2(),
                                p.size(),
                            );
                            ui.scroll_to_rect(rect.expand(24.0), Some(egui::Align::Center));
                        }
                        out
                    })
                    .inner
                })
                .inner
            });
            inner.inner
        };

        self.text = text;

        if let Some(cr) = out.cursor_range {
            let a = cr.primary.index.0;
            let b = cr.secondary.index.0;
            if a != self.last_primary {
                self.status_dirty = true;
            }
            self.last_primary = a;
            self.selection = Some((a.min(b), a.max(b)));
        }

        // 打字检测：文字与上一帧同步副本不同 → 记录撤销点（连续打字会合并）
        if self.text != self.synced_text {
            let now = Instant::now();
            let newline_changed = self.text.bytes().filter(|b| *b == b'\n').count()
                != self.synced_text.bytes().filter(|b| *b == b'\n').count();
            let within = self
                .last_edit_at
                .map_or(false, |t| now.duration_since(t) < Duration::from_millis(TYPING_COALESCE_MS))
                && !newline_changed;
            let before = core::Snapshot {
                text: std::mem::replace(&mut self.synced_text, self.text.clone()),
                cursor: cursor_before,
            };
            self.undo.record_typing(before, within);
            self.last_edit_at = Some(now);
            self.modified = true;
            self.status_dirty = true;
        }

        if self.focus_editor {
            ctx.memory_mut(|m| m.request_focus(editor_id));
            self.focus_editor = false;
        }
    }

    // ---------------------------------------------------------------------
    // 弹窗
    // ---------------------------------------------------------------------

    fn unsaved_modal(&mut self, ctx: &egui::Context) {
        if self.pending.is_none() {
            return;
        }
        let name = self.display_name();
        let mut choice: Option<u8> = None; // 0=保存 1=不保存 2=取消
        egui::Modal::new(egui::Id::unique("miaojipad_unsaved_modal")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading("保存更改？");
            ui.add_space(8.0);
            ui.label(format!("是否保存对“{}”的更改？", name));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.button("保存").clicked() {
                    choice = Some(0);
                }
                if ui.button("不保存").clicked() {
                    choice = Some(1);
                }
                if ui.button("取消").clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                if self.do_save(ctx, false) {
                    if let Some(p) = self.pending.take() {
                        self.execute_pending(ctx, p);
                    }
                }
            }
            Some(1) => {
                self.modified = false;
                if let Some(p) = self.pending.take() {
                    self.execute_pending(ctx, p);
                }
            }
            Some(2) => {
                self.pending = None;
                self.focus_editor = true;
            }
            _ => {}
        }
    }

    fn error_modal(&mut self, ctx: &egui::Context) {
        let Some(msg) = self.error_message.clone() else {
            return;
        };
        let mut close = false;
        egui::Modal::new(egui::Id::unique("miaojipad_error_modal")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("提示");
            ui.add_space(8.0);
            ui.label(&msg);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.button("知道了").clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.error_message = None;
            self.focus_editor = true;
        }
    }

    fn about_modal(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let accent = self.accent();
        let mut close = false;
        egui::Modal::new(egui::Id::unique("miaojipad_about_modal")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(RichText::new(format!("{} {}", APP_NAME, VERSION)).color(accent));
            ui.add_space(6.0);
            ui.label("轻量级 Windows 记事本替代品");
            ui.label("Rust 编写 · OpenGL（GPU）渲染 · 秒开不卡顿");
            ui.add_space(8.0);
            ui.label("支持：新建 / 打开 / 保存 / 另存为 · 撤销 / 重做 · 剪切 / 复制 / 粘贴");
            ui.label("查找 / 替换 · 编码（UTF-8 / UTF-16 / GB18030）· 换行符 · 字号缩放");
            ui.label("自动换行 · 深色模式 · 拖放打开 · 状态栏行列与字数统计");
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.button("确定").clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.about_open = false;
            self.focus_editor = true;
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let star = if self.modified { "● " } else { "" };
        let title = format!("{}{} - {}", star, self.display_name(), APP_NAME);
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}

fn menu_item(ui: &mut egui::Ui, text: &str, shortcut: &str) -> bool {
    let mut b = egui::Button::new(text);
    if !shortcut.is_empty() {
        b = b.shortcut_text(shortcut);
    }
    ui.add(b).clicked()
}

/// 本地时间“YYYY-MM-DD HH:MM”。Windows 下直接调用 GetLocalTime，
/// 不依赖时区数据库，避免极端环境下 panic。
fn local_time_stamp() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut st = SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        unsafe { GetLocalTime(&mut st) };
        if st.wYear >= 1970 {
            return format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute
            );
        }
    }
    // 退化路径：纯算术按 UTC 计算，保证绝不崩溃
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (h, m) = (rem / 3600, (rem % 3600) / 60);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", y, mo, d, h, m)
}

fn friendly_io_error(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => "文件不存在或已被移动。".to_owned(),
        PermissionDenied => "没有访问权限（文件可能是只读的，或被其他程序占用）。".to_owned(),
        _ => e.to_string(),
    }
}

impl eframe::App for MiaojiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.apply_theme(&ctx);
        self.handle_close_request(&ctx);
        self.handle_dropped_files(&ctx);

        let mut action = self.handle_shortcuts(&ctx);
        if let Some(a) = self.menu_bar(ui) {
            action = Some(a);
        }
        if let Some(a) = action {
            self.run_action(&ctx, a);
        }
        if self.find_open {
            if let Some(a) = self.find_panel(ui) {
                self.run_action(&ctx, a);
            }
        }
        self.status_bar(ui);
        // 弹窗打开时，屏蔽会改写正文的文字输入与粘贴事件
        if self.pending.is_some() || self.error_message.is_some() || self.about_open {
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Text(_) | egui::Event::Paste(_))
                });
            });
        }
        self.editor(ui);

        self.unsaved_modal(&ctx);
        self.error_modal(&ctx);
        self.about_modal(&ctx);
        self.update_title(&ctx);

        if let Some((_, at)) = &self.toast {
            if at.elapsed() < Duration::from_secs_f32(TOAST_SECS) {
                ctx.request_repaint_after(Duration::from_millis(200));
            } else {
                self.toast = None;
            }
        }
    }
}