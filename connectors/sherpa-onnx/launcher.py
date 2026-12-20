from __future__ import annotations

import json
import os
import subprocess
import sys
import tarfile
import time
import urllib.request
from pathlib import Path

import common
from common import ConnectorError, emit, log

OUT = sys.stdout


def send(message):
    emit(OUT, message)


def send_error(request_id, code, message, retryable=False):
    send({"type": "error", "id": request_id, "code": code, "message": message, "retryable": retryable})


def handle_check(request):
    result = common.check(request.get("config"))
    result["id"] = request["id"]
    send(result)


class Progress:
    def __init__(self, request_id):
        self.request_id = request_id
        self.last = 0.0

    def report(self, fraction, message, force=False):
        now = time.monotonic()
        if not force and now - self.last < 0.5:
            return
        self.last = now
        send({"type": "progress", "id": self.request_id, "fraction": fraction, "message": message})


def download(url, target, expected_bytes, expected_sha256, on_progress):
    part = target.with_name(target.name + ".part")
    target.parent.mkdir(parents=True, exist_ok=True)
    request = urllib.request.Request(url, headers={"User-Agent": "kiroku-sherpa-onnx-connector"})
    try:
        with urllib.request.urlopen(request, timeout=60) as response, open(part, "wb") as out:
            total = int(response.headers.get("Content-Length") or expected_bytes or 0)
            done = 0
            while True:
                block = response.read(1 << 20)
                if not block:
                    break
                out.write(block)
                done += len(block)
                on_progress(done / total if total else None)
    except OSError as exc:
        part.unlink(missing_ok=True)
        raise ConnectorError("runtime_failed", "다운로드에 실패했습니다: %s" % exc, True)
    if expected_bytes and part.stat().st_size != expected_bytes:
        part.unlink()
        raise ConnectorError("runtime_failed", "다운로드한 파일의 크기가 예상과 다릅니다", True)
    if expected_sha256 and common.file_sha256(part) != expected_sha256:
        part.unlink()
        raise ConnectorError("runtime_failed", "다운로드한 파일의 해시가 예상과 다릅니다", False)
    os.replace(part, target)


def install_model(key, on_progress):
    spec = common.MODELS[key]
    target = common.models_dir() / spec["relative_path"]
    if target.is_file():
        return
    if spec["archive_member"] is None:
        download(spec["source"], target, spec["download_bytes"], spec["download_sha256"],
                 lambda f: on_progress(f))
        return
    archive = common.models_dir() / Path(spec["source"]).name
    download(spec["source"], archive, spec["download_bytes"], spec["download_sha256"],
             lambda f: on_progress(None if f is None else f * 0.9))
    part = target.with_name(target.name + ".part")
    target.parent.mkdir(parents=True, exist_ok=True)
    try:
        with tarfile.open(archive, "r:bz2") as tar:
            member = tar.extractfile(spec["archive_member"])
            if member is None:
                raise ConnectorError("runtime_failed", "압축 파일에서 모델을 찾지 못했습니다")
            with open(part, "wb") as out:
                while True:
                    block = member.read(1 << 20)
                    if not block:
                        break
                    out.write(block)
    except (tarfile.TarError, OSError, EOFError, KeyError) as exc:
        part.unlink(missing_ok=True)
        raise ConnectorError("runtime_failed", "모델 압축을 풀지 못했습니다: %s" % exc)
    os.replace(part, target)
    archive.unlink()
    on_progress(1.0)


def install_runtime():
    common.data_dir()
    if common.probe_runtime(offline=True, timeout=60):
        return
    done = subprocess.run(common.uv_command(offline=False) + ["--probe"], env=common.uv_env(),
                          stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=None)
    if done.returncode != 0:
        raise ConnectorError("runtime_failed", "런타임 의존성을 준비하지 못했습니다", True)


def handle_install(request):
    request_id = request["id"]
    keys = request.get("keys")
    if not isinstance(keys, list) or not keys:
        raise ConnectorError("invalid_input", "keys는 비어 있지 않은 배열이어야 합니다")
    unknown = [k for k in keys if k not in ("runtime", "segmentation_model", "embedding_model")]
    if unknown:
        raise ConnectorError("invalid_input", "알 수 없는 항목입니다: %s" % ", ".join(map(str, unknown)))
    cfg = common.read_config(request.get("config"))
    for key in keys:
        if key != "runtime" and common.model_path(key, cfg)[1]:
            raise ConnectorError("invalid_input", "config로 경로를 지정한 모델은 자동으로 설치할 수 없습니다")
    progress = Progress(request_id)
    for index, key in enumerate(keys):
        label = "런타임" if key == "runtime" else common.MODELS[key]["label"]
        progress.report(index / len(keys), "%s 준비 중" % label, force=True)
        if key == "runtime":
            install_runtime()
        else:
            def on_progress(fraction, index=index, label=label):
                overall = None if fraction is None else (index + fraction) / len(keys)
                progress.report(overall, "%s 다운로드 중" % label)
            install_model(key, on_progress)
    send({"type": "install_result", "id": request_id, "ok": True})


def handle_job(request):
    request_id = request["id"]
    capability = request.get("capability")
    if capability not in common.CAPABILITIES:
        raise ConnectorError("unsupported", "지원하지 않는 기능입니다: %s" % capability)
    cfg = common.read_config(request.get("config"))
    status = common.check(request.get("config"))
    if not status["ready"]:
        missing = [i["label"] for i in status["items"] if not i["ok"]]
        raise ConnectorError("not_ready", "준비되지 않았습니다: %s" % ", ".join(missing))
    audio_path = (request.get("input") or {}).get("audio_path")
    if not isinstance(audio_path, str) or not os.path.isabs(audio_path) or not os.path.isfile(audio_path):
        raise ConnectorError("invalid_input", "오디오 파일을 찾을 수 없습니다: %s" % audio_path)
    output_path = request.get("output_path")
    if not isinstance(output_path, str) or not os.path.isabs(output_path):
        raise ConnectorError("invalid_input", "output_path는 절대 경로여야 합니다")

    worker = subprocess.Popen(common.uv_command(offline=True), env=common.uv_env(),
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=None)
    final = False
    try:
        worker.stdin.write((json.dumps(request, ensure_ascii=False) + "\n").encode("utf-8"))
        worker.stdin.flush()
        for raw in worker.stdout:
            try:
                message = json.loads(raw.decode("utf-8"))
            except ValueError:
                log(raw.decode("utf-8", "replace").rstrip())
                continue
            if message.get("type") in ("progress", "result", "error"):
                message["id"] = request_id
                send(message)
                final = final or message["type"] != "progress"
    finally:
        worker.stdin.close()
        code = worker.wait()
    if not final:
        raise ConnectorError("runtime_failed", "작업 프로세스가 결과 없이 종료되었습니다(종료 코드 %s)" % code, True)


HANDLERS = {"check": handle_check, "install": handle_install, "job": handle_job}


def main():
    send({"type": "hello", "protocol": common.PROTOCOL, "name": common.NAME, "version": common.VERSION,
          "capabilities": common.CAPABILITIES, "audio": common.AUDIO})
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        request_id = None
        try:
            request = json.loads(line)
            if not isinstance(request, dict):
                raise ValueError
            request_id = request.get("id")
        except ValueError:
            send_error(None, "invalid_input", "JSON 객체가 아닌 입력을 받았습니다")
            continue
        kind = request.get("type")
        if kind == "shutdown":
            return
        handler = HANDLERS.get(kind)
        try:
            if handler is None:
                raise ConnectorError("unsupported", "지원하지 않는 요청입니다: %s" % kind)
            handler(request)
        except ConnectorError as exc:
            send_error(request_id, exc.code, exc.message, exc.retryable)
        except Exception as exc:
            log("internal error: %r" % exc)
            send_error(request_id, "internal", "예상하지 못한 오류가 발생했습니다: %s" % exc)


if __name__ == "__main__":
    main()
