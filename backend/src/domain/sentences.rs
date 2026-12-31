//! Turn caption lines into whole sentences: the unit a hook is chosen and cut in.

use crate::domain::clip::TranscriptSegment;

#[derive(Clone, Debug, PartialEq)]
pub struct Sentence {
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
    /// YouTube marked this with `>>`: someone else starts talking here.
    pub new_speaker: bool,
}

/// A gap this long between two words ends the sentence (auto captions rarely punctuate).
const PAUSE: f64 = 0.45;
/// Longer than this stops being a hook.
const MAX_LEN: f64 = 9.0;
/// Shorter fragments join their neighbour when it follows closely.
const MIN_LEN: f64 = 2.0;
const ATTACHED: f64 = 1.0;

/// Words when the captions time them, otherwise whole caption lines.
fn units(segments: &[TranscriptSegment]) -> Vec<Sentence> {
    let mut starts: Vec<(f64, f64, &str, bool)> = Vec::new();
    for segment in segments {
        if segment.words.is_empty() {
            starts.push((segment.start_sec, segment.end_sec, &segment.text, false));
        } else {
            starts.extend(
                segment
                    .words
                    .iter()
                    .map(|w| (w.start_sec, segment.end_sec, w.text.as_str(), true)),
            );
        }
    }
    (0..starts.len())
        .map(|i| {
            let (start_sec, line_end, text, is_word) = starts[i];
            let next = starts.get(i + 1).map_or(f64::INFINITY, |n| n.0);
            // Captions give no word ends, so estimate how long saying it takes.
            let spoken = if is_word {
                start_sec + 0.15 + 0.09 * text.chars().count() as f64
            } else {
                line_end
            };
            Sentence {
                start_sec,
                end_sec: spoken.min(next).max(start_sec),
                text: text.trim().to_string(),
                new_speaker: false,
            }
        })
        .collect()
}

fn join(into: &mut Sentence, next: &Sentence) {
    into.end_sec = next.end_sec;
    into.text.push(' ');
    into.text.push_str(&next.text);
}

pub fn split_sentences(segments: &[TranscriptSegment]) -> Vec<Sentence> {
    let mut sentences: Vec<Sentence> = Vec::new();
    let mut open = false;
    let mut new_speaker = false;
    for mut unit in units(segments) {
        if unit.text.contains(">>") {
            new_speaker = true;
            open = false;
            unit.text = unit.text.replace(">>", " ").trim().to_string();
        }
        if unit.text.is_empty() {
            continue;
        }
        let ended = unit.text.ends_with(['.', '!', '?', '؟', '…']);
        match sentences.last_mut() {
            Some(current)
                if open
                    && unit.start_sec - current.end_sec < PAUSE
                    && unit.end_sec - current.start_sec <= MAX_LEN =>
            {
                join(current, &unit);
            }
            _ => {
                unit.new_speaker = std::mem::take(&mut new_speaker);
                sentences.push(unit);
            }
        }
        open = !ended;
    }

    let mut merged: Vec<Sentence> = Vec::with_capacity(sentences.len());
    for sentence in sentences {
        match merged.last_mut() {
            Some(last)
                if !sentence.new_speaker
                    && last.end_sec - last.start_sec < MIN_LEN
                    && sentence.start_sec - last.end_sec < ATTACHED
                    && sentence.end_sec - last.start_sec <= MAX_LEN =>
            {
                join(last, &sentence);
            }
            _ => merged.push(sentence),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::clip::TranscriptWord;

    fn line(start_sec: f64, end_sec: f64, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            start_sec,
            end_sec,
            text: text.into(),
            words: Vec::new(),
        }
    }

    fn timed(words: &[(f64, &str)]) -> TranscriptSegment {
        TranscriptSegment {
            words: words
                .iter()
                .map(|&(start_sec, text)| TranscriptWord {
                    start_sec,
                    text: text.into(),
                })
                .collect(),
            ..line(words[0].0, words[words.len() - 1].0 + 2.0, "")
        }
    }

    #[test]
    fn a_pause_between_words_splits_even_inside_one_caption_line() {
        let segments = [timed(&[
            (10.0, "هقولك"),
            (10.6, "على"),
            (11.0, "سر"),
            (11.5, "محدش"),
            (12.0, "يعرفه"),
            (14.0, "وده"),
            (14.5, "السبب"),
            (15.2, "الحقيقي"),
            (16.0, "للمشكلة"),
        ])];
        let out = split_sentences(&segments);
        assert_eq!(out.len(), 2, "{out:?}");
        assert_eq!(out[0].text, "هقولك على سر محدش يعرفه");
        assert_eq!(out[1].start_sec, 14.0);
    }

    #[test]
    fn punctuation_ends_a_sentence_and_short_fragments_join() {
        let segments = [
            line(0.0, 3.0, "السؤال هو إيه اللي حصل؟"),
            line(3.0, 3.8, "بص."),
            line(3.8, 7.0, "الموضوع كبير"),
        ];
        let out = split_sentences(&segments);
        assert_eq!(out.len(), 2, "{out:?}");
        assert_eq!(out[1].text, "بص. الموضوع كبير");
    }

    #[test]
    fn a_new_speaker_starts_a_new_sentence_without_the_marker() {
        let segments = [timed(&[
            (10.0, "اتفضل"),
            (10.5, ">>"),
            (10.6, "عندي"),
            (11.0, "سؤال"),
        ])];
        let out = split_sentences(&segments);
        let texts: Vec<_> = out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["اتفضل", "عندي سؤال"]);
        assert!(!out[0].new_speaker && out[1].new_speaker);
    }

    #[test]
    fn talk_without_pauses_is_still_bounded() {
        let segments: Vec<_> = (0..20)
            .map(|i| line(f64::from(i) * 2.0, f64::from(i) * 2.0 + 2.0, "كلام"))
            .collect();
        let out = split_sentences(&segments);
        assert!(out.iter().all(|s| s.end_sec - s.start_sec <= MAX_LEN));
        assert!(out.len() >= 4);
    }
}
