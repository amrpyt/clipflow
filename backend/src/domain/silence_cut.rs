//! Which parts of a clip to keep, given where it is quiet.

use crate::domain::edit_plan::KeptSegment;

/// `silences` are sorted `(start, end)` pairs. A margin of quiet is kept before and
/// after speech, and kept pieces shorter than `min_clip` are dropped.
pub fn kept_from_silences(
    silences: &[(f64, f64)],
    duration: f64,
    margin_before: f64,
    margin_after: f64,
    min_clip: f64,
) -> Vec<KeptSegment> {
    let mut kept = Vec::new();
    let mut cursor = 0.0f64;
    let mut keep = |start_sec: f64, end_sec: f64| {
        if end_sec - start_sec >= min_clip.max(0.01) {
            kept.push(KeptSegment { start_sec, end_sec });
        }
    };
    for &(from, to) in silences {
        // The edges of the file have no speech to leave air around.
        let cut_from = if from <= 0.0 {
            0.0
        } else {
            from + margin_after
        };
        let cut_to = if to >= duration {
            duration
        } else {
            to - margin_before
        };
        if cut_to <= cut_from {
            continue;
        }
        keep(cursor, cut_from);
        cursor = cut_to;
    }
    keep(cursor, duration);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(kept: &[KeptSegment]) -> Vec<(f64, f64)> {
        kept.iter().map(|k| (k.start_sec, k.end_sec)).collect()
    }

    #[test]
    fn quiet_is_cut_but_some_air_stays_around_speech() {
        let kept = kept_from_silences(&[(2.0, 4.0)], 6.0, 0.25, 0.5, 0.2);
        assert_eq!(pairs(&kept), [(0.0, 2.5), (3.75, 6.0)]);
    }

    #[test]
    fn quiet_at_both_ends_goes_and_tiny_pieces_are_dropped() {
        let kept = kept_from_silences(&[(0.0, 1.0), (1.05, 3.0), (5.0, 6.0)], 6.0, 0.0, 0.0, 0.2);
        assert_eq!(pairs(&kept), [(3.0, 5.0)]);
    }

    #[test]
    fn a_silence_shorter_than_its_margins_changes_nothing() {
        let kept = kept_from_silences(&[(2.0, 2.3)], 4.0, 0.2, 0.2, 0.1);
        assert_eq!(pairs(&kept), [(0.0, 4.0)]);
    }
}
