//! Data shared between the Rust side and the web UI (serialized in camelCase).

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Video,
    Audio,
    Subtitles,
}

impl Kind {
    pub fn parse(s: &str) -> Kind {
        match s {
            "audio" => Kind::Audio,
            "subtitles" => Kind::Subtitles,
            _ => Kind::Video,
        }
    }
}

/// One track of a file, as read with `mkvmerge -J`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: u32,
    pub kind: Kind,
    pub codec: String,
    pub name: String,
    /// IETF BCP 47 code (fr, fr-CA, en, und…)
    pub lang: String,
    pub default: bool,
    pub forced: bool,
    /// Short human description: resolution, channels…
    pub detail: String,
    /// Size of the track's data when mkvmerge knows it (statistics tags)
    pub bytes: Option<u64>,
    /// Matroska codec id (V_MPEGH/ISO/HEVC, A_OPUS, S_TEXT/ASS…): gives the extension of an extracted track
    #[serde(default)]
    pub codec_id: String,
}

/// A file stored in the MKV (fonts for styled subtitles, cover…).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub mime: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub duration_ms: u64,
    pub title: String,
    pub tracks: Vec<Track>,
    pub chapters: u32,
    pub attachments: u32,
    #[serde(default)]
    pub attachment_list: Vec<Attachment>,
}

/// What the user chose for one track of the reference file. The list order is the output order.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrackChoice {
    /// Track id in the reference file
    pub id: u32,
    pub kind: Kind,
    pub keep: bool,
    /// Name and language as found in the reference file, used to find the same track in other files
    pub orig_name: String,
    pub orig_lang: String,
    /// Name, language and flags to write
    pub name: String,
    pub lang: String,
    pub default: bool,
    pub forced: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BatchOptions {
    /// Empty = "output" subfolder next to each file
    pub output_dir: String,
    pub replace_originals: bool,
    /// Send replaced originals to the Recycle Bin instead of deleting them
    pub use_recycle_bin: bool,
    /// Rename pattern such as "Show - S01EXX", empty or None = keep names
    pub rename_pattern: Option<String>,
}
