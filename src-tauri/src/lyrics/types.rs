use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncType {
    Word,
    Line,
    Plain,
    None,
}

impl SyncType {
    pub fn priority(&self) -> u8 {
        match self {
            SyncType::Word => 0,
            SyncType::Line => 1,
            SyncType::Plain => 2,
            SyncType::None => 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricSyllable {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricWord {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub syllables: Option<Vec<LyricSyllable>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<i64>,
    pub text: String,
    pub words: Vec<LyricWord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Box<LyricLine>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alignment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub romanization: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderResult {
    pub id: String,
    pub name: String,
    pub origin: String,
    pub supports_word_sync: bool,
    pub status: String, // "found" | "not_found" | "error"
    pub sync_type: SyncType,
    pub latency_ms: u64,
    pub line_count: usize,
    pub word_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched_duration_sec: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
    pub lines: Vec<LyricLine>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedQuery {
    pub raw: String,
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedMeta {
    pub title: String,
    pub artist: String,
    pub duration_sec: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchLyricsResponse {
    pub query: ParsedQuery,
    pub resolved: ResolvedMeta,
    pub best_source_id: Option<String>,
    pub found_count: usize,
    pub word_synced_count: usize,
    pub line_synced_count: usize,
    pub total_latency_ms: u64,
    pub sources: Vec<ProviderResult>,
}
