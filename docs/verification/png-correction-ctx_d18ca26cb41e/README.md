# PNG filter0 최적화 보류·baseline 복원 — 2026-12-02

`7033c055`의 조건부 predictor 생략을 철회하고 제품 `format.ts`를
`a7a5efe8dd7db1eab3ee1468b15daf468eeb798e`와 byte 동일하게 복원한다.
현재 tip은 속도 개선 후보가 아닌 안전 보류 상태다. 독립 성능 검토를 통과한 최소 수정안이 없어
filter0 이득도 유지하지 않는다. 원본 checkout·기존 frozen7033·이전 evidence는 변경하지 않는다.

## 시험한 최소 안과 기각 근거

각 안은 실제 TypeScript 모듈 사본이며, generic predictor를 a7a5로 복원한 뒤 inline 흐름만 추가했다.
지원 format/guard를 줄이거나 fixture 판별·cache·helper framework·VM 설정 변경을 추가하지 않았다.
512² 고정 합성 PNG/RPAINT bytes, 24회 warmup, 별도 process 5쌍, batch N=1/3,
process 내부 7 sample을 같은 harness로 측정했다. 다음은 explicit full-GC 조건의 관측이다.

| 최소 안 | 관측된 adverse 결과 | 판단 |
| --- | --- | --- |
| filter0 RGBA8 행의 조기 copy/previous/continue | Adam7 mixed PNG N3 +4.20%, mixed project N3 +9.19%, 각 5/5쌍 adverse | 기각 |
| 전체 filter0 RGBA8 확인 후 조기 반환 | mixed project N3 +4.84%(4/5), filter1 project N3 +4.66%(5/5) | 인수 근거 부족, 기각 |
| 전체 filter0 RGBA8 확인·기존 단일 return 공유 | mixed project N3 +11.59%(5/5), filter1 project N1 +10.44%(5/5) | 기각 |

앞의 두 안은 gc-on-shapes/, 세 번째는 common-gc-on/에 모든 source/raw/분산/CPU/RSS를 보존했다.
각 안의 filter0 target은 개선됐지만 지원 경로의 adverse 결과를 수용하지 않았다.
이미 full-GC에서 기각된 진단 안의 GC-off는 미실행이며 이를 통과로 처리하지 않는다.
V8 내부 원인은 확정하지 못했다. 공통 반환 site 실험도 내부 map/컴파일러 원인의 증명이 아니다.

## 최종 보류 상태의 검증과 의미

최종 parent/rejected7033/held는 서로 별도 process로 실행하고, 전체 process 순서를 AB/BA로 뒤집는다.
동일한 5개 fixture 조건은 실제 encoder의 압축성·높은 엔트로피 512² 2layer target,
pure filter1, noninterlaced mixed와 Adam7 mixed다. 각각 PNG와 실제 decodeProject를 구분한다.
explicit GC on/off 모두 동일 warmup24·batch N1/3·내부 sample7·독립 process5쌍으로 확인한다.
통계 단위는 process mean이며 내부 sample7이나 조건 수를 독립 process N으로 부풀리지 않는다.
정확한 최종 수치·유리/불리한 모든 process 쌍은 canonical held-gc-{on,off}/summary.md와 raw.jsonl에 둔다.

held와 parent의 codec 및 document source가 동일하므로 측정 간 차이를 최적화 효과로 해석하지 않는다.
서로 다른 process의 GC/JIT·외부 부하·스케줄링 변동이 남으며, loadavg와 CPU/RSS snapshot을 보존한다.
실제로 이 동일-source control도 GC-off N3에서 압축성 PNG +11.47%(4/5), 높은 엔트로피 project
+4.18%(5/5)가 관측됐다. variant별 module URL도 다르므로 이 setup은 source 변경만을 인과적으로
분리한 증명이 아니다. 어느 module URL/loader/VM/부하 요인이 원인인지는 이번에 분리하지 못했다.
유리한 평균을 채택하지 않고, 최적화 재개 전 동일-source control과 고정 module URL 조건의
측정 교정을 먼저 통과시키는 것을 구체 후속안으로 남긴다.
code identity는 source 복원 근거이고 모든 입력/OS의 정합성·성능 보편 증명이 아니다.
제품 분모는 document.ts1288 + format.ts379 =1667 physical LOC(타입/주석 포함),
a7a5 대비 제품 delta0, rejected7033 대비 -1행이다. 전체 Paint/code50%/100배 지표가 아니다.

기존 80 Node 회귀와 원래 5 property test를 보존하고, 독립 literal 마지막 행/filter·짧은 해제량 오류
우선순위 검사 1개를 추가했다. parent/rejected/held 각각의 test6개(500 valid·35 invalid),
기존 Node80개와 all-byte 항등·ownership·BOM·문서 metadata·Redo·취소/실패,
독립 literal4/fault9·profile 검사가 새 namespace에서 통과했다.
Python17+26, TypeScript/Vite build1회와 변경 TS formatter·diff도 통과했다.
빌드 출력은 새 stage/vite-build로 지정해 기존 web-app/dist를 덮어쓰지 않는다.
실제 command/exit/log가 canonical checks/results.json의 최종 판정이다.

## 도구·재현 경계와 인계

기존 prepare-png-filter0.py/check-png-filter0.py는 특정 기계의 donor/stage에 고정된 자료 준비 도구다.
현재 tip에서는 제거했으며 원래7033 Git blob, 기존 canonical 및 새 previous-machine-tools/ 사본은 보존한다.
과거 날짜 문서의 해당 명령은 그 과거 commit/사본을 대상으로 한 기록이며 현재 범용 installer가 아니다.
새 작업의 prepare/run/summary/check 스크립트도 canonical에만 봉인하는 이 로컬 입력·출력 전용 도구다.
기존 자기 dependency closure를 재사용했고 설치/download·다른 mutable donor/cache 공유는 없다.

재현자는 canonical inputs/manifest.json의 정확 byte SHA와 variants/의 named source,
single-bench.ts SHA, 각 run/conditions.json·commands.json을 새 exclusive namespace에 배치한다.
같은 출력에 덮어쓰지 말고 모든 namespace 경로를 함께 고정한다. 새 preparation은 원본 프로젝트 donor를 읽지 않는다.
CPU는 process 전체 user+system delta, RSS는 전후 snapshot이며 peak/unique/bound가 아니다.
import/setup/IO/검증/명시 GC/warmup은 timed window 밖, decode/할당/자동 GC 및 그 시간의 VM 작업은 안이다.
최초 decode는 untimed warmup이며 cold start를 측정하지 않는다.

exact SHA/tree·source/tool/fixture/harness pin·모든 raw·실패·미실행은
`optimization/paint-png-correction-ctx_d18ca26cb41e/`에 봉인한다.
root가 동일 독립 reviewer에게 새 exact 보류 상태를 연결한다. 최적화의 merge-ready 인수는 하지 않는다.
Native/GPUI/Worker/UI/atomic recovery/패키징·중단 Item45/S1·전체 Item54/56/Goal은 이번 인수 범위가 아니다.
실제 model/tier/quota는 unknown이며 worker가 모델/설정을 바꾸는 명령을 실행하지 않았다.
