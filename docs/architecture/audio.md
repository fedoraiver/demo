# 音频运行时架构

源码入口见 [audio/](../../src/audio/mod.rs)。

## 声音请求与播放

`SoundRequest` 连接声音事件与播放端。当前 UI 发送 `MenuHover / MenuConfirm / MenuCancel`。真实焦点变化产生悬停反馈，集中请求入口只对已接受的语义操作发送确认或返回反馈。音量拖动期间合并采样，结束且最终数值改变时汇总确认请求。结束条件与丢弃边界见[声音事件](../assets/audio/events.md)。

`GameAudioPlugin` 安装 Seedling，管理音频加载、播放、混音与设备输出。嵌入的清单无效时停止预加载，并记录 `load_audio_manifest` 错误。菜单声音使用固定大小的 `UiPool` 采样池。排队和播放中的声音都以实体计入并发限制，播放完成后由 Seedling 销毁。Mix 处理加载错误并同步池总线增益，Playback 消费请求。菜单事件的冷却使用 `Time<Real>`，暂停期间仍能反馈。跨功能顺序见[调度与模拟边界](game_flow.md#调度与模拟边界)。

退出时，音频清理系统在 `Last` 的 `OnAppExitSystems` 中读取 `AppExit`，排在窗口退出系统之后、Seedling 的 Pool 之前。声音实体的销毁在采样池运行前生效，停止事件可在本帧的 Queue 和 Flush 阶段送往输出线程。

## 音量预览与混音

UI 在 Style 阶段发布 `AudioPreview.settings`，设置页分类切换保留预览，离页时清空。音频功能读取预览及 `GameSettings.audio`。池总线将默认基准增益、Master 音量与 UI 音量相乘，素材清单音量由各 `SamplePlayer` 应用。振幅倍率换算为分贝，零值使用 `Volume::SILENT`。池总线增益每帧同步，排队和播放中的声音共享当前混音。静音请求不占冷却与并发，恢复后不补播。

## 设备输出与依赖

工作区配置省略 Bevy 的 `audio` feature。普通游戏、检查器和无窗验收均由 Seedling 初始化默认设备。`StartStreamError` 记录为 `audio_device_unavailable`，应用继续运行。音频节点、采样池和输出事件同步依赖 `SampleRate`，其他系统错误沿用 Bevy 默认策略。自动化验收通过启动配置控制总音量。 [验收启动准备](../testing/README.md#自动化启动准备)

Seedling 和其依赖的 Firewheel 来自 crates.io，解析版本见 [Cargo.lock](../../Cargo.lock)。升级 Seedling 时核对 Bevy 兼容性并运行[音频无窗口验证](../testing/audio.md#音频无窗口验证)。

新增素材、事件与通道的接入要求，以及制作、来源与检查入口见 [音频管线](../assets/audio/README.md)，无窗口检查见 [音频验证](../testing/audio.md#音频无窗口验证)。

事件与素材映射见[声音事件](../assets/audio/events.md)。
