# PNG filter0 국소 후보 — 2026-12-02

부모 `a7a5efe8dd7db1eab3ee1468b15daf468eeb798e` 위의 순수 TypeScript codec 변경이다.
`format.ts`에서 행 복사 후 `filter !== 0`일 때만 기존 predictor byte 루프를 실행한다.
제품 helper·다른 필터 알고리즘·입출력 형식은 추가하지 않았다. 후보는 독립 검토 전이며 병합·push하지 않았다.

## 성립 조건과 source 근거

표준 Uint8Array의 각 원소 x에 대해 `(x + 0) & 255 === x`를 256개 모두 검사했다.
filter0에서는 predictor가 0이고 기존 루프에는 외부 호출·관찰 상태 변경이 없다.
raw.slice 복사, pos 이동, previous 배정 및 픽셀 변환은 그대로 실행한다.
들여쓰기를 제거해 비교하면 해당 조건 한 줄 외 기존 source의 모든 행이 같다.
전역 typed-array intrinsic을 외부에서 교체하지 않았다는 전제이며 전체 decoder/OS의 보편 증명이 아니다.

서명·CRC·청크 순서/길이·해제량·geometry·color/depth/interlace·팔레트·tRNS·alpha·resource guard를 보존했다.
filter5/255는 기존 필터 오류, 짧거나 긴 해제 행은 필터 검사에 앞선 해제 길이 오류로 부모와 동일하게 거절한다.
`document.ts`와 부모 `format.ts`는 기존 baseline `d16bd1b`와 byte 동일하다.
선택 실행 모듈 physical LOC는 1667→1668, format.ts는 379→380이다. 전체 Paint 분모나 코드 감축 지표가 아니다.

## 직접 검사

- 기존 full format-compat/core/history/metadata: 80개 통과.
- 새 검사: 부모/후보 각각 5개 test 통과. 고정 seed `0x54f01702`의 valid 500건,
  invalid 35건, 유한 byte 256개 및 모든 byte를 담은 실제 filter0 행을 검사했다.
- valid는 기존 지원 15개 color/depth 조합 × Adam7 유무 × filter0–4/혼합 180건과
  1pixel·행/packed-byte 경계·투명/반투명·palette/tRNS 등을 포함한 generated 320건이다.
  독립 sample→RGBA 기대값, 원본 입력 보존, 출력 소유권, BOM/한글/emoji 이름,
  1–3layer 완전 project state와 실제 encode/decode 결과를 대조했다.
  실패 반례는 없으며 최소 반례는 해당 없음이다. seed/index/spec/실제 PNG·RPAINT corpus를 보존했다.
- PNG fixture는 Node zlib/bitwise CRC와 원래 sample의 forward difference를 사용한다.
  product decoder 재구성을 oracle로 복제하지 않는다. 기존 독립 format vectors도 모두 통과했다.
- codec 실패·취소한 candidate·stale installation 뒤 state/revision/saved identity/Redo 보존을 확인했다.
- TypeScript 6.0.2, Vite 8.3.5 build 1회, 변경 TS Prettier 3.6.2 통과.
  benchmark의 별도 TypeScript 검사도 통과했다.
- Python 3.11.7 build/install failure 17개, stage preservation 26개 통과(합성 임시 root).
  stage 로그의 xcodebuild 환경 경고는 원문 그대로 보존했다. 실제 사이트/네이티브 설치는 실행하지 않았다.
- 처음 benchmark 전용 tsc 명령은 TS5112로 실패했고, project 설정 적용 후에는 digest의
  Uint8ClampedArray 타입 누락이 발견됐다. 타입을 넓힌 최종 검사는 통과했고,
  수정 전후 transpiled JavaScript 동일성을 확인했다. 실패 로그를 삭제하지 않았다.

## 자체 전후 측정

Node 24.22.1 / Darwin 27.0.0 arm64 / Apple M1 Pro, 같은 입력/Node/harness의 실제 부모와 후보 모듈이다.
128²·512²의 압축성/높은 엔트로피 × 9 PNG 모드와 1024²의 filter0/혼합을 합쳐 40조건,
PNG와 실제 RPAINT decode를 구분했다. product encoder filter0 입력도 별도로 포함한다.
직렬 AB/BA 순서, 조건별 first 1쌍/warmup 3쌍, batch N 두 종류마다 measured 9쌍:
원시 3520행·summary 160개를 보존했다. first는 사전 정합성 검사 후의 첫 측정이며 cold start가 아니다.

| 실제 encoder 입력 | 작업 | batch N | 부모 ms/op ± sample SD | 후보 ms/op ± sample SD | 평균 비율 |
| --- | --- | ---: | ---: | ---: | ---: |
| 128² 압축성 | PNG | 5 | 2.049 ± 1.052 | 0.786 ± 0.549 | 2.61 |
| 128² 높은 엔트로피 | project 2layer | 5 | 2.011 ± 0.759 | 0.901 ± 0.011 | 2.23 |
| 512² 압축성 | PNG | 3 | 11.821 ± 2.066 | 7.087 ± 0.069 | 1.67 |
| 512² 높은 엔트로피 | PNG | 3 | 11.584 ± 1.611 | 6.500 ± 0.066 | 1.78 |
| 512² 압축성 | project 2layer | 3 | 19.392 ± 1.310 | 9.281 ± 0.053 | 2.09 |
| 512² 높은 엔트로피 | project 2layer | 3 | 22.522 ± 1.308 | 13.123 ± 0.304 | 1.72 |

import/fixture/deflate/hash/검증/파일 IO/명시 GC는 시간 밖, 실제 decode·할당·자동 GC는 시간 안이다.
프로세스 안에서 같은 byte view를 넘기며 Worker 전송은 없다. CPU는 process.cpuUsage의 user+system
차이(프로세스 전체 thread), RSS는 process.memoryUsage().rss 전후 snapshot(두 모듈/harness 공유)이다.
물리 IO·peak/unique RSS·앱 메모리 상한·배포 startup을 측정하지 않았다. 외부 기계 부하는 통제하지 않았다.
과거 baseline의 19.382ms를 이번 pass로 재사용하지 않았다.

## 불리한 결과와 남은 검토

1차 160 summary 중 47개에서 후보 평균이 느렸다. 선택한 6조건을 새 namespace에서
21쌍씩 재측정한 원시 1104행·summary 24개도 모두 보존했다. 512² product encoder project는
압축성 19.934→9.291ms, 높은 엔트로피 22.068→13.002ms로 filter0 개선이 유지됐다.
그러나 512² 압축성 Adam7 혼합(batch 3, 21쌍)은 PNG 21.993±0.234→23.177±0.956ms,
project 38.178±0.465→39.771±0.807ms였다. CPU 증가도 관측돼 이를 잡음으로 단정하지 않는다.
일반 경로 성능 회귀가 해소됐다는 인수는 보류하고 독립 review에서 원인/수용 여부를 결정한다.

global npm test/format:check, Python local-start, Native/GPUI/Worker/atomic recovery/브라우저/UI/패키징은
이번 범위에서 미실행이다. 전용 Node/Python·정적 build 결과로 이를 대체하지 않는다.
중단 Item45/S1 검토, 전체 Item54/56/Goal, 전체 앱 100배·코드 50%·배포 완료를 주장하지 않는다.
actual external model/tier/quota는 unknown이다.

## 재현과 근거

새 clean worktree에서 설치 없이 `python3 -B web-app/tools/prepare-png-filter0.py`로
지정된 기존 dependency만 COW 복사한다. 기존 dependency/output 교체는 거부한다.
`TSX_DISABLE_CACHE=1`, TMPDIR을 자체 stage/tmp로 두고 web-app에서
`node --expose-gc --import ./node_modules/tsx/dist/loader.mjs tools/png-filter0-compare.ts`를 실행한다.
`python3 -B web-app/tools/check-png-filter0.py`는 선택 로컬 회귀를 실행한다.
추가 측정의 정확한 환경변수·명령·실패 원문·SHA/tree/diff/runtime/corpus/전체 raw는
canonical `optimization/paint-png-filter0-ctx_c0b7fc0922db/`에 봉인한다.
원본/index/ref/remote 쓰기·merge/push·설치/download·추가 worker/provider·기존 evidence 삭제는 없다.
