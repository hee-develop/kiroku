# sherpa-onnx 화자 커넥터

kiroku 의 화자분리(`diarization`)와 화자 임베딩(`speaker_embedding`)을 sherpa-onnx 로 구현하는 커넥터입니다. 규약은 `docs/spec/connector-protocol.md` 를 따릅니다(규약 버전 1).

## 구성

| 파일 | 역할 |
|---|---|
| `connector.json` | 커넥터 선언. `uv` 로 `launcher.py` 를 실행합니다 |
| `launcher.py` | 표준 라이브러리만 씁니다. `hello`, `check`, `install`, `shutdown` 을 직접 처리하고 `job` 은 `worker.py` 를 띄워 중계합니다 |
| `worker.py` | 인라인 의존성(`sherpa-onnx==2.0.4`, `numpy`)을 선언하고 추론합니다 |
| `common.py` | 두 프로그램이 함께 쓰는 설정, 점검, 모델 식별자 |
| `install.sh <대상 폴더>` | `<대상 폴더>/sherpa-onnx/` 에 위 파일을 복사합니다 |
| `test_connector.py` | 규약 수준 시험 스크립트 |

## 요구 사항

- `uv` 가 `PATH` 에 있어야 합니다.
- `worker.py` 는 uv 가 내려받는 Python 3.12 로 실행합니다. uv 의 캐시와 Python 은 `$KIROKU_CONNECTOR_DATA_DIR/uv/` 아래에 둡니다. 사용자의 전역 uv 캐시는 쓰지 않습니다.

## config (모두 선택)

| 키 | 뜻 | 기본값 |
|---|---|---|
| `segmentation_model_path` | 분할 모델 ONNX 의 절대 경로 | `$KIROKU_CONNECTOR_DATA_DIR/models/sherpa-onnx-pyannote-segmentation-3-0/model.onnx` |
| `embedding_model_path` | 임베딩 모델 ONNX 의 절대 경로 | `$KIROKU_CONNECTOR_DATA_DIR/models/3dspeaker_speech_eres2netv2_sv_zh-cn_16k-common.onnx` |
| `cluster_threshold` | 화자 수를 모를 때의 군집 임계값. 낮으면 화자가 잘게 쪼개지고 높으면 뭉칩니다 | 0.5 |
| `num_threads` | 추론 스레드 수 | 6 (CPU 코어가 더 적으면 코어 수) |
| `min_segment_sec` | 임베딩을 내는 최소 구간 길이(초) | 0.5 |

잘못된 값은 `invalid_input` 오류가 됩니다. `min_speakers`, `max_speakers` 옵션은 무시하고, `num_speakers` 는 군집 수로 씁니다.

## 준비 점검(check)

점검은 네트워크를 쓰지 않고 아무것도 만들지 않습니다.

| 항목 | 확인하는 것 | 갖춰지지 않았을 때 |
|---|---|---|
| `runtime` | 데이터 폴더의 uv 캐시로 `worker.py` 가 오프라인에서 실행되는지 | `installable: true` |
| `segmentation_model` | 분할 모델 파일이 있는지 | 기본 경로면 `installable: true`, `source`, `size_bytes`. config 로 준 경로면 `installable: false` |
| `embedding_model` | 임베딩 모델 파일이 있는지 | 위와 같음 |

`model_id` 는 임베딩 모델의 식별자이고 `이름@파일 해시 앞 12자리` 입니다. 이름은 ONNX 메타데이터의 `model_type`, 없으면 `comment` 의 모델 이름, 그것도 없으면 파일 이름입니다. diarization 결과의 `model_id` 는 `분할 모델 식별자+임베딩 모델 식별자` 입니다.

## 설치(install)

| 키 | 하는 일 |
|---|---|
| `runtime` | Python 과 `worker.py` 의 의존성을 데이터 폴더의 uv 캐시에 준비합니다 |
| `segmentation_model` | 분할 모델 압축 파일을 받아 `model.onnx` 만 풉니다 |
| `embedding_model` | 임베딩 모델을 내려받습니다 |

받는 동안은 `.part` 이름으로 두고, 크기와 SHA-256 을 확인한 뒤 이름을 바꿉니다. 진행률은 `progress` 로 알립니다. config 로 경로를 준 모델은 설치하지 않습니다.

## 모델 출처

| 모델 | URL | 크기 |
|---|---|---|
| pyannote segmentation-3.0 (sherpa-onnx 변환본) | https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2 | 6,958,444 바이트(압축 파일) |
| 3D-Speaker ERes2NetV2 (zh-cn 16k common, 192차원) | https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_eres2netv2_sv_zh-cn_16k-common.onnx | 71,441,527 바이트 |

원본 모델 페이지는 https://huggingface.co/pyannote/segmentation-3.0 와 https://www.modelscope.cn/models/iic/speech_eres2netv2_sv_zh-cn_16k-common/summary 입니다. 임베딩 모델은 중국어 데이터로 학습되어 한국어 화자에서 성능이 낮을 수 있습니다.

## 시험

음성, 정답, 모델 경로는 인자나 환경 변수로 받습니다.

```sh
python3 -I test_connector.py --audio <wav> --truth <truth.json>
python3 -I test_connector.py --audio <wav> --truth <truth.json> \
  --data-dir <런타임이 준비된 데이터 폴더> --skip-install \
  --segmentation-model <model.onnx> --embedding-model <embed.onnx>
```

첫 번째 형태는 임시 데이터 폴더에서 `install` 부터 실제로 돌립니다(네트워크 필요). `truth.json` 은 `[시작, 끝, 목소리]` 목록입니다.
