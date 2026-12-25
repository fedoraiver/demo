# ECS 数据与 Component Lifecycle

## Entity、Component 与 Relationship

- 用 `Entity` 表示同一 `World` 内的身份。通过组合 `Component` 表达能力和状态。用 Marker Component 标记 `Entity`，并用 `With<T>`、`Without<T>` 等 Query Filter 选择目标。`Name` 用于诊断，具体 `Entity` 由 `Query`、`Relationship` 或当次输入提供。
- 项目代码创建的运行时 `Entity` 及其子 `Entity` 必须在初始 `Component` 或 `Scene` 组合中提供非空 `Name`，可用 BSN 的 `#name` 或 Required Components 提供。测试 fixture、第三方内部 `Entity` 和导入资产内部节点不受此项约束。
- `Entity` 自身的数据使用 `#[derive(Component)]` 的结构体或枚举。按职责、访问模式和生命周期组合与拆分 `Component`，通过组合复用行为。为同一业务状态保留明确的数据来源，优先复用适用的 Bevy `Component`，例如 `Transform`。
- 持久的跨 `Entity` 关联使用 Bevy 的 `Relationship` / `RelationshipTarget`，由 Bevy 维护反向索引。真实层级使用 `ChildOf` / `Children`。`Children` 使用 `linked_spawn`，销毁父 `Entity` 会递归销毁其子树。选择 `ChildOf` 时核对这些 `Entity` 是否共享该生命周期。其他关联使用表达业务含义的 `Relationship`，并定义目标销毁时的清理策略。普通 `Entity` 字段可以承载 `Message` 目标或 `Command` 参数等操作数据。执行时按需查询当前的 `Entity` 和 `Component`，避免长期持有其他 `Entity` 的 `Component` 引用。[ChildOf](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/hierarchy/struct.ChildOf.html) · [菜单背景清理示例](../../src/ui/tests.rs)

## Resource 与 Local

- `Resource` 是以 `World` 为作用域的单例 `Component`，`#[derive(Resource)]` 为类型实现这两个 trait。当数据归属于整个 `World` 且同类型至多一份时，使用 `Resource`，例如全局设置和全局索引。用 `Res<T>` / `ResMut<T>` 访问，`insert_resource` 会替换同类型的现有值。当前 `World` 只有一个玩家时，玩家自身的数据仍放在玩家的 `Component` 上，可用 `Single` 表达恰好匹配一个 `Entity` 的要求。各 `SubApp` 拥有各自的 `World` 和 `Resource` 实例。[Resource](https://docs.rs/bevy/0.20.1/bevy/ecs/resource/trait.Resource.html)
- 跨次运行的业务状态必须通过 `Component`、`Resource` 或 `Local<T>` 保存，并通过 `SystemParam` 访问。`System` 闭包只能捕获固定输入。其他 `System` 也需要访问的状态按数据归属放入 `Component` 或 `Resource`。只由同一个 `System` 实例跨次使用的状态用 `Local<T>`，例如日志采样时间或可复用的临时缓冲。`System` 停用期间，`Local` 保留原值。需要随 `Entity` 销毁或按应用状态清理的数据，应明确其生命周期和重置时机。
- 用 `init_non_send::<T>()` 初始化或 `insert_non_send` 插入只能在主线程访问的数据，通过 `NonSend<T>` 或 `NonSendMut<T>` 声明访问。如果 `System` 只需要固定在主线程运行，可以使用 `NonSendMarker`。项目用 `NonSendMut<NativePolicies>` 持有原生窗口守卫，相关线程和清理边界由窗口模块维护。[NonSendMarker](https://docs.rs/bevy/0.20.1/bevy/ecs/system/struct.NonSendMarker.html) · [原生窗口策略](../architecture/window_policy.md)

## 数据类型的成员函数与副作用边界

项目为 `Component`、`Resource` 和 `States` 类型自定义的成员函数必须遵守以下约定。其他 trait 要求类型实现 `Component` 或 `Resource` 时也适用，例如 `Relationship` 要求实现 `Component`。[`FromWorld::from_world`](../../src/ui/theme.rs) 等由 Bevy 定义的 trait 接口遵循各自的契约。

规则明确归属于某个类型时，可以写成该类型的成员函数。多个输入地位相当、规则没有明确归属时，保留模块内的普通函数。

| 用途 | 约定 | [`FirstPersonCamera`](../../src/first_person/mod.rs) 示例 |
| --- | --- | --- |
| 只读纯计算 | 查询、判定或派生值用 `&self`，不改变任何状态 | `transform` 根据相机参数和传入的角色位置计算 `Transform` |
| 确定性地更新自身 | 原地更新用 `&mut self`，只修改自身，例如限制取值范围或同步更新关联字段 | `apply_vertical_look` 按传入的角度增量更新 `pitch`，并限制俯仰范围 |

两类方法都只依赖自身数据和显式输入。给定相同的自身初值和输入，返回值和调用后的自身状态应相同。`&self` 本身不保证纯度。两类方法都不得查询 `World` 或产生外部副作用，包括直接或通过共享句柄修改其他对象、记录日志、读写文件、发送 `Message` 或提交 `Command`。

`System`、`Observer` 或 `Command` 负责取得读写权限、协调多个对象的更新并执行外部副作用。例如 [`on_camera_look`](../../src/first_person/camera.rs) 读取反转设置，算出角度增量后调用 `apply_vertical_look`，并按需记录日志。调用可变方法时还要注意[变更检测](systems.md#变更检测)的标记时机。

状态值的成员函数定义在实现 `States` 的类型上。以 [`AppState`](../../src/game_flow/mod.rs) 为例，Bevy 用 `State<AppState>` 这个 `Resource` 保存当前值，[状态转换](scheduling.md#bevy_state-与有限状态机)请求通过 `NextState<AppState>` 提交。

## Component Hook 与 Lifecycle Event

由所属模块的独立 Hook 函数维护 Component Lifecycle 的不变量，例如保持 `Component` 和索引对应。其他功能可通过 `Observer` 监听 Lifecycle Event，用 `On<Add<T>>`、`On<Insert<T>>`、`On<Discard<T>>`、`On<Remove<T>>` 或 `On<Despawn<T>>` 附加响应。需要在 `Schedule` 中批量处理 `Component` 新增或值变化时，使用 Change Detection。

| `Component` 操作 | Component Hook 执行顺序 |
| --- | --- |
| 首次附加 | `on_add`、`on_insert`，此时新值可读 |
| 覆盖已有值 | `on_discard` 在旧值丢弃前运行，随后 `on_insert` 读取新值 |
| 移除 `Component` 或成功 `take` | `on_discard`、`on_remove`，此时旧值仍可读 |
| 销毁 `Entity` | 对附带的 `Component` 依次执行 `on_despawn`、`on_discard`、`on_remove`，这三个阶段均可读旧值 |

- 优先通过 `#[component(on_… = hook)]` 为项目的 `Component` 声明 Component Hook。通过 `World::register_component_hooks` 配置时，在该类型进入任何 `Archetype` 前完成注册。Hook 使用 `DeferredWorld` 访问已有数据，结构修改通过其 `Commands` 排队。保持 Hook 短小，在 `Component` 首次插入前初始化依赖的 `Resource`。
- 跟踪 `Component` 是否存在时成对处理 `on_add` / `on_remove`。索引依赖 `Component` 值时成对处理 `on_insert` / `on_discard`。普通可变借用的原地写入走 Change Detection。需要确保每次写入都经过这对 Hook 时，使用 Immutable Component 约束写入路径，并通过插入替换或能触发相应 Hook 的接口更新。
- 普通 `spawn`、`insert`、`remove` 和 `despawn` 路径中，`Add` 和 `Insert` 先执行 Hook，`Discard`、`Remove` 和 `Despawn` 先执行 `Observer`。`World::modify_component` 保持 `Archetype`，依次执行 `Discard` Hook、`Discard` Observer、修改闭包、`Insert` Hook 和 `Insert` Observer。[Component Lifecycle](https://docs.rs/bevy/0.20.1/bevy/ecs/lifecycle/index.html) · [modify_component 实现](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_ecs/src/world/deferred_world.rs#L144-L230)
- 涉及排队的 `Command` 时，按 `Command` 生效时机判断数据的可见性。验证应覆盖实际影响不变量的写入和清理路径，包括首次插入、覆盖、移除、销毁及功能使用的专用修改入口。

### 读取移除记录

需要读取移除前的值或响应每一次移除时，在 Hook 或 `On<Remove<T>>` 中处理。只需在 `Schedule` 中批量处理移除或销毁记录时，用 [`RemovedComponents<T>`](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/lifecycle/struct.RemovedComponents.html) 读取失去该组件的 `Entity` ID。各读取方有独立的游标，读取时推进进度，记录中没有组件旧值。

移除记录的双缓冲独立于[普通消息](communication.md#消息的可见性与保留期)。每次 `App::update` 结束时，主世界通过 [`World::clear_trackers`](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_ecs/src/world/mod.rs#L1796-L1799) 轮换移除记录，即使本帧没有固定步。独立使用 `World` 时由调用方管理轮换。记录在写入后的第二次轮换时清除，读取方停用过久或只在 `FixedUpdate` 读取都可能漏读。[主世界更新](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_app/src/sub_app.rs#L579-L591) · [移除记录缓冲](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_ecs/src/lifecycle.rs#L522-L528)
