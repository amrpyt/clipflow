//! `auto-editor` CLI adapter implementing [`SilenceAnalyzerPort`] (`--export v3`).

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use serde::Deserialize;

use crate::adapters::tool_locator::{ToolPaths, bg_command, find_tool};
use crate::domain::error::{AppResult, DomainError};
use crate::domain::template::SilenceConfig;
use crate::ports::silence::{KeptSegment, SilenceAnalyzerPort};

#[derive(Clone)]
pub struct AutoEditorAdapter {
    tools: ToolPaths,
}

impl AutoEditorAdapter {
    pub fn new(tools: ToolPaths) -> Self {
        Self { tools }
    }
}

#[derive(Deserialize)]
struct V3Segment {
    dur: i64,
    offset: i64,
    #[serde(default)]
    speed: Option<f64>,
}

#[derive(Deserialize)]
struct V3Timeline {
    timebase: String,
    #[serde(default)]
    v: Vec<Vec<V3Segment>>,
    #[serde(default)]
    a: Vec<Vec<V3Segment>>,
}

#[async_trait]
impl SilenceAnalyzerPort for AutoEditorAdapter {
    async fn analyze_kept_segments(
        &self,
        media_path: &Path,
        cfg: &SilenceConfig,
        cancel: Arc<AtomicBool>,
    ) -> AppResult<Vec<KeptSegment>> {
        let bin = self
            .tools
            .auto_editor
            .clone()
            .or_else(|| find_tool("auto-editor"))
            .ok_or_else(|| DomainError::Tool("auto-editor.exe not found yet — wait for first-run setup".into()))?;
        let media = media_path.to_path_buf();
        let cfg = cfg.clone();

        tokio::task::spawn_blocking(move || {
            let v3_path = std::env::temp_dir().join(format!("clipflow-ae-{}.v3", uuid::Uuid::new_v4()));
            let mut child = bg_command(&bin)
                .arg(&media)
                .arg("--edit")
                .arg(format!("audio:{:.1}dB", cfg.threshold_db))
                .arg("--margin")
                .arg(format!("{:.3}s,{:.3}s", cfg.margin_before, cfg.margin_after))
                .arg("--smooth")
                .arg(format!("{:.3}s,{:.3}s", cfg.min_cut, cfg.min_clip))
                .arg("--export")
                .arg("v3")
                .arg("-o")
                .arg(&v3_path)
                .arg("--progress")
                .arg("none")
                .arg("--no-open")
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| DomainError::Tool(format!("auto-editor launch failed: {e}")))?;

            let stderr_handle = child.stderr.take().map(|mut se| {
                std::thread::spawn(move || {
                    use std::io::Read;
                    let mut buf = Vec::new();
                    let _ = se.read_to_end(&mut buf);
                    String::from_utf8_lossy(&buf).into_owned()
                })
            });

            let status = loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = std::fs::remove_file(&v3_path);
                    return Err(DomainError::Tool("Cancelled by user".into()));
                }
                match child.try_wait()? {
                    Some(s) => break s,
                    None => std::thread::sleep(std::time::Duration::from_millis(80)),
                }
            };
            let stderr_text = stderr_handle.and_then(|h| h.join().ok()).unwrap_or_default();
            let v3_text = std::fs::read_to_string(&v3_path);
            let _ = std::fs::remove_file(&v3_path);

            if !status.success() {
                return Err(DomainError::Tool(format!("auto-editor failed: {}", stderr_text.trim())));
            }
            let json = v3_text.map_err(|e| DomainError::Tool(format!("auto-editor did not produce .v3: {e}")))?;
            parse_v3_segments(&json)
        })
        .await
        .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?
    }
}

pub fn parse_v3_segments(json_str: &str) -> AppResult<Vec<KeptSegment>> {
    let v3: V3Timeline =
        serde_json::from_str(json_str).map_err(|e| DomainError::Tool(format!("invalid auto-editor v3 JSON: {e}")))?;
    let (num, den) = parse_timebase(&v3.timebase)?;
    let fps = num as f64 / den as f64;
    let raw = v3
        .v
        .first()
        .filter(|s| !s.is_empty())
        .or_else(|| v3.a.first())
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut segs: Vec<KeptSegment> = raw
        .iter()
        .filter(|s| s.dur > 0)
        .map(|s| {
            let speed = s.speed.unwrap_or(1.0).max(0.01);
            let start_sec = s.offset as f64 / fps;
            let end_sec = (s.offset as f64 + s.dur as f64 * speed) / fps;
            KeptSegment { start_sec, end_sec }
        })
        .collect();
    segs.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    // Merge adjacent or overlapping segments within 1ms.
    let mut merged: Vec<KeptSegment> = Vec::with_capacity(segs.len());
    for s in segs {
        if s.end_sec <= s.start_sec {
            continue;
        }
        match merged.last_mut() {
            Some(last) if s.start_sec <= last.end_sec + 0.001 => {
                last.end_sec = last.end_sec.max(s.end_sec);
            }
            _ => merged.push(s),
        }
    }
    Ok(merged)
}

fn parse_timebase(tb: &str) -> AppResult<(i64, i64)> {
    if let Some((n, d)) = tb.trim().split_once('/') {
        let num = n.trim().parse::<i64>().map_err(|_| DomainError::Tool(format!("bad timebase {tb}")))?;
        let den = d.trim().parse::<i64>().map_err(|_| DomainError::Tool(format!("bad timebase {tb}")))?;
        if num > 0 && den > 0 {
            return Ok((num, den));
        }
    } else if let Ok(num) = tb.trim().parse::<i64>()
        && num > 0
    {
        return Ok((num, 1));
    }
    Err(DomainError::Tool(format!("bad timebase {tb}")))
}
