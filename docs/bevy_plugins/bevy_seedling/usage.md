# Seedling 使用指南

以下步骤在独立的桌面 Bevy App 中播放一段音效。运行时需要可用的默认音频输出设备。

## 安装和装配

在独立应用的 `Cargo.toml` 中使用以下依赖。关闭 Bevy 默认 feature，并保留应用所需的 feature，避免启用 Bevy 自带的 `audio`。工作区内的现有应用使用 [Cargo.toml](../../../Cargo.toml) 中的共享依赖。

```toml
[dependencies]
bevy = { version = "=0.20.1", default-features = false, features = ["ui", "3d", "bevy_settings"] }
bevy_seedling = { version = "=0.9.0", default-features = false, features = ["cpal", "ogg", "wav", "reflect", "entity_names"] }
```

`cpal` 启用桌面输出后端，`ogg` 启用 Ogg Vorbis 解码，`wav` 启用 PCM WAV 解码。`reflect` 启用反射支持，`entity_names` 为相应的节点和采样实体补充 `Name`。 [Seedling 0.9.0 feature 定义](https://docs.rs/crate/bevy_seedling/0.9.0/source/Cargo.toml.orig)

在 `DefaultPlugins` 之后注册 `SeedlingPlugins`，使 `AssetServer` 可用于注册音频资源。启用 `cpal` 后，插件组包含 `CpalPlatformPlugin`，默认在 `PostStartup` 打开系统默认输出设备。如需设置设备，在流初始化前插入 `AudioStreamConfig<CpalConfig>`。 [CPAL 插件](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/platform/cpal/struct.CpalPlatformPlugin.html)

## 加载和播放一次音效

将 Ogg Vorbis 文件放在应用的 `assets/audio/ui/menu_confirm.ogg`，可使用仓库中已有的[确认音](../../../assets/audio/ui/menu_confirm.ogg)。`AssetServer::load` 的路径相对于资源根目录，返回的 `Handle<AudioSample>` 可直接交给 `SamplePlayer`。Seedling 等资源可用后再分配采样器。 [SamplePlayer](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/sample/struct.SamplePlayer.html)

```rust
use bevy::prelude::*;
use bevy_seedling::prelude::{AudioSample, SamplePlayer, SeedlingPlugins};

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, SeedlingPlugins))
        .add_systems(Startup, play_confirmation)
        .run();
}

fn play_confirmation(mut commands: Commands, assets: Res<AssetServer>) {
    let sample: Handle<AudioSample> = assets.load("audio/ui/menu_confirm.ogg");
    commands.spawn(SamplePlayer::new(sample));
}
```

将示例保存为独立应用的 `src/main.rs`，从该应用的根目录运行 `cargo run`。资源加载成功后应听到一次确认音。未指定池标签且未添加效果的采样进入默认图的 `DefaultPool`。 [默认池](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/pool/label/struct.DefaultPool.html)

一次性音效使用独立实体，默认在播放完成时由 `OnComplete::Despawn` 销毁。若在已有游戏实体上插入采样，可同时插入 `PlaybackSettings::default().remove()`，结束时清理播放组件并保留实体。使用 `.looping()` 可重复播放，使用 `PlaybackSettings` 的 `play()` 和 `pause()` 可控制播放。 [SamplePlayer 生命周期](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/sample/struct.SamplePlayer.html#lifecycle) · [PlaybackSettings](https://docs.rs/bevy_seedling/0.9.0/bevy_seedling/sample/struct.PlaybackSettings.html)

需要分组音量或排查无声时，参见[播放与混音参考](reference.md)。
