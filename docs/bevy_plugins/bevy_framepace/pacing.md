# 帧节奏与诊断

## 选择 Limiter

| 策略 | 行为 |
| --- | --- |
| `Limiter::Auto` | 默认策略。在原生平台查询 Winit 窗口所在显示器的刷新率，以已查询到的最低刷新率计算目标间隔并让出取整余量。查询无结果时保留上一次间隔。 |
| `Limiter::Manual(Duration)` | 使用给定的目标帧间隔，适合用户指定上限的场景。 |
| `Limiter::Off` | 停用插件施加的帧间等待。 |

呈现模式、窗口更新策略和硬件负载也会影响观测帧率。对比不同上限时，同时核对窗口的 `PresentMode`、前后台更新模式和渲染耗时。项目使用 `AutoNoVsync` 请求关闭 VSync，实际呈现方式由平台支持决定。[目标间隔源码](https://github.com/aevyrie/bevy_framepace/blob/839004e6be1b76b1e9b60c6b5017e30b4452322b/src/lib.rs#L175-L228) · [窗口配置](../../../src/window_policy/mod.rs)

## 设置何时生效

主 World 的 `Update` 同步 `FramepaceSettings`，在原生平台把显示器检测结果或手动间隔写入共享的 `FrametimeLimit`。`RenderApp` 的 `RenderSystems::Cleanup` 依据已耗用时间和目标间隔决定本帧剩余等待，耗时达到目标时等待时长为零。限帧只调整渲染帧节奏，固定模拟由 `Time<Fixed>` 管理。[主 World 同步](https://github.com/aevyrie/bevy_framepace/blob/839004e6be1b76b1e9b60c6b5017e30b4452322b/src/lib.rs#L106-L121) · [渲染等待](https://github.com/aevyrie/bevy_framepace/blob/839004e6be1b76b1e9b60c6b5017e30b4452322b/src/lib.rs#L235-L278) · [项目时钟](../../architecture/game_flow.md#时钟与运行条件)

更新通过共享锁跨 World 生效。手动间隔每次 `Update` 都可重试。0.23.0 的策略代理仅在 `FramepaceSettings` 被标记变化时尝试写入，锁竞争可能使一次启停切换未同步，直到设置再次变化。排查时分别核对设置值、共享间隔与窗口实际帧率。[同步实现](https://github.com/aevyrie/bevy_framepace/blob/839004e6be1b76b1e9b60c6b5017e30b4452322b/src/lib.rs#L106-L121) · [间隔更新](https://github.com/aevyrie/bevy_framepace/blob/839004e6be1b76b1e9b60c6b5017e30b4452322b/src/lib.rs#L175-L208)

无窗口测试可以检查目标间隔及配置的生效顺序。窗口前后台的实际帧率通过有窗口环境验证。项目的检查入口和预期值见[设置测试](../../testing/settings.md)。
