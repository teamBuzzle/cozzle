# Changelog

All notable changes to cozzle. Generated from commit messages.

## [0.2.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.2.0) - 2026-11-28

### Features

- **i18n:** 화면 언어 설정과 번역 모듈을 더한다 ([26e0c69](https://github.com/teamBuzzle/cozzle/commit/26e0c69e1db9a4a018e7e030426f34ef237f3ef3))
- **macos:** 권한 사용 목적 문구를 8개 언어로 둔다 ([91e5908](https://github.com/teamBuzzle/cozzle/commit/91e590873e72780ebcfbb7a2bd2c1a249731ef0e))
- **i18n:** 일본어·중국어(간체)·스페인어·포르투갈어(브라질)·독일어·프랑스어 화면 글을 더한다 ([9965384](https://github.com/teamBuzzle/cozzle/commit/99653847064738086854d0c22458555b21e0daa6))

### Bug fixes

- **i18n:** 동의 창·로그인 정보 안내에서 줄였던 보안 사실을 되살린다 ([c5ff708](https://github.com/teamBuzzle/cozzle/commit/c5ff708b2d1af86d714ddad386b9ee56bc95510a))
- **cli:** Cozzle --help·guide는 Cozzle 밖에서도 안내를 보인다 ([b97a4d2](https://github.com/teamBuzzle/cozzle/commit/b97a4d2dada12e2bcccec3570c3e8c578027b5bc))
- **terminal:** 터미널에서도 ⌥+숫자로 워크스페이스를 고른다 ([3c6abc5](https://github.com/teamBuzzle/cozzle/commit/3c6abc51bedf263b129052379d626d6e540734e3))

### Refactoring

- **i18n:** 앱 본체 화면 글을 번역 키로 옮기고 설명 문구를 줄인다 ([ca87654](https://github.com/teamBuzzle/cozzle/commit/ca876540aa04bdd9e93f0dbd668db4529332469f))
- **i18n:** 메뉴 막대·단축키·권한·업데이트 글을 번역 키로 옮긴다 ([756825c](https://github.com/teamBuzzle/cozzle/commit/756825cd343c10d3a3dccb64aa6e8aee9803e999))
- **i18n:** 브라우저·웹 대화상자·로그인 정보·확장 글을 번역 키로 옮긴다 ([c162647](https://github.com/teamBuzzle/cozzle/commit/c162647969f47cff5971533e3c7dfaacd238de83))
- **i18n:** Git 그래프·편집기·에이전트·터미널 글을 번역 키로 옮긴다 ([0ef43d3](https://github.com/teamBuzzle/cozzle/commit/0ef43d330cb1e8e83c48be97320c4a146e7aca38))
- **i18n:** 로그인 정보 사용 확인 창 글을 번역 키로 옮기고 남은 키를 정리한다 ([815a3d9](https://github.com/teamBuzzle/cozzle/commit/815a3d9d445060e28e16eeae19e35ef0268eda33))

### Documentation

- **skill:** 에이전트 주입 프롬프트 작성법을 프로젝트 스킬로 둔다 ([088be60](https://github.com/teamBuzzle/cozzle/commit/088be608f45d1e01ed2e2f1064857051cdcf6322))
- **wiki:** 화면 언어 설정을 설정 문서에 적는다 ([04f6855](https://github.com/teamBuzzle/cozzle/commit/04f68555c699ca50f08906d3a1e4b17194d5eac0))
- **agent:** 에이전트 안내를 영어로 다시 쓰고 XML 구획으로 나눈다 ([8b84241](https://github.com/teamBuzzle/cozzle/commit/8b842410e486c2827fab8f1a6a06aac954521ac2))
- **readme:** 8개 언어 README에 설치 스크립트 절을 더한다 ([6d509c1](https://github.com/teamBuzzle/cozzle/commit/6d509c1d8c8ccc8c0da1e6c1c2cddb84be8e757e))

## [0.1.0](https://github.com/teamBuzzle/cozzle/releases/tag/v0.1.0) - 2026-11-28

### Features

- 워크스페이스·탭·우측 패널·하단 상태 줄 앱 뼈대 추가 ([99123e3](https://github.com/teamBuzzle/cozzle/commit/99123e36c079061ace201a313cb4c015396ac47d))
- **terminal:** 탭에 libghostty-vt 터미널 연결 ([b121127](https://github.com/teamBuzzle/cozzle/commit/b1211278806c2e9dcfa8201b676e053c06a5ea6e))
- **status:** 하단 상태 줄에 Claude·Codex 모델과 사용량 표시 ([c4fda64](https://github.com/teamBuzzle/cozzle/commit/c4fda64b4c3e47c70823393f4e1ca267235f5f59))
- **graph:** Git 그래프 탭에 커밋 줄기와 브랜치 이름표 표시 ([3a68c30](https://github.com/teamBuzzle/cozzle/commit/3a68c305114366264c10b20b868a8c7874fe8d3c))
- **inspector:** 검색 패널과 소스 제어 커밋·올리기 버튼 추가 ([53d39e9](https://github.com/teamBuzzle/cozzle/commit/53d39e9ac533cf3d8e6329c99b87d63704e64e5d))
- 브라우저 탭과 알림·설정 패널 추가, 새 탭 종류 정리 ([2e5b094](https://github.com/teamBuzzle/cozzle/commit/2e5b0947f9ef10ff80afe874d302a1172d29cac5))
- **shortcuts:** 탭·패널·브라우저 단축키 추가 ([e35a078](https://github.com/teamBuzzle/cozzle/commit/e35a07824a0ae389bc7606f97bd8bf4d3b930a41))
- 화면별 우클릭 메뉴, 탭 끌어 옮기기, 탭 이름 바꾸기 ([282a5aa](https://github.com/teamBuzzle/cozzle/commit/282a5aaf1092e0deb1ec17fb40ce1cca82446c93))
- 모든 버튼 단축키·명령 팔레트·⌘ 누름 키 표시, 브라우저 화면 크기와 포커스 ([373a687](https://github.com/teamBuzzle/cozzle/commit/373a6879d6cec69b6c961ba53b21cdcb7182729c))
- **cli:** 에이전트용 Cozzle CLI와 Claude Code·Codex 자동 안내 ([7cc8902](https://github.com/teamBuzzle/cozzle/commit/7cc890247c3a89f33f39752e1ba3f034e8e13d32))
- 세션 복원, 페이지 위 그리기 도구, 설정 토글 ([151ae07](https://github.com/teamBuzzle/cozzle/commit/151ae0741deefbfe8850403109410022bba54e08))
- Cozzle 앱 아이콘 적용 ([fa13a63](https://github.com/teamBuzzle/cozzle/commit/fa13a631be58ebdb5be969079f5e729a6c5382d2))
- **editor:** 파일 목록에서 여는 편집 탭, 파일 아이콘, 숨김 파일 흐리게 ([f8bf9e1](https://github.com/teamBuzzle/cozzle/commit/f8bf9e18e5a319c8d538c89ebf2b4c215a80bab2))
- 탭 아이콘을 브라우저 파비콘과 터미널 앞 프로그램으로 바꾼다 ([1218ee5](https://github.com/teamBuzzle/cozzle/commit/1218ee5ae5a502297b30cb2ce075d7e0b52d16c5))
- **graph:** Git 그래프 탭을 보기 좋게 다듬고 커밋 상세·체크아웃·검색 추가 ([3b3992d](https://github.com/teamBuzzle/cozzle/commit/3b3992d99e10d31d3ac2bcb79fc416dc532a757b))
- **files,notify:** 파일 목록에 Git 무시·상태 색을 칠하고 알림을 운영체제 알림으로도 띄운다 ([f03d8c5](https://github.com/teamBuzzle/cozzle/commit/f03d8c5dc34a7f9ce60d7e9c3171aac7acedb6a3))
- 탭 나눠 보기와 에이전트 탭 재사용 ([4960b9b](https://github.com/teamBuzzle/cozzle/commit/4960b9bfa497bec0bc40a5d3dd13fc3d3f6b206a))
- **inspector:** 우측 패널 구역 탭을 아이콘과 툴팁으로 바꾼다 ([072d60b](https://github.com/teamBuzzle/cozzle/commit/072d60b401bcbcfa32471aaf3842ac50d4c7f53d))
- **layout:** 좌우 사이드바 넓이를 끌어 바꾸고 접기 상태를 세션에 저장 ([8144ddf](https://github.com/teamBuzzle/cozzle/commit/8144ddfa5b823c14e3a1c03c4901006d74f1e3bf))
- **browser:** 확장 프로그램과 사용자 스크립트 설치 ([6d44e9d](https://github.com/teamBuzzle/cozzle/commit/6d44e9d191fedc2f502b9d4f4c68e0392a5f9669))
- **settings:** 터미널 설정을 글꼴·모양·동작·셸 묶음으로 넓힌다 ([41214a8](https://github.com/teamBuzzle/cozzle/commit/41214a8d4eef7afa4446b020ec0f59b89dcae61d))
- **sidebar:** 탭 아래에 서브에이전트 목록과 진행 보기 탭을 둔다 ([ff5c288](https://github.com/teamBuzzle/cozzle/commit/ff5c2882c9cd6097fc46b97833022b2b44e94f46))
- **agent:** 우측 세션 탭을 에이전트 탭으로 바꾸고 Claude Code·Codex 구성 목록 추가 ([01ee5c2](https://github.com/teamBuzzle/cozzle/commit/01ee5c20ff47e466784e3dfbc85f205d2b189673))
- **menubar:** MacOS 메뉴 막대를 Cozzle 메뉴로 채운다 ([06121fd](https://github.com/teamBuzzle/cozzle/commit/06121fdc08ff475a53d37d47e0b8607727d193af))
- **browser:** 로그인 유지, 주소 칸 포커스, 대화상자 막기, 브라우저 설정 ([c4cc016](https://github.com/teamBuzzle/cozzle/commit/c4cc016b427230b04c834048a6f99e8f783aa546))
- **terminal:** 터미널 안에서 ⌘F로 스크롤백까지 찾는다 ([c25fa5c](https://github.com/teamBuzzle/cozzle/commit/c25fa5ce20625d9dc437e8cc94784809a1cb5984))
- **ui:** 메뉴·패널·사이드바에 짧고 은은한 움직임을 넣는다 ([f04ea58](https://github.com/teamBuzzle/cozzle/commit/f04ea584bc3f4dd1fe77761d0b3e60058c5873ec))
- **notify:** 운영체제 알림을 늘 띄우고 설정에 알림 테스트 버튼을 둔다 ([b7ffe7e](https://github.com/teamBuzzle/cozzle/commit/b7ffe7ef78ded517b415f6d4911f2b089e426a36))
- **settings:** 설정을 사용자와 워크스페이스(.cozzle/settings.json)로 나눠 저장한다 ([e413336](https://github.com/teamBuzzle/cozzle/commit/e413336aa92d3a9e280225860baddd2b0fef606d))
- **tabs:** 탭 끌기에 비켜 주기 애니메이션을 넣고 끌어 놓아 나눠 본다 ([7544fa6](https://github.com/teamBuzzle/cozzle/commit/7544fa6653f04223476d5288dbb91acd459b40d1))
- **split:** 나눠 보면 칸마다 탭 줄을 두고 끌어서 나누고 옮긴다 ([0cf946a](https://github.com/teamBuzzle/cozzle/commit/0cf946a783bb189e82990fe36a4c070113aa23f8))
- **permissions:** MacOS 권한 문구·요청·상태 화면을 정리하고 서명이 있으면 공증까지 한다 ([2ff22a8](https://github.com/teamBuzzle/cozzle/commit/2ff22a8d1e6723f078068f51b926587b04941395))
- **editor:** 파일 편집 탭을 코드 편집기답게 고친다 ([db822b3](https://github.com/teamBuzzle/cozzle/commit/db822b33c7701c7c681d38be97c8a3d24e30e39b))
- **editor:** 마크다운 문서 보기와 미리보기 탭 ([527f8da](https://github.com/teamBuzzle/cozzle/commit/527f8da6ad0ac2dbb633b629cd5ff7ab9e844779))
- **editor:** 고친 파일을 닫을 때 저장할지 묻는다 ([f801d1e](https://github.com/teamBuzzle/cozzle/commit/f801d1ef9391e383377df41d10e2eb8857c977df))
- **editor:** 디스크에서 바뀐 파일을 다시 읽는다 ([79a05ac](https://github.com/teamBuzzle/cozzle/commit/79a05acf25b70fd4b4988be6a8686eb3646ba681))
- **git:** 저장소가 아닌 폴더에서 하위 저장소를 찾아 그래프·소스 제어를 저장소별로 다룬다 ([1335687](https://github.com/teamBuzzle/cozzle/commit/13356872696652c07a8d4f3522064b245c3723ca))
- **permissions:** 첫 실행 권한 안내를 강조색 카드와 주 버튼으로 눈에 띄게 한다 ([7feebc1](https://github.com/teamBuzzle/cozzle/commit/7feebc1e4929042db03ab6e00a1d540bd1824c6a))
- **agents:** Claude Code·Codex 최신 변경에 맞춰 연결을 바로잡는다 ([0c55277](https://github.com/teamBuzzle/cozzle/commit/0c552770ad3f626ad1a6d296fa74699887e982b9))
- **editor:** 언어 서버로 함수·메서드·변수·키워드를 자동완성한다 ([212ffff](https://github.com/teamBuzzle/cozzle/commit/212ffff28f6b8e6c84ce9a3a02138a5d8180097b))
- **terminal:** 터미널 웹 주소를 누르면 열 곳을 고르는 메뉴를 띄운다 ([a404ae7](https://github.com/teamBuzzle/cozzle/commit/a404ae7fa122143180c062e416426b5529a982bb))
- **settings:** 워크스페이스가 열려 있으면 설정을 기본으로 .cozzle/settings.json에 저장한다 ([c8fa8a6](https://github.com/teamBuzzle/cozzle/commit/c8fa8a67497297a18871f8eb63baa0161ea48c0e))
- **update:** 새 버전이 나오면 업데이트 카드를 띄우고 설치 방식대로 자동 업데이트한다 ([48786eb](https://github.com/teamBuzzle/cozzle/commit/48786eb5779f14d6dfd001e2b21f41d6a1560a80))
- **usage:** Claude 한도·컨텍스트를 키체인 대신 상태 줄 명령으로 받는다 ([df6ab46](https://github.com/teamBuzzle/cozzle/commit/df6ab46351b1472e5f9007b5fcbd027c605f9462))
- **browser:** 사이트별 로그인 정보를 키체인에 두고 에이전트 브라우저 조작을 넓힌다 ([41d6039](https://github.com/teamBuzzle/cozzle/commit/41d6039d75cd0d7036c51f764fb674c0f4f5c2e3))
- **settings:** 설정 범위를 '이 프로젝트 | 모든 프로젝트'로 바꾸고 뜻과 파일을 두 줄로 보인다 ([3cb357f](https://github.com/teamBuzzle/cozzle/commit/3cb357f9d4f9f73edc1a4fadd0c97cdf767155f0))
- **motion:** 켜기·끄기 스위치의 손잡이가 미끄러지고 바탕색이 차오르게 한다 ([edfdb37](https://github.com/teamBuzzle/cozzle/commit/edfdb3777b4d0d65f74e9926f97d9575be52f210))
- **browser:** Gate passkey requests and explain unsigned builds ([bd782b4](https://github.com/teamBuzzle/cozzle/commit/bd782b4fa62850ed4d38a649d53314207f3edb45))
- **editor:** 마크다운 보기에서 YAML 머리말을 이름·값 표로 보인다 ([ed72df8](https://github.com/teamBuzzle/cozzle/commit/ed72df88ae55423da31ed0f8b36ddff5b126f9b6))
- **lsp:** 언어 서버 설정 탭에 설치 단추를 둔다 ([de6378d](https://github.com/teamBuzzle/cozzle/commit/de6378d8a47f4c2897e3cc9d7e26da8cf75aa3d6))
- **settings:** 저장할 곳을 고르기 단추로 바꾸고 줄마다 실제 값과 출처를 보인다 ([046ce13](https://github.com/teamBuzzle/cozzle/commit/046ce132b3224e5f621336120286efac54b2b4c5))
- **agent:** 구성 탭을 도구 전환과 접힌 묶음으로 단순하게 바꾼다 ([8036494](https://github.com/teamBuzzle/cozzle/commit/803649454677e55bfe7a62b6961eca5680178658))
- **terminal:** 탭 이름이 터미널에서 도는 프로그램을 따른다 ([c8ee2cb](https://github.com/teamBuzzle/cozzle/commit/c8ee2cb7a94210828bb15cbb880edb6cc56cf3fc))

### Bug fixes

- 웹뷰가 키보드를 쥐어도 단축키가 먹게 하고 이름표를 정리 ([9c80b26](https://github.com/teamBuzzle/cozzle/commit/9c80b268388b2d27d6432c70d92795c8a72a8220))
- 그림이 스크롤을 따라가게 하고 설정을 탭으로 나눈다 ([60d858a](https://github.com/teamBuzzle/cozzle/commit/60d858a4ee2780bb4f0b8cca26c31e8d026bbf4d))
- 탭을 끌 때 창이 딸려오지 않게, 터미널 줄 편집 키, 빈 브라우저 배경 ([3494056](https://github.com/teamBuzzle/cozzle/commit/3494056f5b65bdf7578759b4a29618c59ea46b2a))
- **cli:** CLI 링크 폴더를 사용자 전용 폴더로 옮긴다 ([fb716da](https://github.com/teamBuzzle/cozzle/commit/fb716dad714236584b169098c06c4e2674fbf0d1))
- **status:** 상태 줄에 에이전트의 남은 컨텍스트와 한도를 보인다 ([b7a3d31](https://github.com/teamBuzzle/cozzle/commit/b7a3d312d10f45ba1de1285b66fa3eba8b690360))
- **graph:** '-'로 시작하는 이름을 git 옵션으로 넘기지 않는다 ([6119ac2](https://github.com/teamBuzzle/cozzle/commit/6119ac2e0e1dae683dbc66cf3211540a4f229fa1))
- **browser:** 페이지 소식의 비밀값을 JSON.stringify 밖에서 붙인다 ([7d3c633](https://github.com/teamBuzzle/cozzle/commit/7d3c63316bcd3db72bfcddd3a8d3deec99e19007))
- **shortcuts:** MacOS 밖에서 ⇧⌘와 ⌥⌘ 단축키가 겹치지 않게 한다 ([14ed8ff](https://github.com/teamBuzzle/cozzle/commit/14ed8ff3509c371ceaeb09ec4c91c2d9f216aa89))
- **browser:** 주소가 아직 없는 웹뷰의 주소를 읽어도 앱이 죽지 않게 한다 ([7f2c73f](https://github.com/teamBuzzle/cozzle/commit/7f2c73f5873ed741ab61a96f66feef726157f40f))
- **browser:** 사용자 스크립트를 요청한 주소의 문서에만 넣는다 ([89ce431](https://github.com/teamBuzzle/cozzle/commit/89ce431745f485dead4a88db6337d3fa1c3f34ff))
- **notify:** 알림 센터가 거절하면 다른 방법으로 띄우고 권한은 앱을 켤 때 묻는다 ([a227fd9](https://github.com/teamBuzzle/cozzle/commit/a227fd9e3f7c6b79c5785629fb56a4f878971cb0))
- **test:** 입력 주입 훅을 릴리스 빌드에서 켜지 않는다 ([f125ab2](https://github.com/teamBuzzle/cozzle/commit/f125ab241e25797fa71c5bee1fc5b2d76b81a55a))
- **editor:** 원격 이미지 허용을 문서 경로에 묶는다 ([8223545](https://github.com/teamBuzzle/cozzle/commit/822354542961de19887e6e25c68cb4436f5e1483))
- **editor:** 스니펫 펼치기·자리 옮기기를 바로잡는다 ([3e3c958](https://github.com/teamBuzzle/cozzle/commit/3e3c9583bfd6f6b29b383ffc759805bd5952e6bf))
- **git:** 뒤에서 도는 읽기 git이 저장소 설정의 명령을 실행하지 않게 한다 ([4b7ebd8](https://github.com/teamBuzzle/cozzle/commit/4b7ebd890e8387a878774a9e92d0f5e1a10493cf))
- **git:** 뒤에서 도는 git이 저장소 .gitattributes의 filter 명령도 돌리지 않게 한다 ([93c7e54](https://github.com/teamBuzzle/cozzle/commit/93c7e54f5b73041d59e8ad2688bf0d547f892876))
- **git:** 설정에 정의된 filter 드라이버를 이름마다 비우고 프록시·원격 프로토콜도 막는다 ([c7a076a](https://github.com/teamBuzzle/cozzle/commit/c7a076a7290ffd1797194f2bcaba877aa5e94aa6))
- **editor:** 언어 서버 실행 범위를 워크스페이스 경계 안으로 좁힌다 ([bcaf623](https://github.com/teamBuzzle/cozzle/commit/bcaf6238a779b3a010bc6f0d3ef0c9f265914f5a))
- **usage:** 키체인이 토큰 읽기를 거절하면 이번 실행 동안 다시 묻지 않는다 ([1cb4626](https://github.com/teamBuzzle/cozzle/commit/1cb4626948aeae19651b7b23450187cd5c15d278))
- **browser:** 로그인 정보 채우기를 페이지와 떨어진 스크립트 세계에서 하고 엿보기를 막는다 ([7d6f6f9](https://github.com/teamBuzzle/cozzle/commit/7d6f6f9e0dab42e686e0c1c29c2a9dec6395bc42))
- **usage:** 상태 줄 대신 돌리는 원래 명령은 정책·사용자 설정에서만 찾는다 ([7a51a68](https://github.com/teamBuzzle/cozzle/commit/7a51a6864b24ea3d93473e18fb218c6bd5ef6b11))
- **ui:** 새 탭 메뉴를 탭 줄 아래에 띄우고 메뉴가 열리면 브라우저 웹뷰를 잠깐 숨긴다 ([6d989f0](https://github.com/teamBuzzle/cozzle/commit/6d989f041e18747d16cd0eff7919ef35516c28ad))
- **ui:** 업데이트 카드가 떠 있어도 브라우저 페이지를 숨기지 않는다 ([a0a28b3](https://github.com/teamBuzzle/cozzle/commit/a0a28b379044f1e60256a6d28ef0b60515edf6ab))
- **browser:** 로그인 정보 잠금을 문서에 묶고 주입 스크립트·인증 코드 값을 막는다 ([677b302](https://github.com/teamBuzzle/cozzle/commit/677b30219a341b6cc8c6f622738e0c326ea99795))
- **browser:** Mark eval and check fill in one isolated script ([cd517b4](https://github.com/teamBuzzle/cozzle/commit/cd517b4dfaec51297e48bd715c4a458b3ca0fb98))
- **permissions:** 권한 목록에서 키체인 줄을 뺀다 ([c9cda61](https://github.com/teamBuzzle/cozzle/commit/c9cda612ffb54ac2debae41ac43c06ba90c103f5))
- **window:** 빈 제목 줄을 두 번 누르면 시스템 설정대로 창을 확대한다 ([1f79d2d](https://github.com/teamBuzzle/cozzle/commit/1f79d2dc887507fc7b93fc4b5fe9acf917085e8c))
- **terminal:** 탭을 바꿀 때 터미널이 깜빡이지 않게 한다 ([3970940](https://github.com/teamBuzzle/cozzle/commit/39709405f8d1825e21dbed575dfdd57506ff706c))
- **notify:** 알림을 스크립트 편집기가 아닌 Cozzle 이름으로 띄운다 ([2f497f3](https://github.com/teamBuzzle/cozzle/commit/2f497f33f4d1b1ece013f6ece55f2c981d577c9b))
- **terminal:** 빈 인자와 겹겹이 쌓인 실행기 인자에도 탭 이름 계산이 멈추지 않게 한다 ([6fede70](https://github.com/teamBuzzle/cozzle/commit/6fede701de24e1dc95e8a2fc9c817c236409597f))

### Refactoring

- 쓰이지 않던 창 끌기 코드를 지운다 ([e570723](https://github.com/teamBuzzle/cozzle/commit/e570723195fde156c01b04df62d47e1a7348a638))
- **usage:** 키체인으로 요금제 한도를 읽는 실험 기능을 지운다 ([72dd242](https://github.com/teamBuzzle/cozzle/commit/72dd24272b957cd49515f0d8861a062677db2ddb))

### Documentation

- README를 영어 기본으로 다시 쓰고 7개 언어 번역 추가 ([e67d198](https://github.com/teamBuzzle/cozzle/commit/e67d1988c7d7646b9acd63e36276033d393b96f9))
- README 우측 패널 설명을 에이전트 탭으로 맞춘다 ([9680854](https://github.com/teamBuzzle/cozzle/commit/96808545510f6566592be014df2fad672d54f6c7))
- README의 디스크 저장 항목을 브라우저 로그인 유지에 맞게 고친다 ([1e4326c](https://github.com/teamBuzzle/cozzle/commit/1e4326c63c026d569f3b82c20231fc7aa7c9b8cf))
- README.ko 버튼 이름을 화면과 맞춘다 ([463e601](https://github.com/teamBuzzle/cozzle/commit/463e6016c7007c2ad31b2cd09eff9e5e19398441))
- 기업이 믿고 쓸 수 있는 이유에 MIT 라이선스와 의존성 라이선스 설명을 더한다 ([26b92dd](https://github.com/teamBuzzle/cozzle/commit/26b92dd989590e0f4d5ebc4af70b4ad234ee2e0f))
- 확인되지 않은 이름 유래 문장을 README에서 빼고 위키 검증 경고 기준을 적는다 ([bf8aaf6](https://github.com/teamBuzzle/cozzle/commit/bf8aaf6ea98f01438334ad60f3e4fa023797e96a))
- **wiki:** 위키 원본을 docs/wiki OKF 번들로 옮기고 게시 스크립트를 둔다 ([9d8a966](https://github.com/teamBuzzle/cozzle/commit/9d8a9661be837e49ab11d464c1e48aa0a94b6fd0))
- **wiki:** 위키 게시본에서 레포 파일 링크를 GitHub 주소로 바꾼다 ([bed2ab5](https://github.com/teamBuzzle/cozzle/commit/bed2ab5967608674d2f48d039a9e986674cf2c40))
- **agent:** 백그라운드 프로그램은 Cozzle 터미널 탭에서 실행하라는 지침을 넣는다 ([de5e50f](https://github.com/teamBuzzle/cozzle/commit/de5e50fa1ed5e9dd251cc146f018cbdc9f3ea4ce))
- **browser:** Document passkeys and leave them to the user ([99a3fa4](https://github.com/teamBuzzle/cozzle/commit/99a3fa494af38d03b50b35b241a20c230ac4f7c0))
- **wiki:** 상태 줄로 받는 Claude 사용량과 업데이트 확인을 문서에 반영한다 ([36240ef](https://github.com/teamBuzzle/cozzle/commit/36240ef95e675ac901625336fdf507a57fb0bf9b))
- **usage:** 지운 사용량 API 경로 설명을 모듈 주석에서 뺀다 ([c63656f](https://github.com/teamBuzzle/cozzle/commit/c63656f96fcc372fdabdad27abef88c9041485f5))
- **wiki:** 설정 범위 화면 설명을 새 저장 위치 단추에 맞춘다 ([a1a0409](https://github.com/teamBuzzle/cozzle/commit/a1a0409ece2d4d0e8cbf08c5b9a7684b6be3489b))
- **wiki:** 단순해진 에이전트 구성 탭을 문서에 반영한다 ([8a6af99](https://github.com/teamBuzzle/cozzle/commit/8a6af997a170b0c2c11ddce49de5491efdcd3706))
- **wiki:** 프로그램을 따르는 터미널 탭 이름을 터미널 문서에 적는다 ([22f1729](https://github.com/teamBuzzle/cozzle/commit/22f172936d1a47813e405865f6ab4b9d9db8ef8a))

