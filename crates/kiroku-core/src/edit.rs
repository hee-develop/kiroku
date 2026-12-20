//! 수정 연산(`storage.md` 6장)의 `transcript` 변환. 파일을 건드리지 않는 순수 함수들.
//! 없는 발화나 화자를 가리키거나 거부되면 `transcript`를 바꾸지 않고 오류를 돌려준다.

use kiroku_protocol::TranscriptionOutput;

use crate::error::{Error, Result};
use crate::merge::next_speaker_number;
use crate::model::{CorrectionKind, Person, Speaker, SpeakerLink, Transcript, Utterance};

fn utterance_index(t: &Transcript, id: &str) -> Result<usize> {
    t.utterances
        .iter()
        .position(|u| u.id == id)
        .ok_or_else(|| Error::NotFound(format!("발화를 찾을 수 없습니다: {id}")))
}

fn speaker_index(t: &Transcript, id: &str) -> Result<usize> {
    t.speakers
        .iter()
        .position(|s| s.id == id)
        .ok_or_else(|| Error::NotFound(format!("화자를 찾을 수 없습니다: {id}")))
}

/// 문장 고치기. 같은 문장이면 아무것도 하지 않고 `None`을 돌려준다.
pub fn edit_text(
    t: &mut Transcript,
    utterance_id: &str,
    new_text: &str,
) -> Result<Option<CorrectionKind>> {
    let i = utterance_index(t, utterance_id)?;
    let new_text = new_text.trim();
    if new_text.is_empty() {
        return Err(Error::InvalidInput("문장이 비어 있습니다".into()));
    }
    let u = &mut t.utterances[i];
    if u.text == new_text {
        return Ok(None);
    }
    let from = std::mem::replace(&mut u.text, new_text.to_string());
    Ok(Some(CorrectionKind::Text {
        utterance_id: utterance_id.to_string(),
        from,
        to: new_text.to_string(),
    }))
}

/// 문장의 화자 바꾸기. `speaker_confidence`는 `null`이 된다.
pub fn edit_speaker(
    t: &mut Transcript,
    utterance_id: &str,
    speaker_id: &str,
) -> Result<Option<CorrectionKind>> {
    let i = utterance_index(t, utterance_id)?;
    speaker_index(t, speaker_id)?;
    let u = &mut t.utterances[i];
    if u.speaker == speaker_id {
        return Ok(None);
    }
    let from = std::mem::replace(&mut u.speaker, speaker_id.to_string());
    u.speaker_confidence = None;
    Ok(Some(CorrectionKind::Speaker {
        utterance_id: utterance_id.to_string(),
        from,
        to: speaker_id.to_string(),
        start: u.start,
        end: u.end,
    }))
}

/// 새 화자 만들기. 만든 화자의 `id`와 기록할 수정을 돌려준다.
pub fn new_speaker(t: &mut Transcript) -> (String, CorrectionKind) {
    let sp = Speaker::numbered(next_speaker_number(&t.speakers));
    let id = sp.id.clone();
    t.speakers.push(sp);
    (id.clone(), CorrectionKind::SpeakerNew { speaker_id: id })
}

/// 화자를 사람에 연결한다. `None`이면 연결을 끊는다. 바뀐 것이 없으면 `None`을 돌려준다.
pub fn link_speaker(
    t: &mut Transcript,
    speaker_id: &str,
    person: Option<&Person>,
) -> Result<Option<CorrectionKind>> {
    let i = speaker_index(t, speaker_id)?;
    let sp = &mut t.speakers[i];
    let to_person = person.map(|p| p.id.clone());
    if sp.person_id == to_person {
        return Ok(None);
    }
    let from_person = std::mem::replace(&mut sp.person_id, to_person.clone());
    sp.link = if to_person.is_some() {
        SpeakerLink::Confirmed
    } else {
        SpeakerLink::Unassigned
    };
    Ok(Some(CorrectionKind::SpeakerLink {
        speaker_id: speaker_id.to_string(),
        from_person,
        to_person,
    }))
}

fn split_at_chars(s: &str, at: usize) -> (String, String) {
    let front: String = s.chars().take(at).collect();
    let back: String = s.chars().skip(at).collect();
    (front.trim().to_string(), back.trim().to_string())
}

/// 단어별 시간이 있으면 뒷부분의 첫 단어가 시작하는 시각.
fn word_split_time(u: &Utterance, back_first_char: usize, tr: &TranscriptionOutput) -> Option<f64> {
    if u.raw_text.as_deref() != Some(u.text.as_str()) {
        return None;
    }
    let mut words = Vec::new();
    for seg in &tr.segments {
        if seg.end < u.start - 1e-6 || seg.start > u.end + 1e-6 {
            continue;
        }
        for w in seg.words()? {
            let mid = (w.start + w.end) / 2.0;
            if mid >= u.start - 1e-6 && mid <= u.end + 1e-6 {
                words.push(w);
            }
        }
    }
    if words.is_empty() {
        return None;
    }
    let sep = tr.word_separator.as_str();
    let joined = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(sep);
    if joined != u.text {
        return None;
    }
    let sep_len = sep.chars().count();
    let mut offset = 0usize;
    for w in words {
        let len = w.text.chars().count();
        if offset + len > back_first_char {
            return Some(w.start);
        }
        offset += len + sep_len;
    }
    None
}

/// 문장 나누기. `words`는 `analysis/transcription.<트랙>.json`의 내용(있으면).
pub fn split_utterance(
    t: &mut Transcript,
    utterance_id: &str,
    at_char: usize,
    words: Option<&TranscriptionOutput>,
) -> Result<CorrectionKind> {
    let i = utterance_index(t, utterance_id)?;
    let u = t.utterances[i].clone();
    let total = u.text.chars().count();
    if at_char == 0 || at_char >= total {
        return Err(Error::InvalidInput(format!(
            "나눌 위치는 1부터 {}까지여야 합니다({at_char})",
            total.saturating_sub(1)
        )));
    }
    let (front, back) = split_at_chars(&u.text, at_char);
    if front.is_empty() || back.is_empty() {
        return Err(Error::InvalidInput("나눈 앞뒤 문장 중 비어 있는 쪽이 있습니다".into()));
    }
    let back_first_char = at_char
        + u.text
            .chars()
            .skip(at_char)
            .take_while(|c| c.is_whitespace())
            .count();

    let proportional = || {
        let f = front.chars().count() as f64;
        let b = back.chars().count() as f64;
        u.start + (u.end - u.start) * (f / (f + b))
    };
    let mut at_sec = words
        .and_then(|tr| word_split_time(&u, back_first_char, tr))
        .unwrap_or_else(proportional);
    if !(at_sec > u.start && at_sec < u.end) {
        at_sec = (u.start + u.end) / 2.0;
    }

    let (raw_front, raw_back) = match u.raw_text.as_deref() {
        Some(raw) if raw == u.text => {
            let (a, b) = split_at_chars(raw, at_char);
            (Some(a), Some(b))
        }
        _ => (None, None),
    };

    let next = t
        .utterances
        .iter()
        .filter_map(|x| x.id.strip_prefix('u').and_then(|n| n.parse::<usize>().ok()))
        .max()
        .unwrap_or(0)
        + 1;
    let new_id = format!("u{next:04}");

    let mut second = u.clone();
    second.id = new_id.clone();
    second.start = at_sec;
    second.text = back;
    second.raw_text = raw_back;
    second.speaker_confidence = None;

    let first = &mut t.utterances[i];
    first.end = at_sec;
    first.text = front;
    first.raw_text = raw_front;
    first.speaker_confidence = None;

    t.utterances.insert(i + 1, second);
    t.utterances.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| (a.id.len(), &a.id).cmp(&(b.id.len(), &b.id)))
    });
    Ok(CorrectionKind::Split {
        utterance_id: utterance_id.to_string(),
        at_char,
        at_sec,
        new_ids: vec![utterance_id.to_string(), new_id],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Extra;
    use kiroku_protocol::{Capability, Segment, Word};

    fn utt(id: &str, start: f64, end: f64, speaker: &str, text: &str) -> Utterance {
        Utterance {
            id: id.into(),
            track: "mic".into(),
            start,
            end,
            speaker: speaker.into(),
            text: text.into(),
            raw_text: Some(text.into()),
            speaker_confidence: Some(0.9),
            extra: Extra::new(),
        }
    }

    fn transcript() -> Transcript {
        Transcript {
            schema: 1,
            meeting_id: "m".into(),
            speakers: vec![Speaker::numbered(1), Speaker::numbered(2)],
            utterances: vec![
                utt("u0001", 0.0, 10.0, "s1", "안녕하세요 반갑습니다 오늘 회의"),
                utt("u0002", 10.0, 12.0, "s2", "네"),
            ],
            extra: Extra::new(),
        }
    }

    fn words_output() -> TranscriptionOutput {
        let w = |t: &str, s: f64, e: f64| Word {
            text: t.into(),
            start: s,
            end: e,
            prob: None,
            extra: Extra::new(),
        };
        TranscriptionOutput {
            schema: 1,
            capability: Capability::Transcription,
            model_id: "m".into(),
            language: None,
            duration_sec: None,
            word_separator: " ".into(),
            terms_used: None,
            segments: vec![Segment {
                start: 0.0,
                end: 10.0,
                text: "안녕하세요 반갑습니다 오늘 회의".into(),
                words: Some(vec![
                    w("안녕하세요", 0.0, 3.0),
                    w("반갑습니다", 3.5, 6.0),
                    w("오늘", 7.0, 8.0),
                    w("회의", 8.5, 10.0),
                ]),
                extra: Extra::new(),
            }],
            extra: Extra::new(),
        }
    }

    #[test]
    fn text_edit_keeps_raw_text() {
        let mut t = transcript();
        let c = edit_text(&mut t, "u0001", "  고친 문장 ").unwrap().unwrap();
        assert_eq!(t.utterances[0].text, "고친 문장");
        assert_eq!(
            t.utterances[0].raw_text.as_deref(),
            Some("안녕하세요 반갑습니다 오늘 회의")
        );
        assert!(
            matches!(c, CorrectionKind::Text { from, to, .. } if from.starts_with("안녕") && to == "고친 문장")
        );
    }

    #[test]
    fn rejected_edits_leave_transcript_unchanged() {
        let mut t = transcript();
        let before = t.clone();
        assert!(edit_text(&mut t, "u0001", "  ").is_err());
        assert!(edit_text(&mut t, "u9999", "x").is_err());
        assert!(edit_speaker(&mut t, "u0001", "s9").is_err());
        assert!(edit_speaker(&mut t, "u9999", "s1").is_err());
        assert!(link_speaker(&mut t, "s9", None).is_err());
        assert!(split_utterance(&mut t, "u0001", 0, None).is_err());
        assert!(split_utterance(&mut t, "u0001", 999, None).is_err());
        assert!(split_utterance(&mut t, "u9999", 3, None).is_err());
        assert_eq!(t, before);
    }

    #[test]
    fn speaker_edit_clears_confidence() {
        let mut t = transcript();
        let c = edit_speaker(&mut t, "u0001", "s2").unwrap().unwrap();
        assert_eq!(t.utterances[0].speaker, "s2");
        assert_eq!(t.utterances[0].speaker_confidence, None);
        assert!(
            matches!(c, CorrectionKind::Speaker { from, to, start, end, .. } if from == "s1" && to == "s2" && start == 0.0 && end == 10.0)
        );
        assert!(edit_speaker(&mut t, "u0001", "s2").unwrap().is_none());
    }

    #[test]
    fn new_speaker_takes_next_number() {
        let mut t = transcript();
        let (id, c) = new_speaker(&mut t);
        assert_eq!(id, "s3");
        assert_eq!(t.speakers[2].label, "화자 3");
        assert_eq!(
            c,
            CorrectionKind::SpeakerNew {
                speaker_id: "s3".into()
            }
        );
    }

    #[test]
    fn linking_sets_and_clears_person() {
        let mut t = transcript();
        let p = Person {
            schema: 1,
            id: "p_1".into(),
            name: "김민수".into(),
            created_at: crate::model::now(),
            extra: Extra::new(),
        };
        link_speaker(&mut t, "s1", Some(&p)).unwrap().unwrap();
        assert_eq!(t.speakers[0].link, SpeakerLink::Confirmed);
        assert_eq!(t.speakers[0].label, "화자 1");
        let c = link_speaker(&mut t, "s1", None).unwrap().unwrap();
        assert_eq!(t.speakers[0].link, SpeakerLink::Unassigned);
        assert_eq!(t.speakers[0].person_id, None);
        assert!(matches!(
            c,
            CorrectionKind::SpeakerLink {
                from_person: Some(_),
                to_person: None,
                ..
            }
        ));
    }

    #[test]
    fn split_uses_word_times_when_text_is_raw() {
        let mut t = transcript();
        let tr = words_output();
        let c = split_utterance(&mut t, "u0001", 12, Some(&tr)).unwrap();
        assert_eq!(t.utterances.len(), 3);
        assert_eq!(t.utterances[0].text, "안녕하세요 반갑습니다");
        assert_eq!(t.utterances[1].text, "오늘 회의");
        assert_eq!(t.utterances[0].end, 7.0);
        assert_eq!(t.utterances[1].start, 7.0);
        assert_eq!(t.utterances[1].id, "u0003");
        assert_eq!(t.utterances[1].end, 10.0);
        assert_eq!(t.utterances[1].speaker, "s1");
        assert_eq!(
            t.utterances[0].raw_text.as_deref(),
            Some("안녕하세요 반갑습니다")
        );
        assert_eq!(t.utterances[1].raw_text.as_deref(), Some("오늘 회의"));
        assert_eq!(t.utterances[0].speaker_confidence, None);
        assert_eq!(t.utterances[1].speaker_confidence, None);
        assert_eq!(t.utterances[2].id, "u0002");
        assert!(
            matches!(c, CorrectionKind::Split { at_sec, new_ids, at_char: 12, .. } if at_sec == 7.0 && new_ids == ["u0001", "u0003"])
        );
    }

    #[test]
    fn split_is_proportional_without_words_or_after_text_edit() {
        let mut t = transcript();
        let c = split_utterance(&mut t, "u0001", 12, None).unwrap();
        let CorrectionKind::Split { at_sec, .. } = c else {
            panic!()
        };
        assert!((at_sec - 10.0 * 11.0 / 16.0).abs() < 1e-9, "{at_sec}");
        assert_eq!(t.utterances[0].end, at_sec);

        let mut t = transcript();
        edit_text(&mut t, "u0001", "고친 문장 두 번째 부분").unwrap();
        split_utterance(&mut t, "u0001", 6, Some(&words_output())).unwrap();
        assert_eq!(t.utterances[0].text, "고친 문장");
        assert_eq!(t.utterances[1].text, "두 번째 부분");
        assert_eq!(t.utterances[0].raw_text, None);
        assert_eq!(t.utterances[1].raw_text, None);
        let at = t.utterances[0].end;
        assert!((at - 10.0 * 5.0 / 12.0).abs() < 1e-9, "{at}");
    }

    #[test]
    fn split_proportion_is_exact() {
        let mut t = transcript();
        t.utterances[0].text = "가나다라 마바사아자차".into();
        t.utterances[0].raw_text = None;
        split_utterance(&mut t, "u0001", 5, None).unwrap();
        assert!((t.utterances[0].end - 4.0).abs() < 1e-9);
    }

    #[test]
    fn split_rejects_blank_halves() {
        let mut t = transcript();
        t.utterances[0].text = "가나   ".into();
        assert!(split_utterance(&mut t, "u0001", 3, None).is_err());
    }

    #[test]
    fn out_of_range_word_time_falls_back_to_midpoint() {
        let mut t = transcript();
        let mut tr = words_output();
        tr.segments[0].words.as_mut().unwrap()[2].start = 0.0;
        tr.segments[0].words.as_mut().unwrap()[0].end = 0.0;
        split_utterance(&mut t, "u0001", 1, Some(&tr)).unwrap();
        assert!(t.utterances[0].end > 0.0 && t.utterances[0].end < 10.0);
    }
}
