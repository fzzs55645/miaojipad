//! 字体加载：优先使用系统自带的微软雅黑（Windows 11 必有），
//! 找不到或不可用时退回内置的文泉驿微米黑子集，保证中文永远能显示。

use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// 内置回退字体（文泉驿微米黑子集，覆盖 ASCII + 常用汉字/标点）
const EMBED_FONT: &[u8] = include_bytes!("../assets/cjk_subset.ttf");

pub fn editor_family() -> FontFamily {
    FontFamily::Name("editor".into())
}

fn looks_like_font(b: &[u8]) -> bool {
    b.len() > 64 * 1024
        && matches!(&b[..4], [0, 1, 0, 0] | b"OTTO" | b"ttcf" | b"true")
}

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "cjk_embed".to_owned(),
        Arc::new(FontData::from_static(EMBED_FONT)),
    );

    let mut main_name = "cjk_embed".to_owned();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_owned());
    let fonts_dir = format!("{windir}\\Fonts\\");
    for name in ["msyh.ttc", "msyh.ttf", "Deng.ttf", "simsun.ttc"] {
        let path = format!("{fonts_dir}{name}");
        if let Ok(bytes) = std::fs::read(&path) {
            if looks_like_font(&bytes) {
                fonts.font_data.insert(
                    "cjk_sys".to_owned(),
                    Arc::new(FontData::from_blob(Arc::new(bytes), 0)),
                );
                main_name = "cjk_sys".to_owned();
                break;
            }
        }
    }

    let system_ok = main_name != "cjk_embed";
    let families = [
        FontFamily::Proportional,
        FontFamily::Monospace,
        FontFamily::Name("editor".into()),
    ];
    for fam in families {
        let list = fonts.families.entry(fam).or_default();
        if system_ok && !list.iter().any(|n| n == &main_name) {
            list.push(main_name.clone());
        }
        if !list.iter().any(|n| n == "cjk_embed") {
            list.push("cjk_embed".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}