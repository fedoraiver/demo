# scene_assembly 测试

[测试指南](README.md)说明分层和执行边界。脚本覆盖与缺口见[应用自动化验收](app-acceptance.md)。

## 场景与无窗口验证

街区场景与物理检查见 [场景测试](../../src/scene_assembly/tests.rs)，在仓库根目录执行。

```powershell
cargo test --locked scene_assembly::tests
cargo test --locked character::tests
cargo test --locked physics::tests
```

场景测试在最小 `App / World` 中装配本地地形、玩家、相机和方块，等待发布出生点附近的建筑。检查地形与建筑共用网格纹理、粗细线间距、碰撞参数和北向地图的比例，并验证平整的地图地表和道路、区域贴图及立体建筑高度与颜色。验证四侧空气墙可命中、南侧墙可阻挡步行和跳跃、出生点接地及通过 E 拿放方块。瓦片回归检查按索引读取、邻近发布、远处卸载和会话清理。暂停和恢复保留场景，返回主菜单清理场景与建筑瓦片。

场景显示和生命周期的脚本覆盖与待实现条件见[菜单与暂停](app-acceptance.md#菜单与暂停)和[物理交互](app-acceptance.md#物理交互)。
