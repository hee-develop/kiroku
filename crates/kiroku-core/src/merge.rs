//! 전사와 화자분리를 합쳐 발화 목록을 만든다(`core.md` 5장). 파일을 건드리지 않는 순수 함수들.

use std::collections::{BTreeMap, HashMap};

use kiroku_protocol::{DiarSegment, DiarizationOutput, TranscriptionOutput};
use serde::{Deserialize, Serialize};

use crate::model::{Correction, CorrectionKind, Extra, Speaker, Transcript, Utterance, SCHEMA};

const EPS: f64 = 1e-9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MergeReport {
    /// 다시 적용하지 못한 문장 수정(발화) 수
    pub unapplied_text: usize,
    /// 다시 적용하지 못한 화자 수정(줄) 수
    pub unapplied_speaker: usize,
}

struct Unit<'a> {
    start: f64,
    end: f64,
    text: &'a str,
}

struct Chunk<'a> {
    speaker: u32,
    units: Vec<Unit<'a>>,
}

fn overlap(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    (a1.min(b1) - a0.max(b0)).max(0.0)
}

fn assign_speaker(start: f64, end: f64, segs: &[DiarSegment]) -> u32 {
    let mut per: BTreeMap<u32, f64> = BTreeMap::new();
    for s in segs {
        let o = overlap(start, end, s.start, s.end);
        if o > EPS {
            *per.entry(s.speaker).or_default() += o;
        }
    }
    let mut best: Option<(u32, f64)> = None;
    for (sp, o) in per {
        if best.is_none_or(|(_, b)| o > b + EPS) {
            best = Some((sp, o));
        }
    }
    if let Some((sp, _)) = best {
        return sp;
    }
    let dist = |s: &DiarSegment| (s.start - end).max(start - s.end).max(0.0);
    let mut nearest = &segs[0];
    for s in &segs[1..] {
        if dist(s) < dist(nearest) - EPS {
            nearest = s;
        }
    }
    nearest.speaker
}

fn covered_ratio(start: f64, end: f64, speaker: u32, segs: &[DiarSegment]) -> Option<f64> {
    let len = end - start;
    if len <= EPS {
        return None;
    }
    let mut parts: Vec<(f64, f64)> = segs
        .iter()
        .filter(|s| s.speaker == speaker)
        .map(|s| (s.start.max(start), s.end.min(end)))
        .filter(|(a, b)| b > a)
        .collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut covered = 0.0;
    let mut cur: Option<(f64, f64)> = None;
    for (a, b) in parts {
        match cur {
            Some((ca, cb)) if a <= cb => cur = Some((ca, cb.max(b))),
            Some((ca, cb)) => {
                covered += cb - ca;
                cur = Some((a, b));
            }
            None => cur = Some((a, b)),
        }
    }
    if let Some((ca, cb)) = cur {
        covered += cb - ca;
    }
    Some(((covered / len).clamp(0.0, 1.0) * 10000.0).round() / 10000.0)
}

/// 단어(없으면 세그먼트)를 단위로 화자를 배정하고 발화를 만든다.
pub fn merge_transcript(
    meeting_id: &str,
    track: &str,
    transcription: &TranscriptionOutput,
    diarization: Option<&DiarizationOutput>,
) -> Transcript {
    let diar: &[DiarSegment] = diarization.map_or(&[], |d| d.segments.as_slice());
    let sep = transcription.word_separator.as_str();

    struct Raw {
        start: f64,
        end: f64,
        text: String,
        speaker: u32,
    }
    let mut raws: Vec<Raw> = Vec::new();

    for seg in &transcription.segments {
        let units: Vec<Unit> = match seg.words() {
            Some(words) => words
                .iter()
                .map(|w| Unit {
                    start: w.start,
                    end: w.end,
                    text: &w.text,
                })
                .collect(),
            None => vec![Unit {
                start: seg.start,
                end: seg.end,
                text: &seg.text,
            }],
        };
        let mut chunks: Vec<Chunk> = Vec::new();
        for u in units {
            let speaker = if diar.is_empty() {
                0
            } else {
                assign_speaker(u.start, u.end, diar)
            };
            match chunks.last_mut() {
                Some(c) if c.speaker == speaker => c.units.push(u),
                _ => chunks.push(Chunk {
                    speaker,
                    units: vec![u],
                }),
            }
        }

        let mut done: Vec<Chunk> = Vec::new();
        let mut carry: Option<Chunk> = None;
        let total = chunks.len();
        for (i, mut c) in chunks.into_iter().enumerate() {
            if let Some(mut first) = carry.take() {
                first.units.append(&mut c.units);
                c.units = first.units;
            }
            if c.units.len() < 2 && total > 1 {
                if let Some(prev) = done.last_mut() {
                    prev.units.append(&mut c.units);
                    continue;
                }
                if i + 1 < total {
                    carry = Some(c);
                    continue;
                }
            }
            done.push(c);
        }

        let mut joined: Vec<Chunk> = Vec::with_capacity(done.len());
        for mut c in done {
            match joined.last_mut() {
                Some(prev) if prev.speaker == c.speaker => prev.units.append(&mut c.units),
                _ => joined.push(c),
            }
        }

        for c in joined {
            let text = if c.units.len() == 1 {
                c.units[0].text.to_string()
            } else {
                c.units.iter().map(|u| u.text).collect::<Vec<_>>().join(sep)
            };
            raws.push(Raw {
                start: c.units[0].start,
                end: c.units[c.units.len() - 1].end,
                text,
                speaker: c.speaker,
            });
        }
    }

    raws.sort_by(|a, b| a.start.total_cmp(&b.start));

    let mut order: Vec<u32> = Vec::new();
    let utterances: Vec<Utterance> = raws
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let idx = match order.iter().position(|s| *s == r.speaker) {
                Some(p) => p,
                None => {
                    order.push(r.speaker);
                    order.len() - 1
                }
            };
            Utterance {
                id: format!("u{:04}", i + 1),
                track: track.to_string(),
                start: r.start,
                end: r.end,
                speaker: format!("s{}", idx + 1),
                text: r.text.clone(),
                raw_text: Some(r.text.clone()),
                speaker_confidence: if diar.is_empty() {
                    None
                } else {
                    covered_ratio(r.start, r.end, r.speaker, diar)
                },
                extra: Extra::new(),
            }
        })
        .collect();

    Transcript {
        schema: SCHEMA,
        meeting_id: meeting_id.to_string(),
        speakers: (1..=order.len()).map(Speaker::numbered).collect(),
        utterances,
        extra: Extra::new(),
    }
}

pub fn next_speaker_number(speakers: &[Speaker]) -> usize {
    speakers
        .iter()
        .filter_map(|s| s.id.strip_prefix('s').and_then(|n| n.parse::<usize>().ok()))
        .max()
        .unwrap_or(0)
        + 1
}

/// 사람의 수정이 있는 회의를 다시 결합한 새 `transcript`에 이전 것의 수정을 이어 붙인다(5.1).
/// 나누기는 다시 적용하지 않는다.
pub fn reconnect(
    new: &mut Transcript,
    prev: &Transcript,
    corrections: &[Correction],
) -> MergeReport {
    let mut report = MergeReport::default();

    let mut shared: HashMap<(&str, &str), f64> = HashMap::new();
    let mut new_len: HashMap<&str, f64> = HashMap::new();
    for nu in &new.utterances {
        *new_len.entry(nu.speaker.as_str()).or_default() += (nu.end - nu.start).max(0.0);
        for pu in &prev.utterances {
            let o = overlap(nu.start, nu.end, pu.start, pu.end);
            if o > EPS {
                *shared
                    .entry((nu.speaker.as_str(), pu.speaker.as_str()))
                    .or_default() += o;
            }
        }
    }
    let mut candidates: Vec<(String, String, f64)> = Vec::new();
    for ns in &new.speakers {
        let mut best: Option<(&str, f64)> = None;
        for ps in &prev.speakers {
            let o = shared
                .get(&(ns.id.as_str(), ps.id.as_str()))
                .copied()
                .unwrap_or(0.0);
            if o > EPS && best.is_none_or(|(_, b)| o > b + EPS) {
                best = Some((ps.id.as_str(), o));
            }
        }
        if let Some((p, o)) = best {
            if o > new_len.get(ns.id.as_str()).copied().unwrap_or(0.0) / 2.0 {
                candidates.push((ns.id.clone(), p.to_string(), o));
            }
        }
    }
    candidates.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut prev_to_new: HashMap<String, String> = HashMap::new();
    let mut new_taken: Vec<String> = Vec::new();
    for (n, p, _) in candidates {
        if prev_to_new.contains_key(&p) || new_taken.contains(&n) {
            continue;
        }
        prev_to_new.insert(p.clone(), n.clone());
        new_taken.push(n);
    }
    for (p, n) in &prev_to_new {
        let (Some(ps), Some(ns)) = (
            prev.speaker(p),
            new.speakers.iter_mut().find(|s| &s.id == n),
        ) else {
            continue;
        };
        ns.person_id = ps.person_id.clone();
        ns.link = ps.link;
    }

    let mut inherited = vec![false; prev.utterances.len()];
    for nu in &mut new.utterances {
        let Some(raw) = nu.raw_text.as_deref() else {
            continue;
        };
        let hit = prev.utterances.iter().position(|pu| {
            (pu.start - nu.start).abs() <= 0.05
                && (pu.end - nu.end).abs() <= 0.05
                && pu.raw_text.as_deref() == Some(raw)
        });
        if let Some(i) = hit {
            nu.text = prev.utterances[i].text.clone();
            inherited[i] = true;
        }
    }
    report.unapplied_text = prev
        .utterances
        .iter()
        .zip(&inherited)
        .filter(|(pu, done)| !**done && pu.raw_text.as_deref().is_some_and(|r| r != pu.text))
        .count();

    for c in corrections {
        let CorrectionKind::Speaker { to, start, end, .. } = &c.kind else {
            continue;
        };
        let Some(prev_speaker) = prev.speaker(to) else {
            report.unapplied_speaker += 1;
            continue;
        };
        let hits: Vec<usize> = new
            .utterances
            .iter()
            .enumerate()
            .filter(|(_, u)| {
                let len = u.end - u.start;
                len > EPS && overlap(u.start, u.end, *start, *end) > len / 2.0
            })
            .map(|(i, _)| i)
            .collect();
        if hits.is_empty() {
            report.unapplied_speaker += 1;
            continue;
        }
        let target = match prev_to_new.get(to) {
            Some(n) => n.clone(),
            None => {
                let mut sp = Speaker::numbered(next_speaker_number(&new.speakers));
                sp.person_id = prev_speaker.person_id.clone();
                sp.link = prev_speaker.link;
                let id = sp.id.clone();
                new.speakers.push(sp);
                prev_to_new.insert(to.clone(), id.clone());
                id
            }
        };
        for i in hits {
            new.utterances[i].speaker = target.clone();
            new.utterances[i].speaker_confidence = None;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{now, SpeakerLink};
    use kiroku_protocol::{Capability, Segment, Word};

    fn word(t: &str, s: f64, e: f64) -> Word {
        Word {
            text: t.into(),
            start: s,
            end: e,
            prob: None,
            extra: Default::default(),
        }
    }

    fn seg_with_words(words: Vec<Word>) -> Segment {
        Segment {
            start: words[0].start,
            end: words[words.len() - 1].end,
            text: words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            words: Some(words),
            extra: Default::default(),
        }
    }

    fn tr(segments: Vec<Segment>) -> TranscriptionOutput {
        TranscriptionOutput {
            schema: 1,
            capability: Capability::Transcription,
            model_id: "m".into(),
            language: None,
            duration_sec: None,
            word_separator: " ".into(),
            terms_used: None,
            segments,
            extra: Default::default(),
        }
    }

    fn di(segs: &[(f64, f64, u32)]) -> DiarizationOutput {
        DiarizationOutput {
            schema: 1,
            capability: Capability::Diarization,
            model_id: "d".into(),
            num_speakers: None,
            segments: segs
                .iter()
                .map(|(s, e, sp)| DiarSegment {
                    start: *s,
                    end: *e,
                    speaker: *sp,
                    extra: Default::default(),
                })
                .collect(),
            extra: Default::default(),
        }
    }

    fn texts(t: &Transcript) -> Vec<(&str, &str)> {
        t.utterances
            .iter()
            .map(|u| (u.speaker.as_str(), u.text.as_str()))
            .collect()
    }

    #[test]
    fn word_level_split_by_speaker() {
        let t = tr(vec![seg_with_words(vec![
            word("하나", 0.0, 0.9),
            word("둘", 1.0, 1.9),
            word("셋", 2.0, 2.9),
            word("넷", 3.0, 3.9),
        ])]);
        let d = di(&[(0.0, 2.0, 7), (2.0, 4.0, 3)]);
        let m = merge_transcript("m1", "mic", &t, Some(&d));
        assert_eq!(texts(&m), vec![("s1", "하나 둘"), ("s2", "셋 넷")]);
        assert_eq!(m.utterances[0].id, "u0001");
        assert_eq!(m.utterances[1].start, 2.0);
        assert_eq!(m.utterances[1].end, 3.9);
        assert_eq!(m.speakers[1].label, "화자 2");
        assert_eq!(m.utterances[0].track, "mic");
        assert_eq!(m.utterances[0].raw_text.as_deref(), Some("하나 둘"));
    }

    #[test]
    fn speaker_numbers_follow_first_appearance() {
        let t = tr(vec![
            seg_with_words(vec![word("a", 0.0, 1.0), word("b", 1.0, 2.0)]),
            seg_with_words(vec![word("c", 3.0, 4.0), word("d", 4.0, 5.0)]),
        ]);
        let d = di(&[(0.0, 2.0, 5), (3.0, 5.0, 0)]);
        let m = merge_transcript("m", "mic", &t, Some(&d));
        assert_eq!(texts(&m), vec![("s1", "a b"), ("s2", "c d")]);
    }

    #[test]
    fn short_chunk_is_absorbed_into_previous() {
        let t = tr(vec![seg_with_words(vec![
            word("a", 0.0, 0.9),
            word("b", 1.0, 1.9),
            word("c", 2.0, 2.9),
            word("d", 3.0, 3.9),
            word("e", 4.0, 4.9),
            word("f", 5.0, 5.9),
        ])]);
        let d = di(&[(0.0, 3.0, 0), (3.0, 4.0, 1), (4.0, 6.0, 0)]);
        let m = merge_transcript("m", "mic", &t, Some(&d));
        assert_eq!(texts(&m), vec![("s1", "a b c d e f")]);
        let d = di(&[(0.0, 3.0, 0), (3.0, 4.0, 1), (4.0, 5.0, 0), (5.0, 6.0, 2)]);
        let m = merge_transcript("m", "mic", &t, Some(&d));
        assert_eq!(texts(&m), vec![("s1", "a b c d e f")]);
    }

    #[test]
    fn neighbours_with_the_same_speaker_are_joined_after_absorption() {
        let t = tr(vec![
            seg_with_words(vec![
                word("a", 0.0, 0.9),
                word("b", 1.0, 1.9),
                word("c", 2.0, 2.9),
                word("d", 3.0, 3.9),
                word("e", 4.0, 4.9),
                word("f", 5.0, 5.9),
            ]),
            seg_with_words(vec![word("g", 6.0, 6.9), word("h", 7.0, 7.9)]),
        ]);
        let d = di(&[(0.0, 3.0, 0), (3.0, 4.0, 1), (4.0, 8.0, 0)]);
        let m = merge_transcript("m", "mic", &t, Some(&d));
        assert_eq!(
            texts(&m),
            vec![("s1", "a b c d e f"), ("s1", "g h")],
            "세그먼트 경계는 넘지 않는다"
        );
        assert_eq!(m.utterances[0].end, 5.9);
    }

    #[test]
    fn short_first_chunk_goes_into_next() {
        let t = tr(vec![seg_with_words(vec![
            word("a", 0.0, 0.9),
            word("b", 1.0, 1.9),
            word("c", 2.0, 2.9),
            word("d", 3.0, 3.9),
        ])]);
        let d = di(&[(0.0, 1.0, 0), (1.0, 4.0, 1)]);
        let m = merge_transcript("m", "mic", &t, Some(&d));
        assert_eq!(texts(&m), vec![("s1", "a b c d")]);
        assert_eq!(m.utterances[0].start, 0.0);
    }

    #[test]
    fn single_short_chunk_stays() {
        let t = tr(vec![seg_with_words(vec![word("네", 0.0, 0.5)])]);
        let m = merge_transcript("m", "mic", &t, Some(&di(&[(0.0, 1.0, 0)])));
        assert_eq!(texts(&m), vec![("s1", "네")]);
    }

    #[test]
    fn utterances_do_not_cross_segment_boundaries() {
        let t = tr(vec![
            seg_with_words(vec![word("a", 0.0, 1.0), word("b", 1.0, 2.0)]),
            seg_with_words(vec![word("c", 2.0, 3.0), word("d", 3.0, 4.0)]),
        ]);
        let m = merge_transcript("m", "mic", &t, Some(&di(&[(0.0, 4.0, 0)])));
        assert_eq!(m.utterances.len(), 2);
    }

    #[test]
    fn segment_level_when_no_words() {
        let t = tr(vec![
            Segment {
                start: 0.0,
                end: 5.0,
                text: "첫 문장입니다".into(),
                words: None,
                extra: Default::default(),
            },
            Segment {
                start: 5.0,
                end: 9.0,
                text: "둘째 문장".into(),
                words: None,
                extra: Default::default(),
            },
        ]);
        let d = di(&[(0.0, 4.0, 1), (4.0, 6.0, 0), (6.0, 9.0, 0)]);
        let m = merge_transcript("m", "mic", &t, Some(&d));
        assert_eq!(
            texts(&m),
            vec![("s1", "첫 문장입니다"), ("s2", "둘째 문장")]
        );
        assert_eq!(m.utterances[0].speaker_confidence, Some(0.8));
        assert_eq!(m.utterances[1].speaker_confidence, Some(1.0));
    }

    #[test]
    fn nearest_segment_when_no_overlap() {
        let t = tr(vec![Segment {
            start: 10.0,
            end: 11.0,
            text: "x".into(),
            words: None,
            extra: Default::default(),
        }]);
        let d = di(&[(0.0, 2.0, 4), (8.0, 9.0, 6)]);
        let m = merge_transcript("m", "mic", &t, Some(&d));
        assert_eq!(m.utterances[0].speaker, "s1");
        assert_eq!(m.utterances[0].speaker_confidence, Some(0.0));
        let d = di(&[(0.0, 2.0, 4), (11.5, 12.0, 6)]);
        assert_eq!(
            merge_transcript("m", "mic", &t, Some(&d)).utterances[0].speaker_confidence,
            Some(0.0)
        );
    }

    #[test]
    fn no_diarization_means_single_speaker_and_null_confidence() {
        let t = tr(vec![seg_with_words(vec![
            word("a", 0.0, 1.0),
            word("b", 1.0, 2.0),
        ])]);
        for d in [None, Some(di(&[]))] {
            let m = merge_transcript("m", "mic", &t, d.as_ref());
            assert_eq!(m.speakers.len(), 1);
            assert_eq!(texts(&m), vec![("s1", "a b")]);
            assert_eq!(m.utterances[0].speaker_confidence, None);
        }
    }

    #[test]
    fn utterances_are_sorted_by_start() {
        let t = tr(vec![
            Segment {
                start: 5.0,
                end: 6.0,
                text: "later".into(),
                words: None,
                extra: Default::default(),
            },
            Segment {
                start: 1.0,
                end: 2.0,
                text: "earlier".into(),
                words: None,
                extra: Default::default(),
            },
        ]);
        let m = merge_transcript("m", "mic", &t, None);
        assert_eq!(m.utterances[0].text, "earlier");
        assert_eq!(m.utterances[0].id, "u0001");
    }

    fn base_prev() -> (Transcript, TranscriptionOutput, DiarizationOutput) {
        let t = tr(vec![
            seg_with_words(vec![word("a", 0.0, 1.0), word("b", 1.0, 2.0)]),
            seg_with_words(vec![word("c", 3.0, 4.0), word("d", 4.0, 5.0)]),
            seg_with_words(vec![word("e", 6.0, 7.0), word("f", 7.0, 8.0)]),
        ]);
        let d = di(&[(0.0, 2.0, 0), (3.0, 5.0, 1), (6.0, 8.0, 0)]);
        (merge_transcript("m", "mic", &t, Some(&d)), t, d)
    }

    fn corr(kind: CorrectionKind) -> Correction {
        Correction {
            at: now(),
            by: "user".into(),
            kind,
        }
    }

    #[test]
    fn reconnect_inherits_person_text_and_speaker_edits() {
        let (mut prev, t, _) = base_prev();
        prev.speakers[0].person_id = Some("p_1".into());
        prev.speakers[0].link = SpeakerLink::Confirmed;
        prev.utterances[0].text = "고친 문장".into();
        prev.utterances[1].speaker = "s1".into();
        let corrections = vec![
            corr(CorrectionKind::Text {
                utterance_id: "u0001".into(),
                from: "a b".into(),
                to: "고친 문장".into(),
            }),
            corr(CorrectionKind::Speaker {
                utterance_id: "u0002".into(),
                from: "s2".into(),
                to: "s1".into(),
                start: 3.0,
                end: 5.0,
            }),
        ];
        let d2 = di(&[(0.0, 2.0, 3), (3.0, 5.0, 4), (6.0, 8.0, 3)]);
        let mut new = merge_transcript("m", "mic", &t, Some(&d2));
        let rep = reconnect(&mut new, &prev, &corrections);
        assert_eq!(rep, MergeReport::default());
        assert_eq!(new.speakers[0].person_id.as_deref(), Some("p_1"));
        assert_eq!(new.speakers[0].link, SpeakerLink::Confirmed);
        assert_eq!(new.utterances[0].text, "고친 문장");
        assert_eq!(new.utterances[0].raw_text.as_deref(), Some("a b"));
        assert_eq!(new.utterances[1].speaker, "s1");
        assert_eq!(new.utterances[1].speaker_confidence, None);
    }

    #[test]
    fn reconnect_counts_what_could_not_be_applied() {
        let (mut prev, _, _) = base_prev();
        prev.utterances[0].text = "고친 문장".into();
        let corrections = vec![corr(CorrectionKind::Speaker {
            utterance_id: "u0002".into(),
            from: "s2".into(),
            to: "s1".into(),
            start: 30.0,
            end: 35.0,
        })];
        let t2 = tr(vec![seg_with_words(vec![
            word("x", 0.0, 1.0),
            word("y", 1.0, 2.0),
        ])]);
        let mut new = merge_transcript("m", "mic", &t2, None);
        let rep = reconnect(&mut new, &prev, &corrections);
        assert_eq!(
            rep,
            MergeReport {
                unapplied_text: 1,
                unapplied_speaker: 1
            }
        );
    }

    #[test]
    fn reconnect_creates_speaker_when_none_continues() {
        let (mut prev, t, _) = base_prev();
        prev.speakers[1].person_id = Some("p_2".into());
        prev.speakers[1].link = SpeakerLink::Confirmed;
        let corrections = vec![corr(CorrectionKind::Speaker {
            utterance_id: "u0001".into(),
            from: "s1".into(),
            to: "s2".into(),
            start: 0.0,
            end: 2.0,
        })];
        let d2 = di(&[(0.0, 8.0, 0)]);
        let mut new = merge_transcript("m", "mic", &t, Some(&d2));
        assert_eq!(new.speakers.len(), 1);
        let rep = reconnect(&mut new, &prev, &corrections);
        assert_eq!(rep, MergeReport::default());
        assert_eq!(new.speakers.len(), 2);
        assert_eq!(new.speakers[1].id, "s2");
        assert_eq!(new.speakers[1].label, "화자 2");
        assert_eq!(new.speakers[1].person_id.as_deref(), Some("p_2"));
        assert_eq!(new.utterances[0].speaker, "s2");
        assert_eq!(new.utterances[1].speaker, "s1");
    }

    #[test]
    fn reconnect_later_correction_wins_and_prev_speaker_maps_once() {
        let (mut prev, t, _) = base_prev();
        prev.speakers[0].person_id = Some("p_1".into());
        let corrections = vec![
            corr(CorrectionKind::Speaker {
                utterance_id: "u0001".into(),
                from: "s1".into(),
                to: "s2".into(),
                start: 0.0,
                end: 2.0,
            }),
            corr(CorrectionKind::Speaker {
                utterance_id: "u0001".into(),
                from: "s2".into(),
                to: "s1".into(),
                start: 0.0,
                end: 2.0,
            }),
        ];
        let d2 = di(&[(0.0, 2.0, 0), (3.0, 5.0, 1), (6.0, 8.0, 0)]);
        let mut new = merge_transcript("m", "mic", &t, Some(&d2));
        reconnect(&mut new, &prev, &corrections);
        assert_eq!(new.utterances[0].speaker, "s1");
        let linked = new
            .speakers
            .iter()
            .filter(|s| s.person_id.as_deref() == Some("p_1"))
            .count();
        assert_eq!(linked, 1);
    }
}
