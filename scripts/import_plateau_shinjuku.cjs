#!/usr/bin/env node

// 缓存 PLATEAU 新宿区 2025 年建筑瓦片，再生成可随机读取的本地几何档案。
const fs = require('node:fs/promises');
const path = require('node:path');

const ROOT = path.resolve(__dirname, '..');
const CACHE = path.join(ROOT, 'tmp', 'shinjuku');
const OUTPUT = path.join(ROOT, 'assets', 'maps', 'shinjuku');
const SOURCE = 'https://api.plateauview.mlit.go.jp/datacatalog/3dtiles/13104-bldg-lod2-notexture-2025/tileset.json';
const ORIGIN = [139.6888, 35.6897, 80.0];
const REQUEST_LIMIT = 8;
const RETRY_LIMIT = 4;
const FETCH_TIMEOUT_MS = 30_000;
const OVERVIEW_SIZE = 1024;
const WGS84_AXIS_M = 6_378_137;
const WGS84_FLATTENING = 1 / 298.257223563;

async function cached(url, relativePath) {
  const target = path.join(CACHE, relativePath);
  try {
    return await fs.readFile(target);
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
  let failure;
  for (let attempt = 1; attempt <= RETRY_LIMIT; attempt++) {
    try {
      const reply = await fetch(url, { signal: AbortSignal.timeout(FETCH_TIMEOUT_MS) });
      if (!reply.ok) throw new Error(`HTTP ${reply.status}`);
      const data = Buffer.from(await reply.arrayBuffer());
      await fs.mkdir(path.dirname(target), { recursive: true });
      await fs.writeFile(`${target}.part`, data);
      await fs.rename(`${target}.part`, target);
      return data;
    } catch (error) {
      failure = error;
      if (attempt < RETRY_LIMIT) await new Promise((resolve) => setTimeout(resolve, attempt * 750));
    }
  }
  throw new Error(`Unable to cache ${url}: ${failure.message}`);
}

function sourceTiles(node, tiles, depth = 0) {
  const uri = node.content?.uri;
  if (node.transform) throw new Error(`Unexpected tileset transform: ${uri ?? '[empty tile]'}`);
  if (uri) {
    const match = /^data\/data(\d+)\.b3dm$/.exec(uri);
    if (!match) throw new Error(`Unexpected tile content: ${uri}`);
    tiles.push({ uri, depth, id: Number(match[1]) });
  }
  for (const child of node.children ?? []) sourceTiles(child, tiles, depth + 1);
}

async function download() {
  const wrapper = JSON.parse(await cached(SOURCE, 'wrapper.json'));
  const cmsTileset = wrapper.root.children[0].content.uri;
  const content = JSON.parse(await cached(cmsTileset, 'root.json'));
  const tiles = [];
  sourceTiles(content.root, tiles);
  if (new Set(tiles.map((tile) => tile.id)).size !== tiles.length || !tiles.length) {
    throw new Error('Empty tileset or duplicate tile paths');
  }
  tiles.sort((a, b) => a.id - b.id);
  let next = 0;
  let ready = 0;
  let bytes = 0;
  const worker = async () => {
    while (next < tiles.length) {
      const { uri } = tiles[next++];
      const tile = await cached(new URL(uri, cmsTileset), uri);
      bytes += tile.length;
      if (++ready % 100 === 0 || ready === tiles.length) console.log(`Cached ${ready}/${tiles.length} source tiles`);
    }
  };
  await Promise.all(Array.from({ length: REQUEST_LIMIT }, worker));
  console.log(`Source tileset: ${cmsTileset} (${tiles.length} b3dm tiles, ${bytes} bytes)`);
  return { cmsTileset, tiles, bytes };
}

function parseB3dm(buffer) {
  if (buffer.toString('ascii', 0, 4) !== 'b3dm' || buffer.readUInt32LE(4) !== 1
      || buffer.readUInt32LE(8) !== buffer.length) {
    throw new Error('Invalid b3dm header');
  }
  const batchJsonStart = 28 + buffer.readUInt32LE(12) + buffer.readUInt32LE(16);
  const batchBinStart = batchJsonStart + buffer.readUInt32LE(20);
  const glbStart = batchBinStart + buffer.readUInt32LE(24);
  const batch = JSON.parse(buffer.subarray(batchJsonStart, batchBinStart));
  if (!batch.gml_id?.length || batch._lod?.componentType !== 'BYTE' || batch._lod?.type !== 'SCALAR') {
    throw new Error('Expected PLATEAU feature IDs and binary LODs');
  }
  const lods = new Int8Array(buffer.buffer, buffer.byteOffset + batchBinStart + batch._lod.byteOffset,
    batch.gml_id.length);
  return { ids: batch.gml_id, lods, glb: buffer.subarray(glbStart) };
}

async function readTile(tile) {
  try {
    return parseB3dm(await fs.readFile(path.join(CACHE, tile.uri)));
  } catch (error) {
    throw new Error(`Cannot parse ${tile.uri}: ${error.message}`);
  }
}

function dracoPayload(glb) {
  if (glb.toString('ascii', 0, 4) !== 'glTF' || glb.readUInt32LE(4) !== 2
      || glb.toString('ascii', 16, 20) !== 'JSON') {
    throw new Error('Expected a glTF 2.0 binary model');
  }
  const jsonEnd = 20 + glb.readUInt32LE(12);
  const gltf = JSON.parse(glb.subarray(20, jsonEnd));
  const center = gltf.extensions?.CESIUM_RTC?.center;
  const meshIndex = gltf.nodes?.[0]?.mesh;
  const primitive = gltf.meshes?.[meshIndex]?.primitives?.[0];
  const compressed = primitive?.extensions?.KHR_draco_mesh_compression;
  if (center?.length !== 3 || gltf.nodes.length !== 1 || gltf.meshes.length !== 1
      || gltf.meshes[meshIndex].primitives.length !== 1 || primitive.mode !== 4 || !compressed
      || Object.keys(gltf.nodes[0]).some((key) => key !== 'mesh')) {
    throw new Error('Unexpected node or primitive layout in Shinjuku source model');
  }
  const view = gltf.bufferViews[compressed.bufferView];
  const start = jsonEnd + 8 + (view.byteOffset ?? 0);
  return { center, attributes: compressed.attributes, bytes: glb.subarray(start, start + view.byteLength) };
}

function decodeDraco(module, decoder, { attributes, bytes }) {
  const mesh = new module.Mesh();
  try {
    const status = decoder.DecodeArrayToMesh(bytes, bytes.length, mesh);
    if (!status.ok()) throw new Error(status.error_msg());

    function readArray(type, count, read) {
      const size = type.BYTES_PER_ELEMENT * count;
      const pointer = module._malloc(size);
      if (!pointer) throw new Error(`Draco allocation failed for ${size} bytes`);
      try {
        if (!read(size, pointer)) throw new Error('Cannot read Draco attribute or triangle indexes');
        return new type(module.HEAPU8.buffer, pointer, count).slice();
      } finally {
        module._free(pointer);
      }
    }

    const pointCount = mesh.num_points();
    const position = decoder.GetAttributeByUniqueId(mesh, attributes.POSITION);
    const batchId = decoder.GetAttributeByUniqueId(mesh, attributes._BATCHID);
    if (position.num_components() !== 3 || batchId.num_components() !== 1) {
      throw new Error('Invalid Draco vertex layout');
    }
    return {
      positions: readArray(Float32Array, pointCount * 3, (size, pointer) =>
        decoder.GetAttributeDataArrayForAllPoints(mesh, position, module.DT_FLOAT32, size, pointer)),
      batches: readArray(Uint32Array, pointCount, (size, pointer) =>
        decoder.GetAttributeDataArrayForAllPoints(mesh, batchId, module.DT_UINT32, size, pointer)),
      indices: readArray(Uint32Array, mesh.num_faces() * 3, (size, pointer) =>
        decoder.GetTrianglesUInt32Array(mesh, size, pointer)),
    };
  } finally {
    module.destroy(mesh);
  }
}

function localProjector() {
  const [lon, lat] = ORIGIN.map((degrees) => degrees * Math.PI / 180);
  const sinLat = Math.sin(lat);
  const cosLat = Math.cos(lat);
  const sinLon = Math.sin(lon);
  const cosLon = Math.cos(lon);
  const eccentricitySquared = WGS84_FLATTENING * (2 - WGS84_FLATTENING);
  const radius = WGS84_AXIS_M / Math.sqrt(1 - eccentricitySquared * sinLat * sinLat);
  const originX = (radius + ORIGIN[2]) * cosLat * cosLon;
  const originY = (radius + ORIGIN[2]) * cosLat * sinLon;
  const originZ = (radius * (1 - eccentricitySquared) + ORIGIN[2]) * sinLat;
  return (x, y, z, center) => {
    // glTF 按 Y-up 存储，3D Tiles 在应用 CESIUM_RTC 偏移前转换为 ECEF Z-up。
    const dx = center[0] + x - originX;
    const dy = center[1] - z - originY;
    const dz = center[2] + y - originZ;
    return [
      Math.fround(-sinLon * dx + cosLon * dy),
      Math.fround(cosLat * cosLon * dx + cosLat * sinLon * dy + sinLat * dz),
      Math.fround(sinLat * cosLon * dx + sinLat * sinLon * dy - cosLat * dz),
    ];
  };
}

function boundsOf(vertices) {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (let index = 0; index < vertices.length; index++) {
    const axis = index % 3;
    min[axis] = Math.min(min[axis], vertices[index]);
    max[axis] = Math.max(max[axis], vertices[index]);
  }
  if (![...min, ...max].every(Number.isFinite)) throw new Error('Invalid geometry bounds');
  return [min, max];
}

function convertTile(module, decoder, input, selected, project) {
  const payload = dracoPayload(input.glb);
  const { positions, batches, indices } = decodeDraco(module, decoder, payload);
  const vertices = [];
  const triangles = [];
  const welded = new Map();
  const remap = new Int32Array(batches.length);
  const found = new Uint8Array(selected.length);
  remap.fill(-1);

  function point(rawIndex) {
    if (remap[rawIndex] >= 0) return remap[rawIndex];
    const offset = rawIndex * 3;
    const x = positions[offset];
    const y = positions[offset + 1];
    const z = positions[offset + 2];
    const key = `${x},${y},${z}`;
    let index = welded.get(key);
    if (index === undefined) {
      index = vertices.length / 3;
      vertices.push(...project(x, y, z, payload.center));
      welded.set(key, index);
    }
    remap[rawIndex] = index;
    return index;
  }

  for (let index = 0; index < indices.length; index += 3) {
    const a = indices[index];
    const b = indices[index + 1];
    const c = indices[index + 2];
    const feature = batches[a];
    if (feature === undefined || feature >= input.ids.length || batches[b] !== feature || batches[c] !== feature) {
      throw new Error('Triangle spans invalid feature IDs');
    }
    if (selected[feature]) {
      triangles.push(point(a), point(b), point(c));
      found[feature] = 1;
    }
  }
  if (selected.some((include, index) => include && !found[index])) {
    throw new Error('A selected feature has no triangles');
  }
  return { vertices, triangles };
}

function encode(vertices, triangles) {
  const buffer = Buffer.allocUnsafe(8 + 4 * (vertices.length + triangles.length));
  buffer.writeUInt32LE(vertices.length / 3, 0);
  buffer.writeUInt32LE(triangles.length / 3, 4);
  let offset = 8;
  for (const value of vertices) offset = buffer.writeFloatLE(value, offset);
  for (const index of triangles) offset = buffer.writeUInt32LE(index, offset);
  return buffer;
}

function occupancy(tiles, bounds) {
  const result = Buffer.alloc(OVERVIEW_SIZE * OVERVIEW_SIZE);
  const [[minX, , minZ], [maxX, , maxZ]] = bounds;
  const scaleX = OVERVIEW_SIZE / (maxX - minX);
  const scaleZ = OVERVIEW_SIZE / (maxZ - minZ);
  for (const { vertices, triangles } of tiles) {
    const points = new Float32Array(2 * vertices.length / 3);
    for (let index = 0; index < vertices.length / 3; index++) {
      points[index * 2] = (vertices[index * 3] - minX) * scaleX;
      points[index * 2 + 1] = (vertices[index * 3 + 2] - minZ) * scaleZ;
    }
    for (let index = 0; index < triangles.length; index += 3) {
      const a = triangles[index] * 2;
      const b = triangles[index + 1] * 2;
      const c = triangles[index + 2] * 2;
      const ax = points[a], az = points[a + 1];
      const bx = points[b], bz = points[b + 1];
      const cx = points[c], cz = points[c + 1];
      const abx = bx - ax, abz = bz - az;
      const bcx = cx - bx, bcz = cz - bz;
      const cax = ax - cx, caz = az - cz;
      const area = abx * (cz - az) - abz * (cx - ax);
      if (Math.abs(area) < 0.0001) continue;
      const sign = Math.sign(area);
      const left = Math.max(0, Math.floor(Math.min(ax, bx, cx)));
      const right = Math.min(OVERVIEW_SIZE - 1, Math.floor(Math.max(ax, bx, cx)));
      const top = Math.max(0, Math.floor(Math.min(az, bz, cz)));
      const bottom = Math.min(OVERVIEW_SIZE - 1, Math.floor(Math.max(az, bz, cz)));
      // 将各边向外放宽半个像素方格的投影距离，保留小于像素的建筑屋顶。
      const abMargin = (Math.abs(abx) + Math.abs(abz)) * 0.5;
      const bcMargin = (Math.abs(bcx) + Math.abs(bcz)) * 0.5;
      const caMargin = (Math.abs(cax) + Math.abs(caz)) * 0.5;
      for (let row = top; row <= bottom; row++) {
        for (let col = left; col <= right; col++) {
          const x = col + 0.5, z = row + 0.5;
          if (sign * (abx * (z - az) - abz * (x - ax)) >= -abMargin
              && sign * (bcx * (z - bz) - bcz * (x - bx)) >= -bcMargin
              && sign * (cax * (z - cz) - caz * (x - cx)) >= -caMargin) {
            result[row * OVERVIEW_SIZE + col] = 255;
          }
        }
      }
    }
  }
  return result;
}

async function importBuildings({ cmsTileset, tiles, bytes: sourceBytes }) {
  const dependency = require.resolve('draco3dgltf', { paths: [CACHE] });
  const module = await require(dependency).createDecoderModule({});
  const decoder = new module.Decoder();
  const chosen = new Map();
  let featureOccurrences = 0;
  // 原瓦片按 REPLACE 展示。按地物 ID 选择最精细的表示，避免近处的多个块产生重复碰撞。
  for (const tile of tiles) {
    const { ids, lods } = await readTile(tile);
    featureOccurrences += ids.length;
    for (let index = 0; index < ids.length; index++) {
      const id = ids[index];
      const lod = lods[index];
      const previous = chosen.get(id);
      if (!previous || lod > previous.lod || (lod === previous.lod && tile.depth > previous.depth)) {
        chosen.set(id, { tileId: tile.id, depth: tile.depth, lod });
      }
    }
  }

  const project = localProjector();
  const bounds = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
  const overviewTiles = [];
  const records = [];
  let offset = 0;
  let vertexCount = 0;
  let triangleCount = 0;
  const packPath = path.join(CACHE, 'buildings.bin.part');
  const pack = await fs.open(packPath, 'w');
  try {
    for (const tile of tiles) {
      const input = await readTile(tile);
      const selected = input.ids.map((id) => chosen.get(id).tileId === tile.id);
      if (!selected.some(Boolean)) continue;
      let geometry;
      try {
        geometry = convertTile(module, decoder, input, selected, project);
      } catch (error) {
        throw new Error(`Cannot convert ${tile.uri}: ${error.message}`);
      }
      const tileBounds = boundsOf(geometry.vertices);
      for (let axis = 0; axis < 3; axis++) {
        bounds[0][axis] = Math.min(bounds[0][axis], tileBounds[0][axis]);
        bounds[1][axis] = Math.max(bounds[1][axis], tileBounds[1][axis]);
      }
      const chunk = encode(geometry.vertices, geometry.triangles);
      await pack.writeFile(chunk);
      records.push({ id: tile.id, bounds: tileBounds, offset, size: chunk.length });
      offset += chunk.length;
      vertexCount += geometry.vertices.length / 3;
      triangleCount += geometry.triangles.length / 3;
      overviewTiles.push(geometry);
    }
  } finally {
    await pack.close();
    module.destroy(decoder);
  }
  const mask = occupancy(overviewTiles, bounds);
  await fs.mkdir(OUTPUT, { recursive: true });
  const manifest = {
    version: 1, origin: ORIGIN, bounds, tiles: records,
    source: { url: SOURCE, tileset: cmsTileset, tile_count: tiles.length, byte_count: sourceBytes },
  };
  await fs.writeFile(path.join(CACHE, 'buildings-overview.bin.part'), mask);
  await fs.writeFile(path.join(CACHE, 'buildings.json.part'), `${JSON.stringify(manifest)}\n`);
  await fs.rename(packPath, path.join(OUTPUT, 'buildings.bin'));
  await fs.rename(path.join(CACHE, 'buildings-overview.bin.part'), path.join(OUTPUT, 'buildings-overview.bin'));
  await fs.rename(path.join(CACHE, 'buildings.json.part'), path.join(OUTPUT, 'buildings.json'));
  console.log(`Converted ${chosen.size}/${featureOccurrences} feature occurrences into ${records.length} tiles, `
    + `${vertexCount} vertices, ${triangleCount} triangles, ${offset} packed bytes`);
  console.log(`Local X/Y/Z bounds: ${JSON.stringify(bounds)}`);
}

async function main() {
  await importBuildings(await download());
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
