//! 可选的调试日志：只有设置了环境变量 `MIAOJIPAD_LOG=<文件路径>` 才会写文件，
//! 平时零开销。崩溃（panic）信息也会记到这里，方便排查。

use std::io::Write;
use std::sync::OnceLock;

static LOG_PATH: OnceLock<Option<String>> = OnceLock::new();

fn log_path() -> Option<&'static str> {
    LOG_PATH
        .get_or_init(|| std::env::var("MIAOJIPAD_LOG").ok())
        .as_deref()
}

pub fn write(msg: &str) {
    let Some(path) = log_path() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "[{:.3}] {}", uptime_secs(), msg);
    }
}

pub fn init_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_owned()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "未知 panic".to_owned()
        };
        write(&format!("PANIC @ {}: {}", location, payload));
    }));
}

fn uptime_secs() -> f64 {
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}