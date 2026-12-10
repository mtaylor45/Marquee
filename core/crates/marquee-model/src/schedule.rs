use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaylistItem {
    Sequence {
        name: String,
    },
    /// Hold a static look for a while (attract mode between songs).
    Hold {
        look: String,
        seconds: u32,
    },
    /// Fire an HA/MQTT action, e.g. a fog machine relay.
    Action {
        action: String,
        #[serde(default)]
        data: serde_json::Value,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub items: Vec<PlaylistItem>,
    #[serde(default)]
    pub repeat: bool,
    #[serde(default)]
    pub shuffle: bool,
}

/// Start anchor: a fixed clock time or a solar event with an offset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimeAnchor {
    Clock { hhmm: String },
    Sunset { offset_min: i32 },
    Sunrise { offset_min: i32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub playlist: String,
    /// RFC 5545 RRULE subset: `FREQ=DAILY` / `FREQ=WEEKLY;BYDAY=FR,SA` plus optional `UNTIL=YYYYMMDD`.
    pub rrule: String,
    pub start: TimeAnchor,
    pub end: TimeAnchor,
    #[serde(default)]
    pub priority: i32,
    /// Hard curfew `HH:MM`; nothing plays after it regardless of `end`.
    #[serde(default)]
    pub curfew: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Music Assistant player for this time slot's music. `None` (the
    /// default) uses the default speaker from Settings; `""` plays the
    /// lights without music.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TriggerSource {
    HaEvent {
        event_type: String,
        #[serde(default)]
        filter: serde_json::Value,
    },
    Mqtt {
        topic: String,
    },
    Webhook {
        id: String,
    },
    Time {
        hhmm: String,
    },
    MaTrackStart {
        player_id: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trigger {
    pub id: String,
    pub source: TriggerSource,
    /// `play:<playlist>`, `stop`, `blackout`, `sequence:<name>` …
    pub action: String,
}
