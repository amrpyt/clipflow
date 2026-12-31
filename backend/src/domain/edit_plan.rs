//! Integer-microsecond timeline math, rational FPS, and shared A/V edit decision plan.

use serde::{Deserialize, Serialize};

use crate::domain::error::{AppResult, DomainError};

/// Exact rational frame rate (e.g. `30000/1001` or `60/1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RationalFps {
    pub num: u32,
    pub den: u32,
}

impl RationalFps {
    pub fn as_f64(self) -> f64 {
        if self.den == 0 {
            30.0
        } else {
            (f64::from(self.num) / f64::from(self.den)).clamp(10.0, 120.0)
        }
    }
}

impl Default for RationalFps {
    fn default() -> Self {
        Self { num: 30, den: 1 }
    }
}

/// A kept (non-silent) media time interval `[start_sec, end_sec)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeptSegment {
    pub start_sec: f64,
    pub end_sec: f64,
}

/// Half-open microsecond interval `[start_us, end_us)` in local downloaded-media time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeIntervalUs {
    pub start_us: i64,
    pub end_us: i64,
}

impl TimeIntervalUs {
    #[cfg(test)]
    pub fn duration_us(self) -> i64 {
        (self.end_us - self.start_us).max(0)
    }
}

/// Shared A/V edit decision plan: exact trim bounds intersected with retained speech intervals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditPlan {
    pub media_origin_us: i64,
    pub trim_start_us: i64,
    pub trim_end_us: i64,
    pub kept_intervals: Vec<TimeIntervalUs>,
}

impl EditPlan {
    /// Build a validated [`EditPlan`] from acquisition origin, requested source `[req_start_us, req_end_us)`,
    /// actual downloaded media duration, and optional speech intervals (in local media time).
    pub fn build(
        media_origin_us: i64,
        req_start_us: i64,
        req_end_us: i64,
        media_duration_us: i64,
        speech_intervals: Option<&[TimeIntervalUs]>,
    ) -> AppResult<Self> {
        if media_duration_us <= 0 {
            return Err(DomainError::InvalidInput(
                "media duration must be positive".into(),
            ));
        }

        // Convert requested source interval to local downloaded-media coordinates.
        let (trim_start_us, trim_end_us) = if req_end_us > req_start_us {
            let local_start = (req_start_us - media_origin_us).clamp(0, media_duration_us);
            let local_end = (req_end_us - media_origin_us).clamp(0, media_duration_us);
            if local_end <= local_start {
                return Err(DomainError::InvalidInput(
                    "requested trim interval falls outside downloaded media bounds".into(),
                ));
            }
            (local_start, local_end)
        } else {
            (0, media_duration_us)
        };

        let kept_intervals = match speech_intervals {
            Some(segs) => {
                let mut clipped = Vec::new();
                for s in segs {
                    if s.end_us <= s.start_us {
                        continue;
                    }
                    let a = s.start_us.max(trim_start_us);
                    let b = s.end_us.min(trim_end_us);
                    if b > a {
                        clipped.push(TimeIntervalUs {
                            start_us: a,
                            end_us: b,
                        });
                    }
                }
                clipped.sort_by_key(|i| i.start_us);
                let mut merged: Vec<TimeIntervalUs> = Vec::with_capacity(clipped.len());
                for iv in clipped {
                    match merged.last_mut() {
                        Some(last) if iv.start_us <= last.end_us + 1_000 => {
                            last.end_us = last.end_us.max(iv.end_us);
                        }
                        _ => merged.push(iv),
                    }
                }
                if merged.is_empty() {
                    return Err(DomainError::InvalidInput(
                        "silence analysis removed 100% of audio — adjust threshold or disable silence cutting".into(),
                    ));
                }
                merged
            }
            None => vec![TimeIntervalUs {
                start_us: trim_start_us,
                end_us: trim_end_us,
            }],
        };

        Ok(Self {
            media_origin_us,
            trim_start_us,
            trim_end_us,
            kept_intervals,
        })
    }

    #[cfg(test)]
    pub fn total_output_us(&self) -> i64 {
        self.kept_intervals.iter().map(|i| i.duration_us()).sum()
    }

    /// Map an absolute source timestamp (microseconds) to its position in the edited output timeline.
    #[cfg(test)]
    pub fn map_source_to_output_us(&self, source_us: i64) -> Option<i64> {
        let local_us = source_us - self.media_origin_us;
        let mut out_cursor = 0i64;
        for iv in &self.kept_intervals {
            if local_us >= iv.start_us && local_us < iv.end_us {
                return Some(out_cursor + (local_us - iv.start_us));
            }
            out_cursor += iv.duration_us();
        }
        None
    }

    pub fn to_kept_segments(&self) -> Vec<KeptSegment> {
        self.kept_intervals
            .iter()
            .map(|iv| KeptSegment {
                start_sec: iv.start_us as f64 / 1_000_000.0,
                end_sec: iv.end_us as f64 / 1_000_000.0,
            })
            .collect()
    }
}
