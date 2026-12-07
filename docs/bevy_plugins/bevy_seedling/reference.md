# Seedling 播放与混音参考

## 采样池与路由

用 `PoolLabel` 派生池标签，在池实体上插入 `SamplerPool(Label)`，并将同一标签与 `SamplePlayer` 一起插入播放实体。池实体带有汇总池内信号的 `VolumeNode`。在默认音频图中，未显式连接输出的池接入 `MainBus`。 [SamplerPool](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/pool/struct.SamplerPool.html) · [默认连接实现](https://docs.rs/crate/bevy_seedling/0.9.0/source/src/edge/mod.rs)

```rust
use bevy::prelude::*;
use bevy_seedling::prelude::{PoolLabel, PoolSize, SamplePlayer, SamplerPool, VolumeNode};

#[derive(PoolLabel, Debug, Clone, PartialEq, Eq, Hash)]
struct EffectsPool;

fn spawn_effects_pool(mut commands: Commands) {
    commands.spawn((
        Name::new("Effects sampler pool"),
        SamplerPool(EffectsPool),
        PoolSize(4..=4),
        VolumeNode::from_decibels(-6.0),
    ));
}

fn play_effect(mut commands: Commands, assets: Res<AssetServer>) {
    commands.spawn((
        EffectsPool,
        SamplePlayer::new(assets.load("audio/ui/menu_confirm.ogg")),
    ));
}
```

`PoolSize` 设置采样器数量范围，此处固定为四个。池满时，新请求可能等待或按优先级和循环状态抢占采样器。`SampleQueueLifetime` 默认是 `100 ms`，从素材已加载且首次未分配到采样器后开始计时。等待超时进入 `OnComplete` 处理。需要限制排队与播放实体总数时，由调用方在生成实体前控制请求。 [队列分配实现](https://docs.rs/crate/bevy_seedling/0.9.0/source/src/pool/queue.rs) · [SampleQueueLifetime](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/sample/struct.SampleQueueLifetime.html)

## 播放增益

`SamplePlayer::with_volume` 设置单次播放的初始增益。播放中调整单个声音时，将 `VolumeNode` 加为该采样的效果。调整整组声音时，查询池实体的 `VolumeNode`，例如 `Query<&mut VolumeNode, With<SamplerPool<EffectsPool>>>`，再更新 `volume`。 [动态音量](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/#how-do-i-dynamically-change-a-samples-volume)

Firewheel 的 `Volume::Linear` 使用响度曲线。给定正的振幅倍率 `g` 时，用 `Volume::Decibels(20.0 * g.log10())` 表示相同增益，零值用 `Volume::SILENT`。`VolumeNode::min_gain` 决定低增益何时钳制为静音，`smooth_seconds` 决定增益变化的平滑时间。 [Firewheel 0.15.0 Volume 源码](https://docs.rs/crate/firewheel-core/0.15.0/source/src/dsp/volume.rs) · [VolumeNode](https://docs.rs/firewheel-nodes/0.15.0/firewheel_nodes/volume/struct.VolumeNode.html)

## 排查无声

| 现象 | 如何确认 |
| --- | --- |
| CPAL 初始化失败 | `PostStartup` 的流启动系统将 `StartStreamError` 交给 Bevy，只有启动成功才初始化 `SampleRate`。启动失败时，Seedling 0.9.0 无法通过其流重启路径恢复。项目的继续运行策略见[设备输出与依赖](../../architecture/audio.md#设备输出与依赖)。 |
| 句柄存在，采样仍未播放 | 检查 `Assets<AudioSample>` 是否包含该句柄，并读取 `AssetLoadFailedEvent<AudioSample>` 排查路径和解码错误。默认加载器在输出流启动后才完成注册。采样一直未加载时，池的等待超时尚未开始。 |
| 采样已加载但未出声 | 核对播放实体的池标签、池容量、`PlaybackSettings` 和总线路由。检查单次播放和池总线的音量，以及增益是否低于或等于 `VolumeNode::min_gain`。 |

设备和资源的初始化顺序见 [CPAL 后端源码](https://docs.rs/crate/bevy_seedling/0.9.0/source/src/platform/cpal.rs)和 [AudioSample 加载器源码](https://docs.rs/crate/bevy_seedling/0.9.0/source/src/sample/assets.rs)。
