# Bevy ECS 开发规范

修改代码前阅读本页，再按改动内容查阅对应的规范。Bevy API 以 [Cargo.lock](../../Cargo.lock) 锁定的版本为准。

| 改动内容 | 按需查阅 |
| --- | --- |
| `Entity`、`Component`、`Relationship`、`Resource`、`Local`、`NonSend` 或 Component Hook | [ECS 数据与 Component Lifecycle](data.md) |
| 选择纯成员函数或普通函数，判断是否值得提取共用逻辑 | [数据类型的纯成员函数](data.md#数据类型的纯成员函数) · [避免过度抽象](systems.md#避免过度抽象) |
| `SystemParam`、`Query`、Change Detection、按需运行 `System` 或共用接口 | [System 与接口设计](systems.md) |
| `Scene`、UI、`Entity` 层级、BSN、`Ready` 或 `Component` 装配 | [Scene 与 UI 装配规范](assembly.md) |
| `Schedule`、`SystemSet`、`Command` 生效时机或 `bevy_state` | [Schedule、Command 与 States](scheduling.md) |
| `Message`、集中处理请求、`Event`、`EntityEvent` 或 `Observer` | [ECS 通信](communication.md) |

[Bevy ECS 机制参考](reference.md)供排查内部行为或查找少用 API 时选读，包括 Event 派发、默认 Query Filter、Entity 复制和动态访问。

`App` 装配、默认 `Schedule` 和模块入口见 [Bevy App 与项目模块](../architecture/README.md)。项目状态、时钟和跨功能 `Schedule` 契约见 [应用流程](../architecture/game_flow.md)。
