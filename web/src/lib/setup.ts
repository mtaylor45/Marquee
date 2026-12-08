// The "set up your show" checklist on the Show page (unit-tested). Each step
// is worked out from the project itself, so it is never out of date.

export type Step = { id: string; title: string; detail: string; href: string; action: string; done: boolean; optional?: boolean };

export type SetupState = {
  devices: any[];
  sequences: string[];
  schedules: any[];
  playlists: any[];
  settings: any | null;
  music: { configured: boolean; players: any[] };
};

/** Marquee's built-in default location: still at it means "not set". */
const DEFAULT_LOCATION = [40, -75];

export function setupSteps(s: SetupState): Step[] {
  const lights = s.devices.filter((d) => d.config?.kind !== 'audio');
  const playable = new Set(s.playlists.filter((p) => p.items?.length).map((p) => p.id));
  const scheduled = s.schedules.some((x) => x.enabled && playable.has(x.playlist));
  const located = !!s.settings && !(s.settings.latitude === DEFAULT_LOCATION[0] && s.settings.longitude === DEFAULT_LOCATION[1]);
  const calibrated = lights.some((d) => d.timing?.measured_at) || s.music.players.some((p) => p.latency_ms != null);
  return [
    { id: 'lights', title: 'Add your lights', detail: 'Connect each light and draw where it is on the house.', href: '/devices/add', action: 'Add a light', done: lights.length > 0 },
    { id: 'sequence', title: 'Make a sequence', detail: 'Pick a song; Marquee times the lights to it. You can fine-tune it afterwards.', href: '/sequences', action: 'Generate from a song', done: s.sequences.length > 0 },
    { id: 'location', title: 'Set your location', detail: 'So shows can start at sunset where you live.', href: '/settings', action: 'Open settings', done: located },
    { id: 'schedule', title: 'Choose when the show runs', detail: 'For example every evening from sunset until 10 pm.', href: '/schedule', action: 'Set the schedule', done: scheduled },
    { id: 'music', title: 'Play music with the lights', detail: 'Connect Music Assistant to play songs on your speakers.', href: '/settings', action: 'Connect music', done: s.music.configured, optional: true },
    { id: 'calibrate', title: 'Fine-tune the timing', detail: 'Measure light and speaker delays with your phone so everything lands on the beat.', href: '/calibrate', action: 'Calibrate', done: calibrated, optional: true },
  ];
}

/** The first required step still to do, else the first optional one. */
export function nextStep(steps: Step[]): Step | null {
  return steps.find((s) => !s.done && !s.optional) ?? steps.find((s) => !s.done) ?? null;
}
