// Live connection to the show server: status + per-device colours + clock sync.
import { token } from './api';
import { estimate, sample, type Sample } from './clock';

class Live {
  connected = $state(false);
  /** True once the socket has opened, so a later drop can be reported. */
  everConnected = $state(false);
  state = $state('idle');
  sequence = $state<string | null>(null);
  position = $state(0);
  duration = $state(0);
  mode = $state<string | null>(null);
  player = $state<string | null>(null);
  paused = $state(false);
  colors = $state<Record<string, string[]>>({});
  offset = $state<{ offset: number; error: number } | null>(null);
  #ws: WebSocket | null = null;
  #samples: Sample[] = [];
  #pending = new Map<number, number>();

  connect() {
    if (typeof window === 'undefined' || this.#ws) return;
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const t = token();
    const ws = new WebSocket(`${proto}://${location.host}/ws${t ? `?token=${encodeURIComponent(t)}` : ''}`);
    this.#ws = ws;
    ws.onopen = () => { this.connected = true; this.everConnected = true; this.syncClock(); };
    ws.onclose = () => {
      this.connected = false;
      this.#ws = null;
      setTimeout(() => this.connect(), 2000);
    };
    ws.onmessage = (ev) => {
      const m = JSON.parse(ev.data);
      if (m.type === 'status') {
        this.state = m.state;
        this.sequence = m.sequence;
        this.position = m.position_ms;
        this.duration = m.duration_ms;
        this.colors = m.live;
        this.mode = m.mode;
        this.player = m.player;
        this.paused = m.paused;
      } else if (m.type === 'pong') {
        const sent = this.#pending.get(m.client_t);
        if (sent !== undefined) {
          this.#samples.push(sample(sent, m.server_t, performance.now()));
          this.#pending.delete(m.client_t);
          this.offset = estimate(this.#samples);
        }
      }
    };
  }

  /** Fire a burst of pings; `offset` converges as pongs return. */
  syncClock(n = 15) {
    this.#samples = [];
    for (let i = 0; i < n; i++) {
      setTimeout(() => {
        const t = performance.now();
        this.#pending.set(t, t);
        this.#ws?.send(JSON.stringify({ type: 'ping', client_t: t }));
      }, i * 60);
    }
  }

  /** Convert a server timestamp (ms) to this page's performance.now() timebase. */
  toLocal(serverMs: number): number | null {
    return this.offset ? serverMs - this.offset.offset : null;
  }
}

export const live = new Live();
