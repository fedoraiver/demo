# 新宿区离线地图导入

本指南供开发者从 PLATEAU 重建新宿区本地地图。随仓库提供的 `assets/maps/shinjuku/` 可直接用于离线运行。数据来源、署名与使用条件见[地图数据来源](../../assets/maps/shinjuku/ATTRIBUTION.md)。

## 重建资产

在仓库根目录使用支持原生 `fetch` 的 Node.js、npm 和 Python 3.11 或更新版本。首次执行需要网络。两个脚本各自缓存所需源瓦片，便于从同一数据快照重新生成。

```powershell
npm install --prefix tmp/shinjuku --no-save --ignore-scripts --no-audit --no-fund draco3dgltf@1.5.7
node scripts/import_plateau_shinjuku.cjs
python -B scripts/shinjuku_terrain.py
```

建筑导入器遍历发布瓦片树并保留新宿区整份 LOD2 建筑数据。父子瓦片中同一地物保留最细的表示，避免重复渲染和碰撞。地形导入器选择覆盖建筑及边缘缓冲区的完整地形瓦片，拼接接缝。建筑与地形使用同一个东、上、南米制坐标系。

## 验证输出

- `buildings.json` 记录建筑范围和各瓦片在 `buildings.bin` 的字节区间。`buildings-overview.bin` 是同一建筑数据的北向俯视占用图。
- `terrain.json` 记录地形完整覆盖范围和源瓦片校验值。`terrain.bin` 包含连续的地形三角网。
- 打包或移动游戏时复制整个 `assets/`，保留索引与对应数据文件。缺少文件或建筑与地形原点不一致时，游戏记录资产路径及原因并停止启动。

运行[场景测试](../testing/scene_assembly.md)检查几何装配、出生点地面与瓦片生命周期。[应用验收](../testing/app-acceptance.md#人物移动与镜头)通过离屏画面检查全区地图与实际场景。
