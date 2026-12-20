from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

NAME = "sherpa-onnx"
VERSION = "0.1.0"
PROTOCOL = 1
CAPABILITIES = ["diarization", "speaker_embedding"]
AUDIO = {"container": "wav", "encoding": "pcm_s16le", "sample_rate": 16000, "channels": 1}

SHERPA_ONNX_PYPI = "https://pypi.org/project/sherpa-onnx/"
RELEASE_BASE = "https://github.com/k2-fsa/sherpa-onnx/releases/download"

DEFAULT_CLUSTER_THRESHOLD = 0.5
DEFAULT_MIN_SEGMENT_SEC = 0.5
DEFAULT_NUM_THREADS = max(1, min(6, os.cpu_count() or 1))

MODELS = {
    "segmentation_model": {
        "label": "화자 분할 모델",
        "config_key": "segmentation_model_path",
        "relative_path": "sherpa-onnx-pyannote-segmentation-3-0/model.onnx",
        "source": RELEASE_BASE + "/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2",
        "download_bytes": 6958444,
        "download_sha256": "24615ee884c897d9d2ba09bb4d30da6bb1b15e685065962db5b02e76e4996488",
        "archive_member": "sherpa-onnx-pyannote-segmentation-3-0/model.onnx",
    },
    "embedding_model": {
        "label": "화자 임베딩 모델",
        "config_key": "embedding_model_path",
        "relative_path": "3dspeaker_speech_eres2netv2_sv_zh-cn_16k-common.onnx",
        "source": RELEASE_BASE + "/speaker-recongition-models/3dspeaker_speech_eres2netv2_sv_zh-cn_16k-common.onnx",
        "download_bytes": 71441527,
        "download_sha256": "eda0bf86422a9725a3523d5a1d3d75dedf340664e0ba65cfc1c7b2a78b6cf0b5",
        "archive_member": None,
    },
}


class ConnectorError(Exception):
    def __init__(self, code, message, retryable=False):
        super().__init__(message)
        self.code = code
        self.message = message
        self.retryable = retryable


def data_dir():
    value = os.environ.get("KIROKU_CONNECTOR_DATA_DIR")
    if not value or not os.path.isabs(value):
        raise ConnectorError("internal", "KIROKU_CONNECTOR_DATA_DIR 환경 변수가 절대 경로로 주어지지 않았습니다")
    return Path(value)


def models_dir():
    return data_dir() / "models"


def uv_env():
    env = dict(os.environ)
    base = data_dir() / "uv"
    env["UV_CACHE_DIR"] = str(base / "cache")
    env["UV_PYTHON_INSTALL_DIR"] = str(base / "python")
    return env


def uv_command(offline):
    uv = os.environ.get("UV") or shutil.which("uv") or "uv"
    command = [uv, "run", "--no-project", "--managed-python", "--python", "3.12"]
    if offline:
        command.append("--offline")
    command += ["--quiet", "--script", str(Path(__file__).resolve().parent / "worker.py")]
    return command


def probe_runtime(offline, timeout=120):
    try:
        done = subprocess.run(
            uv_command(offline) + ["--probe"],
            env=uv_env(),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE if offline else None,
            timeout=timeout,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    if done.returncode != 0:
        return None
    try:
        return json.loads(done.stdout.decode("utf-8").strip().splitlines()[-1])
    except (ValueError, IndexError):
        return None


def read_config(config):
    config = config if isinstance(config, dict) else {}
    out = {}
    for key in ("segmentation_model_path", "embedding_model_path"):
        value = config.get(key)
        if value is not None and (not isinstance(value, str) or not os.path.isabs(value)):
            raise ConnectorError("invalid_input", "config.%s 값은 절대 경로 문자열이어야 합니다" % key)
        out[key] = value

    def number(key, default, kind, minimum):
        value = config.get(key)
        if value is None:
            return default
        if isinstance(value, bool) or not isinstance(value, (int, float)) or (kind is int and int(value) != value):
            raise ConnectorError("invalid_input", "config.%s 값은 숫자여야 합니다" % key)
        if value < minimum:
            raise ConnectorError("invalid_input", "config.%s 값은 %s 이상이어야 합니다" % (key, minimum))
        return kind(value)

    out["cluster_threshold"] = number("cluster_threshold", DEFAULT_CLUSTER_THRESHOLD, float, 0.0)
    out["num_threads"] = number("num_threads", DEFAULT_NUM_THREADS, int, 1)
    out["min_segment_sec"] = number("min_segment_sec", DEFAULT_MIN_SEGMENT_SEC, float, 0.0)
    return out


def model_path(key, cfg):
    spec = MODELS[key]
    given = cfg.get(spec["config_key"])
    if given:
        return Path(given), True
    return models_dir() / spec["relative_path"], False


def _read_varint(buf, pos):
    result = shift = 0
    while True:
        byte = buf[pos]
        pos += 1
        result |= (byte & 0x7F) << shift
        if byte < 0x80:
            return result, pos
        shift += 7


def onnx_metadata(path):
    buf = Path(path).read_bytes()
    pos = 0
    meta = {}
    while pos < len(buf):
        tag, pos = _read_varint(buf, pos)
        field, wire = tag >> 3, tag & 7
        if wire == 0:
            _, pos = _read_varint(buf, pos)
        elif wire == 1:
            pos += 8
        elif wire == 5:
            pos += 4
        elif wire == 2:
            length, pos = _read_varint(buf, pos)
            if field == 14:
                entry, at, kv = buf[pos:pos + length], 0, {}
                while at < len(entry):
                    etag, at = _read_varint(entry, at)
                    elen, at = _read_varint(entry, at)
                    kv[etag >> 3] = entry[at:at + elen].decode("utf-8", "replace")
                    at += elen
                meta[kv.get(1, "")] = kv.get(2, "")
            pos += length
        else:
            break
    return meta


def file_sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def model_id(path):
    try:
        meta = onnx_metadata(path)
    except (IndexError, ValueError):
        meta = {}
    name = meta.get("model_type")
    if not name:
        comment = meta.get("comment", "")
        marker = "This model is from "
        name = comment[len(marker):] if comment.startswith(marker) else ""
    if not name:
        name = Path(path).stem
    return "%s@%s" % (name.replace(" ", "-"), file_sha256(path)[:12])


def check(config):
    cfg = read_config(config)
    items = []

    runtime = None
    if (data_dir() / "uv" / "cache").is_dir():
        runtime = probe_runtime(offline=True, timeout=60)
    if runtime:
        items.append({"key": "runtime", "label": "화자 분리 런타임", "ok": True,
                      "detail": "sherpa-onnx %s, Python %s" % (runtime.get("sherpa_onnx"), runtime.get("python")),
                      "installable": False, "size_bytes": None, "source": None})
    else:
        items.append({"key": "runtime", "label": "화자 분리 런타임", "ok": False,
                      "detail": "sherpa-onnx 실행 환경이 준비되어 있지 않습니다",
                      "installable": True, "size_bytes": None, "source": SHERPA_ONNX_PYPI})

    embedding_id = None
    for key in ("segmentation_model", "embedding_model"):
        spec = MODELS[key]
        path, from_config = model_path(key, cfg)
        if path.is_file():
            if key == "embedding_model":
                embedding_id = model_id(path)
            items.append({"key": key, "label": spec["label"], "ok": True, "detail": str(path),
                          "installable": False, "size_bytes": None, "source": None})
        elif from_config:
            items.append({"key": key, "label": spec["label"], "ok": False,
                          "detail": "config로 지정한 파일이 없습니다: %s" % path,
                          "installable": False, "size_bytes": None, "source": None})
        else:
            items.append({"key": key, "label": spec["label"], "ok": False, "detail": "파일이 없습니다",
                          "installable": True, "size_bytes": spec["download_bytes"], "source": spec["source"]})

    return {"type": "check_result", "ready": all(i["ok"] for i in items), "model_id": embedding_id,
            "items": items, "limits": {}}


def diarization_model_id(cfg):
    seg, _ = model_path("segmentation_model", cfg)
    emb, _ = model_path("embedding_model", cfg)
    return "%s+%s" % (model_id(seg), model_id(emb))


def embedding_model_id(cfg):
    emb, _ = model_path("embedding_model", cfg)
    return model_id(emb)


def emit(stream, message):
    stream.write(json.dumps(message, ensure_ascii=False, separators=(",", ":")) + "\n")
    stream.flush()


def log(text):
    print(text, file=sys.stderr, flush=True)
