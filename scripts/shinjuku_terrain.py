"""离线生成与新宿建筑同坐标系的 PLATEAU 地面网格。"""

from __future__ import annotations

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
import json
import math
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
from urllib.error import URLError
from urllib.request import Request, urlopen


REPO = Path(__file__).resolve().parents[1]
TERRAIN = "https://tile.plateauview.mlit.go.jp/terrain/"
BUILDING_TILESET = (
    "https://api.plateauview.mlit.go.jp/datacatalog/3dtiles/"
    "13104-bldg-lod2-notexture-2025/tileset.json"
)
ORIGIN = (139.6888, 35.6897, 80.0)
# 发布的高层级可用范围不连续，14 级完整覆盖新宿且可常驻作为行走支撑。
LEVEL = 14
GROUND_MARGIN_M = 50
QUANTIZED_MAX = 32767
TILE_HEADER_SIZE = 88
WGS84_SEMI_MAJOR_M = 6378137.0
WGS84_FLATTENING = 1 / 298.257223563
WGS84_ECCENTRICITY_SQUARED = WGS84_FLATTENING * (2 - WGS84_FLATTENING)
TEMP_ROOT = REPO / "tmp"


def write_atomically(path, data):
    TEMP_ROOT.mkdir(exist_ok=True)
    with TemporaryDirectory(prefix="plateau-terrain-", dir=TEMP_ROOT) as temporary:
        staged = Path(temporary) / path.name
        staged.write_bytes(data)
        staged.replace(path)


def cached(url, path, *, headers=None):
    if path.is_file():
        return path.read_bytes()
    last_error = None
    for _ in range(3):
        try:
            with urlopen(Request(url, headers=headers or {}), timeout=30) as response:
                data = response.read()
            write_atomically(path, data)
            return data
        except URLError as error:
            last_error = error
    raise RuntimeError(f"Failed to download {url}: {last_error}")


def ecef(lon, lat, height):
    sin_lat, cos_lat = math.sin(lat), math.cos(lat)
    radius = WGS84_SEMI_MAJOR_M / math.sqrt(
        1 - WGS84_ECCENTRICITY_SQUARED * sin_lat * sin_lat
    )
    return (
        (radius + height) * cos_lat * math.cos(lon),
        (radius + height) * cos_lat * math.sin(lon),
        (radius * (1 - WGS84_ECCENTRICITY_SQUARED) + height) * sin_lat,
    )


def local_projection():
    lon, lat = map(math.radians, ORIGIN[:2])
    origin = ecef(lon, lat, ORIGIN[2])
    sin_lon, cos_lon = math.sin(lon), math.cos(lon)
    sin_lat, cos_lat = math.sin(lat), math.cos(lat)

    def project(longitude, latitude, height):
        x, y, z = ecef(math.radians(longitude), math.radians(latitude), height)
        dx, dy, dz = x - origin[0], y - origin[1], z - origin[2]
        radial = dx * cos_lon + dy * sin_lon
        return (
            -dx * sin_lon + dy * cos_lon,
            radial * cos_lat + dz * sin_lat,
            radial * sin_lat - dz * cos_lat,
        )

    return project


def unzigzag(values):
    current = 0
    for value in values:
        current += (value >> 1) ^ -(value & 1)
        if not 0 <= current <= QUANTIZED_MAX:
            raise ValueError("Invalid terrain vertex coordinate")
        yield current


def decode_tile(data):
    """读取 quantized-mesh 的顶点和逆时针三角形，保留源网格密度。"""
    if data.startswith(b"\x1f\x8b"):
        data = gzip.decompress(data)
    minimum_height, maximum_height = struct.unpack_from("<2f", data, 24)
    if not (
        math.isfinite(minimum_height) and math.isfinite(maximum_height)
        and minimum_height <= maximum_height
    ):
        raise ValueError("Invalid terrain height range")
    count, = struct.unpack_from("<I", data, TILE_HEADER_SIZE)
    cursor = TILE_HEADER_SIZE + 4
    coordinates = []
    for _ in range(3):
        values = struct.unpack_from(f"<{count}H", data, cursor)
        coordinates.append(list(unzigzag(values)))
        cursor += count * 2

    width, encoding = (4, "I") if count > 65536 else (2, "H")
    cursor = (cursor + width - 1) // width * width
    triangle_count, = struct.unpack_from("<I", data, cursor)
    cursor += 4

    indices = []
    highest = 0
    for value, in struct.iter_unpack("<" + encoding, data[cursor:cursor + triangle_count * 3 * width]):
        index = highest - value
        if not 0 <= index < count:
            raise ValueError("Invalid terrain triangle index")
        indices.append(index)
        highest += value == 0
    if len(indices) != triangle_count * 3:
        raise ValueError("Truncated terrain index array")

    return coordinates, indices, minimum_height, maximum_height


def mesh_tiles(tile_data, step):
    """按地理格点接合相邻瓦片的共享边界顶点。"""
    vertices, indices = [], []
    border_vertices = {}
    project = local_projection()
    for (x, y), data in tile_data:
        coordinates, local, min_height, max_height = decode_tile(data)
        vertex_map = []
        for u, v, h in zip(*coordinates):
            lon_index = x * QUANTIZED_MAX + u
            lat_index = y * QUANTIZED_MAX + v
            shared = u in (0, QUANTIZED_MAX) or v in (0, QUANTIZED_MAX)
            seam_key = (lon_index, lat_index)
            if shared and seam_key in border_vertices:
                vertex_map.append(border_vertices[seam_key])
                continue

            vertex_map.append(len(vertices))
            if shared:
                border_vertices[seam_key] = len(vertices)
            height = min_height + h / QUANTIZED_MAX * (max_height - min_height)
            vertices.append(project(
                lon_index * step / QUANTIZED_MAX - 180,
                lat_index * step / QUANTIZED_MAX - 90,
                height,
            ))
        indices.extend(vertex_map[index] for index in local)

    return vertices, indices, border_vertices


def covered_bounds(vertices, indices, border, x_range, y_range):
    """检查接缝连通性，计算投影后由地面覆盖的内接矩形。"""
    west = x_range.start * QUANTIZED_MAX
    east = x_range.stop * QUANTIZED_MAX
    south = y_range.start * QUANTIZED_MAX
    north = y_range.stop * QUANTIZED_MAX
    west_vertices = {index for (x, _), index in border.items() if x == west}
    east_vertices = {index for (x, _), index in border.items() if x == east}
    south_vertices = {index for (_, y), index in border.items() if y == south}
    north_vertices = {index for (_, y), index in border.items() if y == north}

    # 内部边应由两块三角形共享。开口只允许出现在下载范围的四条外沿。
    edge_count = Counter()
    for a, b, c in zip(indices[::3], indices[1::3], indices[2::3]):
        edge_count.update((tuple(sorted((a, b))), tuple(sorted((b, c))), tuple(sorted((c, a)))))
    sides = (west_vertices, east_vertices, south_vertices, north_vertices)
    for edge, count in edge_count.items():
        if count != 2 and not (count == 1 and any(side.issuperset(edge) for side in sides)):
            raise ValueError(f"Invalid terrain edge incidence {edge}: {count}")

    return [
        [
            max(vertices[index][0] for index in west_vertices),
            max(vertices[index][2] for index in north_vertices),
        ],
        [
            min(vertices[index][0] for index in east_vertices),
            min(vertices[index][2] for index in south_vertices),
        ],
    ]


def generate(cache_dir, output_dir):
    cache_dir.mkdir(parents=True, exist_ok=True)
    output_dir.mkdir(parents=True, exist_ok=True)
    layer = json.loads(cached(TERRAIN + "layer.json", cache_dir / "layer.json"))
    if (layer["scheme"], layer["projection"], layer["format"]) != ("tms", "EPSG:4326", "quantized-mesh-1.0"):
        raise ValueError("Unexpected PLATEAU terrain scheme, projection or format")
    building_info = json.loads(cached(BUILDING_TILESET, cache_dir / "building-tileset.json"))
    region = [
        math.degrees(coordinate)
        for coordinate in building_info["root"]["boundingVolume"]["region"][:4]
    ]
    west, south, east, north = region
    step = 180 / (1 << LEVEL)
    # 为城区外缘留出落脚区，只扩展下载选择，保留瓦片上的原始三角形。
    latitude_margin = math.degrees(GROUND_MARGIN_M / WGS84_SEMI_MAJOR_M)
    longitude_margin = latitude_margin / math.cos(math.radians(max(abs(south), abs(north))))
    x_range = range(
        math.floor((west + 180 - longitude_margin) / step),
        math.floor((east + 180 + longitude_margin) / step) + 1,
    )
    y_range = range(
        math.floor((south + 90 - latitude_margin) / step),
        math.floor((north + 90 + latitude_margin) / step) + 1,
    )
    tiles = [(x, y) for y in y_range for x in x_range]

    def download(tile):
        x, y = tile
        url = f"{TERRAIN}{LEVEL}/{x}/{y}.terrain"
        data = cached(
            url,
            cache_dir / f"{LEVEL}-{x}-{y}.terrain",
            headers={"Accept": "application/vnd.quantized-mesh,application/octet-stream;q=0.9"},
        )
        return tile, data

    with ThreadPoolExecutor(max_workers=6) as pool:
        tile_data = list(pool.map(download, tiles))

    vertices, indices, border = mesh_tiles(tile_data, step)
    triangle_count = len(indices) // 3
    geometry = bytearray(struct.pack("<II", len(vertices), triangle_count))
    for vertex in vertices:
        geometry.extend(struct.pack("<3f", *vertex))
    geometry.extend(struct.pack(f"<{len(indices)}I", *indices))

    bounds = [
        [bound(vertex[axis] for vertex in vertices) for axis in range(3)]
        for bound in (min, max)
    ]
    metadata = {
        "version": 1,
        "origin": ORIGIN,
        "bounds": bounds,
        "coverage_xz": covered_bounds(vertices, indices, border, x_range, y_range),
        "source": TERRAIN + "layer.json",
        "source_version": layer["version"],
        "source_coverage": BUILDING_TILESET,
        "source_coverage_degrees": region,
        "tile_level": LEVEL,
        "vertices": len(vertices),
        "triangles": triangle_count,
        "tile_sha256": {
            f"{LEVEL}/{tile[0]}/{tile[1]}": hashlib.sha256(data).hexdigest()
            for tile, data in tile_data
        },
    }
    write_atomically(output_dir / "terrain.bin", geometry)
    write_atomically(output_dir / "terrain.json", (json.dumps(metadata, indent=2) + "\n").encode("utf-8"))
    print(f"Terrain: {len(tiles)} tiles, {len(vertices):,} vertices, {triangle_count:,} triangles")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache-dir", type=Path, default=TEMP_ROOT / "shinjuku-terrain")
    parser.add_argument("--output-dir", type=Path, default=REPO / "assets/maps/shinjuku")
    args = parser.parse_args()
    generate(args.cache_dir, args.output_dir)


if __name__ == "__main__":
    main()
