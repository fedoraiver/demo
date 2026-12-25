# Bevy ECS 开发规范

修改代码前阅读本页，再按改动内容查阅对应的规范。Bevy API 以 [Cargo.lock](../../Cargo.lock) 锁定的版本为准。

| 改动内容 | 按需查阅 |
| --- | --- |
| `Entity`、`Component`、`Relationship`、`Resource`、`Local`、`NonSend` 或 Component Hook | [ECS 数据与 Component Lifecycle](data.md) |
| 选择成员函数或普通函数，判断是否值得提取共用逻辑 | [数据类型的成员函数与副作用边界](data.md#数据类型的成员函数与副作用边界) · [避免过度抽象](systems.md#避免过度抽象) |
| `SystemParam`、`Query`、Change Detection、按需运行 `System` 或共用接口 | [System 与接口设计](systems.md) · [错误处理](systems.md#错误处理) |
| `Scene`、UI、`Entity` 层级、BSN、`Ready` 或 `Component` 装配 | [Scene 与 UI 装配规范](assembly.md) |
| `Schedule`、`SystemSet`、`Command` 生效时机或 `bevy_state` | [Schedule、Command 与 States](scheduling.md) |
| `Message`、`Event`、`EntityEvent`、`Observer` 或跨阶段保留请求 | [通信选型](communication.md#通信选型) |
| 选择无窗口测试入口和断言时机 | [无窗口测试入口](../testing/README.md#无窗口测试入口) |

[Bevy ECS 机制参考](reference.md)供排查内部行为或查找少用 API 时选读，包括 Event 派发、默认 Query Filter、Entity 复制和动态访问。

`App` 装配、默认 `Schedule` 和模块入口见 [Bevy App 与项目模块](../architecture/README.md)。项目状态、时钟和跨功能 `Schedule` 契约见 [应用流程](../architecture/game_flow.md)。

## 按现象排查

| 现象 | 先检查什么 |
| --- | --- |
| `Commands::spawn` 已返回 ID，后续查询却找不到实体 | [生成命令在查询前应用了吗？](scheduling.md#schedule-与-deferred-commands) |
| 值没变，`Changed<T>` 却每帧都匹配 | [写入方是否做了可变解引用或写回相同的值？](systems.md#变更检测) |
| 消息有时晚到，恢复运行后还会漏读 | [是否先写后读？停用期间缓冲轮换了几次？](communication.md#消息的可见性与保留期) |
| 只在固定步读取时偶尔漏掉组件移除记录 | [两次读取之间主世界更新了几次？](data.md#读取移除记录) |
| 状态值没变，`OnEnter` 却再次运行 | [是否用 `set` 提交了同值请求？](scheduling.md#bevy_state-与有限状态机) |
| BSN 子树已装配，首次读到的 UI 尺寸仍不对 | [读取时本帧的 `UiSystems::Layout` 已经完成了吗？](assembly.md) |
