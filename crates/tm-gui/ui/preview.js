// 3D preview of a generated level. Tiles load nearest-first and appear as they
// arrive; meshes sharing a material are merged so a 100 km² level draws in
// about 2000 calls (ADR 0010).
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { MapControls } from 'three/addons/controls/MapControls.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';

const { invoke } = window.__TAURI__.core;
const BASE = navigator.userAgent.includes('Windows') ? 'http://level.localhost/' : 'level://localhost/';

let view = null; // { renderer, scene, camera, controls, level, out }

function setup(canvas) {
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(0xbfd3e6);
  scene.fog = new THREE.Fog(0xbfd3e6, 6000, 30000);
  scene.add(new THREE.HemisphereLight(0xffffff, 0x6b7a66, 1.6));
  const sun = new THREE.DirectionalLight(0xfff4e0, 2.2);
  sun.position.set(-0.6, 1, 0.4);
  scene.add(sun);
  const camera = new THREE.PerspectiveCamera(50, 1, 2, 60000);
  const controls = new MapControls(camera, canvas);
  controls.enableDamping = true;
  controls.maxPolarAngle = Math.PI * 0.47;
  const level = new THREE.Group();
  scene.add(level);
  view = { renderer, scene, camera, controls, level, out: null };
  const resize = () => {
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (!w || !h) return;
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
  };
  new ResizeObserver(resize).observe(canvas);
  const loop = () => {
    requestAnimationFrame(loop);
    if (!canvas.offsetParent) return; // hidden tab
    controls.update();
    renderer.render(scene, camera);
  };
  loop();
}

function isCollision(o) {
  return /colonly|_collision|^UCX_/.test(o.name) || /colonly|_collision/.test(o.parent?.name || '');
}

/// Merge every mesh that shares a material; per-chunk ground and instanced
/// meshes stay separate.
function merged(gltfScene) {
  const out = new THREE.Group();
  gltfScene.updateMatrixWorld(true);
  const groups = new Map();
  gltfScene.traverse((o) => {
    if (!o.isMesh || isCollision(o)) return;
    // EXT_mesh_gpu_instancing trees (unity and blender profiles) stay instanced: one call each.
    if (o.isInstancedMesh || /_ground$/.test(o.material.name)) {
      const m = o.isInstancedMesh ? new THREE.InstancedMesh(o.geometry, o.material, o.count) : new THREE.Mesh(o.geometry, o.material);
      if (o.isInstancedMesh) m.instanceMatrix = o.instanceMatrix;
      m.matrixAutoUpdate = false;
      m.matrix.copy(o.matrixWorld);
      out.add(m);
      return;
    }
    const g = o.geometry.clone().applyMatrix4(o.matrixWorld);
    for (const k of Object.keys(g.attributes)) if (!['position', 'normal', 'uv', 'color'].includes(k)) g.deleteAttribute(k);
    const key = o.material.uuid + '|' + Object.keys(g.attributes).sort().join() + (g.index ? 'i' : '');
    if (!groups.has(key)) groups.set(key, { mat: o.material, list: [] });
    groups.get(key).list.push(g);
  });
  for (const { mat, list } of groups.values()) {
    const g = mergeGeometries(list, false);
    if (g) out.add(new THREE.Mesh(g, mat));
  }
  return out;
}

export async function openPreview(out, canvas, status) {
  if (!view) setup(canvas);
  if (view.out === out) return;
  view.out = out;
  view.level.clear();
  status.textContent = 'Loading...';
  let manifest;
  try {
    manifest = await invoke('level_files', { out });
  } catch (err) {
    status.textContent = String(err);
    return;
  }
  // Frame the level from its chunk origins (glTF: x east, -z north).
  const size = manifest.chunk_size;
  const xs = manifest.chunks.map((c) => c.origin[0]);
  const ys = manifest.chunks.map((c) => c.origin[1]);
  const [x0, x1] = [Math.min(...xs), Math.max(...xs) + size];
  const [y0, y1] = [Math.min(...ys), Math.max(...ys) + size];
  const cx = (x0 + x1) / 2, cz = -(y0 + y1) / 2;
  const [hmin, hmax] = manifest.height_range;
  const extent = Math.max(x1 - x0, y1 - y0);
  view.controls.target.set(cx, (hmin + hmax) / 2, cz);
  view.camera.position.set(cx - extent * 0.25, hmax + extent * 0.85, cz + extent * 0.95);
  view.camera.far = extent * 6;
  view.scene.fog.near = extent * 1.2;
  view.scene.fog.far = extent * 4;
  view.camera.updateProjectionMatrix();

  let files = manifest.files.tiles
    ? manifest.files.tiles.map((t) => {
      const ox = t.chunks.reduce((s, c) => s + c[0], 0) / t.chunks.length * size;
      const oy = t.chunks.reduce((s, c) => s + c[1], 0) / t.chunks.length * size;
      return { file: t.file, d: Math.hypot(ox - cx, -oy - cz) };
    }).sort((a, b) => a.d - b.d).map((t) => t.file)
    : [manifest.files.level];
  const loader = new GLTFLoader();
  const t0 = performance.now();
  let done = 0;
  for (const f of files) {
    if (view.out !== out) return; // another level was opened meanwhile
    status.textContent = files.length > 1 ? `Loading tile ${done + 1} of ${files.length}...` : 'Loading level...';
    try {
      const g = await loader.loadAsync(BASE + f);
      if (view.out !== out) return;
      view.level.add(merged(g.scene));
    } catch (err) {
      status.textContent = `Could not load ${f}: ${err}`;
      return;
    }
    done++;
  }
  status.textContent = `Loaded in ${((performance.now() - t0) / 1000).toFixed(1)} s`;
  setTimeout(() => { if (view.out === out) status.textContent = ''; }, 4000);
}
