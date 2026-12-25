# GachaTracker

젠레스 존 제로, 붕괴: 스타레일, 명일방주: 엔드필드, 명일방주(한국 서버)의 뽑기 기록을 내 PC에 모아 천장과 픽뚫을 보여 주는 Windows 앱입니다. 게임은 계속 추가할 예정이에요.

**[최신 버전 받기](https://github.com/dbxkr/gachaTracker/releases/latest)** · 새 버전이 나오면 앱이 알려 줍니다.

## 쓰는 법

1. `GachaTracker.exe`를 받아 실행합니다. 설치는 필요 없어요.
2. PC에서 게임을 켜고 뽑기 기록 화면을 연 뒤 목록이 뜰 때까지 기다립니다.
3. 앱에서 **기록 가져오기**를 누릅니다. 명일방주는 게임을 켜는 대신 열리는 창에서 요스타 계정으로 로그인하면 됩니다.

글자가 작거나 크면 **설정 → 화면 크기**에서 바꿀 수 있어요. 업데이트할 때는 앱을 끄고 새 파일로 덮어쓰면 되고, 기록은 그대로 남습니다.

서명이 없는 앱이라 "Windows의 PC 보호" 창이 뜰 수 있어요. **추가 정보 → 실행**을 누르면 됩니다. 화면을 그리는 데 Microsoft Edge WebView2가 필요한데, 윈도우 11에는 기본으로 들어 있어요.

## 무엇을 하고, 무엇을 안 하나요

- 게임 안 기록 화면이 남긴 웹 캐시나 로그에서 조회 주소를 찾아, 게임 회사 서버에서 기록을 직접 받습니다.
- 명일방주는 요스타 계정 센터(`account.yostar.kr`)를 앱 안의 창으로 열고, 로그인된 그 창 안에서 기록을 조회합니다. 앱은 조회 결과만 받고 이메일, 인증 코드, 쿠키는 읽지 않습니다. 로그인 상태는 `%LOCALAPPDATA%\GachaTracker\login`에 남고, 설정의 **요스타 로그아웃**으로 지울 수 있습니다.
- 비밀번호를 묻지 않고, 게임 프로세스나 메모리를 건드리지 않습니다.
- 젠레스의 **호요랩에서 옛 기록 채우기**도 같은 방식입니다. 호요랩 공식 변조 통계 도구(`act.hoyolab.com`)를 창으로 열고, 게임 안 기록에서 사라진 옛 S급과 횟수만 받습니다. 로그인 상태는 `%LOCALAPPDATA%\GachaTracker\login-hoyolab`에 남고 **호요랩 로그아웃**으로 지웁니다.
- 조회에 쓰는 임시 키(authkey, 토큰)는 저장하지 않고, 그 게임 회사의 서버(`hoyoverse.com`, `mihoyo.com`, `gryphline.com`) 말고는 어디에도 보내지 않습니다.
- 기록은 내 PC의 `%LOCALAPPDATA%\GachaTracker\records`에만 저장됩니다.
- 켤 때 GitHub에서 새 버전이 있는지 확인합니다. 파일을 스스로 바꾸지는 않습니다.
- 캐릭터 이름과 그림은 개발자의 개인 서버에서 받기만 합니다. 받은 자료는 서명과 해시로 확인하고, 기록이 있는 게임의 그림만 받습니다.

비공식 도구이며 호요버스, 하이퍼그리프, 그리프라인, 요스타와 관련이 없습니다. 게임 이름과 그림의 권리는 각 회사에 있어요.

## 게임별로 알아 둘 것

- **엔드필드**: 게임 서버에는 최근 90일 기록만 남아요. 서버가 계정 번호를 알려 주지 않아 "아시아 서버 계정 1"처럼 저장하고, 겹치는 기록으로 같은 계정을 알아봅니다. 긴급 모집(무료 10회)은 천장과 평균에서 빼고 "무료"로 표시합니다.
- **명일방주**: 최근 90일 기록만 남습니다. 표준과 커널은 배너가 바뀌어도 이어서 세고, 한정과 콜라보는 배너마다 따로 셉니다. 배너별 픽업 정보가 없어 픽업·픽뚫은 표시하지 않습니다.
- **스타레일**: 픽뚫 목록에 새로 들어온 캐릭터는 들어온 시점부터 픽뚫로 봅니다. 판정이 틀리면 딱지를 눌러 바꿀 수 있어요.

## 개발

`x86_64-pc-windows-gnu` 타깃과 mingw-w64가 필요합니다.

    cargo test
    cargo build --release --target x86_64-pc-windows-gnu

| 위치 | 내용 |
|---|---|
| `src/providers/` | 게임별 기록 수집 |
| `src/stats.rs` | 천장·픽업 계산 |
| `src/catalog.rs` | 캐릭터 이름·그림 받기 |
| `src/update.rs` | 새 버전 확인 |
| `ui/index.html` | 화면 |
| `server/tracker_update.py` | 자료 서버 갱신 스크립트 |

**게임 추가**
- 호요버스 게임: `src/providers/zzz.rs`를 본떠 `Hoyo` 값을 만들고 `providers/mod.rs`의 `ALL`에 넣습니다.
- 그 밖의 게임: `endfield.rs`처럼 `Provider`를 구현한 파일을 만들고 `ALL`에 넣습니다. 탭, 통계, 저장은 그대로 씁니다.
- 배경색은 `ui/index.html`의 `COLOR`에, 픽뚫 목록은 `zzz.rs`, `hsr.rs`의 `STANDARD`에 있습니다. 엔드필드는 배너별 픽업을 자료 서버와 공식 서버에서 받고, 지난 배너는 `endfield.rs`의 `UPS`에 있습니다.
- 자료는 `server/tracker_update.py`의 `GAMES`에 추가합니다.

**자료 서버**
- `server/tracker_update.py`를 크론으로 돌립니다. 옆에 생기는 `signing.key`는 지우거나 공개하면 안 됩니다.
- 앱은 `catalog.rs`의 `SERVER_KEY`로 서명한 자료만 받습니다. 키를 새로 만들면 `version.json`의 `key` 값으로 바꾸고 다시 배포해야 합니다.

## 출처

- 젠레스 이름과 그림 주소: [Starward](https://github.com/Scighost/Starward)가 공개한 목록. 스타레일의 조회 방식과 픽뚫 목록도 참고했습니다
- 스타레일 이름과 아이콘: HoYoLAB 육성 계산기, 큰 그림: [StarRailRes](https://github.com/Mar-7th/StarRailRes)
- 엔드필드 이름, 그림, 배너 정보: [Headhunt](https://github.com/baguspangestu/headhunt)(MIT). 조회 방식은 [endfield-gacha-tracker](https://github.com/Laily6026/endfield-gacha-tracker)도 참고했습니다
- 명일방주 이름: [ArknightsGamedata](https://github.com/ArknightsAssets/ArknightsGamedata), 그림: [ArknightsGameResource](https://github.com/yuanyan3060/ArknightsGameResource). 조회 방식은 [Arknights-Global-Gacha-Helper-App](https://github.com/arknights-gacha/Arknights-Global-Gacha-Helper-App)을 참고했습니다
- 게임 로고: 젠레스 존 제로 시작 화면([이미지 출처](https://www.postype.com/@allofstar/post/18623196)), [명일방주 한국 공식 사이트](https://www.arknights.kr/), StarRailRes, [Wikimedia Commons](https://commons.wikimedia.org/). 각 로고는 해당 회사의 상표입니다. 자료 서버의 `logos/게임.png`로 바꿀 수 있습니다
- `vendor/webview2-com-sys`: [webview2-rs](https://github.com/wravery/webview2-rs)(MIT)를 고친 사본
- `assets/WebView2Loader.dll`: Microsoft WebView2 SDK
