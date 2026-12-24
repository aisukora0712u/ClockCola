#![windows_subsystem = "windows"]
//! ClockCola 界面程序。`--background`：只在托盘里启动，不显示窗口。
mod gui;

fn main() {
    std::panic::set_hook(Box::new(|p| {
        let _ = std::fs::create_dir_all(clockcola::ipc::data_dir());
        let _ = std::fs::write(clockcola::ipc::data_dir().join("crash.log"), format!("{} {p}\n", env!("CARGO_PKG_VERSION")));
    }));
    gui::app::run(std::env::args().any(|a| a == "--background"));
}
