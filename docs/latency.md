# Latency calibration and compensation

## Timing profile

`{transport_latency_ms, device_response_ms, jitter_ms_p95, max_rate_hz,
max_inflight, coalesce, native_transition{supported,min_ms,max_ms},
bridge_id, measured_at}` per device (`marquee_model::TimingProfile`).

## Phone-camera wizard (implemented)

1. The page sends 15–20 `ping`s over `/ws`; the server answers with its
   monotonic time. The offset is the median of the lowest-RTT third
   (`web/src/lib/clock.ts`), typically ±1–3 ms on Wi-Fi.
2. The camera samples the centre of the frame per video frame
   (`requestVideoFrameCallback`, 60–120 fps where supported).
3. `POST /api/calibrate/step` fires black→white and returns the server send
   time; the first luminance edge gives `t_seen − t_sent`.
4. Ten repetitions → `POST /api/calibrate/result` stores the median as
   latency and p95−median as jitter.

## A/V sync (planned, phase 1)

Same clock sync plus the microphone: the audio sink plays a click at
timeline *t* while a light flashes at *t*; the offset calibrates each Music
Assistant player / Snapcast client / FM transmitter
(`settings.audio_latency_ms[player]`, already honoured by `/api/play`).

## Photodiode probe (planned)

ESP32 + phototransistor on an ADC, NTP-synced, reporting edges over UDP —
for unattended nightly regression runs.

## Scheduler

* Timeline zero = audio send time + sink latency.
* Frame at *t* is sent at `t − latency`; keyframes at
  `t − latency − transition` so a native fade *ends* on the beat.
* Token buckets per device and per `bridge_id`; latest-wins slots.
* Music Assistant position reports are slewed (20 % per report); jumps
  > 750 ms are treated as seeks.
