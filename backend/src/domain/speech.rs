//! Where someone is talking, and how to move a cut so no word is chopped.

use crate::domain::edit_plan::KeptSegment;

/// Gaps shorter than this are inside a phrase, not a pause.
const MIN_PAUSE: f64 = 0.15;
/// Air kept before the first word and after the last one. The tail is long enough
/// for the transition whoosh to land after the speaker has finished.
const LEAD_PAD: f64 = 0.15;
const TAIL_PAD: f64 = 0.2;
/// How far a cut may travel to reach the edge of the phrase it landed in.
const MAX_START_SHIFT: f64 = 2.0;
const MAX_END_SHIFT: f64 = 2.5;
/// A cut leaving less than this of a neighbouring phrase is a spill: drop it.
const SPILL: f64 = 0.35;
/// Window searched for the quietest instant when there is no pause in reach.
const DIP_SEARCH: f64 = 0.4;

/// Speech and loudness for a stretch of audio. Times are seconds in the analyzed file.
#[derive(Clone, Debug, Default)]
pub struct SpeechProfile {
    /// Time of the first `energy` frame.
    pub offset_sec: f64,
    pub frame_sec: f64,
    /// Loudness per frame, used only when speech has no pause.
    pub energy: Vec<f32>,
    /// Voiced regions, sorted.
    pub speech: Vec<KeptSegment>,
}

impl SpeechProfile {
    fn phrases(&self) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for s in &self.speech {
            match out.last_mut() {
                Some(last) if s.start_sec - last.1 < MIN_PAUSE => last.1 = last.1.max(s.end_sec),
                _ => out.push((s.start_sec, s.end_sec)),
            }
        }
        out
    }

    /// Move `start` and `end` into pauses, keeping whole phrases. Returns the input
    /// when nothing sensible is in reach.
    pub fn snap(&self, start: f64, end: f64) -> (f64, f64) {
        let phrases = self.phrases();
        if phrases.is_empty() {
            return (start, end);
        }
        let new_start = self.snap_start(&phrases, start, end);
        let new_end = self.snap_end(&phrases, new_start, end);
        if new_end - new_start < 0.5 {
            (start, end)
        } else {
            (new_start, new_end)
        }
    }

    fn snap_start(&self, phrases: &[(f64, f64)], start: f64, end: f64) -> f64 {
        let before = |i: usize| {
            let previous_end = if i == 0 { 0.0 } else { phrases[i - 1].1 };
            (phrases[i].0 - LEAD_PAD).max(previous_end).max(0.0)
        };
        let Some(i) = phrases.iter().position(|&(s, e)| s < start && start < e) else {
            // In silence: trim the dead air up to the next phrase.
            return match phrases.iter().position(|&(s, _)| s >= start) {
                Some(i) if phrases[i].0 - start <= MAX_START_SHIFT && phrases[i].0 < end => {
                    before(i)
                }
                _ => start,
            };
        };
        let (s, e) = phrases[i];
        let tail_of_previous = e - start <= SPILL && e - start < start - s;
        if tail_of_previous && phrases.get(i + 1).is_some_and(|next| next.0 < end) {
            before(i + 1)
        } else if start - s <= MAX_START_SHIFT {
            before(i)
        } else {
            self.quietest_near(start)
        }
    }

    fn snap_end(&self, phrases: &[(f64, f64)], start: f64, end: f64) -> f64 {
        let after = |i: usize| {
            let next_start = phrases.get(i + 1).map_or(f64::INFINITY, |next| next.0);
            (phrases[i].1 + TAIL_PAD).min(next_start)
        };
        let Some(i) = phrases.iter().position(|&(s, e)| s < end && end < e) else {
            // In silence: stop right after the last phrase that was heard.
            return match phrases.iter().rposition(|&(_, e)| e <= end) {
                Some(i) if phrases[i].1 > start && end - phrases[i].1 <= MAX_END_SHIFT => after(i),
                _ => end,
            };
        };
        let (s, e) = phrases[i];
        let head_of_next = end - s <= SPILL && end - s < e - end;
        if head_of_next && i > 0 && phrases[i - 1].1 > start {
            after(i - 1)
        } else if e - end <= MAX_END_SHIFT {
            after(i)
        } else {
            self.quietest_near(end)
        }
    }

    /// Middle of the quietest three-frame run around `at`.
    fn quietest_near(&self, at: f64) -> f64 {
        if self.frame_sec <= 0.0 {
            return at;
        }
        let frame = |t: f64| ((t - self.offset_sec) / self.frame_sec).max(0.0) as usize;
        let lo = frame(at - DIP_SEARCH);
        let hi = frame(at + DIP_SEARCH).min(self.energy.len().saturating_sub(3));
        (lo..=hi)
            .filter(|&i| i + 3 <= self.energy.len())
            .min_by(|&a, &b| {
                let loudness = |i: usize| self.energy[i..i + 3].iter().sum::<f32>();
                loudness(a).total_cmp(&loudness(b))
            })
            .map_or(at, |i| self.offset_sec + (i as f64 + 1.5) * self.frame_sec)
    }

    /// Cut the voiced parts out of `silences` (given relative to `base`), so a quiet
    /// speaker is never removed just for being quiet.
    pub fn protect_speech(&self, silences: &[(f64, f64)], base: f64) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for &(from, to) in silences {
            let mut cursor = from;
            for s in &self.speech {
                let (voice_from, voice_to) = (s.start_sec - base, s.end_sec - base);
                if voice_to <= cursor || voice_from >= to {
                    continue;
                }
                if voice_from > cursor {
                    out.push((cursor, voice_from));
                }
                cursor = voice_to;
            }
            if cursor < to {
                out.push((cursor, to));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talking(spans: &[(f64, f64)]) -> SpeechProfile {
        SpeechProfile {
            offset_sec: 0.0,
            frame_sec: 0.016,
            energy: Vec::new(),
            speech: spans
                .iter()
                .map(|&(start_sec, end_sec)| KeptSegment { start_sec, end_sec })
                .collect(),
        }
    }

    fn close(actual: (f64, f64), expected: (f64, f64)) {
        assert!(
            (actual.0 - expected.0).abs() < 0.001 && (actual.1 - expected.1).abs() < 0.001,
            "got {actual:?}, expected {expected:?}"
        );
    }

    #[test]
    fn cuts_inside_a_sentence_grow_to_the_pauses_around_it() {
        let profile = talking(&[(2.0, 4.0), (5.0, 9.0), (10.0, 12.0)]);
        close(profile.snap(5.8, 8.1), (4.85, 9.2));
    }

    #[test]
    fn a_spill_of_the_neighbouring_sentence_is_dropped() {
        let profile = talking(&[(2.0, 4.0), (5.0, 9.0), (10.0, 12.0)]);
        close(profile.snap(3.8, 10.2), (4.85, 9.2));
    }

    #[test]
    fn dead_air_at_both_ends_is_trimmed() {
        let profile = talking(&[(5.0, 9.0)]);
        close(profile.snap(3.5, 10.5), (4.85, 9.2));
    }

    #[test]
    fn short_gaps_between_words_are_not_pauses() {
        let profile = talking(&[(5.0, 6.0), (6.1, 7.0), (7.08, 8.0)]);
        close(profile.snap(6.05, 7.05), (4.85, 8.2));
    }

    #[test]
    fn speech_without_a_pause_is_cut_at_its_quietest_instant() {
        let mut profile = talking(&[(0.0, 30.0)]);
        profile.energy = vec![1.0; 2000];
        for quiet in [(10.2, 637), (15.0, 938)] {
            profile.energy[quiet.1..quiet.1 + 6].fill(0.0);
        }
        let (start, end) = profile.snap(10.0, 15.2);
        assert!(
            (start - 10.0).abs() < 0.4 && (start - 10.0).abs() > 0.1,
            "{start}"
        );
        assert!((end - 15.0).abs() < 0.1, "{end}");
    }

    #[test]
    fn no_speech_leaves_the_cut_alone() {
        close(talking(&[]).snap(3.0, 7.0), (3.0, 7.0));
    }

    #[test]
    fn silence_removal_never_touches_voice() {
        let profile = talking(&[(11.0, 12.0)]);
        let kept = profile.protect_speech(&[(0.5, 3.0), (4.0, 5.0)], 10.0);
        assert_eq!(kept, vec![(0.5, 1.0), (2.0, 3.0), (4.0, 5.0)]);
    }
}
