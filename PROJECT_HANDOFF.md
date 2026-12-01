# myPaint 인수인계

2026-12-02 성능 changes_required 후속은 `6b1adf1eda049d65baf94adca930b7e8d195e1ad`에 반영했다.
시험한 세 최소 inline 안이 성능 gate를 충족하지 못해 filter0 shortcut을 철회하고,
제품 codec을 `a7a5efe8`와 byte 동일하게 복원한 **최적화 보류 상태**다.
기존 Node80+property6(500 valid/35 invalid), literal/fault·Redo·BOM, Python43,
TypeScript/Vite build·변경 포맷이 통과했다. 새 측정 raw9100행과 실패한 세 안을 보존했다.
동일 source인 parent/held에도 process/module URL/VM/부하 차이가 남아, 측정 교정 전 최적화 인수는 하지 않는다.
[이번 보류 결정·재현·독립 재검토 범위](docs/verification/png-correction-ctx_d18ca26cb41e/README.md).
원본 merge/push는 없으며 아래7033 후보 기록·기존 evidence·old commit은 이력으로 그대로 보존한다.

2026-12-02 순수 PNG filter0 후보는 별도 `paint-png-filter0-20261202` worktree의
`e40b1034f0bdf78647ef776a705a600e405c8cce`에 동결했다(부모 `a7a5efe8`).
filter0의 동일 byte 재기록만 생략하며, 고정 seed valid 500건/invalid 35건과 기존 codec·history·metadata
80개, 새 test 5개, Python 43개, TypeScript/Vite 로컬 build가 통과했다.
512² 실제 encoder 프로젝트의 개선과 함께 Adam7 혼합 입력의 반복 측정 회귀도 남아 있다.
독립 review에서 회귀 원인/수용 여부를 결정하기 전 병합 인수는 보류한다.
[이번 근거와 재현 범위](docs/verification/png-filter0-ctx_c0b7fc0922db/README.md).
이는 Native/GPUI/Worker/UI/atomic recovery 검수나 중단 Item45/S1 검토를 대신하지 않으며, 원본 merge/push는 없다.

macOS에서 같은 5레이어 프로젝트의 문서 준비 중앙값을 517.0ms에서 133.2ms로 줄였다. 레이어 디코딩을 병렬화하고 Apple Silicon의 SHA-256 경로를 활성화했다. [단계별 열기 계측](docs/CURRENT_STATUS.md#2026-11-19-macos-gpui-대용량-문서-읽기와-디코딩)

macOS의 4,096×3,072, 5레이어 프로젝트에서 첫 캔버스 준비 중앙값을 96.1ms에서 11.6ms로, 선택 이동 첫 준비를 143.4ms에서 24.8ms로 줄였다. [첫 프레임과 PNG 미리보기 계측](docs/CURRENT_STATUS.md#2026-11-19-macos-gpui-대용량-문서-첫-프레임)

macOS에서 4,096×3,072 크기의 5레이어 `.rpaint`를 열어 저장과 PNG 내보내기를 다시 확인했다. 미확정 편집의 동일한 픽셀과 화면 타일을 재사용해 작업 전후의 재합성을 줄였다. [대용량 문서의 프레임과 검증 결과](docs/CURRENT_STATUS.md#2026-11-19-macos-gpui-대용량-다중-레이어-저장)

GPUI의 프로젝트 저장과 PNG 내보내기는 파일 선택 후 백그라운드에서 인코딩하고 쓴다. Apple Silicon Mac에서 2,048×2,048 문서의 다음 프레임 대기 중앙값이 두 작업 모두 약 122ms에서 33.3ms로 줄었다. [동작과 회귀검증](docs/CURRENT_STATUS.md#2026-11-19-macos-gpui-저장내보내기-응답성)

macOS GPUI 릴리스의 실제 앱에서 저장과 PNG 내보내기의 프레임 간격을 측정할 수 있습니다. [재현 명령](docs/LOCAL_CHECKS.md#저장과-복구의-자원-계측)과 [결과](docs/CURRENT_STATUS.md#2026-11-19-macos-gpui-릴리스-저장-프레임)를 참고하세요.

2026-11-19에는 원격 `8332a63`을 통합하고 웹 저장·복구 RSS와 GPUI 저장·내보내기 시간을 재현 가능한 검사로 추가했습니다. 검증 결과와 환경 제한은 [현재 상태](docs/CURRENT_STATUS.md#2026-11-19-저장내보내기-자원-계측)에 기록했습니다.

`b8b2f06` 기반 후속 변경은 루트 `npm run start:local` 실행기입니다. 최초 `npm ci --prefix web-app` 뒤 환경변수 없이 실행하며, 준비·주소·종료는 [README](README.md#로컬-웹-편집기-시작), Linux 검증과 Windows/Mac 미검증은 [현재 상태](docs/CURRENT_STATUS.md#2026-11-18-루트-로컬-실행-명령)에 기록했습니다. 정확한 변경 커밋은 이 문서를 포함한 Git 커밋을 기준으로 확인합니다.

2026-11-18 레이어·복구·탭 후속 수정은 원격 `b8b2f06`에 반영됐습니다. 레이어 이름·복구 목록·키보드·탭별 다운로드 검증과 남은 플랫폼 범위는 [현재 상태](docs/CURRENT_STATUS.md#2026-11-18-레이어-이름복구키보드다운로드)를 참고하세요.

2026-11-16 인수인계. myPaint Studio는 로컬에서 편집하고 `.rpaint` 프로젝트나 이미지로 저장하는 그림판입니다. 현재 제품 경로는 TypeScript 픽셀 엔진·DOM UI와 Tauri/Rust 저장 경계가 있는 `web-app/`입니다. 초기 Qt/C++ 실행 및 빌드 경로를 제거한 뒤에도 고정 픽셀 fixture와 이전 복구 파일 보호는 유지합니다.

## 로컬 검사 정책

이번 변경은 `a8a3eca`를 기반으로 로컬 검사로 전환합니다. 사용자의 리소스 절약 요청에 따라 이 브랜치의 `studio.yml`을 제거했습니다. 테스트·브라우저 매트릭스·OS별 빌드·패키징은 [로컬 검사 안내](docs/LOCAL_CHECKS.md)를 따릅니다. 기존 여섯 브라우저 그룹의 38개 스크립트는 `npm run test:local-browser -- <group|all>`로 선택 실행합니다. 명령만 실행하면 목록을 출력하며 대규모 검사를 시작하지 않습니다.

GitHub 저장소 설정과 다른 브랜치는 변경하지 않았습니다. 워크플로 제거는 이 변경이 반영된 브랜치에 적용되며 이미 실행 중인 작업은 별도로 취소해야 합니다. GitHub 웹에서 Actions를 끄고 실행을 취소하는 절차는 로컬 검사 문서 끝에 기록했습니다.

## a8a3eca의 구현과 검증

`a8a3eca`는 `21ea74f`를 기반으로 탭 닫기·앱 종료 취소와 열린 프로젝트의 내보내기 충돌을 수정했습니다. 저장·닫기 계약과 회귀 테스트를 반영했으며 당시 CI 등록은 이후 로컬 실행으로 전환했습니다.

- Tauri는 닫기 확인과 종료 확인을 위해 탭을 활성화하지 않습니다. 대상 문서를 직접 저장하고, 비활성 닫기는 해당 네이티브 키만 해제합니다. 취소·저장 창 취소·쓰기 실패·종료 IPC 실패 시 현재 미확정 편집과 Redo를 유지합니다.
- GPUI도 비활성 탭의 저장을 위해 현재 탭을 전환하지 않습니다. 전체 종료의 저장은 비활성 문서부터 처리하고 현재 미확정 편집은 마지막에 저장합니다.
- 공유 Rust 저장소는 모든 열린 프로젝트의 경로·파일 identity를 저장 대상 선택, 쓰기 준비, 최종 교체 직전에 확인해 이미지 덮어쓰기를 거절합니다.
- 최종 macOS arm64 결과: Tauri 33개·GPUI 71개·Node 362개·Python 43개 통과. 새 Chromium 회귀 14개와 기존 문서 탭 회귀 통과. [명령과 검증 한계](docs/CURRENT_STATUS.md#2026-11-16-닫기종료-취소와-내보내기-충돌-수정)

## 로컬 실행 준비

이번 Apple Silicon Mac에는 Rust 1.100.0과 Xcode Metal Toolchain을 추가했습니다. Tauri 검사는 Rust 1.94.0을 사용했습니다. `gpui-app/`의 rustup 디렉터리 override는 이 Mac에만 등록된 설정이며 저장소에 포함되지 않습니다. 최신 수정의 Rust 전체 테스트와 브라우저 검증은 통과했으며 GPUI GUI·설치 패키지 검수는 남아 있습니다.

Rust 1.100.0과 Metal 도구가 준비된 Mac에서는 저장소 루트에서 다음 명령으로 별도 개발 저장소를 사용하는 앱을 시작할 수 있습니다.

```sh
cargo +1.100.0 run --manifest-path gpui-app/Cargo.toml --locked -- --persistence-root /private/tmp/mypaint-gpui-dev
```

## 브랜치와 기준

| 브랜치 | 역할과 기준 |
| --- | --- |
| `codex/studio-recovery` | Qt 제거 반영 지점 `48e4058`에서 복구 저장소와 탭 수명을 정리했습니다. 제품 코드 기준은 `04a2c5d`입니다. |
| `codex/gpui-compare` | `04a2c5d` Tauri 기준에 별도 `gpui-app/`과 `bench/`를 추가했습니다. `620584c` 첫 비교, `ea24e72` 기능 이식, `f4e2095` Windows 화면·입력 비교로 이어졌습니다. [Windows 비교 보고서](docs/GPUI_WINDOWS_COMPARISON.md) |

## 확인된 범위

- 웹 복구 사본은 Studio 전용 DB에 기록합니다. 탭을 전환하면 떠나는 탭의 편집을 확정하고 복구를 예약합니다. 열린 탭만 네이티브 저장 경로를 사용하며 닫힌 탭의 늦은 쓰기는 거절합니다.
- Windows MSVC로 Tauri NSIS를 빌드했습니다. 실제 Windows 앱에서 탭을 전환한 편집을 재시작 뒤 복구하고, 탭을 닫은 뒤 저장 경로가 해제되는 것을 확인했습니다.
- GPUI는 Tauri와 호환되는 `.rpaint`, 복구, 내보내기 미리보기와 설정 재시작을 확인했습니다. 공통 Windows GDI 화면 관측값은 [현재 검증 범위](docs/CURRENT_STATUS.md)에 있습니다.

## 이어서 검증할 항목

- 최신 수정은 해당 OS의 로컬 검사로 확인합니다. 원격 CI를 인수 조건으로 사용하지 않습니다. macOS 로컬 단위 검사 통과는 전체 브라우저 회귀·실제 GUI·설치 패키지 검증을 포함하지 않습니다.
- 닫기·종료 취소와 내보내기 충돌의 로컬 회귀는 통과했습니다. 실제 OS 대화상자와 Windows/WebView 런타임 검수는 남았습니다. 나머지 편집 실패·자원 경계 항목은 [2026-11-15 코드베이스 감사](docs/archive/STUDIO_CODEBASE_REAUDIT.md)를 따릅니다.
- GPUI 한글 글리프 표시는 확인했습니다. Windows IME 조합, 물리 펜 필압, 실제 두 손가락 제스처, macOS 설치본은 남아 있습니다. GDI 관측값은 하드웨어 펜 지연을 포함하지 않습니다.

[설치·실행 안내](README.md) · [현재 상태](docs/CURRENT_STATUS.md) · [기술 문서](docs/README.md) · [작업 연혁](docs/PROJECT_HISTORY.md) · [과거 기록](docs/archive/README.md)
