<script lang="ts">
  // Phone-camera latency wizard: sync clocks over the WebSocket, point the
  // camera at one light, fire black→white steps and time the luminance edge.
  import { onDestroy, onMount } from 'svelte';
  import { api } from '#lib/api';
  import Icon from '#lib/Icon.svelte';
  import { detectEdge } from '#lib/clock';
  import { autoThreshold, clickDelays, detectClicks } from '#lib/clicks';
  import { live } from '#lib/live.svelte';

  let devices = $state<any[]>([]);
  let device = $state('');
  let video: HTMLVideoElement;
  let stream = $state<MediaStream | null>(null);
  let samples = $state<number[]>([]);
  let running = $state(false);
  let msg = $state('');
  let result = $state<any>(null);

  // Speaker (A/V) calibration
  let players = $state<any>({ configured: false, players: [] });
  let speaker = $state('');
  let spkMsg = $state('');
  let spkRunning = $state(false);

  // Saved measurements, with a way to go back to the estimate.
  const measured = $derived(devices.filter((d) => d.timing?.measured_at));
  const measuredSpeakers = $derived(players.players.filter((p: any) => p.latency_ms != null));
  let savedMsg = $state('');
  async function resetDevice(d: any) {
    if (!confirm(`Forget the measured delay for “${d.name}” and go back to the estimate for its type?`)) return;
    try {
      const r = await api(`/api/calibrate/devices/${encodeURIComponent(d.id)}`, { method: 'DELETE' });
      savedMsg = `${d.name} is back to the estimate of ${Math.round(r.latency_ms)} ms.`;
      devices = await api('/api/devices');
    } catch (e) { savedMsg = `Couldn't reset it: ${(e as Error).message}`; }
  }
  async function resetSpeaker(p: any) {
    const label = p.name ?? p.player_id;
    if (!confirm(`Forget the measured delay for the speaker “${label}”?`)) return;
    try {
      await api(`/api/calibrate/speakers/${encodeURIComponent(p.player_id)}`, { method: 'DELETE' });
      savedMsg = `Forgot the delay for ${label}. Shows start its lights with no added delay until you measure again.`;
      players = await api('/api/music/players');
    } catch (e) { savedMsg = `Couldn't forget it: ${(e as Error).message}`; }
  }

  async function measureSpeaker() {
    if (!live.offset) { spkMsg = 'Still syncing the clock with the server; try again in a moment.'; live.syncClock(); return; }
    spkRunning = true;
    spkMsg = 'Starting the click track…';
    let mic: MediaStream | null = null;
    try {
      mic = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false } });
      const ctx = new AudioContext();
      const src = ctx.createMediaStreamSource(mic);
      const proc = ctx.createScriptProcessor(2048, 1, 1);
      const chunks: { t: number; data: Float32Array }[] = [];
      proc.onaudioprocess = (e) => {
        // Map this buffer's audio-clock time to performance.now().
        const ts = ctx.getOutputTimestamp();
        const perfAtCtx = (ts.performanceTime ?? performance.now()) - (ts.contextTime ?? ctx.currentTime) * 1000;
        chunks.push({ t: perfAtCtx + e.playbackTime * 1000, data: new Float32Array(e.inputBuffer.getChannelData(0)) });
      };
      src.connect(proc);
      proc.connect(ctx.destination);
      const r = await api('/api/calibrate/audio/start', { method: 'POST', json: { player: speaker } });
      spkMsg = 'Listening… keep the phone near the speaker and the yard quiet.';
      const total = r.click_start_ms + r.clicks * r.interval_ms + 3500;
      await new Promise((res) => setTimeout(res, total));
      proc.disconnect(); src.disconnect(); await ctx.close();
      const all = new Float32Array(chunks.reduce((n, c) => n + c.data.length, 0));
      let o = 0;
      for (const c of chunks) { all.set(c.data, o); o += c.data.length; }
      const heard = detectClicks(all, ctx.sampleRate, chunks[0]?.t ?? 0, autoThreshold(all));
      const firstClickLocal = live.toLocal(r.anchor_server_ms + r.click_start_ms)!;
      const delays = clickDelays(heard, firstClickLocal, r.interval_ms, r.clicks);
      if (delays.length < 3) {
        spkMsg = `Heard ${delays.length} of ${r.clicks} clicks. Turn the speaker up or move the phone closer, then try again.`;
      } else {
        const res = await api('/api/calibrate/audio/result', { method: 'POST', json: { player: speaker, samples_ms: delays } });
        spkMsg = `Saved: this speaker plays ${Math.round(res.latency_ms)} ms after Music Assistant reports (clicks varied by ${Math.round(res.spread_ms)} ms). Shows on it now start the lights that much later.`;
        players = await api('/api/music/players');
      }
    } catch (e) {
      spkMsg = `Couldn't measure: ${(e as Error).message}`;
    } finally {
      mic?.getTracks().forEach((t) => t.stop());
      spkRunning = false;
    }
  }

  onMount(async () => {
    players = await api('/api/music/players').catch(() => ({ configured: false, players: [] }));
    speaker = players.default ?? players.players[0]?.player_id ?? '';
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

<div class="page-head">
  <div class="stack-sm">
    <a class="btn btn-plain back" href="/devices"><Icon name="caret-left" />Lights</a>
    <h1 class="large-title">Calibrate</h1>
  </div>
</div>

<section class="section" aria-labelledby="light-h">
  <h2 id="light-h">Light delay</h2>
  <div class="card stack">
    <p class="help">Measures how long each light takes to visibly change after Marquee sends a command, so every light lands on the beat. Point the camera at the light; takes about 30 seconds per light.</p>
    <div class="row setup">
      <label class="label grow"><span>Light</span>
        <select bind:value={device}>{#each devices as d}<option value={d.id}>{d.name}</option>{/each}</select>
      </label>
      <p class="footnote muted num">Clock sync: {live.offset ? `±${live.offset.error.toFixed(1)} ms` : 'syncing…'}</p>
    </div>
    <div class="cam stage">
      <!-- svelte-ignore a11y_media_has_caption -->
      <video bind:this={video} playsinline muted></video>
      {#if !stream}<p class="cam-hint subhead">Start the camera, then frame the light inside the square.</p>{/if}
      <div class="target" aria-hidden="true"></div>
    </div>
    <div class="actions">
      <button class="btn" onclick={startCamera}><Icon name="camera" />Start camera</button>
      <button class="btn btn-prominent" onclick={run} disabled={running || !stream || !device}>{running ? 'Measuring…' : 'Measure delay'}</button>
    </div>
    {#if msg}<p class="subhead" aria-live="polite">{msg}</p>{/if}
    {#if samples.length}<p class="footnote muted num">Samples: {samples.join(', ')} ms</p>{/if}
  </div>
</section>

<section class="section" aria-labelledby="spk-h">
  <h2 id="spk-h">Speaker delay</h2>
  <div class="card stack">
    <p class="help">Speakers play a little after Music Assistant says they do (buffering, Wi-Fi; AirPlay adds about 2 seconds). Marquee plays a click track on the speaker and listens with this device's microphone. Takes about 25 seconds.</p>
    {#if players.configured}
      <div class="row setup">
        <label class="label grow"><span>Speaker</span>
          <select bind:value={speaker}>{#each players.players as p}<option value={p.player_id}>{p.name ?? p.player_id}{p.latency_ms != null ? ` (now ${Math.round(p.latency_ms)} ms)` : ''}</option>{/each}</select>
        </label>
        <button class="btn btn-prominent" onclick={measureSpeaker} disabled={spkRunning || !speaker}><Icon name="microphone" />{spkRunning ? 'Measuring…' : 'Measure speaker delay'}</button>
      </div>
      {#if spkMsg}<p class="subhead" aria-live="polite">{spkMsg}</p>{/if}
    {:else}
      <p class="subhead">Connect Music Assistant in <a href="/settings">Settings</a> first.</p>
    {/if}
  </div>
</section>

<section class="section" aria-labelledby="saved-h">
  <h2 id="saved-h">Saved measurements</h2>
  {#if measured.length || measuredSpeakers.length}
    <ul class="list">
      {#each measured as d (d.id)}
        <li>
          <Icon name="lightbulb" />
          <span class="row-link"><span class="t"><b>{d.name}</b><span class="num">{Math.round(d.timing.transport_latency_ms + d.timing.device_response_ms)} ms · measured {new Date(d.timing.measured_at * 1000).toLocaleDateString()}</span></span></span>
          <button class="btn btn-sm" onclick={() => resetDevice(d)} aria-label="Reset {d.name} to the estimate">Reset</button>
        </li>
      {/each}
      {#each measuredSpeakers as p (p.player_id)}
        <li>
          <Icon name="speaker-high" />
          <span class="row-link"><span class="t"><b>{p.name ?? p.player_id}</b><span class="num">Speaker · {Math.round(p.latency_ms)} ms</span></span></span>
          <button class="btn btn-sm" onclick={() => resetSpeaker(p)} aria-label="Forget the delay for {p.name ?? p.player_id}">Forget</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="empty">Nothing measured yet. Lights use an estimate for their type until you measure them.</p>
  {/if}
  {#if savedMsg}<p class="subhead" aria-live="polite">{savedMsg}</p>{/if}
</section>

<style>
  .back { justify-self: start; margin-left: -8px; min-height: 36px; }
  .setup { flex-wrap: wrap; align-items: end; }
  .grow { flex: 1; min-width: 200px; }
  .cam { position: relative; max-width: 480px; aspect-ratio: 4 / 3; overflow: hidden; border-radius: var(--radius-inner); }
  video { width: 100%; height: 100%; object-fit: cover; display: block; }
  .cam-hint { position: absolute; inset: auto 16px 16px; color: var(--on-stage); text-align: center; }
  .target { position: absolute; inset: 37.5%; border: 2px solid var(--on-stage); border-radius: 6px; box-shadow: 0 0 0 1px var(--stage); }
</style>
