//! 秒记（MiaoJiPad）— 轻量原生 Windows 记事本替代品
//! Rust + egui/eframe（OpenGL GPU 渲染），无控制台窗口，秒开不卡顿。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod fonts;
mod icon;
mod log;

use eframe::egui;

fn main() -> eframe::Result {
    log::init_panic_hook();
    log::write("=== 秒记 启动 ===");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("未命名 - 秒记")
            .with_inner_size([940.0, 640.0])
            .with_min_inner_size([460.0, 300.0])
            .with_drag_and_drop(true)
            .with_icon(std::sync::Arc::new(icon::app_icon())),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        app::APP_NAME,
        options,
        Box::new(|cc| Ok(Box::new(app::MiaojiApp::new(cc)))),
    )
}