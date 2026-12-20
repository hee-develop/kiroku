# /// script
# requires-python = ">=3.10,<3.14"
# dependencies = [
#   "sherpa-onnx==2.0.4",
#   "numpy",
# ]
# ///
from __future__ import annotations

import json
import os
import sys
import threading
import wave

# 규약 메시지 전용 출력. sherpa-onnx 가 fd 1 에 쓰는 로그가 규약 메시지에 섞이면 본체가 읽지 못한다
REAL_STDOUT = os.fdopen(os.dup(1), "w", encoding="utf-8")
os.dup2(2, 1)

import numpy as np  # noqa: E402
import sherpa_onnx  # noqa: E402

import common  # noqa: E402
from common import ConnectorError  # noqa: E402

SAMPLE_RATE = 16000
SILENT_PEAK = 1e-4


def send(message):
    common.emit(REAL_STDOUT, message)


def exit_when_parent_closes_stdin():
    def wait():
        sys.stdin.buffer.read()
        os._exit(1)

    threading.Thread(target=wait, daemon=True).start()


def read_wav(path):
    try:
        with wave.open(path, "rb") as handle:
            rate, width, channels = handle.getframerate(), handle.getsampwidth(), handle.getnchannels()
            frames = handle.readframes(handle.getnframes())
    except (wave.Error, EOFError, OSError) as exc:
        raise ConnectorError("invalid_input", "WAV 파일을 읽지 못했습니다: %s" % exc)
    if (rate, width, channels) != (SAMPLE_RATE, 2, 1):
        raise ConnectorError("invalid_input", "16kHz 모노 16비트 WAV 가 필요합니다(받은 값: %s Hz, %s 채널, %s 바이트)" % (rate, channels, width))
    return np.frombuffer(frames, dtype=np.int16).astype(np.float32) / 32768.0


def write_output(path, payload):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    temp = "%s.tmp-%d" % (path, os.getpid())
    try:
        with open(temp, "w", encoding="utf-8") as out:
            json.dump(payload, out, ensure_ascii=False)
        os.replace(temp, path)
    except OSError as exc:
        if os.path.exists(temp):
            os.unlink(temp)
        raise ConnectorError("internal", "결과 파일을 쓰지 못했습니다: %s" % exc)


def diarize(request, cfg):
    options = request.get("options") or {}
    num_speakers = options.get("num_speakers")
    if num_speakers is not None and (isinstance(num_speakers, bool) or not isinstance(num_speakers, int) or num_speakers < 1):
        raise ConnectorError("invalid_input", "num_speakers 는 1 이상의 정수여야 합니다")
    samples = read_wav(request["input"]["audio_path"])
    seg_path, _ = common.model_path("segmentation_model", cfg)
    emb_path, _ = common.model_path("embedding_model", cfg)
    threads = cfg["num_threads"]
    config = sherpa_onnx.OfflineSpeakerDiarizationConfig(
        segmentation=sherpa_onnx.OfflineSpeakerSegmentationModelConfig(
            pyannote=sherpa_onnx.OfflineSpeakerSegmentationPyannoteModelConfig(model=str(seg_path)),
            num_threads=threads,
        ),
        embedding=sherpa_onnx.SpeakerEmbeddingExtractorConfig(model=str(emb_path), num_threads=threads),
        clustering=sherpa_onnx.FastClusteringConfig(
            num_clusters=num_speakers if num_speakers else -1,
            threshold=cfg["cluster_threshold"],
        ),
    )
    if not config.validate():
        raise ConnectorError("not_ready", "모델 설정이 올바르지 않습니다")
    engine = sherpa_onnx.OfflineSpeakerDiarization(config)
    last = [-1.0]

    def on_progress(done, total):
        fraction = done / total if total else None
        if fraction is not None and fraction - last[0] >= 0.02:
            last[0] = fraction
            send({"type": "progress", "id": request["id"], "fraction": min(fraction, 0.99), "message": "화자 분리 중"})
        return 0

    result = engine.process(samples, callback=on_progress).sort_by_start_time()
    labels = {}
    segments = []
    for item in result:
        speaker = labels.setdefault(item.speaker, len(labels))
        segments.append({"start": round(float(item.start), 3), "end": round(float(item.end), 3), "speaker": speaker})
    return {
        "schema": 1,
        "capability": "diarization",
        "model_id": common.diarization_model_id(cfg),
        "num_speakers": len(labels),
        "segments": segments,
    }


def parse_segments(raw):
    if not isinstance(raw, list):
        raise ConnectorError("invalid_input", "input.segments 는 배열이어야 합니다")
    seen = set()
    parsed = []
    for item in raw:
        if not isinstance(item, dict) or not isinstance(item.get("id"), str):
            raise ConnectorError("invalid_input", "segments 의 각 항목에는 문자열 id 가 필요합니다")
        start, end = item.get("start"), item.get("end")
        numeric = all(isinstance(v, (int, float)) and not isinstance(v, bool) for v in (start, end))
        if not numeric or start < 0 or end < start:
            raise ConnectorError("invalid_input", "구간 %s 의 시작과 끝이 올바르지 않습니다" % item["id"])
        if item["id"] in seen:
            raise ConnectorError("invalid_input", "구간 id 가 중복되었습니다: %s" % item["id"])
        seen.add(item["id"])
        parsed.append((item["id"], float(start), float(end)))
    return parsed


def embed(request, cfg):
    segments = parse_segments((request.get("input") or {}).get("segments"))
    samples = read_wav(request["input"]["audio_path"])
    emb_path, _ = common.model_path("embedding_model", cfg)
    config = sherpa_onnx.SpeakerEmbeddingExtractorConfig(model=str(emb_path), num_threads=cfg["num_threads"])
    if not config.validate():
        raise ConnectorError("not_ready", "모델 설정이 올바르지 않습니다")
    extractor = sherpa_onnx.SpeakerEmbeddingExtractor(config)
    vectors = []
    last = 0.0
    for index, (segment_id, start, end) in enumerate(segments):
        first = min(int(round(start * SAMPLE_RATE)), len(samples))
        chunk = samples[first:min(int(round(end * SAMPLE_RATE)), len(samples))]
        vector, reason = None, None
        if end - start < cfg["min_segment_sec"] or len(chunk) == 0:
            reason = "too_short"
        elif float(np.max(np.abs(chunk))) < SILENT_PEAK:
            reason = "silent"
        else:
            stream = extractor.create_stream()
            stream.accept_waveform(sample_rate=SAMPLE_RATE, waveform=chunk)
            stream.input_finished()
            if not extractor.is_ready(stream):
                reason = "too_short"
            else:
                raw = np.asarray(extractor.compute(stream), dtype=np.float64)
                norm = float(np.linalg.norm(raw))
                if norm == 0.0 or not np.isfinite(norm):
                    reason = "silent"
                else:
                    vector = (raw / norm).tolist()
        vectors.append({"id": segment_id, "vector": vector, "reason": reason})
        fraction = (index + 1) / len(segments)
        if fraction - last >= 0.02:
            last = fraction
            send({"type": "progress", "id": request["id"], "fraction": min(fraction, 0.99), "message": "화자 벡터 추출 중"})
    return {
        "schema": 1,
        "capability": "speaker_embedding",
        "model_id": common.embedding_model_id(cfg),
        "dim": extractor.dim,
        "normalized": True,
        "vectors": vectors,
    }


def run_job(request):
    cfg = common.read_config(request.get("config"))
    capability = request.get("capability")
    if capability == "diarization":
        payload = diarize(request, cfg)
    elif capability == "speaker_embedding":
        payload = embed(request, cfg)
    else:
        raise ConnectorError("unsupported", "지원하지 않는 기능입니다: %s" % capability)
    write_output(request["output_path"], payload)
    send({"type": "result", "id": request["id"], "output_path": request["output_path"], "model_id": payload["model_id"]})


def main():
    if "--probe" in sys.argv:
        print(json.dumps({"sherpa_onnx": sherpa_onnx.__version__, "python": "%d.%d.%d" % sys.version_info[:3]}), file=REAL_STDOUT, flush=True)
        return
    request = json.loads(sys.stdin.buffer.readline().decode("utf-8"))
    exit_when_parent_closes_stdin()
    try:
        run_job(request)
    except ConnectorError as exc:
        send({"type": "error", "id": request.get("id"), "code": exc.code, "message": exc.message, "retryable": exc.retryable})
    except Exception as exc:
        send({"type": "error", "id": request.get("id"), "code": "runtime_failed",
              "message": "추론 중 오류가 발생했습니다: %s" % exc, "retryable": False})


if __name__ == "__main__":
    main()
    REAL_STDOUT.flush()
    os._exit(0)
