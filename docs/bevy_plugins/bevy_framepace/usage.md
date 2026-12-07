# 接入与配置

## 安装依赖

项目关闭默认的 `framepace_debug` feature。应用从 workspace 继承已有的依赖声明。[Cargo.toml](../../../Cargo.toml)

```toml
bevy_framepace = { version = "0.23.0", default-features = false }
```

## 装配窗口应用

先安装提供 `RenderApp` 的 Bevy 插件，再安装 `FramepacePlugin`。`RenderApp` 必须已经存在。插件构建时插入默认的 `FramepaceSettings`，自定义设置在插件安装后写入。下面的窗口应用使用连续更新模式并配置 60 FPS 上限。[应用装配示例](../../../apps/game/src/lib.rs) · [FramepacePlugin 实现](https://github.com/aevyrie/bevy_framepace/blob/839004e6be1b76b1e9b60c6b5017e30b4452322b/src/lib.rs#L48-L75)

```rust
use bevy::{prelude::*, render::RenderApp, winit::WinitSettings};
use bevy_framepace::{FramepacePlugin, FramepaceSettings, Limiter};

fn main() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    if app.get_sub_app(RenderApp).is_some() {
        app.insert_resource(WinitSettings::continuous())
            .add_plugins(FramepacePlugin)
            .insert_resource(
                FramepaceSettings::default().with_limiter(Limiter::from_framerate(60.0)),
            );
    }
    app.run();
}
```

运行时通过 `ResMut<FramepaceSettings>` 更新 `limiter`。调用 `Limiter::from_framerate` 前确认帧率为有限正数，并确保其倒数能换算成非零的 `Duration`。已有非零目标间隔时直接使用 `Limiter::Manual(duration)`。策略选择和同步时机见[帧节奏与诊断](pacing.md)。[Limiter 源码](https://github.com/aevyrie/bevy_framepace/blob/839004e6be1b76b1e9b60c6b5017e30b4452322b/src/lib.rs#L123-L145)

项目将用户的 `max_fps` 转为 `Limiter::Manual`，由设置模块安排同帧同步。无窗验收使用自己的运行方式。配置入口与验证范围见[设置架构](../../architecture/settings.md#渲染限帧)和[设置测试](../../testing/settings.md)。
