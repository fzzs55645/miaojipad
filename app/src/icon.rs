//! 程序图标：64×64 程序化绘制（蓝色渐变圆角方块 + 白色纸页与三条横线）。

use eframe::egui::{Color32, IconData};

fn rounded_rect_coverage(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hx = ((x1 - x0) * 0.5 - r).max(0.0);
    let hy = ((y1 - y0) * 0.5 - r).max(0.0);
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    let inside = dx.max(dy).min(0.0);
    let dist = outside + inside - r;
    (0.5 - dist).clamp(0.0, 1.0)
}

fn blend(dst: &mut [u8], i: usize, color: Color32, a: f32) {
    if a <= 0.0 {
        return;
    }
    let da = dst[i + 3] as f32 / 255.0;
    let oa = a + da * (1.0 - a);
    if oa <= 0.0 {
        return;
    }
    let sr = color.r() as f32;
    let sg = color.g() as f32;
    let sb = color.b() as f32;
    let dr = dst[i] as f32;
    let dg = dst[i + 1] as f32;
    let db = dst[i + 2] as f32;
    dst[i] = ((sr * a + dr * da * (1.0 - a)) / oa).round().clamp(0.0, 255.0) as u8;
    dst[i + 1] = ((sg * a + dg * da * (1.0 - a)) / oa).round().clamp(0.0, 255.0) as u8;
    dst[i + 2] = ((sb * a + db * da * (1.0 - a)) / oa).round().clamp(0.0, 255.0) as u8;
    dst[i + 3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
}

pub fn app_icon() -> IconData {
    const S: usize = 64;
    let mut rgba = vec![0u8; S * S * 4];

    for y in 0..S {
        for x in 0..S {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let i = (y * S + x) * 4;

            // 背景：蓝色渐变圆角方块
            let cov = rounded_rect_coverage(px, py, 2.0, 2.0, 62.0, 62.0, 14.0);
            if cov > 0.0 {
                let t = ((py - 2.0) / 60.0).clamp(0.0, 1.0);
                let r = (56.0 + (36.0 - 56.0) * t) as u8;
                let g = (128.0 + (88.0 - 128.0) * t) as u8;
                let b = (245.0 + (214.0 - 245.0) * t) as u8;
                blend(&mut rgba, i, Color32::from_rgb(r, g, b), cov);
            }

            // 白色纸页
            let page = rounded_rect_coverage(px, py, 18.0, 12.0, 46.0, 52.0, 4.5);
            blend(&mut rgba, i, Color32::from_rgb(255, 255, 255), page * 0.97);

            // 纸页上的三条蓝色横线
            let line_color = Color32::from_rgb(47, 111, 237);
            for (ly, lw) in [(23.0f32, 1.0f32), (31.0, 1.0), (39.0, 0.72)] {
                let line = rounded_rect_coverage(px, py, 23.0, ly, 23.0 + 18.0 * lw, ly + 3.0, 1.5);
                blend(&mut rgba, i, line_color, line);
            }
        }
    }

    IconData {
        rgba,
        width: S as u32,
        height: S as u32,
    }
}