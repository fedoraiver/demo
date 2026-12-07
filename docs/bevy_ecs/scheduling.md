# Schedule、Command 与 States

## Schedule 与 Deferred Commands

- 使用 `add_systems` 注册 `System`。启动初始化使用 `Startup`，逐帧逻辑使用 `Update`，固定时间步模拟使用 `FixedUpdate` 和对应的时间步数据。初始化、退出和 `Entity` 清理与实际生命周期对应。
- 同一 `Schedule` 内的先后依赖用 `.before()`、`.after()` 或 `.chain()` 明确表达，跨功能优先通过 `configure_sets` 配置公开 `SystemSet` 之间的顺序。`.in_set()` 只指定归属，`.run_if()` 指定执行条件，注册顺序、元组顺序和数据访问冲突也不会建立依赖。顺序配置的两端都需注册到相应的 `Schedule`。跨 `Schedule` 的协作以实际执行阶段为准。
- 生成或销毁 `Entity`、增删 `Component` 等结构修改优先使用 `Commands`。`Commands::spawn` 可立即提供预分配的 `Entity` ID，`Query` 在 `Command` 应用前仍看到原来的结构。后续 `System` 依赖 `Command` 的结果时，在生产者与消费者之间建立顺序与同步点。默认自动同步配置下，常规顺序依赖可插入 `ApplyDeferred`。自定义 `Schedule`、关闭自动插入或使用 `.chain_ignore_deferred()` 等跳过同步的依赖时，显式核对同步点。[Commands::spawn](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/system/struct.Commands.html#method.spawn) · [ApplyDeferred](https://docs.rs/bevy/0.20.1/bevy/ecs/schedule/struct.ApplyDeferred.html)
- 手动操作 `World` 时，按调用入口确认 `Command` 的应用时机。`World::flush` 应用已进入 `World` 队列的操作。经 `SystemState` 获取的 `Commands` 仍在参数缓冲区时，通过 `SystemState::apply(world)` 应用。[World::flush](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/world/struct.World.html#method.flush) · [SystemState::apply](https://docs.rs/bevy_ecs/0.20.1/bevy_ecs/system/struct.SystemState.html#method.apply)
- 简单的单步修改直接使用 Bevy 内建的 `Command`。需要复用或以业务名称封装的 `World` 修改，尤其是必须一同完成的多步结构修改，优先定义具名 `Command`，通过 `commands.queue(...)` 提交。参数只携带操作所需数据，`apply` 在同步点独占访问 `World`。`Command` 应保持短小，复杂计算和耗时工作交由 `Schedule` 中负责该工作的 `System`。
- 在 `Command` 应用时复核 `Entity`、`Component` 和业务前置条件，处理排队后目标失效、重复请求及其他写入。先完成可能失败的检查，明确跳过与报错条件，保证失败后状态可用。排队成功表示请求已经提交，实际修改结果以应用为准。[Command](https://docs.rs/bevy/0.20.1/bevy/ecs/system/trait.Command.html)

## bevy_state 与有限状态机

- 以 `World` 为作用域的有限状态机用 `bevy_state` 建模。用 `#[derive(States)]` 声明 `States` 类型，用 `StatesPlugin` 和 `init_state::<S>()` 装配 `Schedule` 与初始值，通过 `State<S>` 读取当前值，用 `NextState<S>` 提交转换。各 `Entity` 独立演进的状态存为 `Component`，合法转换由归属 `System` 统一处理。
- `NextState<S>` 保存一个待生效的请求，由 `StateTransition` 对应的 `Schedule` 取出。`Commands::set_state` 排队写入这个槽。同一次 `StateTransition` 前的多个请求以最后生效的写入为准，调用方应通过一个入口校验合法转换并仲裁冲突。[NextState](https://docs.rs/bevy_state/0.20.1/bevy_state/state/enum.NextState.html) · [CommandsStatesExt](https://docs.rs/bevy_state/0.20.1/bevy_state/commands/trait.CommandsStatesExt.html)
- `StatesPlugin` 默认在 `PreStartup` 前运行启动时的 `StateTransition`，每帧在 `PreUpdate` 后运行常规转换。在默认顺序下，`Update` 写入的 `NextState<S>` 最早在下一次 `StateTransition` 生效。[StatesPlugin](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_state/src/app.rs#L327-L339) · [项目执行顺序](../architecture/game_flow.md#调度与模拟边界)
- `OnExit(A)` 运行时，转换已写入目标 `State<S>`。如果转换移除了对应的 `State<S>`，例如 `SubStates` 随上层状态退出，该值此时已不存在。需要退出前的值时，读取 `PreviousState<S>` 或本次 `StateTransitionEvent<S>` 的 `exited` 字段。[StateTransition 的写入顺序](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_state/src/state/transitions.rs#L138-L230)
- 同值请求通过 `set` 可重新运行 `OnExit` 和 `OnEnter`。单独使用 `set_if_different` 提交同值请求可跳过这两个 `Schedule`，但仍会记录 `StateTransitionEvent` 并运行匹配的 `OnTransition`。同一个目标已经通过 `set` 排队时，`set_if_different` 保留该请求。
- 用 `in_state` 将 `System` 的运行限制在指定的 `State`。`StateTransition` 应用本次转换及其依赖后，按 `OnExit`、`OnTransition`、`OnEnter` 的顺序执行对应工作。依赖上层 `State` 且仍能独立切换时可使用 `SubStates`，完全由其他 `State` 推导时可使用 `ComputedStates`。存在依赖时先应用来源再应用依赖，`OnExit` 先执行依赖方，`OnEnter` 则先执行来源。[转换阶段](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_state/src/state/transitions.rs#L217-L291) · [依赖顺序](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_state/src/state/state_set.rs#L126-L137)
- 按 `State` 的进入与退出管理 `Entity` 的创建和清理。`DespawnOnExit<S>` 和 `DespawnOnEnter<S>` 分别在退出和进入阶段读转换记录，排队清理匹配的 `Entity`。内置清理与 `OnExit` 或 `OnEnter` 处在同一阶段，彼此没有显式顺序。需要在销毁前读取目标时，在同一 `OnExit` 或 `OnEnter` 中明确安排读取和清理的顺序，并由该流程负责销毁。[内置清理注册](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_state/src/app.rs#L244-L275) · [State-scoped components](https://docs.rs/bevy_state/0.20.1/bevy_state/state_scoped/)

转换记录、依赖求值和固定时间步的接口见 [StateTransition 与固定时间步](reference.md#statetransition-与固定时间步)。
