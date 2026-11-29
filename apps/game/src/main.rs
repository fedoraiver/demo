//! 运行普通窗口游戏。

use bevy::app::AppExit;
use demo::{SessionLogGuard, build_app};

fn main() -> AppExit {
    let mut app = build_app();
    // 运行器接管应用，日志守卫须保留到应用释放之后。
    let session = app
        .world_mut()
        .remove_non_send::<SessionLogGuard>()
        .expect("The app must contain its session log guard");
    let exit = app.run();
    drop(app);
    if let Err(error) = session.record_exit(&exit) {
        eprintln!("Failed to flush session log on exit: {error}");
        return AppExit::error();
    }
    exit
}
