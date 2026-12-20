#!/usr/bin/env python3
"""kiroku 커넥터 규약 수준 시험. 사용법은 README.md 의 "시험" 절 참고."""
import argparse
import hashlib
import json
import os
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
FAILURES = []


def check(name, cond, detail=""):
    print(("통과  " if cond else "실패  ") + name + (f"  [{detail}]" if detail and not cond else ""))
    if not cond:
        FAILURES.append(name)
    return cond


class Connector:
    def __init__(self, command, cwd, data_dir, stderr_path):
        env = dict(os.environ)
        env["KIROKU_CONNECTOR_DIR"] = cwd
        env["KIROKU_CONNECTOR_DATA_DIR"] = data_dir
        self.stderr_file = open(stderr_path, "wb")
        self.proc = subprocess.Popen(
            command, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.stderr_file
        )
        self.buf = b""
        self.stderr_path = stderr_path
        self.hello = self.recv(30)

    def send(self, msg):
        self.proc.stdin.write((json.dumps(msg, ensure_ascii=False) + "\n").encode())
        self.proc.stdin.flush()

    def recv(self, timeout):
        deadline = time.time() + timeout
        fd = self.proc.stdout.fileno()
        while b"\n" not in self.buf:
            left = deadline - time.time()
            if left <= 0:
                raise TimeoutError("응답 시간 초과")
            ready, _, _ = select.select([fd], [], [], left)
            if ready:
                chunk = os.read(fd, 65536)
                if not chunk:
                    raise EOFError("커넥터가 표준 출력을 닫았다")
                self.buf += chunk
        line, self.buf = self.buf.split(b"\n", 1)
        return json.loads(line)

    def request(self, msg, timeout=600, on_progress=None):
        self.send(msg)
        progress = []
        while True:
            m = self.recv(timeout)
            if m.get("id") != msg.get("id"):
                raise AssertionError(f"id 가 다르다: {m}")
            if m["type"] == "progress":
                progress.append(m)
                if on_progress and on_progress(m):
                    return None, progress
                continue
            return m, progress

    def stderr_text(self):
        self.stderr_file.flush()
        with open(self.stderr_path, "rb") as f:
            return f.read().decode("utf-8", "replace")

    def shutdown(self):
        try:
            self.send({"type": "shutdown"})
            self.proc.wait(timeout=10)
        except Exception:
            self.proc.kill()
            self.proc.wait()
        self.stderr_file.close()
        return self.proc.returncode

    def kill(self):
        self.proc.send_signal(signal.SIGKILL)
        self.proc.wait()
        self.stderr_file.close()


def validate_transcription(path, expected_duration, expect_terms_used=None):
    with open(path, encoding="utf-8") as f:
        d = json.load(f)
    check("출력: schema, capability, model_id", d.get("schema") == 1 and d.get("capability") == "transcription" and str(d.get("model_id", "")).startswith("whisper.cpp/"), str(d.get("model_id")))
    check("출력: word_separator 가 공백", d.get("word_separator") == " ")
    segs = d["segments"]
    check(f"출력: 세그먼트 15개 이상 (실제 {len(segs)})", len(segs) >= 15)
    check("출력: duration_sec 약 136", abs(d["duration_sec"] - expected_duration) < 1.0, str(d["duration_sec"]))
    mono = all(segs[i]["start"] <= segs[i + 1]["start"] for i in range(len(segs) - 1)) and all(s["end"] >= s["start"] >= 0 for s in segs)
    check("출력: 시각 단조 증가", mono)
    check("출력: text 비어 있지 않고 앞뒤 공백 없음", all(s["text"] and s["text"] == s["text"].strip() for s in segs))
    with_words = [s for s in segs if "words" in s]
    check(f"출력: words 이은 글 == text (words 있는 세그먼트 {len(with_words)}/{len(segs)})", len(with_words) > 0 and all(" ".join(w["text"] for w in s["words"]) == s["text"] for s in with_words))
    wordsok = all(
        all(0 <= w.get("prob", 0) <= 1 and w["start"] <= w["end"] and s["start"] - 1e-6 <= w["start"] and w["end"] <= s["end"] + 1e-6 for w in s["words"])
        for s in with_words
    )
    check("출력: 단어 시각이 세그먼트 안, prob 0-1", wordsok)
    check("출력: '배포 일정' 포함", any("배포 일정" in s["text"] for s in segs))
    if expect_terms_used is not None:
        check(f"출력: terms_used == {expect_terms_used}", d.get("terms_used") == expect_terms_used, str(d.get("terms_used")))
    return d


def run_job(conn, jid, audio, out, options=None, config=None):
    return conn.request(
        {"type": "job", "id": jid, "capability": "transcription", "input": {"audio_path": audio}, "options": options or {}, "output_path": out, "config": config or {}}
    )


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--audio", required=True)
    ap.add_argument("--model", required=True, help="ggml 모델 파일의 절대 경로")
    ap.add_argument("--binary", default=os.path.join(ROOT, "target", "release", "kiroku-connector-whisper-cpp"))
    ap.add_argument("--whisper-cli", default=None, help="config.binary_path 로 넘길 whisper-cli 경로(없으면 자동 탐색)")
    ap.add_argument("--names-audio", default=None, help="Zephyrix, Quillbase, Noctivane, Kiroku, Heka 를 한글 발음으로 여러 번 말하는 음성. 주면 terms 반영 시험을 한다")
    ap.add_argument("--truth", default=None, help="발화 경계 [시작, 끝, 목소리] 목록 JSON. 주면 발화 첫 단어의 시작 시각 오차를 본다")
    ap.add_argument("--skip-install", action="store_true")
    ap.add_argument("--skip-install-sh", action="store_true")
    args = ap.parse_args()

    work = tempfile.mkdtemp(prefix="kiroku-whisper-e2e-")
    audio = os.path.abspath(args.audio)
    cfg = {"model_path": os.path.abspath(args.model)}
    if args.whisper_cli:
        cfg["binary_path"] = os.path.abspath(args.whisper_cli)
    data_dir = os.path.join(work, "data")
    os.makedirs(data_dir)
    conn = Connector([args.binary], ROOT, data_dir, os.path.join(work, "stderr-main.log"))

    print("== hello")
    h = conn.hello
    check("hello 내용", h.get("type") == "hello" and h.get("protocol") == 1 and h.get("name") == "whisper-cpp" and h.get("capabilities") == ["transcription"] and h.get("audio") == {"container": "wav", "encoding": "pcm_s16le", "sample_rate": 16000, "channels": 1}, str(h))

    print("== check (model_path 지정)")
    r, _ = conn.request({"type": "check", "id": "c1", "config": cfg}, 60)
    check("check: ready true", r["type"] == "check_result" and r["ready"] is True, json.dumps(r, ensure_ascii=False))
    check("check: model_id", str(r["model_id"]).startswith("whisper.cpp/ggml-"), str(r["model_id"]))
    check("check: limits.terms_max_tokens 224", r["limits"] == {"terms_max_tokens": 224})
    check("check: runtime, model 항목", [i["key"] for i in r["items"]] == ["runtime", "model"] and all(i["ok"] for i in r["items"]))
    check("check: 항목 필드 완비", all({"key", "label", "ok", "detail", "installable", "size_bytes", "source"} <= set(i) for i in r["items"]))
    model_id = r["model_id"]

    print("== job (terms 없음)")
    out1 = os.path.join(work, "out1.json")
    t0 = time.time()
    res, prog = run_job(conn, "j1", audio, out1, {"language": "ko"}, cfg)
    elapsed = time.time() - t0
    check("job: result 응답", res["type"] == "result" and res["output_path"] == out1 and res["model_id"] == model_id, json.dumps(res, ensure_ascii=False))
    check(f"job: progress {len(prog)}번, 0-1 사이", len(prog) >= 2 and all(p["fraction"] is None or 0 <= p["fraction"] <= 1 for p in prog))
    print(f"      처리 시간 {elapsed:.1f}초")
    d1 = validate_transcription(out1, 136.0, 0)
    if args.truth:
        with open(args.truth, encoding="utf-8") as f:
            truth = json.load(f)
        starts = [w["start"] for sg in d1["segments"] for w in sg.get("words", [])]
        errs = [min(abs(st - t[0]) for st in starts) for t in truth]
        check(f"단어 시각: 발화 첫 단어 시작이 정답과 0.4초 이내 (최대 오차 {max(errs):.2f}초)", max(errs) <= 0.4, str([round(e, 2) for e in errs]))
    check("job: 임시 파일이 남지 않음", not [f for f in os.listdir(work) if ".tmp" in f])
    leftover = [f for f in os.listdir(tempfile.gettempdir()) if f.startswith("kiroku-whisper-") and f.endswith(".json")]
    check("job: 런타임 임시 파일 삭제", not leftover, str(leftover))

    print("== job (terms 3개)")
    out2 = os.path.join(work, "out2.json")
    res, _ = run_job(conn, "j2", audio, out2, {"language": "ko", "terms": ["배포 일정", "검증", "kiroku"]}, cfg)
    check("job(terms): result", res["type"] == "result", json.dumps(res, ensure_ascii=False))
    validate_transcription(out2, 136.0, 3)

    print("== job (아주 긴 terms)")
    out3 = os.path.join(work, "out3.json")
    terms = [f"고유명사{i}번" for i in range(5000)]
    res, _ = run_job(conn, "j3", audio, out3, {"language": "ko", "terms": terms}, cfg)
    check("job(긴 terms): 실패하지 않음", res["type"] == "result", json.dumps(res, ensure_ascii=False))
    if res["type"] == "result":
        d3 = validate_transcription(out3, 136.0)
        check(f"job(긴 terms): terms_used 가 0보다 크고 5000보다 작음 ({d3['terms_used']})", 0 < d3["terms_used"] < 5000)

    if args.names_audio:
        print("== terms 반영 (표기가 목록을 따르는지)")
        names_audio = os.path.abspath(args.names_audio)
        names = ["Zephyrix", "Quillbase", "Noctivane", "Kiroku", "Heka"]

        def latin_hits(path):
            with open(path, encoding="utf-8") as f:
                d = json.load(f)
            early = sum(sum(s["text"].lower().count(n.lower()) for n in names) for s in d["segments"] if s["start"] < 30)
            late = sum(sum(s["text"].lower().count(n.lower()) for n in names) for s in d["segments"] if s["start"] >= 30)
            return d, early, late

        outn0 = os.path.join(work, "names0.json")
        res, _ = run_job(conn2 := Connector([args.binary], ROOT, data_dir, os.path.join(work, "stderr-names.log")), "n0", names_audio, outn0, {"language": "ko"}, cfg)
        d0, e0, l0 = latin_hits(outn0)
        check(f"terms 없음: 목록 표기 0회 (앞 {e0}, 이후 {l0})", res["type"] == "result" and e0 + l0 == 0)
        outn1 = os.path.join(work, "names1.json")
        res, _ = run_job(conn2, "n1", names_audio, outn1, {"language": "ko", "terms": names}, cfg)
        d1n, e1, l1 = latin_hits(outn1)
        check(f"terms 있음: 앞 30초 이후에도 목록 표기 (앞 {e1}, 이후 {l1})", res["type"] == "result" and e1 >= 1 and l1 >= 3)
        check("terms_used 5", d1n["terms_used"] == 5)
        log = conn2.stderr_text()
        check("런타임 프롬프트 경고 없음, -mc 로그 있음", "too long" not in log and "-mc " in log, log[-300:])
        conn2.shutdown()

    print("== 실패 경로")
    r, _ = conn.request({"type": "check", "id": "f1", "config": {"model_path": os.path.join(work, "no-such.bin")}}, 60)
    check("모델 없음: check ready false, installable false", r["ready"] is False and r["model_id"] is None and r["items"][1]["installable"] is False)
    outf = os.path.join(work, "outf.json")
    r, _ = run_job(conn, "f2", audio, outf, {}, {**cfg, "model_path": os.path.join(work, "no-such.bin")})
    check("모델 없음: job not_ready", r["type"] == "error" and r["code"] == "not_ready" and r["id"] == "f2", json.dumps(r, ensure_ascii=False))
    check("모델 없음: 출력 파일 없음", not os.path.exists(outf))
    r, _ = run_job(conn, "f3", os.path.join(work, "none.wav"), outf, {}, cfg)
    check("없는 오디오: invalid_input", r["type"] == "error" and r["code"] == "invalid_input", json.dumps(r, ensure_ascii=False))
    bad = os.path.join(work, "bad.wav")
    with open(bad, "wb") as f:
        f.write(b"not audio")
    r, _ = run_job(conn, "f4", bad, outf, {}, cfg)
    check("WAV 아닌 파일: invalid_input", r["type"] == "error" and r["code"] == "invalid_input")
    r, _ = conn.request({"type": "frobnicate", "id": "f5"}, 30)
    check("모르는 type: unsupported", r["type"] == "error" and r["code"] == "unsupported" and r["id"] == "f5")
    r, _ = conn.request({"type": "job", "id": "f6", "capability": "diarization", "input": {"audio_path": audio}, "options": {}, "output_path": outf, "config": cfg}, 30)
    check("모르는 capability: unsupported", r["type"] == "error" and r["code"] == "unsupported")
    r, _ = conn.request({"type": "check", "id": "f7", "config": {"model": "tiny"}}, 60)
    m = r["items"][1]
    check("모델 이름만 지정(파일 없음): installable, source, size null", m["installable"] is True and m["size_bytes"] is None and m["source"] == "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin", json.dumps(m, ensure_ascii=False))
    r, _ = conn.request({"type": "check", "id": "f8", "config": {"model": "large-v3"}}, 60)
    m = r["items"][1]
    check("large-v3 크기", m["size_bytes"] == 3095033483)
    check("점검이 데이터 폴더에 아무것도 만들지 않음", os.listdir(data_dir) == [])
    r, _ = conn.request({"type": "check", "id": "f9", "config": {"binary_path": os.path.join(work, "no-cli")}}, 60)
    check("런타임 없음: ok false, installable false, 안내 문구", r["items"][0]["ok"] is False and r["items"][0]["installable"] is False and "brew install" in r["items"][0]["detail"])
    code = conn.shutdown()
    check("shutdown 으로 종료 코드 0", code == 0, str(code))

    if not args.skip_install:
        print("== install (tiny, 이어받기)")
        install_test(args, work)
    if not args.skip_install_sh:
        print("== install.sh")
        install_sh_test(args, work, audio, cfg)

    shutil.rmtree(work, ignore_errors=True)
    print()
    if FAILURES:
        print(f"실패 {len(FAILURES)}건: " + "; ".join(FAILURES))
        sys.exit(1)
    print("모두 통과")


def install_test(args, work):
    data = os.path.join(work, "install-data")
    os.makedirs(data)
    cfg = {"model": "tiny"}
    final = os.path.join(data, "models", "ggml-tiny.bin")
    part = final + ".part"
    conn = Connector([args.binary], ROOT, data, os.path.join(work, "stderr-install1.log"))
    r, _ = conn.request({"type": "check", "id": "i0", "config": cfg}, 60)
    check("install 전: model 항목 ok false", r["items"][1]["ok"] is False)
    res, prog = conn.request({"type": "install", "id": "i1", "keys": ["model"], "config": cfg}, 300, on_progress=lambda m: m["fraction"] is not None and m["fraction"] >= 0.25)
    part_size = os.path.getsize(part) if os.path.exists(part) else -1
    conn.kill()
    check(f"중간에 끊으면 .part 만 남음 ({part_size} 바이트)", part_size > 0 and not os.path.exists(final))
    conn = Connector([args.binary], ROOT, data, os.path.join(work, "stderr-install2.log"))
    res, prog = conn.request({"type": "install", "id": "i2", "keys": ["model"], "config": cfg}, 600)
    check("재시작 후 install_result ok", res["type"] == "install_result" and res["ok"] is True, json.dumps(res, ensure_ascii=False))
    log = conn.stderr_text()
    check("이어받기 로그", "이어받기" in log, log[-200:])
    first = next((p["fraction"] for p in prog if p["fraction"] is not None), 1)
    check(f"이어받은 첫 진행률이 0 보다 큼 ({first:.2f})", first > 0.1)
    check("완료 후 .part 없음, 최종 파일 있음", os.path.exists(final) and not os.path.exists(part))
    size = os.path.getsize(final)
    etag = None
    head = subprocess.run(["curl", "-sI", "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin"], capture_output=True, text=True).stdout
    for line in head.splitlines():
        if line.lower().startswith("x-linked-etag:"):
            etag = line.split(":", 1)[1].strip().strip('"')
    h = hashlib.sha256()
    with open(final, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    if etag:
        check(f"sha256 이 서버 값과 같음 ({size} 바이트)", h.hexdigest() == etag, f"{h.hexdigest()} != {etag}")
    else:
        print(f"확인 못 함  서버 sha256 을 얻지 못했다 (크기 {size}, sha256 {h.hexdigest()})")
    r, _ = conn.request({"type": "check", "id": "i3", "config": cfg}, 60)
    check("install 후: model 항목 ok, model_id", r["items"][1]["ok"] is True and r["model_id"] == "whisper.cpp/ggml-tiny", json.dumps(r, ensure_ascii=False))
    res, prog = conn.request({"type": "install", "id": "i4", "keys": ["model"], "config": cfg}, 60)
    check("이미 있으면 다시 받지 않고 ok", res["type"] == "install_result" and res["ok"] and len(prog) <= 1)
    res, _ = conn.request({"type": "install", "id": "i5", "keys": ["runtime"], "config": cfg}, 60)
    check("runtime 설치 요청: unsupported", res["type"] == "error" and res["code"] == "unsupported")
    conn.shutdown()


def install_sh_test(args, work, audio, cfg):
    dest = os.path.join(work, "installed")
    out = subprocess.run([os.path.join(ROOT, "install.sh"), dest], capture_output=True, text=True)
    check("install.sh 종료 코드 0", out.returncode == 0, out.stderr[-300:])
    folder = os.path.join(dest, "whisper-cpp")
    check("install.sh 결과물 위치", os.path.isfile(os.path.join(folder, "connector.json")) and os.access(os.path.join(folder, "bin", "kiroku-connector-whisper-cpp"), os.X_OK))
    with open(os.path.join(folder, "connector.json"), encoding="utf-8") as f:
        manifest = json.load(f)
    command = list(manifest["command"])
    if "/" in command[0] and not os.path.isabs(command[0]):
        command[0] = os.path.join(folder, command[0])
    data = os.path.join(work, "installed-data")
    os.makedirs(data)
    conn = Connector(command, folder, data, os.path.join(work, "stderr-installed.log"))
    h = conn.hello
    check("설치본: hello 가 선언 파일과 일치", h["name"] == manifest["name"] and h["version"] == manifest["version"] and h["protocol"] == manifest["protocol"] and h["capabilities"] == manifest["capabilities"] and h["audio"] == manifest["audio"])
    out_path = os.path.join(work, "out-installed.json")
    res, _ = run_job(conn, "s1", audio, out_path, {"language": "ko"}, cfg)
    check("설치본: job 성공", res["type"] == "result", json.dumps(res, ensure_ascii=False))
    if res["type"] == "result":
        validate_transcription(out_path, 136.0)
    conn.shutdown()


if __name__ == "__main__":
    main()
