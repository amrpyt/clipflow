//! Find, download and parse YouTube captions.

use crate::domain::clip::TranscriptSegment;
use crate::domain::clip::TranscriptWord;
use crate::domain::error::AppResult;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

/// Ordered candidate subtitle `(ext, url)` pairs from yt-dlp `-J` JSON:
/// manual Arabic > manual English > auto Arabic > auto English, `json3` > `vtt`.
pub(crate) fn pick_best_caption_urls(v: &serde_json::Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut push_from_map = |map_opt: Option<&serde_json::Map<String, serde_json::Value>>| {
        let Some(map) = map_opt else { return };
        let mut keys: Vec<&String> = map
            .keys()
            .filter(|k| {
                let low = k.to_ascii_lowercase();
                low == "ar" || low.starts_with("ar-") || low == "en" || low.starts_with("en-")
            })
            .collect();
        keys.sort_by_key(|k| {
            let low = k.to_ascii_lowercase();
            let lang_rank = if low == "ar-orig" {
                0
            } else if low == "ar" {
                1
            } else if low.starts_with("ar-") {
                2
            } else if low == "en-orig" {
                3
            } else if low == "en" {
                4
            } else {
                5
            };
            (lang_rank, low)
        });
        for k in keys {
            let Some(arr) = map.get(k).and_then(|val| val.as_array()) else {
                continue;
            };
            for wanted_ext in ["json3", "vtt"] {
                if let Some(u) = arr.iter().find_map(|item| {
                    let ext = item["ext"].as_str()?;
                    if ext.eq_ignore_ascii_case(wanted_ext) {
                        item["url"].as_str()
                    } else {
                        None
                    }
                }) && !out
                    .iter()
                    .any(|(_, existing): &(String, String)| existing == u)
                {
                    out.push((wanted_ext.to_string(), u.to_string()));
                }
            }
        }
    };
    push_from_map(v["subtitles"].as_object());
    push_from_map(v["automatic_captions"].as_object());
    out
}

pub(super) async fn download_caption_candidates(
    candidates: &[(String, String)],
) -> Option<Vec<TranscriptSegment>> {
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    for (ext, url) in candidates.iter().take(4) {
        for attempt in 0..2u32 {
            match client.get(url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(body) = resp.text().await {
                        let segs = if ext == "json3" {
                            parse_json3_transcript(&body)
                        } else {
                            parse_vtt_transcript(&body)
                        };
                        if !segs.is_empty() {
                            return Some(segs);
                        }
                    }
                    break;
                }
                Ok(resp) if resp.status().as_u16() == 429 && attempt == 0 => {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                }
                _ => break,
            }
        }
    }
    None
}

pub(super) fn read_sub_from_dir(dir: &Path) -> AppResult<Vec<TranscriptSegment>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    // Prefer Arabic json3 > Arabic vtt > English json3 > English vtt.
    files.sort_by_key(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let lang_rank = if name.contains(".ar") { 0 } else { 1 };
        let fmt_rank = if name.ends_with(".json3") { 0 } else { 1 };
        (lang_rank, fmt_rank)
    });
    for f in files {
        let content = std::fs::read_to_string(&f)?;
        let segs = if f.extension().and_then(|e| e.to_str()) == Some("json3") {
            parse_json3_transcript(&content)
        } else {
            parse_vtt_transcript(&content)
        };
        if !segs.is_empty() {
            return Ok(segs);
        }
    }
    Ok(Vec::new())
}

pub fn parse_json3_transcript(raw: &str) -> Vec<TranscriptSegment> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(events) = v["events"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ev in events {
        let start_ms = ev["tStartMs"].as_f64().unwrap_or(0.0);
        let dur_ms = ev["dDurationMs"].as_f64().unwrap_or(0.0);
        let Some(segs) = ev["segs"].as_array() else {
            continue;
        };
        let text: String = segs
            .iter()
            .filter_map(|s| s["utf8"].as_str())
            .collect::<String>()
            .replace('\n', " ");
        let shown = without_sound_tags(&text.replace(">>", " "));
        if shown.is_empty() {
            continue;
        }
        out.push(TranscriptSegment {
            start_sec: start_ms / 1000.0,
            end_sec: (start_ms + dur_ms.max(1000.0)) / 1000.0,
            words: json3_words(start_ms, segs),
            text: shown,
        });
    }
    out
}

/// Drops sound descriptions such as `[music]` and tidies the spaces left behind.
fn without_sound_tags(text: &str) -> String {
    let mut depth = 0u32;
    let kept: String = text
        .chars()
        .filter(|&c| match c {
            '[' => {
                depth += 1;
                false
            }
            ']' => {
                depth = depth.saturating_sub(1);
                false
            }
            _ => depth == 0,
        })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Auto captions give each word an offset from its event. Manual captions put the
/// whole line in one piece with no offsets, which tells us nothing about words.
fn json3_words(event_start_ms: f64, segs: &[serde_json::Value]) -> Vec<TranscriptWord> {
    // `>>` marks a new speaker; the words keep it even when the line shows without it.
    let marked = segs
        .iter()
        .any(|s| s["utf8"].as_str().is_some_and(|t| t.contains(">>")));
    if !marked && !segs.iter().any(|s| s["tOffsetMs"].is_number()) {
        return Vec::new();
    }
    segs.iter()
        .filter_map(|s| {
            let text = without_sound_tags(s["utf8"].as_str()?);
            (!text.is_empty()).then(|| TranscriptWord {
                start_sec: (event_start_ms + s["tOffsetMs"].as_f64().unwrap_or(0.0)) / 1000.0,
                text,
            })
        })
        .collect()
}

pub fn parse_vtt_transcript(raw: &str) -> Vec<TranscriptSegment> {
    let mut out = Vec::new();
    let mut cur_start: Option<f64> = None;
    let mut cur_end: Option<f64> = None;
    let mut cur_text = Vec::<String>::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((a, b)) = trimmed.split_once("-->") {
            if let (Some(s), Some(e)) = (cur_start.take(), cur_end.take()) {
                let joined = strip_vtt_tags(&cur_text.join(" "));
                if !joined.is_empty() {
                    out.push(TranscriptSegment {
                        start_sec: s,
                        end_sec: e,
                        text: joined,
                        words: Vec::new(),
                    });
                }
                cur_text.clear();
            }
            cur_start = parse_vtt_time(a.trim());
            cur_end = parse_vtt_time(b.split_whitespace().next().unwrap_or("").trim());
        } else if trimmed.is_empty() {
            if let (Some(s), Some(e)) = (cur_start.take(), cur_end.take()) {
                let joined = strip_vtt_tags(&cur_text.join(" "));
                if !joined.is_empty() {
                    out.push(TranscriptSegment {
                        start_sec: s,
                        end_sec: e,
                        text: joined,
                        words: Vec::new(),
                    });
                }
                cur_text.clear();
            }
        } else if cur_start.is_some() {
            cur_text.push(trimmed.to_string());
        }
    }
    if let (Some(s), Some(e)) = (cur_start, cur_end) {
        let joined = strip_vtt_tags(&cur_text.join(" "));
        if !joined.is_empty() {
            out.push(TranscriptSegment {
                start_sec: s,
                end_sec: e,
                text: joined,
                words: Vec::new(),
            });
        }
    }
    out
}

pub(super) fn parse_vtt_time(s: &str) -> Option<f64> {
    let clean = s.replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.as_slice() {
        [m, s] => Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?),
        [h, m, s] => Some(
            h.parse::<f64>().ok()? * 3600.0
                + m.parse::<f64>().ok()? * 60.0
                + s.parse::<f64>().ok()?,
        ),
        _ => None,
    }
}

fn strip_vtt_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for ch in s.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
