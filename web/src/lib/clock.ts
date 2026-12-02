// NTP-style clock offset estimation between this device and the server.
// offset = server_t - client_t at the midpoint of the round trip; keep the
// samples with the smallest RTT (least queuing) and take their median.
export type Sample = { rtt: number; offset: number };

export function sample(clientSend: number, serverT: number, clientRecv: number): Sample {
  const rtt = clientRecv - clientSend;
  return { rtt, offset: serverT - (clientSend + rtt / 2) };
}

export function estimate(samples: Sample[]): { offset: number; error: number } | null {
  if (samples.length < 3) return null;
  const best = [...samples].sort((a, b) => a.rtt - b.rtt).slice(0, Math.max(3, Math.ceil(samples.length / 3)));
  const offs = best.map((s) => s.offset).sort((a, b) => a - b);
  return { offset: offs[Math.floor(offs.length / 2)], error: best[0].rtt / 2 };
}

/** Index of the first frame whose mean luma jumps by > threshold over the baseline. */
export function detectEdge(lumas: number[], threshold = 25): number {
  if (lumas.length < 4) return -1;
  const base = lumas.slice(0, 3).reduce((a, b) => a + b, 0) / 3;
  return lumas.findIndex((l, i) => i >= 3 && l - base > threshold);
}
