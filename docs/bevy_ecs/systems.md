# System 与接口设计

## System 与 Query

- 用职责明确的普通 Rust 函数编写 `System`，通过 `Query`、`Res`、`Commands` 等参数显式声明访问。一个 `System` 负责一个清晰的数据变换或流程步骤。需要独占 `&mut World` 的 `System` 应说明原因并限制访问范围。
- 只访问所需的 `Component` 和 `Resource`。只读访问用 `&T` / `Res<T>`，确需写入时才声明可变访问。`Query` 访问冲突用拆分 `System`、互斥的 Query Filter 或分时借用的 `ParamSet` 解决。禁止用 `unsafe` 或随意添加锁来绕过冲突。`ParamSet` 中的访问在 `System` 内分时借用，`Schedule` 仍使用各参数访问的并集来判断并行性。[ParamSet](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/system/struct.ParamSet.html)
- 同组 `Query` 字段在多个 `System` 复用，或元组位置难以表达字段职责时，使用 `#[derive(QueryData)]` 定义具名字段，字段名说明其在 `System` 中的作用。简短且用途明确的 `Query` 可用元组。筛选范围由调用处显式选择。多个 `System` 复用同一组选择条件时，可用 `#[derive(QueryFilter)]` 定义具名条件。跨 `Plugin` 重构更新到目标分支后，逐个 `Plugin` 核对必需与可选的 `Component`、读写权限、Query Filter、Change Detection 和执行顺序。[QueryData](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/query/trait.QueryData.html) · [QueryFilter](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/query/trait.QueryFilter.html)
- 只需要判断 `Component` 是否存在时用 `Has<T>` 取得布尔值，例如 `GroundSupport` 中的 `Has<Sensor>`。至少需要 `A` 或 `B` 之一且要访问其值时，可以用 `AnyOf<(&A, &B)>` 匹配，返回各自的 `Option`。[GroundSupport](../../src/character/queries.rs) · [AnyOf](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/query/struct.AnyOf.html)
- `Single<D, F>` 只在恰好匹配一个 `Entity` 时允许 `System` 运行，零个或多个匹配都会跳过。`Populated` 在零个匹配时跳过。`Option<Single<D, F>>` 把零个或多个匹配都转换为 `None`，让 `System` 可以继续运行。[Single](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/system/struct.Single.html) · [Populated](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/system/struct.Populated.html) · [Option 参数实现](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_ecs/src/system/system_param.rs#L1652-L1678)
- 需要区分缺少和重复匹配，或在查询失败时仍执行清理或回退时，用 `Query::single()` 的 `Result` 显式处理。菜单构建在窗口查询失败时回退到 `DESIGN_VIEWPORT`，指针处理在缺少有效窗口或光标时仍能清理按下状态。[菜单构建](../../src/ui/pages.rs) · [指针处理](../../src/ui/pointer.rs)
- 默认使用 Bevy 的 ECS 存储与 `Schedule` 机制，优先通过 `Query` 批量处理 `Entity`。避免逐帧扫描整个 `World`、无必要的分配和克隆以及高频增删 `Component`。使用 `Added<T>`、`Changed<T>`、Run Condition 或 `Message` 跳过可省略的工作，保留必要的连续更新。测量确认有收益后再调整 `Component` 存储、并行迭代或缓存策略。
- 在测试或持有 `World` 独占借用的入口中，单个 `Query` 可用 `World::query` 或 `query_filtered` 建立 `QueryState`，在同一 `World` 复用匹配状态。要手动获取一组 `SystemParam`，用 `SystemState<P>`。复用同一个 `SystemState` 可保留 Change Detection 的基线、`Local` 和 `MessageReader` 的读取进度。手动排入 `Commands` 时，在结束参数借用后用 `SystemState::apply(world)` 应用。[QueryState](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/query/struct.QueryState.html) · [SystemState](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/system/struct.SystemState.html) · [CarryRotationQuery 测试](../../src/item_interaction/tests.rs)

### 变更检测

`Changed<T>` 检查自该 `System` 上次运行以来的变更标记，新增的组件也会匹配。Bevy 不自动比较新旧值。声明可写的 `Query` 或 `ResMut<T>` 会影响调度，但仅取得 `Mut<T>` 或 `ResMut<T>` 并只读访问不会标记变更。

通过 `Mut<T>` 或 `ResMut<T>` 调用 `T` 的 `&mut self` 方法时，可变解引用会在进入方法体前标记变更。即使方法提前返回或写回相同的值，标记也已生效。例如通过 `ResMut<SettingsDraft>` 调用 [`set_volume`](../../src/settings/draft.rs) 时，返回 `false` 表示音量没变，草稿仍会被标记为已变更。

如果下游只应响应实际的值变化，按业务语义选择写入方式。即使只在部分分支写入，`System` 仍需声明写入访问。

- 更新字段时，可先只读判断，确需修改时再做可变解引用。例如 [`jump_characters`](../../src/character/motion.rs) 先读取 `jump_pending`，有请求才清除标志。[跳跃系统测试](../../src/character/tests.rs) 分别检查无请求和消费请求时 `CharacterIntent` 的变更标记。
- 替换整个值且 `PartialEq` 符合业务语义时，可用 [`set_if_neq`](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/change_detection/trait.DetectChangesMut.html#method.set_if_neq) 跳过相同值的写入和标记，例如[音量预览](../../src/ui/style.rs)。

`Added<T>` 和 [`Changed<T>`](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/query/struct.Changed.html) 逐个检查候选 `Entity` 的 change tick，成本随候选数量变化。按业务语义加入 `With<T>` 或 `Without<T>` 等 Archetype Filter 缩小候选范围。

## 错误处理

调用方需要根据失败原因回退或提示用户时，在调用点处理业务错误。例如[菜单处理设置请求](../../src/ui/requests.rs)时，根据 `apply_draft` 返回的 `DraftValidationError` 显示对应提示。

注册到 `Schedule` 的 `System` 可以返回 `Result`，把未在本地处理的错误交给 Bevy。默认处理器 [`match_severity`](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_ecs/src/error/handler.rs#L119-L138) 按错误级别处理，`Severity::Panic` 会触发 panic。

[`App::set_error_handler`](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_app/src/app.rs#L1471-L1499) 设置应用级的后备处理器，在同一个 `App` 上重复调用会 panic。项目已在[装配音频输出](../architecture/audio.md#设备输出与依赖)时设置该处理器。它对 `StartStreamError` 记录错误并允许应用继续运行，其他错误交回 `match_severity`。

## 按需运行 System

- 测试和诊断可用 `run_system_once` 或 `run_system_once_with` 按需运行 `System`。每次传入普通 Rust 函数都会创建独立的 `System` 实例，`Local`、Change Detection 的运行记录和 `MessageReader` 的进度各自重新初始化。需要跨调用保留这些状态时，用 `register_system` 注册并对同一个 `SystemId` 调用 `World::run_system` 或 `Commands::run_system`，或使用 `run_system_cached`。`World::run_system` 当场运行目标 `System`，`Commands::run_system` 排队等待应用。[RunSystemOnce](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/system/trait.RunSystemOnce.html) · [run_system_cached](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/world/struct.World.html#method.run_system_cached) · [单次运行示例](../../src/settings/tests.rs) · [注册运行示例](../../src/first_person/tests.rs)
- 验证多个 `System` 的执行顺序、Run Condition 或 Deferred Commands 的可见时机时，运行实际装配的 `Schedule`。[Schedule 与 Deferred Commands](scheduling.md#schedule-与-deferred-commands)

`Query` 的其他读取模式和 `System` 组合方式见 [Query 与 System 扩展](reference.md#query-与-system-扩展)。

## 共用规则与接口

本节适用于项目的普通 Rust 代码和 ECS 接口。

- 多个入口共享判定、校验、换算或更新规则时，优先复用归属模块提供的接口。需要提取时，按规则归属选择[数据类型的成员函数](data.md#数据类型的成员函数与副作用边界)或模块内的普通函数。Run Condition 和其他调用方共享判定时，提取共同的判定逻辑，各入口保留各自的数据访问与触发条件。
- 调用点越多，参数越应接近计算所需的值，优先使用纯函数，尽量减少 `Component` 读取、写入和其他副作用。读取多组 `Component`、修改 `World` 或执行显著副作用的操作应集中到少数由归属功能维护的执行入口。多个入口可各自提交请求，统一由归属方执行。
- 复用成组 ECS 参数时可以使用 `#[derive(SystemParam)]` 定义具名参数。保持类型和字段的可见性与实际调用范围一致。需要执行顺序或依赖其他 `System` 的流程通过 `Schedule`、`Component`、`Resource` 或 `Message` 协作，禁止直接调用其他 `System` 来隐式驱动流程。各 `System` 由所属 `Plugin` 注册。
- 接口名称表达调用方的意图。通过参数类型、返回值或文档说明单位、有效范围和结果，需区分失败原因时使用业务错误类型。合并规则时保留各入口的触发条件、反馈和特有策略，核对默认值、取整、边界和正常跳过等行为。
- 提交操作先校验，再写入状态并执行或排队所需副作用。存在延迟时，明确返回成功代表已经完成哪些步骤、何时生效，以及失败如何反馈。通过原有入口验证受影响的结果和边界。[按变更类型选择检查](../testing/README.md#按变更类型选择检查)

### 避免过度抽象

- 提取前先看调用方。多个入口必须遵守同一条规则时，集中维护这条规则。即使只有一个调用点，给复杂判定命名或把需要一同完成的修改集中起来也有价值。简单表达式在原处更易读时就地保留。
- 区分共同规则和写法相似的代码。若合并需要增加模式开关、可选参数或按调用方分支，优先只提取稳定的共同部分，把各自的策略留在调用处。不要为尚无实际用例的扩展预设泛型或 trait。
- 对照提取前后的完整调用路径。若新函数只转发参数，或新类型只让调用方打包后立即拆包，又没有说明单位、约束或职责，优先内联或复用已有接口。检查 `SystemParam`、`QueryData` 和 `Command` 时，同时核对实际访问范围、字段含义和副作用的生效时机。
