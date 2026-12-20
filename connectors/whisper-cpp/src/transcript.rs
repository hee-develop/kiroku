use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub prob: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Option<Vec<Word>>,
}

#[derive(Debug)]
pub struct Parsed {
    pub language: Option<String>,
    pub segments: Vec<Segment>,
}

const REPEAT_LIMIT: usize = 3;
const BLANK_MARKER: &str = "[BLANK_AUDIO]";

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn is_special(token: &str) -> bool {
    let t = token.trim();
    (t.starts_with("[_") && t.ends_with(']')) || (t.starts_with("<|") && t.ends_with("|>"))
}

pub fn parse(bytes: &[u8], use_dtw: bool) -> Result<Parsed, String> {
    let text = String::from_utf8_lossy(bytes);
    let root: Value = serde_json::from_str(&text).map_err(|e| format!("런타임 출력을 읽을 수 없습니다: {e}"))?;
    let items = root
        .get("transcription")
        .and_then(Value::as_array)
        .ok_or("런타임 출력에 transcription이 없습니다")?;
    let mut segments = Vec::new();
    for item in items {
        let ms = |v: &Value, k: &str| v["offsets"][k].as_f64().map(|x| x / 1000.0);
        let (Some(start), Some(end)) = (ms(item, "from"), ms(item, "to")) else {
            continue;
        };
        let text = item["text"].as_str().unwrap_or("").trim().to_string();
        let words = item["tokens"].as_array().and_then(|t| words_from_tokens(t, start, end, &text, use_dtw));
        segments.push(Segment { start, end, text, words });
    }
    Ok(Parsed {
        language: root["result"]["language"].as_str().map(str::to_string),
        segments,
    })
}

fn words_from_tokens(tokens: &[Value], seg_start: f64, seg_end: f64, seg_text: &str, use_dtw: bool) -> Option<Vec<Word>> {
    struct Acc {
        text: String,
        start: f64,
        end: f64,
        probs: Vec<f64>,
    }
    let dtw_time = |token: &Value| token["t_dtw"].as_f64().filter(|t| *t >= 0.0).map(|t| t / 100.0);
    let use_dtw = use_dtw
        && tokens
            .iter()
            .filter(|t| t["text"].as_str().is_some_and(|x| !is_special(x) && !x.trim().is_empty()))
            .all(|t| dtw_time(t).is_some());
    let mut words: Vec<Acc> = Vec::new();
    let mut open = false;
    for token in tokens {
        let Some(raw) = token["text"].as_str() else { continue };
        if is_special(raw) {
            continue;
        }
        let mut start = token["offsets"]["from"].as_f64()? / 1000.0;
        if use_dtw {
            start = dtw_time(token).unwrap_or(start);
        }
        let end = token["offsets"]["to"].as_f64()? / 1000.0;
        let piece = raw.trim_start();
        if piece.is_empty() {
            open = false;
            continue;
        }
        let begins_word = raw.starts_with(char::is_whitespace) || !open;
        if begins_word {
            words.push(Acc { text: String::new(), start, end, probs: Vec::new() });
            open = true;
        }
        let w = words.last_mut()?;
        w.text.push_str(piece);
        w.end = w.end.max(end);
        if let Some(p) = token["p"].as_f64() {
            w.probs.push(p);
        }
    }
    if use_dtw {
        let mut floor = seg_start;
        for w in &mut words {
            w.start = w.start.clamp(floor, seg_end.max(floor));
            floor = w.start;
        }
        let starts: Vec<f64> = words.iter().map(|w| w.start).collect();
        for (i, w) in words.iter_mut().enumerate() {
            w.end = starts.get(i + 1).copied().unwrap_or(seg_end);
        }
    }
    let words: Vec<Word> = words
        .into_iter()
        .map(|w| {
            let start = w.start.clamp(seg_start, seg_end);
            let end = w.end.clamp(start, seg_end);
            let prob = (!w.probs.is_empty()).then(|| round3((w.probs.iter().sum::<f64>() / w.probs.len() as f64).clamp(0.0, 1.0)));
            Word { text: w.text, start: round3(start), end: round3(end), prob }
        })
        .collect();
    let joined = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    (!words.is_empty() && joined == seg_text).then_some(words)
}

pub fn clean(segments: Vec<Segment>) -> Vec<Segment> {
    let kept: Vec<Segment> = segments
        .into_iter()
        .filter(|s| !s.text.is_empty() && s.text != BLANK_MARKER)
        .collect();
    let mut out: Vec<Segment> = Vec::with_capacity(kept.len());
    let mut i = 0;
    while i < kept.len() {
        let mut j = i + 1;
        while j < kept.len() && kept[j].text == kept[i].text {
            j += 1;
        }
        if j - i >= REPEAT_LIMIT {
            out.push(kept[i].clone());
        } else {
            out.extend_from_slice(&kept[i..j]);
        }
        i = j;
    }
    let mut prev_start = 0.0f64;
    for s in &mut out {
        s.start = round3(s.start.max(prev_start));
        s.end = round3(s.end.max(s.start));
        prev_start = s.start;
    }
    out
}

pub fn to_output(
    model_id: &str,
    language: &str,
    duration_sec: f64,
    terms_used: usize,
    segments: &[Segment],
) -> Value {
    let segs: Vec<Value> = segments
        .iter()
        .map(|s| {
            let mut v = json!({"start": s.start, "end": s.end, "text": s.text});
            if let Some(words) = &s.words {
                v["words"] = words
                    .iter()
                    .map(|w| {
                        let mut o = json!({"text": w.text, "start": w.start, "end": w.end});
                        if let Some(p) = w.prob {
                            o["prob"] = json!(p);
                        }
                        o
                    })
                    .collect();
            }
            v
        })
        .collect();
    json!({
        "schema": 1,
        "capability": "transcription",
        "model_id": model_id,
        "language": language,
        "duration_sec": round3(duration_sec),
        "word_separator": " ",
        "terms_used": terms_used,
        "segments": segs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(text: &str, from: u32, to: u32, p: f64) -> Value {
        json!({"text": text, "offsets": {"from": from, "to": to}, "p": p})
    }

    fn doc(segs: Vec<Value>) -> Vec<u8> {
        json!({"result": {"language": "ko"}, "transcription": segs}).to_string().into_bytes()
    }

    fn seg(from: u32, to: u32, text: &str, tokens: Vec<Value>) -> Value {
        json!({"offsets": {"from": from, "to": to}, "text": text, "tokens": tokens})
    }

    fn plain(start: f64, text: &str) -> Segment {
        Segment { start, end: start + 1.0, text: text.into(), words: None }
    }

    #[test]
    fn groups_tokens_into_words_and_attaches_punctuation() {
        let tokens = vec![
            tok("[_BEG_]", 0, 0, 0.99),
            tok(" 이번", 0, 320, 0.9),
            tok(" 배", 400, 500, 0.8),
            tok("포", 500, 600, 1.0),
            tok("를", 600, 700, 0.9),
            tok(".", 700, 720, 0.5),
            tok("[_TT_276]", 720, 720, 0.1),
        ];
        let parsed = parse(&doc(vec![seg(0, 720, " 이번 배포를.", tokens)]), false).unwrap();
        assert_eq!(parsed.language.as_deref(), Some("ko"));
        let words = parsed.segments[0].words.clone().unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!(words[1].text, "배포를.");
        assert_eq!((words[1].start, words[1].end), (0.4, 0.72));
        assert_eq!(words[1].prob, Some(0.8));
    }

    fn tok_dtw(text: &str, from: u32, to: u32, dtw: i64) -> Value {
        json!({"text": text, "offsets": {"from": from, "to": to}, "p": 0.9, "t_dtw": dtw})
    }

    #[test]
    fn dtw_times_become_word_starts_and_next_start_ends_word() {
        let tokens = vec![
            tok_dtw("[_BEG_]", 0, 0, -1),
            tok_dtw(" 이번", 0, 320, 120),
            tok_dtw(" 배", 400, 500, 180),
            tok_dtw("포", 500, 600, 200),
            tok_dtw(".", 600, 620, 230),
        ];
        let parsed = parse(&doc(vec![seg(0, 3000, " 이번 배포.", tokens)]), true).unwrap();
        let words = parsed.segments[0].words.clone().unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!((words[0].start, words[0].end), (1.2, 1.8));
        assert_eq!((words[1].start, words[1].end), (1.8, 3.0));
    }

    #[test]
    fn dtw_falls_back_to_token_times_when_any_token_lacks_it() {
        let tokens = vec![tok_dtw(" 가", 0, 100, 50), tok_dtw(" 나", 100, 200, -1)];
        let parsed = parse(&doc(vec![seg(0, 200, " 가 나", tokens)]), true).unwrap();
        let words = parsed.segments[0].words.clone().unwrap();
        assert_eq!((words[0].start, words[0].end), (0.0, 0.1));
        assert_eq!((words[1].start, words[1].end), (0.1, 0.2));
    }

    #[test]
    fn dtw_starts_never_decrease_and_stay_inside_segment() {
        let tokens = vec![tok_dtw(" 가", 0, 100, 150), tok_dtw(" 나", 100, 200, 100), tok_dtw(" 다", 200, 300, 900)];
        let parsed = parse(&doc(vec![seg(100, 500, " 가 나 다", tokens)]), true).unwrap();
        let words = parsed.segments[0].words.clone().unwrap();
        assert!(words.windows(2).all(|w| w[0].start <= w[1].start));
        assert!(words.iter().all(|w| w.start >= 0.1 && w.end <= 0.5 && w.start <= w.end));
    }

    #[test]
    fn words_dropped_when_join_differs_from_text() {
        let tokens = vec![tok(" 가", 0, 100, 0.9), tok(" 나", 100, 200, 0.9)];
        let parsed = parse(&doc(vec![seg(0, 200, "가  나", tokens)]), false).unwrap();
        assert!(parsed.segments[0].words.is_none());
    }

    #[test]
    fn word_times_are_clamped_into_segment() {
        let tokens = vec![tok(" 가", 0, 900, 0.9)];
        let parsed = parse(&doc(vec![seg(100, 500, " 가", tokens)]), false).unwrap();
        let w = &parsed.segments[0].words.as_ref().unwrap()[0];
        assert_eq!((w.start, w.end), (0.1, 0.5));
    }

    #[test]
    fn invalid_utf8_bytes_do_not_abort() {
        let mut bytes = doc(vec![seg(0, 100, " 가", vec![tok(" 가", 0, 100, 0.9)])]);
        bytes.extend_from_slice(b"  ");
        assert!(parse(&bytes, false).is_ok());
        let mut broken = br#"{"transcription":[{"offsets":{"from":0,"to":100},"text":" "#.to_vec();
        broken.push(0xEA);
        broken.extend_from_slice(br#"","tokens":[]}]}"#);
        assert_eq!(parse(&broken, false).unwrap().segments.len(), 1);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(b"nope", false).is_err());
        assert!(parse(b"{}", false).is_err());
    }

    #[test]
    fn empty_and_blank_segments_dropped() {
        let out = clean(vec![plain(0.0, ""), plain(1.0, "[BLANK_AUDIO]"), plain(2.0, "안녕")]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "안녕");
    }

    #[test]
    fn three_repeats_collapse_two_stay() {
        let out = clean(vec![plain(0.0, "가"), plain(1.0, "가"), plain(2.0, "가"), plain(3.0, "나"), plain(4.0, "다"), plain(5.0, "다")]);
        let texts: Vec<&str> = out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, vec!["가", "나", "다", "다"]);
    }

    #[test]
    fn starts_never_decrease() {
        let out = clean(vec![plain(5.0, "가"), plain(3.0, "나")]);
        assert!(out[1].start >= out[0].start && out[1].end >= out[1].start);
    }

    #[test]
    fn output_shape() {
        let s = Segment {
            start: 0.0,
            end: 1.0,
            text: "가".into(),
            words: Some(vec![Word { text: "가".into(), start: 0.0, end: 1.0, prob: None }]),
        };
        let v = to_output("whisper.cpp/x", "ko", 1.23456, 2, &[s, plain(1.0, "나")]);
        assert_eq!(v["duration_sec"], 1.235);
        assert_eq!(v["word_separator"], " ");
        assert!(v["segments"][0]["words"][0].get("prob").is_none());
        assert!(v["segments"][1].get("words").is_none());
    }
}
