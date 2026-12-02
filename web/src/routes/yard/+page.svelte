<script lang="ts">
  // 3D yard preview: every fixture node is a point coloured by live output.
  import { onDestroy, onMount } from 'svelte';
  import * as THREE from 'three';
  import { api } from '$lib/api';
  import { live } from '$lib/live.svelte';

  let host: HTMLDivElement;
  let stop = () => {};
  let empty = $state(false);

  onMount(async () => {
    const layout = await api('/api/layout').catch(() => ({ fixtures: [] }));
    if (!layout.fixtures.length) { empty = true; return; }
    const scene = new THREE.Scene();
    scene.background = new THREE.Color('#14182b');
    const camera = new THREE.PerspectiveCamera(45, host.clientWidth / host.clientHeight, 0.1, 500);
    const renderer = new THREE.WebGLRenderer({ antialias: true });
    renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
    renderer.setSize(host.clientWidth, host.clientHeight);
    host.appendChild(renderer.domElement);

    const ground = new THREE.Mesh(new THREE.PlaneGeometry(200, 200), new THREE.MeshBasicMaterial({ color: '#10142a' }));
    ground.rotation.x = -Math.PI / 2;
    ground.position.y = -0.01;
    scene.add(ground);

    // One Points object per fixture; colours come from the devices it maps to.
    const fixtures: { pts: THREE.Points; map: any[]; n: number }[] = [];
    const box = new THREE.Box3();
    for (const f of layout.fixtures) {
      const n = f.nodes.length;
      const pos = new Float32Array(n * 3);
      f.nodes.forEach((p: any, i: number) => { pos.set([p.x, p.y, p.z ?? 0], i * 3); box.expandByPoint(new THREE.Vector3(p.x, p.y, p.z ?? 0)); });
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.BufferAttribute(pos, 3));
      g.setAttribute('color', new THREE.BufferAttribute(new Float32Array(n * 3), 3));
      const pts = new THREE.Points(g, new THREE.PointsMaterial({ size: n > 1 ? 0.22 : 0.6, vertexColors: true, sizeAttenuation: true }));
      scene.add(pts);
      fixtures.push({ pts, map: f.map, n });
    }
    const c = box.getCenter(new THREE.Vector3());
    const size = box.getSize(new THREE.Vector3()).length() || 10;
    let angle = 0;
    let raf = 0;
    const col = new THREE.Color();
    const tick = () => {
      angle += 0.0015;
      camera.position.set(c.x + Math.sin(angle) * size * 0.9, c.y + size * 0.35, c.z + Math.cos(angle) * size * 0.9);
      camera.lookAt(c);
      for (const f of fixtures) {
        const attr = f.pts.geometry.getAttribute('color') as THREE.BufferAttribute;
        for (const m of f.map) {
          const cells: string[] = live.colors[m.device] ?? [];
          for (let k = 0; k < m.count; k++) {
            const node = m.node_start + k;
            if (node >= f.n) break;
            const cell = cells.length ? cells[Math.min(cells.length - 1, Math.floor((k * cells.length) / m.count))] : '#20263f';
            col.set(cell);
            attr.setXYZ(node, col.r, col.g, col.b);
          }
        }
        attr.needsUpdate = true;
      }
      renderer.render(scene, camera);
      raf = requestAnimationFrame(tick);
    };
    tick();
    const onResize = () => { camera.aspect = host.clientWidth / host.clientHeight; camera.updateProjectionMatrix(); renderer.setSize(host.clientWidth, host.clientHeight); };
    addEventListener('resize', onResize);
    stop = () => { cancelAnimationFrame(raf); removeEventListener('resize', onResize); renderer.dispose(); };
  });
  onDestroy(() => stop());
</script>

<h1>Yard</h1>
{#if empty}
  <p class="muted">No layout yet. Import an xLights layout or run <code>marquee demo</code> to see your yard here.</p>
{/if}
<div class="view" bind:this={host} aria-label="3D preview of the yard showing live colours"></div>

<style>
  .view { height: min(70vh, 640px); border-radius: var(--r-lg); overflow: hidden; background: var(--panel); }
</style>
