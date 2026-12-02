<script lang="ts">
  // Phone-camera latency wizard: sync clocks over the WebSocket, point the
  // camera at one light, fire black→white steps and time the luminance edge.
  import { onDestroy, onMount } from 'svelte';
  import { api } from '$lib/api';
  import { detectEdge } from '$lib/clock';
  import { live } from '$lib/live.svelte';

  let devices = $state<any[]>([]);
  let device = $state('');
  let video: HTMLVideoElement;
  let stream: MediaStream | null = null;
  let samples = $state<number[]>([]);
  let running = $state(false);
  let msg = $state('');
  let result = $state<any>(null);

  onMount(async () => {
    devices = await api('/api/devices').catch(() => []);
    device = devices[0]?.id ?? '';
    live.syncClock(20);
  });
  onDestroy(() => stream?.getTracks().forEach((t) => t.stop()));

  async function startCamera() {
    try {
      stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment', frameRate: { ideal: 120 } } });
      video.srcObject = stream;
      await video.play();
      msg = 'Frame the light in the centre square, keep the phone still, then start.';
    } catch (e) { msg = `Camera unavailable: ${(e as Error).message}. Camera access needs HTTPS.`; }
  }

  /** Mean luma of the centre region, sampled per video frame with timestamps. */
  function record(ms: number): Promise<{ t: number; l: number }[]> {
    const c = document.createElement('canvas');
    c.width = c.height = 32;
    const ctx = c.getContext('2d', { willReadFrequently: true })!;
    const out: { t: number; l: number }[] = [];
    return new Promise((resolve) => {
      const end = performance.now() + ms;
      const grab = (now: number, meta?: any) => {
        const w = video.videoWidth, h = video.videoHeight, s = Math.min(w, h) / 4;
        ctx.drawImage(video, (w - s) / 2, (h - s) / 2, s, s, 0, 0, 32, 32);
        const d = ctx.getImageData(0, 0, 32, 32).data;
        let sum = 0;
        for (let i = 0; i < d.length; i += 4) sum += 0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2];
        // expectedDisplayTime ≈ capture time when the browser provides it.
        out.push({ t: meta?.expectedDisplayTime ?? now, l: sum / 1024 });
        if (performance.now() < end) (video as any).requestVideoFrameCallback ? (video as any).requestVideoFrameCallback(grab) : requestAnimationFrame(grab);
        else resolve(out);
      };
      (video as any).requestVideoFrameCallback ? (video as any).requestVideoFrameCallback(grab) : requestAnimationFrame(grab);
    });
  }

  async function run() {
    if (!live.offset) { msg = 'Still syncing the clock with the server; try again in a moment.'; live.syncClock(); return; }
    running = true; samples = []; result = null;
    for (let i = 0; i < 10; i++) {
      await api('/api/calibrate/step', { method: 'POST', json: { device, state: 'off' } });
      await new Promise((r) => setTimeout(r, 1200));
      const rec = record(2500);
      await new Promise((r) => setTimeout(r, 300));
      const { sent_at_ms } = await api('/api/calibrate/step', { method: 'POST', json: { device, state: 'on' } });
      const frames = await rec;
      const edge = detectEdge(frames.map((f) => f.l));
      const sentLocal = live.toLocal(sent_at_ms);
      if (edge > 0 && sentLocal !== null) samples = [...samples, Math.round(frames[edge].t - sentLocal)];
      msg = `Step ${i + 1} of 10`;
    }
    running = false;
    if (samples.length >= 3) {
      result = await api('/api/calibrate/result', { method: 'POST', json: { device, samples_ms: samples } });
      msg = `Saved: ${Math.round(result.latency_ms)} ms latency, ±${Math.round(result.jitter_ms_p95)} ms (p95). Shows now send to this light that much earlier.`;
    } else msg = 'Could not see the light change. Move closer, dim the room, or frame the bulb tighter.';
  }
</script>

<h1>Calibrate a light</h1>
<p class="muted">Measures how long each light takes to visibly change after Marquee sends a command, so every light lands on the beat. Takes about 30 seconds per light.</p>

<div class="setup">
  <label>Light
    <select bind:value={device}>{#each devices as d}<option value={d.id}>{d.name}</option>{/each}</select>
  </label>
  <p class="muted">Clock sync: {live.offset ? `±${live.offset.error.toFixed(1)} ms` : 'syncing…'}</p>
</div>

<div class="cam">
  <!-- svelte-ignore a11y_media_has_caption -->
  <video bind:this={video} playsinline muted></video>
  <div class="target" aria-hidden="true"></div>
</div>
<div class="toolbar">
  <button onclick={startCamera}>Start camera</button>
  <button class="primary" onclick={run} disabled={running || !stream || !device}>{running ? 'Measuring…' : 'Measure latency'}</button>
</div>
{#if msg}<p aria-live="polite">{msg}</p>{/if}
{#if samples.length}<p class="muted">Samples: {samples.join(', ')} ms</p>{/if}

<style>
  .setup { display: flex; gap: 1.5rem; align-items: end; flex-wrap: wrap; }
  .setup label { display: grid; gap: .3rem; }
  .cam { position: relative; max-width: 480px; aspect-ratio: 4 / 3; background: var(--panel); border-radius: var(--r-lg); overflow: hidden; margin: 1rem 0; }
  video { width: 100%; height: 100%; object-fit: cover; }
  .target { position: absolute; inset: 37.5%; border: 2px solid var(--bulb); border-radius: 4px; }
  .toolbar { display: flex; gap: .5rem; flex-wrap: wrap; }
</style>
