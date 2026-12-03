# Agent Note: 新宿区地图的 2D 与 3D 视图

Status: implemented

Archived: 2026-12-02

当前地图见[随缩放连续倾斜的地图](2026-12-02-continuous-district-map.md)。

## Problem

现有 M 键地图能查看全区建筑轮廓和人物位置，需要在同一入口看清局部布局与建筑高度。[街区探索记录](2026-12-01-district-exploration.md) · [Issue #36](https://github.com/fedoraiver/demo/issues/36)

## Decision

用户确认沿用现有新宿地形和建筑。2D 保持北向，3D 从倾斜视角呈现建筑高度。两种视图共用地图中心和比例，切换后可以接着浏览同一区域。

## Changes

- [地图 UI](../../architecture/ui.md#街区地图)提供模式切换、拖动、滚轮缩放和回到人物位置，沿用 M 键与玩法输入归属。玩家标记随人物位置更新。
- 3D 在后台合并离线建筑并复用地形网格，以单独的相机与渲染层绘制。3D 相机在切回 2D、关闭地图或退出运行状态时销毁。

## Alternatives considered

玩法场景只流送人物附近的瓦片。地图能浏览全区任意位置，因此在离屏场景中独立加载全区建筑。

## Consequences

2D 放大的细节受现有建筑占用图分辨率限制。首次切换到 3D 时等待全区网格准备，缓存由本次应用进程复用。

## Verification

[人物移动与镜头验收](../../testing/app-acceptance.md#人物移动与镜头)驱动地图缩放、拖动、旋转、切换、标记跟随和鼠标捕获交接，保留两种模式的离屏画面。原生窗口交互由用户实机确认。
