from __future__ import annotations

import argparse
import json
import math
import os
import subprocess
import sys
import tempfile
import time
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
FAILS = []


def expect(ok, label, detail=""):
    print(("통과  " if ok else "실패  ") + label + (("  " + str(detail)) if detail != "" else ""))
    if not ok:
        FAILS.append(label)


class Client:
    def __init__(self, connector_dir, data_dir):
        spec = json.loads((connector_dir / "connector.json").read_text())
        env = dict(os.environ, KIROKU_CONNECTOR_DIR=str(connector_dir), KIROKU_CONNECTOR_DATA_DIR=str(data_dir))
        self.started = time.monotonic()
        self.proc = subprocess.Popen(spec["command"], cwd=connector_dir, env=env, stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, text=True, bufsize=1)
        self.counter = 0

    def read(self):
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError("커넥터가 응답 없이 끝났습니다")
        return json.loads(line)

    def hello(self):
        message = self.read()
        return message, time.monotonic() - self.started

    def request(self, message, final=("check_result", "install_result", "result", "error")):
        self.counter += 1
        message = dict(message, id=str(self.counter))
        self.proc.stdin.write(json.dumps(message, ensure_ascii=False) + "\n")
        self.proc.stdin.flush()
        progress = []
        while True:
            reply = self.read()
            assert reply.get("id") == message["id"], reply
            if reply["type"] == "progress":
                progress.append(reply)
            elif reply["type"] in final:
                return reply, progress

    def close(self):
        try:
            self.proc.stdin.write('{"type":"shutdown"}\n')
            self.proc.stdin.flush()
        except OSError:
            pass
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        return self.proc.returncode


def weighted_accuracy(segments, truth):
    overlap = defaultdict(lambda: defaultdict(float))
    total = 0.0
    for t_start, t_end, voice in truth:
        total += t_end - t_start
        for s in segments:
            common = min(t_end, s["end"]) - max(t_start, s["start"])
            if common > 0:
                overlap[s["speaker"]][voice] += common
    matched = sum(max(votes.values()) for votes in overlap.values())
    return matched / total if total else 0.0


def check_diarization(out, label):
    segs = out["segments"]
    expect(out["schema"] == 1 and out["capability"] == "diarization" and out["model_id"], label + " 공통 필드")
    expect([s["start"] for s in segs] == sorted(s["start"] for s in segs), label + " 시작 시각 순서")
    speakers = sorted({s["speaker"] for s in segs})
    expect(speakers == list(range(len(speakers))), label + " 화자 번호 0부터 연속", speakers)
    expect(out["num_speakers"] == len(speakers), label + " num_speakers 일치", out["num_speakers"])
    expect(all(s["end"] > s["start"] >= 0 for s in segs), label + " 구간 시간 유효")
    return len(speakers)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--audio", default=os.environ.get("KIROKU_TEST_AUDIO"))
    parser.add_argument("--truth", default=os.environ.get("KIROKU_TEST_TRUTH"))
    parser.add_argument("--segmentation-model", default=os.environ.get("KIROKU_TEST_SEGMENTATION_MODEL"))
    parser.add_argument("--embedding-model", default=os.environ.get("KIROKU_TEST_EMBEDDING_MODEL"))
    parser.add_argument("--connector-dir", default=str(HERE))
    parser.add_argument("--data-dir", default=os.environ.get("KIROKU_TEST_DATA_DIR"),
                        help="런타임이 준비된 데이터 폴더. 없으면 임시 폴더에서 install 부터 진행한다")
    parser.add_argument("--skip-install", action="store_true")
    args = parser.parse_args()
    connector_dir = Path(args.connector_dir).resolve()
    scratch = Path(tempfile.mkdtemp(prefix="sherpa-connector-test-"))
    data_dir = Path(args.data_dir) if args.data_dir else scratch / "data"
    data_dir.mkdir(parents=True, exist_ok=True)
    config = {}
    if args.segmentation_model:
        config["segmentation_model_path"] = args.segmentation_model
    if args.embedding_model:
        config["embedding_model_path"] = args.embedding_model
    truth = json.loads(Path(args.truth).read_text())

    print("== hello")
    client = Client(connector_dir, data_dir)
    hello, elapsed = client.hello()
    expect(hello["type"] == "hello" and hello["protocol"] == 1 and hello["name"] == "sherpa-onnx"
           and hello["capabilities"] == ["diarization", "speaker_embedding"], "hello 내용")
    expect(elapsed < 10, "hello 10초 이내", "%.2f초" % elapsed)

    if not args.skip_install:
        print("== 준비 전 check / job")
        reply, _ = client.request({"type": "check", "config": config})
        expect(reply["type"] == "check_result" and reply["ready"] is False, "빈 데이터 폴더에서 ready false", reply.get("ready"))
        expect(sorted(i["key"] for i in reply["items"]) == ["embedding_model", "runtime", "segmentation_model"], "check 항목 키")
        runtime_item = next(i for i in reply["items"] if i["key"] == "runtime")
        expect(runtime_item["installable"] is True, "runtime installable")
        before = sorted(str(p) for p in data_dir.rglob("*"))
        client.request({"type": "check", "config": config})
        expect(before == sorted(str(p) for p in data_dir.rglob("*")), "check 가 데이터 폴더를 바꾸지 않음")
        out_path = str(scratch / "none.json")
        reply, _ = client.request({"type": "job", "capability": "diarization", "input": {"audio_path": args.audio},
                                   "options": {}, "output_path": out_path, "config": config})
        expect(reply["type"] == "error" and reply["code"] == "not_ready", "준비 전 job 은 not_ready", reply.get("code"))
        reply, _ = client.request({"type": "frobnicate"})
        expect(reply["type"] == "error" and reply["code"] == "unsupported", "모르는 type 은 unsupported")


    if not args.skip_install:
        print("== install (runtime, 모델 %s)" % ("config 경로 사용" if config else "내려받기"))
        keys = ["runtime"] + ([] if config else ["segmentation_model", "embedding_model"])
        started = time.monotonic()
        reply, progress = client.request({"type": "install", "keys": keys, "config": config})
        expect(reply["type"] == "install_result" and reply["ok"] is True, "install 성공", reply)
        print("     소요 %.1f초, progress %d건, 마지막 %s" % (time.monotonic() - started, len(progress), progress[-1:] ))
        leftovers = [str(p) for p in data_dir.rglob("*.part")]
        expect(not leftovers, ".part 파일이 남지 않음", leftovers)

    print("== 준비 후 check")
    reply, _ = client.request({"type": "check", "config": config})
    expect(reply["ready"] is True, "ready true", [(i["key"], i["ok"], i["detail"]) for i in reply["items"]])
    expect(isinstance(reply["model_id"], str) and "@" in reply["model_id"], "model_id", reply["model_id"])
    embedding_model_id = reply["model_id"]
    again, _ = client.request({"type": "check", "config": config})
    expect(again["model_id"] == embedding_model_id, "model_id 가 호출마다 같음")

    print("== diarization")
    out_path = scratch / "diar.json"
    started = time.monotonic()
    reply, progress = client.request({"type": "job", "capability": "diarization", "input": {"audio_path": args.audio},
                                      "options": {}, "output_path": str(out_path), "config": config})
    print("     소요 %.1f초, progress %d건" % (time.monotonic() - started, len(progress)))
    expect(reply["type"] == "result" and reply["output_path"] == str(out_path), "result 응답", reply)
    out = json.loads(out_path.read_text())
    expect(reply["model_id"] == out["model_id"], "result.model_id 와 출력 일치")
    n = check_diarization(out, "기본")
    expect(4 <= n <= 8, "기본 설정 화자 4-8명", n)
    accuracy = weighted_accuracy(out["segments"], truth)
    expect(accuracy >= 0.7, "시간 가중 정확도 0.7 이상", "%.3f" % accuracy)
    expect(len(progress) > 0 and all(0 <= (p["fraction"] or 0) <= 1 for p in progress), "progress fraction 범위")
    expect(not list(scratch.glob("*.tmp-*")), "임시 출력 파일이 남지 않음")

    out6 = scratch / "diar6.json"
    reply, _ = client.request({"type": "job", "capability": "diarization", "input": {"audio_path": args.audio},
                               "options": {"num_speakers": 6}, "output_path": str(out6), "config": config})
    data6 = json.loads(out6.read_text())
    expect(check_diarization(data6, "num_speakers=6") == 6, "num_speakers 6 을 주면 6명", data6["num_speakers"])
    print("     num_speakers=6 정확도 %.3f" % weighted_accuracy(data6["segments"], truth))

    print("== speaker_embedding")
    segments = [{"id": "g%04d" % i, "start": s["start"], "end": s["end"]} for i, s in enumerate(out["segments"])]
    segments.append({"id": "short", "start": 1.0, "end": 1.2})
    emb_path = scratch / "emb.json"
    started = time.monotonic()
    reply, progress = client.request({"type": "job", "capability": "speaker_embedding",
                                      "input": {"audio_path": args.audio, "segments": segments},
                                      "options": {}, "output_path": str(emb_path), "config": config})
    print("     소요 %.1f초(구간 %d개)" % (time.monotonic() - started, len(segments)))
    expect(reply["type"] == "result" and reply["model_id"] == embedding_model_id, "result.model_id 가 check 의 model_id 와 같음")
    emb = json.loads(emb_path.read_text())
    expect(emb["schema"] == 1 and emb["capability"] == "speaker_embedding" and emb["normalized"] is True, "공통 필드")
    ids = Counter(v["id"] for v in emb["vectors"])
    expect(set(ids) == {s["id"] for s in segments} and set(ids.values()) == {1}, "모든 id 가 한 번씩")
    expect(emb["dim"] == 192, "dim 192", emb["dim"])
    real = [v for v in emb["vectors"] if v["vector"] is not None]
    lengths = [math.sqrt(sum(x * x for x in v["vector"])) for v in real]
    expect(real and all(len(v["vector"]) == emb["dim"] for v in real), "벡터 차원")
    expect(lengths and max(abs(l - 1) for l in lengths) < 1e-4, "벡터 길이 1", "최대 오차 %.2e" % max(abs(l - 1) for l in lengths))
    short = next(v for v in emb["vectors"] if v["id"] == "short")
    expect(short["vector"] is None and short["reason"] == "too_short", "짧은 구간은 too_short")
    expect(all(v["reason"] is None for v in real), "벡터가 있으면 reason null")

    print("== 오류 경로")
    reply, _ = client.request({"type": "job", "capability": "diarization",
                               "input": {"audio_path": str(scratch / "missing.wav")}, "options": {},
                               "output_path": str(scratch / "x.json"), "config": config})
    expect(reply["type"] == "error" and reply["code"] == "invalid_input", "없는 오디오는 invalid_input", reply.get("code"))
    reply, _ = client.request({"type": "job", "capability": "transcription", "input": {"audio_path": args.audio},
                               "options": {}, "output_path": str(scratch / "x.json"), "config": config})
    expect(reply["type"] == "error" and reply["code"] == "unsupported", "모르는 capability 는 unsupported", reply.get("code"))
    bad_config = dict(config, embedding_model_path=str(scratch / "nope.onnx"))
    reply, _ = client.request({"type": "check", "config": bad_config})
    item = next(i for i in reply["items"] if i["key"] == "embedding_model")
    expect(reply["ready"] is False and item["ok"] is False and item["installable"] is False, "config 경로가 없으면 installable false")
    reply, _ = client.request({"type": "job", "capability": "diarization", "input": {"audio_path": args.audio},
                               "options": {}, "output_path": str(scratch / "x.json"), "config": bad_config})
    expect(reply["type"] == "error" and reply["code"] == "not_ready", "config 모델이 없으면 job 은 not_ready")

    code = client.close()
    expect(code == 0, "shutdown 후 정상 종료", code)
    print("\n결과: %s (임시 폴더 %s)" % ("모두 통과" if not FAILS else "실패 %d건: %s" % (len(FAILS), FAILS), scratch))
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
