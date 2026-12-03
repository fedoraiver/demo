# 新宿区地图数据来源

建筑来源为东京都新宿区与日本国土交通省 Project PLATEAU 的 2025 年版 [新宿区 LOD2 建筑 3D Tiles](https://api.plateauview.mlit.go.jp/datacatalog/3dtiles/13104-bldg-lod2-notexture-2025/tileset.json)，地区代码 `13104`。数据集元数据见 [G 空间信息中心](https://www.geospatial.jp/ckan/dataset/plateau-13104-shinjuku-ku-2025)，利用条件见 [PLATEAU Site Policy](https://www.mlit.go.jp/plateau/site-policy/)。本项目将建筑重投影为米制几何，合并同一地物的重复层级表示，并生成俯视占用图。

地形使用 [PLATEAU-Terrain](https://docs.plateauview.mlit.go.jp/datasets/terrain/) 的 quantized-mesh 瓦片，署名 `PLATEAU | 国土地理院`。地形数据经重投影并焊接相邻瓦片的重复边界顶点。

> 地形データは、測量法に基づく国土地理院長承認（使用）R3JHs 778 を得て使用

道路来源为日本国土地理院的[最优化矢量瓦片](https://github.com/gsi-cyberjapan/optimal_bvmap)道路中心线 `RdCL`，道路数据截至 2026 年 10 月 1 日，PMTiles 快照 ETag 为 `8f362ed1d08130b73c6936bc72d0fc76-2015`。使用条款见[国土地理院内容利用规约](https://www.gsi.go.jp/kikakuchousei/kikakuchousei40182.html)。本项目将道路重投影、裁剪到地图范围并按道路分类绘制，画面中的线宽与高度用于地图呈现。[道路中心线包](roads.json)

数据入口与瓦片来源见[建筑索引](buildings.json)和[地形索引](terrain.json)。[重建流程](../../../docs/assets/shinjuku.md)
