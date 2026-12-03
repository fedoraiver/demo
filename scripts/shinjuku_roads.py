"""从国土地理院道路中心线生成新宿离线地图的道路图层。"""

from __future__ import annotations

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
import gzip
import hashlib
import json
import math
from pathlib import Path
import sys
from threading import Lock
from urllib.error import URLError
from urllib.request import Request, urlopen

from shinjuku_terrain import ORIGIN, REPO, local_projection, write_atomically


ARCHIVE_URL = "https://cyberjapandata.gsi.go.jp/xyz/optimal_bvmap-v1/optimal_bvmap-v1.pmtiles"
CACHE = REPO / "tmp/shinjuku-roads"
OUTPUT = REPO / "assets/maps/shinjuku"
ZOOM = 16
PLAY_MARGIN_M = 25.0
MIN_EARTH_RADIUS_M = 6_300_000.0
COORDINATE_DECIMALS = 1
DOWNLOAD_WORKERS = 8
RANGE_ATTEMPTS = 3
RANGE_TIMEOUT_SECONDS = 30
ROAD_CODES = frozenset([2701, 2702, 2703, 2711, 2712, 2713, 2721, 2722, 2723, 2731, 2732, 2733])


class ArchiveRanges:
    """缓存同一档案快照的指定字节区间，不下载整个日本档案。"""

    def __init__(self, directory):
        self.directory = directory
        self.directory.mkdir(parents=True, exist_ok=True)
        self.snapshot = directory / "snapshot.json"
        self.identity = self.snapshot.read_text(encoding="utf-8") if self.snapshot.is_file() else None
        self.locks = {}
        self.lock = Lock()

    @lru_cache(maxsize=64)
    def get(self, offset, length):
        # 多个瓦片可能指向同一个目录区间，Windows 不允许替换正在读取的文件。
        with self.lock:
            lock = self.locks.setdefault((offset, length), Lock())
        with lock:
            return self.read_range(offset, length)

    def read_range(self, offset, length):
        path = self.directory / f"{offset}-{length}.bin"
        if path.is_file() and self.identity:
            data = path.read_bytes()
            if len(data) == length:
                return data
        last_error = None
        end = offset + length - 1
        request = Request(ARCHIVE_URL, headers={"Range": f"bytes={offset}-{end}"})
        for _ in range(RANGE_ATTEMPTS):
            try:
                with urlopen(request, timeout=RANGE_TIMEOUT_SECONDS) as response:
                    content_range = response.headers.get("Content-Range", "")
                    if response.status != 206 or not content_range.startswith(f"bytes {offset}-{end}/"):
                        raise RuntimeError(f"Server did not return the requested archive range {offset}-{end}")
                    identity = response.headers.get("ETag")
                    if not identity:
                        raise RuntimeError("PMTiles archive did not provide an ETag")
                    if self.identity and self.identity != identity:
                        raise RuntimeError("PMTiles archive changed. Use a fresh --cache-dir to import another snapshot.")
                    data = response.read(length + 1)
                if len(data) != length:
                    raise RuntimeError(f"Incomplete PMTiles archive range {offset}-{end}")
                if self.identity is None:
                    self.identity = identity
                    write_atomically(self.snapshot, identity.encode("utf-8"))
                write_atomically(path, data)
                return data
            except URLError as error:
                last_error = error
        raise RuntimeError(f"Failed to download PMTiles range {offset}-{end}: {last_error}")


def playable_bounds(building_index):
    index = json.loads(building_index.read_text(encoding="utf-8"))
    if tuple(index["origin"]) != ORIGIN:
        raise ValueError("Building origin differs from the Shinjuku terrain projection")
    lower, upper = index["bounds"]
    return (
        lower[0] - PLAY_MARGIN_M, lower[2] - PLAY_MARGIN_M,
        upper[0] + PLAY_MARGIN_M, upper[2] + PLAY_MARGIN_M,
    )


def source_tiles(bounds):
    """先用保守经纬度范围枚举瓦片，最终以本地米制范围裁剪。"""
    min_x, min_z, max_x, max_z = bounds
    origin_lon, origin_lat, _ = ORIGIN
    latitude_scale = math.degrees(1.0 / MIN_EARTH_RADIUS_M)
    south = origin_lat - max_z * latitude_scale
    north = origin_lat - min_z * latitude_scale
    longitude_scale = latitude_scale / math.cos(math.radians(max(abs(south), abs(north))))
    west = origin_lon + min_x * longitude_scale
    east = origin_lon + max_x * longitude_scale
    edge = 1 << ZOOM

    def tile_x(lon):
        return math.floor(edge * (lon + 180.0) / 360.0)

    def tile_y(lat):
        return math.floor(edge * (1.0 - math.asinh(math.tan(math.radians(lat))) / math.pi) / 2.0)

    return [
        (x, y)
        for x in range(tile_x(west), tile_x(east) + 1)
        for y in range(tile_y(north), tile_y(south) + 1)
    ]


def road_class(properties):
    feature_code = properties.get("vt_code")
    # 16 级瓦片也携带 17 级的替代几何。保留同一层级可避免平行重复。
    if feature_code not in ROAD_CODES or properties.get("vt_flag17") == 2:
        return None
    category = properties.get("vt_rdctg")
    if properties.get("vt_motorway") == 1 or category == "高速自動車国道等":
        return 3
    if category == "国道":
        return 2
    width = properties.get("vt_rnkwidth", "").replace(" ", "")
    if category == "都道府県道" or width in ("13m-19.5m未満", "19.5m以上"):
        return 1
    return 0


def line_parts(geometry):
    if geometry.geom_type == "LineString":
        if not geometry.is_empty:
            yield geometry
    elif geometry.geom_type in ("MultiLineString", "GeometryCollection"):
        for part in geometry.geoms:
            yield from line_parts(part)


def quantized_points(coordinates, bounds):
    scale = 10 ** COORDINATE_DECIMALS
    min_x, min_z, max_x, max_z = bounds
    lower = (math.ceil(min_x * scale), math.ceil(min_z * scale))
    upper = (math.floor(max_x * scale), math.floor(max_z * scale))
    result = []
    for point in coordinates:
        rounded = tuple(
            min(hi, max(lo, round(value * scale))) / scale
            for value, lo, hi in zip(point, lower, upper)
        )
        if not result or rounded != result[-1]:
            result.append(rounded)
    return tuple(result)


def unpack_roads(tile, raw, bounds, project):
    from mapbox_vector_tile import decode
    from shapely.geometry import LineString, box

    if raw is None:
        raise ValueError(f"Missing expected PMTiles tile {ZOOM}/{tile[0]}/{tile[1]}")
    if raw.startswith(b"\x1f\x8b"):
        raw = gzip.decompress(raw)
    layer = decode(raw, default_options={"y_coord_down": True}).get("RdCL")
    if not layer:
        return
    extent = layer["extent"]
    tile_rectangle = box(0.0, 0.0, extent, extent)
    play_rectangle = box(*bounds)
    tx, ty = tile
    edge = 1 << ZOOM

    def to_local(x, y):
        lon = (tx + x / extent) / edge * 360.0 - 180.0
        mercator_lat = math.pi * (1.0 - 2.0 * (ty + y / extent) / edge)
        lat = math.degrees(math.atan(math.sinh(mercator_lat)))
        east, _, south = project(lon, lat, ORIGIN[2])
        return east, south

    for feature in layer["features"]:
        kind = road_class(feature["properties"])
        if kind is None:
            continue
        geometry = feature["geometry"]
        if geometry["type"] == "LineString":
            paths = [geometry["coordinates"]]
        elif geometry["type"] == "MultiLineString":
            paths = geometry["coordinates"]
        else:
            raise ValueError(f"Unexpected RdCL geometry: {geometry['type']}")
        for path in paths:
            if len(path) < 2:
                continue
            # MVT 的周边缓冲区会在相邻瓦片内重复。先裁剪到原瓦片边界。
            clipped_to_tile = LineString(path).intersection(tile_rectangle)
            for part in line_parts(clipped_to_tile):
                line = LineString([to_local(*point) for point in part.coords])
                for within_play in line_parts(line.intersection(play_rectangle)):
                    points = quantized_points(within_play.coords, bounds)
                    if len(points) > 1:
                        yield kind, min(points, points[::-1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache-dir", type=Path, default=CACHE / "ranges")
    parser.add_argument("--building-index", type=Path, default=OUTPUT / "buildings.json")
    parser.add_argument("--output-dir", type=Path, default=OUTPUT)
    args = parser.parse_args()

    dependency_path = CACHE / "deps"
    if dependency_path.is_dir():
        sys.path.insert(0, str(dependency_path))
    from pmtiles.reader import Reader

    bounds = playable_bounds(args.building_index)
    tiles = source_tiles(bounds)
    ranges = ArchiveRanges(args.cache_dir)
    archive = Reader(ranges.get)
    if archive.header()["max_zoom"] < ZOOM:
        raise ValueError(f"Missing the expected PMTiles zoom level {ZOOM}")
    projection = local_projection()

    def read_tile(tile):
        raw = archive.get(ZOOM, *tile)
        return tuple(unpack_roads(tile, raw, bounds, projection))

    # executor.map 保持瓦片枚举顺序，重复片段跨瓦片统一去重。
    roads = set()
    with ThreadPoolExecutor(max_workers=DOWNLOAD_WORKERS) as executor:
        for tile_roads in executor.map(read_tile, tiles):
            roads.update(tile_roads)
    counts = Counter(kind for kind, _ in roads)
    if set(counts) != {0, 1, 2, 3}:
        raise ValueError(f"Missing expected Shinjuku road classes: {dict(counts)}")

    lines = [
        json.dumps({"class": kind, "points": points}, separators=(",", ":"))
        for kind, points in sorted(roads)
    ]
    data = ('{"version":1,"roads":[\n' + ",\n".join(lines) + "\n]}\n").encode("utf-8")
    args.output_dir.mkdir(parents=True, exist_ok=True)
    write_atomically(args.output_dir / "roads.json", data)
    print(f"PMTiles ETag {ranges.identity}")
    print(f"PMTiles tiles: {len(tiles)} at z{ZOOM}; roads by class: {dict(sorted(counts.items()))}")
    print(f"roads.json: {len(data)} bytes, SHA-256 {hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()

