# Show mode: lights in sync with Music Assistant

Show mode is how a sequence plays *with its song*. Marquee owns the song and
the timeline, and Music Assistant (MA) only plays the song:

1. **Render first.** The sequence is compiled for every light before any
   sound plays.
2. **Hand MA a link.** Marquee serves the sequence's song
   (`<project>/audio/<path>`) at a one-off link,
   `/media/<random key>/<file>`, and asks MA to play it on the chosen player
   (`player_queues/play_media`). Speakers can't send the API token, so the
   key is the protection: it is 128 random bits, works only for that file,
   and expires after 6 hours. Range requests are supported, so players can
   seek.
3. **Anchor.** When MA reports that the player is *playing our link*, the
   lights start at `MA position − player delay`. The player delay comes from
   the speaker calibration (below). Nothing lights up before the player has
   started, so a slow start doesn't put the lights ahead.
4. **Follow.**
   * Position reports correct drift. Errors under 750 ms are slewed (20 % per
     report); larger jumps are treated as seeks.
   * Pause holds the lights; resume continues from the reported position.
   * A different track on the player, or a stopped or idle player, ends the
     show and blacks out.
   * Stop and seek in Marquee are sent to the player
     (`player_queues/stop`, `player_queues/seek`), and the lights follow the
     player's report.

Without a player (**Play music on: No music**), sequences run on Marquee's own
clock, as before.

## Setting it up

1. **Settings → Music Assistant**: the address (`ws://<host>:8095/ws`) and a
   long-lived token. Restart Marquee after changing them.
2. If speakers can't reach Marquee at the detected address (Marquee guesses
   the IP it uses to reach MA), set **Address speakers use to reach
   Marquee**.
3. **Calibrate → Speaker delay** for each speaker you'll use.
4. Give each sequence a song: in the sequence editor, **Choose a song**
   searches the music library (`<project>/audio/`, subfolders included;
   see `docs/music-library.md`).
5. Optional: a **speaker for scheduled shows** makes the scheduler start
   sequences that have songs in show mode on that speaker. Home Assistant's
   play actions use the same speaker.

## Speaker calibration

MA reports the position *it* thinks the player is at. Real speakers play
later: Chromecast and Wi-Fi speakers buffer, AirPlay adds about 2 s, and a
Snapcast or FM chain adds its own delay. Calibration measures that gap:

1. The phone syncs its clock with Marquee over the WebSocket.
2. Marquee plays a click track on the player through MA: 2 s of silence,
   then 6 clicks 3 s apart. When MA reports the player is playing,
   Marquee returns the server time of position 0.
3. The phone records with its microphone (echo cancellation and noise
   suppression off), finds each click, and measures how late it arrived. The
   median is stored as `settings.audio_latency_ms[player]`.

Clicks 3 s apart mean a speaker up to ~2.8 s late can't be mistaken for a
fast one. Expect a few tens of milliseconds of uncertainty from the phone's
own audio input path. Run it twice and compare; run it again after changing
speaker hardware, groups or the network.

## Accuracy notes

* MA position reports carry MA's sample timestamp. Marquee uses it when
  present, so the MA host and the Marquee host should both run NTP.
* Seeking in Sendspin flow mode has a known MA bug (elapsed time resets to
  about 0 after a seek), so expect a jump in the lights after seeking there.
* Grouped players: use the group leader's player id; calibrate the group as
  a whole.
