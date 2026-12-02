//! Calendar-driven playlist runner: every few seconds, if a schedule is
//! active and nothing is playing, start the next playlist item.

use std::time::Duration;

use chrono::{Local, Offset};

use marquee_model::schedule::PlaylistItem;

use crate::api::{start_sequence, PlayReq};
use crate::calendar::{current, Site};
use crate::engine::Engine;
use crate::project::Project;
use crate::showmode::ShowMode;

/// Scheduled shows use show mode on `music_assistant.player_id` when it's set
/// and the sequence has a song; otherwise lights only.
pub async fn run(project: Project, engine: Engine, show: ShowMode) {
    let mut cursor: (String, usize) = (String::new(), 0);
    let mut was_active = false;
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    loop {
        tick.tick().await;
        let (Ok(st), Ok(scheds), Ok(playlists)) =
            (project.settings(), project.schedules(), project.playlists())
        else {
            continue;
        };
        let now = Local::now();
        let offset = if st.use_local_tz {
            now.offset().fix().local_minus_utc() / 60
        } else {
            st.utc_offset_min
        };
        let site = Site {
            lat: st.latitude,
            lon: st.longitude,
            utc_offset_min: offset,
        };
        let active = current(&scheds, now.naive_local(), site);
        match active {
            None => {
                if was_active {
                    show.stop().await;
                    was_active = false;
                }
            }
            Some(s) => {
                was_active = true;
                if engine.snapshot().state != "idle" {
                    continue;
                }
                let Some(pl) = playlists.iter().find(|p| p.id == s.playlist) else {
                    continue;
                };
                if pl.items.is_empty() {
                    continue;
                }
                if cursor.0 != pl.id {
                    cursor = (pl.id.clone(), 0);
                }
                if cursor.1 >= pl.items.len() {
                    if !pl.repeat {
                        continue;
                    }
                    cursor.1 = 0;
                }
                if let PlaylistItem::Sequence { name } = &pl.items[cursor.1] {
                    let r = PlayReq {
                        sequence: name.clone(),
                        from_ms: 0.0,
                        player: None,
                    };
                    let (p, e) = (project.clone(), engine.clone());
                    if let Ok(Err(err)) =
                        tokio::task::spawn_blocking(move || start_sequence(&p, &e, &r)).await
                    {
                        tracing::warn!(%err, "scheduled sequence failed");
                    }
                }
                cursor.1 += 1;
            }
        }
    }
}
