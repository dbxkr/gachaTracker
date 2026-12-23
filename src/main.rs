#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
mod catalog;
mod model;
mod providers;
mod stats;
mod store;
mod update;
mod view;

#[cfg(windows)]
mod app;

fn main() {
    #[cfg(windows)]
    app::run();
    // 리눅스에서는 화면 테스트용 자료만 출력한다: GachaTracker <저장 폴더>
    #[cfg(not(windows))]
    if let Some(root) = std::env::args().nth(1) {
        println!("{}", view::state(&store::Store { root: root.into() }, None));
    }
}
