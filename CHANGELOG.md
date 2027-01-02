# Changelog

## [2.0.0-alpha.31](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.30...v2.0.0-alpha.31) (2027-01-02)


### Features

* **access:** manage Mira dashboard permissions separately from API tokens ([#1065](https://github.com/rajohan/homelab/issues/1065)) ([d8aa947](https://github.com/rajohan/homelab/commit/d8aa9475678a5d008d7ce48054723f162e8e9d27))
* **access:** scope dashboard calls to the active Mira run ([#1064](https://github.com/rajohan/homelab/issues/1064)) ([57bf1c2](https://github.com/rajohan/homelab/commit/57bf1c263182ef00839b1db89d380d0450763a4a))
* **access:** separate deletion rights and show actual API use ([#1063](https://github.com/rajohan/homelab/issues/1063)) ([29af847](https://github.com/rajohan/homelab/commit/29af84757dbac57957bceef81276e3938ada9296))
* **automations:** set mail access per Mira schedule ([#1066](https://github.com/rajohan/homelab/issues/1066)) ([dd3df9c](https://github.com/rajohan/homelab/commit/dd3df9c6df684d3c55020d96ec5058a8d89fd01c))


### Bug Fixes

* **chat:** use the written progress update for Live narration ([#1061](https://github.com/rajohan/homelab/issues/1061)) ([191671b](https://github.com/rajohan/homelab/commit/191671b300c6980e4212451e00fbbac7c61e843c))

## [2.0.0-alpha.30](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.29...v2.0.0-alpha.30) (2027-01-02)


### Bug Fixes

* **chat:** link spoken updates to the reply presented during a call ([#1057](https://github.com/rajohan/homelab/issues/1057)) ([a2b2bf6](https://github.com/rajohan/homelab/commit/a2b2bf64f9ae493517ec62e0eff7bff8e70a8ee6))
* **chat:** require fresh step-up before deleting a conversation ([#1058](https://github.com/rajohan/homelab/issues/1058)) ([289251d](https://github.com/rajohan/homelab/commit/289251d3c1548faec5e9667262b581c73dd34bb3))
* **dashboard:** give Worker activity arrows more space ([#1059](https://github.com/rajohan/homelab/issues/1059)) ([0aa10da](https://github.com/rajohan/homelab/commit/0aa10da49bc1ed515bdffacdd595dc9970a09052))

## [2.0.0-alpha.29](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.28...v2.0.0-alpha.29) (2027-01-02)


### Features

* **ops:** coordinate maintenance with dashboard and phone alerts ([#1050](https://github.com/rajohan/homelab/issues/1050)) ([a8e315d](https://github.com/rajohan/homelab/commit/a8e315d2ac39255a0b74b4f7a7f9f1e0710ef097))


### Bug Fixes

* **chat:** keep spoken replies intact through pauses and questions ([#1051](https://github.com/rajohan/homelab/issues/1051)) ([2567a82](https://github.com/rajohan/homelab/commit/2567a82efd0006d4dae82469c0b8f9399c99a28c))
* **chat:** keep Windows connected after retiring computer input ([#1052](https://github.com/rajohan/homelab/issues/1052)) ([dff2e58](https://github.com/rajohan/homelab/commit/dff2e584fb8a4196ce252264ab351ae242b15eff))
* **dashboard:** keep incident icons clear of labels and inspected actions readable ([#1055](https://github.com/rajohan/homelab/issues/1055)) ([bdfc10b](https://github.com/rajohan/homelab/commit/bdfc10b2dc88f303e582c93103e4a6a780986512))
* **mira:** release silent browser host locks after a broken connection ([#1053](https://github.com/rajohan/homelab/issues/1053)) ([42f5288](https://github.com/rajohan/homelab/commit/42f5288aa9e9e492cec396d2b649fa9eb2a5334e))
* **monitoring:** reconnect Home Assistant logs without local DNS ([#1054](https://github.com/rajohan/homelab/issues/1054)) ([12f8ccd](https://github.com/rajohan/homelab/commit/12f8ccdae94fca3eb831ff24c3f0a13aeff209a6))

## [2.0.0-alpha.28](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.27...v2.0.0-alpha.28) (2027-01-02)


### Features

* **chat:** speed up Computer Use and hold keys in focused windows ([#1048](https://github.com/rajohan/homelab/issues/1048)) ([4ac7e53](https://github.com/rajohan/homelab/commit/4ac7e53c8eab4ad55727bd34857b851b31f06e49))


### Bug Fixes

* **chat:** bound memory used by conversation excerpts ([#1044](https://github.com/rajohan/homelab/issues/1044)) ([5228318](https://github.com/rajohan/homelab/commit/52283188141a223df2cae214515f0b41c3049ed6))
* **chat:** keep call audio awake and group spoken counts ([#1046](https://github.com/rajohan/homelab/issues/1046)) ([9185637](https://github.com/rajohan/homelab/commit/9185637be96e1166067cc745000e81f2b67f35e7))
* **chat:** keep Windows connected across small clock differences ([#1045](https://github.com/rajohan/homelab/issues/1045)) ([31d2031](https://github.com/rajohan/homelab/commit/31d203131bc4c0f7c2d51fee351bd5581a0e2c1f))


### Performance Improvements

* **chat:** speed up Computer Use window checks and feedback ([#1049](https://github.com/rajohan/homelab/issues/1049)) ([48f1c63](https://github.com/rajohan/homelab/commit/48f1c63fa52b713e642d43fa52986eafdb6cbea5))

## [2.0.0-alpha.27](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.26...v2.0.0-alpha.27) (2027-01-02)


### Bug Fixes

* **chat:** distinguish invalid computer input from missing access ([#1042](https://github.com/rajohan/homelab/issues/1042)) ([3bd6cdb](https://github.com/rajohan/homelab/commit/3bd6cdb4e2d75ce2c32e4e9878b10e608ea31831))
* **chat:** keep reply actions and group spoken lists in calls ([#1041](https://github.com/rajohan/homelab/issues/1041)) ([9ad54f3](https://github.com/rajohan/homelab/commit/9ad54f3a26ee7aad0a70349f87333c0fded1c322))

## [2.0.0-alpha.26](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.25...v2.0.0-alpha.26) (2027-01-01)


### Features

* **chat:** show a persistent Mira pointer and control one focused window ([#1040](https://github.com/rajohan/homelab/issues/1040)) ([42a7f5e](https://github.com/rajohan/homelab/commit/42a7f5e06cdf7fdeb40eac2f08beac8d6aa2f47c))


### Bug Fixes

* **chat:** show one reply when Live reads the chat answer aloud ([#1038](https://github.com/rajohan/homelab/issues/1038)) ([baa899e](https://github.com/rajohan/homelab/commit/baa899ef86c01abc4ce40b60d1c5be5ca9d816ff))
* **mira:** save memory review summaries as unlinked change reports ([#1037](https://github.com/rajohan/homelab/issues/1037)) ([386ada5](https://github.com/rajohan/homelab/commit/386ada50bb97d47dcc97df34959d634c576128a7))

## [2.0.0-alpha.25](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.24...v2.0.0-alpha.25) (2027-01-01)


### Features

* **chat:** open links from Mira in the conversation browser ([#1035](https://github.com/rajohan/homelab/issues/1035)) ([80f2b1b](https://github.com/rajohan/homelab/commit/80f2b1b75609279ce64b3f6e91fab661ea60f95d))
* **chat:** show recent PC and browser views alongside Activity ([#1034](https://github.com/rajohan/homelab/issues/1034)) ([f362b48](https://github.com/rajohan/homelab/commit/f362b4826ef05804871a4de12da144893b54b077))
* **chat:** use the selected Windows PC on demand ([#1033](https://github.com/rajohan/homelab/issues/1033)) ([72f0f7d](https://github.com/rajohan/homelab/commit/72f0f7d88ac24595627479747fb8fd7a7fff9b5f))
* **chat:** work in a selected Windows app in the background ([#1036](https://github.com/rajohan/homelab/issues/1036)) ([4a8923d](https://github.com/rajohan/homelab/commit/4a8923dadd58549f443d40a539fce453feb574dc))


### Bug Fixes

* **chat:** keep spoken replies together during Live calls ([#1029](https://github.com/rajohan/homelab/issues/1029)) ([621e671](https://github.com/rajohan/homelab/commit/621e6715a8b0e15898b8ce6a9ea8597e269aa805))
* **chat:** let independent reports proceed while approvals wait ([#1031](https://github.com/rajohan/homelab/issues/1031)) ([4f56182](https://github.com/rajohan/homelab/commit/4f561824d9ef6e96a8732329e0bcb9f6e5551f58))
* **chat:** relay live progress and make blocked questions audible ([#1030](https://github.com/rajohan/homelab/issues/1030)) ([6dc0d99](https://github.com/rajohan/homelab/commit/6dc0d99ef1336ab1f1638dad2a71dd8f8032b58f))

## [2.0.0-alpha.24](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.23...v2.0.0-alpha.24) (2027-01-01)


### Features

* **chat:** add quick chat and voice and video calls with Mira ([#1015](https://github.com/rajohan/homelab/issues/1015)) ([3b87f19](https://github.com/rajohan/homelab/commit/3b87f19915fa9944ca309e0f8d4206bccaed7bd8))
* **chat:** answer questions and decide pending requests during Mira calls ([#1016](https://github.com/rajohan/homelab/issues/1016)) ([3f1014f](https://github.com/rajohan/homelab/commit/3f1014f6b141023ef24ca645bbc563de6e75153c))
* **mira:** guide Windows users and verify scoped computer actions ([#1020](https://github.com/rajohan/homelab/issues/1020)) ([e428ed6](https://github.com/rajohan/homelab/commit/e428ed68dc4cb525221394587a53b2701c459186))


### Bug Fixes

* **chat:** reuse chat requests and reviews during Mira calls ([#1018](https://github.com/rajohan/homelab/issues/1018)) ([316a849](https://github.com/rajohan/homelab/commit/316a84969288248ba555a17e958b8a1138182a2c))
* **jobs:** avoid repeated scans of matching job names ([#1012](https://github.com/rajohan/homelab/issues/1012)) ([ac42d05](https://github.com/rajohan/homelab/commit/ac42d05814e5af28eafe0ec0b92b91a10e585dd8))
* **mira:** stop following unavailable tasks from reports and run history ([#1013](https://github.com/rajohan/homelab/issues/1013)) ([cc143d0](https://github.com/rajohan/homelab/commit/cc143d0682e707f790d7f7e1ba2bb934c123852e))
* **overview:** keep job activity colors independent of past failures ([#1027](https://github.com/rajohan/homelab/issues/1027)) ([a9f1f93](https://github.com/rajohan/homelab/commit/a9f1f93def75fb01ca2c238993bc9867d815e0f9))


### Performance Improvements

* **mira:** handle explicit page keys in an active computer chat ([#1023](https://github.com/rajohan/homelab/issues/1023)) ([f6ca696](https://github.com/rajohan/homelab/commit/f6ca696ee02dadafe5609601e7d01da94e3c044b))
* **mira:** prepare window graphics after consent and check partial reads ([#1026](https://github.com/rajohan/homelab/issues/1026)) ([b848b79](https://github.com/rajohan/homelab/commit/b848b797b2d900a3a6d6b2142b8c014b70fe5350))
* **mira:** wake computer commands on commit and reuse window capture ([#1019](https://github.com/rajohan/homelab/issues/1019)) ([0841007](https://github.com/rajohan/homelab/commit/084100764b76f6c7d758ae81515b346992f2cd62))

## [2.0.0-alpha.23](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.22...v2.0.0-alpha.23) (2026-12-30)


### Features

* **chat:** separate automatic task archives from personal chats ([#1009](https://github.com/rajohan/homelab/issues/1009)) ([bcf9ada](https://github.com/rajohan/homelab/commit/bcf9adaa6c830a8fd1337fd01f0dad24f04aad88))
* **ops:** stage cleanup for old kernels, rollback copies and trash ([#1011](https://github.com/rajohan/homelab/issues/1011)) ([7b6d4d7](https://github.com/rajohan/homelab/commit/7b6d4d77d95ecac8108111dc1080c33482a0cca4))


### Bug Fixes

* **ops:** restart the UniFi receiver after verified host updates ([#1008](https://github.com/rajohan/homelab/issues/1008)) ([c509301](https://github.com/rajohan/homelab/commit/c50930155592ec06dde8323a2fabfa4f20557aa5))

## [2.0.0-alpha.22](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.21...v2.0.0-alpha.22) (2026-12-30)


### Bug Fixes

* **mira:** disambiguate flow state when deleting a conversation ([#1005](https://github.com/rajohan/homelab/issues/1005)) ([38a3293](https://github.com/rajohan/homelab/commit/38a32938eaf2db83f65a38a3d2770a5dac51556c))
* **ops:** rank a full release page before limiting preview choices ([#1006](https://github.com/rajohan/homelab/issues/1006)) ([5b1daed](https://github.com/rajohan/homelab/commit/5b1daed0b9178e862db452697708103294135242))

## [2.0.0-alpha.21](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.20...v2.0.0-alpha.21) (2026-12-30)


### Features

* **ops:** inspect hourly Edge requests and refusals ([#1004](https://github.com/rajohan/homelab/issues/1004)) ([4b97e3c](https://github.com/rajohan/homelab/commit/4b97e3c70ffef0b2aa7679323d817f8209cee9b7))


### Bug Fixes

* **mira:** preserve tool results across questions and model handoffs ([#999](https://github.com/rajohan/homelab/issues/999)) ([68f504e](https://github.com/rajohan/homelab/commit/68f504ef9289f9c4969610275f19a81be60581f9))
* **mira:** review custom host analysis in an isolated session ([#1000](https://github.com/rajohan/homelab/issues/1000)) ([d2dc836](https://github.com/rajohan/homelab/commit/d2dc83644a103b8b89e348ba9f151c5ef528b6b0))
* **ops:** avoid cancelled Loki searches and isolate log delivery checks ([#1001](https://github.com/rajohan/homelab/issues/1001)) ([52e2331](https://github.com/rajohan/homelab/commit/52e233160e38228e7e32e926b431c82cd6fc9adf))
* **ops:** preserve Edge traffic counts across log rotation ([#1003](https://github.com/rajohan/homelab/issues/1003)) ([574e7df](https://github.com/rajohan/homelab/commit/574e7dff1120050f9f370e3bb93bbf4feaf21e07))

## [2.0.0-alpha.20](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.19...v2.0.0-alpha.20) (2026-12-29)


### Features

* **dashboard:** display country flags in Edge and UniFi details ([#997](https://github.com/rajohan/homelab/issues/997)) ([5c7edcc](https://github.com/rajohan/homelab/commit/5c7edcce4dc5860675b0d75be77d36be59e10c16))
* **ops:** report rapid Auth failures with a verified CrowdSec Hub rule ([#993](https://github.com/rajohan/homelab/issues/993)) ([05b39f3](https://github.com/rajohan/homelab/commit/05b39f370230431bb4ca720b734d25eac7a947a3))
* **ops:** show incoming UniFi threats separately from Edge detections ([#996](https://github.com/rajohan/homelab/issues/996)) ([0c4e7ed](https://github.com/rajohan/homelab/commit/0c4e7edc9b948608e664775d56ebde066210285c))
* **ops:** show local IP country estimates in Edge security ([#994](https://github.com/rajohan/homelab/issues/994)) ([8414b9e](https://github.com/rajohan/homelab/commit/8414b9e65d8eb4afdd3a083beea5f8e4f11bbaf3))


### Bug Fixes

* **chat:** preserve measured values across provider handoffs ([#987](https://github.com/rajohan/homelab/issues/987)) ([82599d5](https://github.com/rajohan/homelab/commit/82599d5c432b4e4a619ccf24989cd06acb61d1a8))
* **dashboard:** record Edge security choices without a reason prompt ([#984](https://github.com/rajohan/homelab/issues/984)) ([8476ea4](https://github.com/rajohan/homelab/commit/8476ea4b598c47dce3b718ac90e66f472d772fac))
* **files:** reach the last diff line on the first End keypress ([#988](https://github.com/rajohan/homelab/issues/988)) ([03381e0](https://github.com/rajohan/homelab/commit/03381e01dafb0f584467ab82f339939a3755b354))
* **jobs:** let queued restart checks retry after guest startup ([#989](https://github.com/rajohan/homelab/issues/989)) ([1b1b659](https://github.com/rajohan/homelab/commit/1b1b659d27b1ed15205ff2199e20486acbc4edff))
* **mira:** distinguish browser stops from transport errors ([#990](https://github.com/rajohan/homelab/issues/990)) ([f4e4e74](https://github.com/rajohan/homelab/commit/f4e4e742f6378bc142d4dc0c95b2b5cce11a3aa1))
* **mira:** review argument-free cat as a non-TTY input filter ([#983](https://github.com/rajohan/homelab/issues/983)) ([8bc4c69](https://github.com/rajohan/homelab/commit/8bc4c69836eab6d41195c4679395528c579b8f66))
* **ops:** distinguish observed blocklists from active blocking on Edge ([#985](https://github.com/rajohan/homelab/issues/985)) ([2396c41](https://github.com/rajohan/homelab/commit/2396c418a528121442f15f8aff2a3175217df456))
* **overview:** distinguish PBS verification from backup creation ([#991](https://github.com/rajohan/homelab/issues/991)) ([664ad17](https://github.com/rajohan/homelab/commit/664ad17b1f0b71f12784ce1e2d891256e1f07bdf))
* **preview:** open details in the dashboard inspector and restore row focus ([#998](https://github.com/rajohan/homelab/issues/998)) ([ca18c8d](https://github.com/rajohan/homelab/commit/ca18c8d0cd5bca77cf8e6655b2df1b62f2d70b40))

## [2.0.0-alpha.19](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.18...v2.0.0-alpha.19) (2026-12-29)


### Features

* **mira:** review bounded sudo diagnostics in direct chat ([#976](https://github.com/rajohan/homelab/issues/976)) ([5308304](https://github.com/rajohan/homelab/commit/5308304a36f64b11bfd00216ab0611794a3a8144))
* **ops:** add Edge security with CrowdSec detection and guarded blocking ([#972](https://github.com/rajohan/homelab/issues/972)) ([e1959bf](https://github.com/rajohan/homelab/commit/e1959bfe522ec8a94a49c1863131decc7112c8b8))


### Bug Fixes

* **dashboard:** extend the header divider to the viewport edges ([#982](https://github.com/rajohan/homelab/issues/982)) ([2fbc535](https://github.com/rajohan/homelab/commit/2fbc53530ef141b6c7bc85af6f8f09b5d0e238ee))
* **mira:** allow public CDN rotation in the connected browser proxy ([#978](https://github.com/rajohan/homelab/issues/978)) ([c9c7300](https://github.com/rajohan/homelab/commit/c9c73004d79572e7340976d543e76d1582901488))
* **mira:** keep findings with questions across model changes ([#975](https://github.com/rajohan/homelab/issues/975)) ([d75f7b9](https://github.com/rajohan/homelab/commit/d75f7b99b187364d1b6224e13d95f449054dddc3))
* **mira:** restore browser clicks and offer a confirmed switch to Direct ([#980](https://github.com/rajohan/homelab/issues/980)) ([7d95ac0](https://github.com/rajohan/homelab/commit/7d95ac0675d4546ffcf4868fa1fb5070fbff6b3d))
* **terminal:** use the native touch clipboard menu on visible output ([#979](https://github.com/rajohan/homelab/issues/979)) ([a3f4f77](https://github.com/rajohan/homelab/commit/a3f4f77548ce0aa0d326c4878cdcb65f037fe966))

## [2.0.0-alpha.18](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.17...v2.0.0-alpha.18) (2026-12-28)


### Features

* **chat:** resize the chat history panel ([#969](https://github.com/rajohan/homelab/issues/969)) ([772fa2d](https://github.com/rajohan/homelab/commit/772fa2d9bd2024e7f06efa5e7af202e0a936cd7f))
* **mira:** add reviewed interactive SSH sessions for direct chat ([#961](https://github.com/rajohan/homelab/issues/961)) ([dd5b0f2](https://github.com/rajohan/homelab/commit/dd5b0f22bac67052e6437064b70e7cde954a73ac))
* **mira:** let a second model collaborate on the same assignment ([#971](https://github.com/rajohan/homelab/issues/971)) ([b92f197](https://github.com/rajohan/homelab/commit/b92f19701498f1a4770393f3b32b282869597ca1))
* **mira:** review direct actions in context and isolate custom commands ([#964](https://github.com/rajohan/homelab/issues/964)) ([5647be5](https://github.com/rajohan/homelab/commit/5647be575acb2761dd1f887f3012c93b77306507))
* **mira:** review direct SSH commands and improve mobile browser, chat, terminal and WebAuthn ([#949](https://github.com/rajohan/homelab/issues/949)) ([91655c6](https://github.com/rajohan/homelab/commit/91655c6c9104d9d3540169e6b0c32a8624a4ce9c))
* **mira:** run the managed GitHub CLI across accessible repositories ([#959](https://github.com/rajohan/homelab/issues/959)) ([f2778f9](https://github.com/rajohan/homelab/commit/f2778f91e4179afa19f901d30674c4943073171b))
* **ops:** restore enrolled Meshnet gateways after confirmed sign-out ([#974](https://github.com/rajohan/homelab/issues/974)) ([f7d1028](https://github.com/rajohan/homelab/commit/f7d1028b9d7ab4ffba45a82f0c243c2f5477e87a))


### Bug Fixes

* **auth:** preserve complete passkey transport hints on mobile and desktop ([#956](https://github.com/rajohan/homelab/issues/956)) ([5757d3d](https://github.com/rajohan/homelab/commit/5757d3d07a3f00453aa879afefb45f6d869e2521))
* **mira:** apply and verify labels on published pull requests ([#960](https://github.com/rajohan/homelab/issues/960)) ([d068891](https://github.com/rajohan/homelab/commit/d068891a3c8afe23c2120383649a5d0b412af717))
* **mira:** bind SSH review to the latest operator instructions ([#952](https://github.com/rajohan/homelab/issues/952)) ([b6f5c52](https://github.com/rajohan/homelab/commit/b6f5c522c3f3efdf7a4f314148500fe685d125bf))
* **mira:** settle interrupted text after a confirmed steered answer ([#951](https://github.com/rajohan/homelab/issues/951)) ([dbfd841](https://github.com/rajohan/homelab/commit/dbfd841224a1b66e34b20404b508bb00c74184ab))
* **mira:** surface question cards and align tool inputs with runtime checks ([#958](https://github.com/rajohan/homelab/issues/958)) ([e4d0058](https://github.com/rajohan/homelab/commit/e4d00584bb2edee272e5e049d7da8b53065d82bb))
* **notifications:** open the report that triggered a notification ([#970](https://github.com/rajohan/homelab/issues/970)) ([dda163f](https://github.com/rajohan/homelab/commit/dda163fca576b46f880233ea9700ce6db2ed469a))
* **ops:** alert when Meshnet loses its gateway interface ([#973](https://github.com/rajohan/homelab/issues/973)) ([5396bb1](https://github.com/rajohan/homelab/commit/5396bb19daa1aa41a9e09a06fc9e1b20b926083b))
* **ops:** check GHCR updates beyond two thousand tags ([#950](https://github.com/rajohan/homelab/issues/950)) ([08a0b2a](https://github.com/rajohan/homelab/commit/08a0b2a7cfc59e3284dfcc2fff6403f25633cb36))
* **ops:** recover the Main system bus and affected clients after updates ([#957](https://github.com/rajohan/homelab/issues/957)) ([f18e09e](https://github.com/rajohan/homelab/commit/f18e09e3b8ffe3f55653c52118b6aee01299f407))
* **terminal:** reject hidden control input in mobile paste previews ([#955](https://github.com/rajohan/homelab/issues/955)) ([d838c4c](https://github.com/rajohan/homelab/commit/d838c4cce636a120f4a690e73ff6007d4e65ac78))


### Dependencies

* **deps:** update Rust, Bun packages, WebView2 SDK and build dependencies ([#968](https://github.com/rajohan/homelab/issues/968)) ([e4a8dbd](https://github.com/rajohan/homelab/commit/e4a8dbd77a6003fd4fb70e1b0dd11e3936e768dd))

## [2.0.0-alpha.17](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.16...v2.0.0-alpha.17) (2026-12-23)


### Bug Fixes

* **ops:** prevent host file retries from interrupting a verified release ([#946](https://github.com/rajohan/homelab/issues/946)) ([9f4330a](https://github.com/rajohan/homelab/commit/9f4330acbdcd8cea2986bc5cfc160a5f7e02e520))

## [2.0.0-alpha.16](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.15...v2.0.0-alpha.16) (2026-12-23)


### Bug Fixes

* **ops:** flag overdue daily PBS verification after 32 hours ([#944](https://github.com/rajohan/homelab/issues/944)) ([f7fd6ba](https://github.com/rajohan/homelab/commit/f7fd6ba6b23ab07c24a7db83b94637e6f481a8dd))

## [2.0.0-alpha.15](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.14...v2.0.0-alpha.15) (2026-12-23)


### Bug Fixes

* **mira:** default daily reports to Bokmål and check weather and mail in the morning ([#941](https://github.com/rajohan/homelab/issues/941)) ([e457e9d](https://github.com/rajohan/homelab/commit/e457e9da1708bd9448dffbb8b39c046bafc20424))
* **ops:** confirm zero firing alerts with a fresh Watchdog ([#940](https://github.com/rajohan/homelab/issues/940)) ([9e0fcbd](https://github.com/rajohan/homelab/commit/9e0fcbdfa8c8ec0d4cb255c0513b3eeeb88d6fc5))

## [2.0.0-alpha.14](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.13...v2.0.0-alpha.14) (2026-12-23)


### Features

* **calendar:** choose a model, thinking level and fallback for each Mira reminder ([#934](https://github.com/rajohan/homelab/issues/934)) ([2832648](https://github.com/rajohan/homelab/commit/28326483b18c9a476dbda82b09a6d7efc1fb52fb))
* **mira:** add specialist schedules and shared starter flows ([#938](https://github.com/rajohan/homelab/issues/938)) ([81fa471](https://github.com/rajohan/homelab/commit/81fa4715635bc0e10c58e42ed9138e9aceeb03e3))
* **mira:** review the checked changes before scheduled publication ([#937](https://github.com/rajohan/homelab/issues/937)) ([d8bbca7](https://github.com/rajohan/homelab/commit/d8bbca787ba9d884c2942c7a390641928df11640))
* **mira:** run a selected specialist flow on any automation schedule ([#936](https://github.com/rajohan/homelab/issues/936)) ([09679cb](https://github.com/rajohan/homelab/commit/09679cb3442990b1e1caaa766b2a7c45cb90c58f))


### Bug Fixes

* **mira:** distinguish inherited, provider and fixed model choices ([#933](https://github.com/rajohan/homelab/issues/933)) ([92154a5](https://github.com/rajohan/homelab/commit/92154a5a4dda24a2eede1cdd625b887e1d2261b0))

## [2.0.0-alpha.13](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.12...v2.0.0-alpha.13) (2026-12-23)


### Features

* **knowledge:** prioritize changed sources and separate operator decisions ([#931](https://github.com/rajohan/homelab/issues/931)) ([0bead7a](https://github.com/rajohan/homelab/commit/0bead7a7861e3e991ae3a76d64af46fdfd8421d0))

## [2.0.0-alpha.12](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.11...v2.0.0-alpha.12) (2026-12-22)


### Features

* **knowledge:** connect release guides, decisions and memory in the dashboard ([#929](https://github.com/rajohan/homelab/issues/929)) ([38d0d29](https://github.com/rajohan/homelab/commit/38d0d29318a626f6aa699f3fa4fc51646bc2e8b9))

## [2.0.0-alpha.11](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.10...v2.0.0-alpha.11) (2026-12-22)


### Bug Fixes

* **settings:** wait for the previous SSH inventory when reopening access ([#925](https://github.com/rajohan/homelab/issues/925)) ([49e115e](https://github.com/rajohan/homelab/commit/49e115ed9f58fc304560665ea48581c0ae504644))
* **terminal:** restore approved SSH access during host bootstrap ([#927](https://github.com/rajohan/homelab/issues/927)) ([3f45c64](https://github.com/rajohan/homelab/commit/3f45c640fb110593e709798877084087334ef26d))
* **updates:** keep slow Supervisor checks from hiding local versions ([#924](https://github.com/rajohan/homelab/issues/924)) ([e3a1dfa](https://github.com/rajohan/homelab/commit/e3a1dfa714fa48f11ccd7eaa6ef58c547ebf9022))

## [2.0.0-alpha.10](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.9...v2.0.0-alpha.10) (2026-12-22)


### Bug Fixes

* **settings:** distinguish VS Code rows and align the extensions scrollbar ([#921](https://github.com/rajohan/homelab/issues/921)) ([cb70b7d](https://github.com/rajohan/homelab/commit/cb70b7d535f5d8a1838e9ffa2335bbfdb4ffe713))
* **terminal:** handle paired SSH access with a restricted host command ([#922](https://github.com/rajohan/homelab/issues/922)) ([b209ed9](https://github.com/rajohan/homelab/commit/b209ed90fa7044755e7e6ec5108d96c1513b1c96))

## [2.0.0-alpha.9](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.8...v2.0.0-alpha.9) (2026-12-22)


### Features

* **windows:** approve and revoke SSH access for a paired PC ([#919](https://github.com/rajohan/homelab/issues/919)) ([c0a1f4a](https://github.com/rajohan/homelab/commit/c0a1f4a05971b42c584dad26bc3717107ed8b520))
* **windows:** show verified download and installation progress ([#915](https://github.com/rajohan/homelab/issues/915)) ([645571a](https://github.com/rajohan/homelab/commit/645571a624032f15abf50712c8984888645613bd))
* **windows:** verify PC setup and enable the OpenSSH agent ([#918](https://github.com/rajohan/homelab/issues/918)) ([cdfee43](https://github.com/rajohan/homelab/commit/cdfee43f9389219fa7b27f6b9d9f860b01ad1acd))


### Bug Fixes

* **ops:** provision the private Windows receiver on Main ([#914](https://github.com/rajohan/homelab/issues/914)) ([4132a34](https://github.com/rajohan/homelab/commit/4132a345b45ed7626d68b90b93065f068d941561))
* **windows:** remember window size and center installer steps ([#917](https://github.com/rajohan/homelab/issues/917)) ([88ba953](https://github.com/rajohan/homelab/commit/88ba9532b3d339f8ff1e85cad5655600f8d011c6))

## [2.0.0-alpha.8](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.7...v2.0.0-alpha.8) (2026-12-22)


### Features

* **windows:** set up trusted SSH shortcuts and connect the NAS drive ([#912](https://github.com/rajohan/homelab/issues/912)) ([9b87955](https://github.com/rajohan/homelab/commit/9b87955833f9692d301e0ff95a4ebfd929f792d2))
* **windows:** sync a paired VS Code profile to code-server ([#911](https://github.com/rajohan/homelab/issues/911)) ([a69b050](https://github.com/rajohan/homelab/commit/a69b050824b98c5c745a57aca5b32ae1d054f703))


### Dependencies

* **deps:** update WebView2 Runtime to 159.0.4402.78 ([#909](https://github.com/rajohan/homelab/issues/909)) ([84606e7](https://github.com/rajohan/homelab/commit/84606e773c3b3056df1b1b53dac1d208a0f8986b))

## [2.0.0-alpha.7](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.6...v2.0.0-alpha.7) (2026-12-21)


### Bug Fixes

* **files:** pass PDF page numbers through the preview input stream ([#907](https://github.com/rajohan/homelab/issues/907)) ([e4b61a2](https://github.com/rajohan/homelab/commit/e4b61a2a61aa349825439206e967a4ee25cb3fab))

## [2.0.0-alpha.6](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.5...v2.0.0-alpha.6) (2026-12-21)


### Features

* **windows:** opt into verified pre-release updates per PC ([#903](https://github.com/rajohan/homelab/issues/903)) ([7f25581](https://github.com/rajohan/homelab/commit/7f255814d8a399cc2b1f4f84c4a9c37713e61cda))


### Bug Fixes

* **releases:** align the tools job action with the right edge ([#904](https://github.com/rajohan/homelab/issues/904)) ([4ce171a](https://github.com/rajohan/homelab/commit/4ce171adba98a4bcc4998c680d1a2388986f0af9))

## [2.0.0-alpha.5](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.4...v2.0.0-alpha.5) (2026-12-21)


### Features

* **agents:** include Writer in the starter team for documentation and copy ([#896](https://github.com/rajohan/homelab/issues/896)) ([19c7c79](https://github.com/rajohan/homelab/commit/19c7c79ea7a7d48d4c71af4ad3abd172c8c3f138))
* **files:** play audio and video in Chat, Mail and Files ([#899](https://github.com/rajohan/homelab/issues/899)) ([a95cc23](https://github.com/rajohan/homelab/commit/a95cc231059d4529f1cecd308f849bff21d63cf0))
* **files:** read Office and OpenDocument attachments across Chat, Mail and Files ([#898](https://github.com/rajohan/homelab/issues/898)) ([e6b07de](https://github.com/rajohan/homelab/commit/e6b07dead9e195919927832a8202bc9156c1380f))


### Bug Fixes

* **files:** bound long attachment lists inside messages ([#900](https://github.com/rajohan/homelab/issues/900)) ([1e32cbb](https://github.com/rajohan/homelab/commit/1e32cbb10207a8f221fd33627e1b95178219b68e))
* **files:** isolate slow uploads from attachment previews ([#901](https://github.com/rajohan/homelab/issues/901)) ([90aafe2](https://github.com/rajohan/homelab/commit/90aafe254b7adc5662f6e7d7661b8cd138ab66c7))
* **files:** navigate PDF pages in Mail and stored attachment previews ([#895](https://github.com/rajohan/homelab/issues/895)) ([b1bb833](https://github.com/rajohan/homelab/commit/b1bb83347bc0ea56f3f17b2dcfbac3e3dade0574))
* **mail:** let agents continue long messages as readable text ([#894](https://github.com/rajohan/homelab/issues/894)) ([3f960b4](https://github.com/rajohan/homelab/commit/3f960b40bc634e757011aaf23143f39a154372b3))
* **mail:** show complete messages and preserve safe formatting ([#893](https://github.com/rajohan/homelab/issues/893)) ([9cb158e](https://github.com/rajohan/homelab/commit/9cb158efba0a91d9c47b2de5d48dd10524875867))
* **settings:** close the agent picture picker before leaving the editor ([#897](https://github.com/rajohan/homelab/issues/897)) ([6cdc0e8](https://github.com/rajohan/homelab/commit/6cdc0e82c7fe6fc1b20494df0171851ffb712f02))
* **updates:** confirm the Alloy store offer after a slow reload ([#889](https://github.com/rajohan/homelab/issues/889)) ([0dfc44b](https://github.com/rajohan/homelab/commit/0dfc44ba2781bc1296690c56c9dd099dba06f126))


### Performance Improvements

* **jobs:** share minute restart checks by host ([#892](https://github.com/rajohan/homelab/issues/892)) ([a8a1755](https://github.com/rajohan/homelab/commit/a8a175561dce3d9385c5417af8791cc1fd4ce10c))
* **updates:** verify single targets and overlap host checks ([#890](https://github.com/rajohan/homelab/issues/890)) ([07e62b0](https://github.com/rajohan/homelab/commit/07e62b06557e9a73d5a6a7958e499ca8efc48937))

## [2.0.0-alpha.4](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.3...v2.0.0-alpha.4) (2026-12-21)


### Features

* **automations:** review scheduled code changes under Custom ([#884](https://github.com/rajohan/homelab/issues/884)) ([83aa1f3](https://github.com/rajohan/homelab/commit/83aa1f3c689766c4361d0c1252e20a125c5c03e7))
* **releases:** accept pinned preview archives for manual host upgrades ([#883](https://github.com/rajohan/homelab/issues/883)) ([318d215](https://github.com/rajohan/homelab/commit/318d2151d7f41a777e7b643109da3d375cfc4faf))
* **releases:** confirm host tools with a manual pre-release ([#886](https://github.com/rajohan/homelab/issues/886)) ([e5f2787](https://github.com/rajohan/homelab/commit/e5f2787a2f58a8a93cd5df1ed2cd72a505e3b639))


### Bug Fixes

* **automations:** show coding permission before resuming improvements ([#881](https://github.com/rajohan/homelab/issues/881)) ([98d6753](https://github.com/rajohan/homelab/commit/98d6753ce8471ab30a5c1af9981484d8bc28f4fe))
* **automations:** show the required Cloudflare code scope ([#885](https://github.com/rajohan/homelab/issues/885)) ([42eec29](https://github.com/rajohan/homelab/commit/42eec292f02a467d5f8df981fae7a6b541296ce5))
* **browser:** keep Squid diagnostics on inherited stderr ([#882](https://github.com/rajohan/homelab/issues/882)) ([0d2ef6a](https://github.com/rajohan/homelab/commit/0d2ef6ac095330996d580404318a220214fd7a7d))
* **mail:** keep nested HTML messages readable ([#887](https://github.com/rajohan/homelab/issues/887)) ([b9cc9f4](https://github.com/rajohan/homelab/commit/b9cc9f4621ca3efd59ae0e6c9702fd96b66720fe))
* **mail:** send UTC window boundaries accepted by AgentMail ([#877](https://github.com/rajohan/homelab/issues/877)) ([ecad41d](https://github.com/rajohan/homelab/commit/ecad41d9c9e0776e60a70b057a0e9dd5b8e92b1d))
* **maintenance:** report shared restart evidence in service checks ([#879](https://github.com/rajohan/homelab/issues/879)) ([9e9d8d0](https://github.com/rajohan/homelab/commit/9e9d8d0fccbc659c495369b8cf92503b83e649b0))
* **mira:** distinguish snapshot checks and report active controls ([#880](https://github.com/rajohan/homelab/issues/880)) ([9653ba7](https://github.com/rajohan/homelab/commit/9653ba7cefedbdc83655a003f646eb503d47f4d7))
* **releases:** verify completed journals against their original image packages ([#872](https://github.com/rajohan/homelab/issues/872)) ([867ca08](https://github.com/rajohan/homelab/commit/867ca08d060dc72d89659dba7b13614d57369f46))
* **ui:** show accepted checks immediately and stabilize activity panels ([#874](https://github.com/rajohan/homelab/issues/874)) ([319e31d](https://github.com/rajohan/homelab/commit/319e31d4a7e4bd651e3712ac6252aec19cef7c7b))
* **windows:** open computer settings directly from the tray ([#876](https://github.com/rajohan/homelab/issues/876)) ([2d9f378](https://github.com/rajohan/homelab/commit/2d9f37844fd9751e59d80bc00d90d36df72c605f))


### Dependencies

* **deps:** bump grafana/alloy in /deploy/home-assistant/alloy-app ([#878](https://github.com/rajohan/homelab/issues/878)) ([47a6aa6](https://github.com/rajohan/homelab/commit/47a6aa6eaad42339ff75bdb1faefd46623e2fb51))

## [2.0.0-alpha.3](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.2...v2.0.0-alpha.3) (2026-12-21)


### Features

* **chat:** switch the shared ChatGPT account through Mira ([#869](https://github.com/rajohan/homelab/issues/869)) ([d340cc2](https://github.com/rajohan/homelab/commit/d340cc2a558d7cb71a6607b2ee6d681d2820f035))
* **ops:** check Cloudflare ranges and review both Edge lists together ([#868](https://github.com/rajohan/homelab/issues/868)) ([dd688dd](https://github.com/rajohan/homelab/commit/dd688ddcdb103ddd6ecb8cabec13641c81550a06))


### Bug Fixes

* **incidents:** distinguish the expected Watchdog heartbeat from alerts ([#866](https://github.com/rajohan/homelab/issues/866)) ([dd71340](https://github.com/rajohan/homelab/commit/dd71340af65b75e787fa764babe605fdfa56f037))
* **mira:** guide both providers to verify delegated replies ([#865](https://github.com/rajohan/homelab/issues/865)) ([4e1f3e3](https://github.com/rajohan/homelab/commit/4e1f3e3fad1363de4a5aa69ac7151fdf7cac8f23))
* **notifications:** keep clear-read confirmation alive after the inbox closes ([#861](https://github.com/rajohan/homelab/issues/861)) ([287db86](https://github.com/rajohan/homelab/commit/287db869c430bbd83961ad91ea21d74f289e3db7))
* **ui:** fit menus between the page scrollbar gutters ([#870](https://github.com/rajohan/homelab/issues/870)) ([eb2ac22](https://github.com/rajohan/homelab/commit/eb2ac22947a852eea908535a958cca84e58f5549))
* **updates:** defer container updates while a provider can replace them ([#864](https://github.com/rajohan/homelab/issues/864)) ([318889c](https://github.com/rajohan/homelab/commit/318889ca1fa195a7dc29f25d98ce2baf3c1ed32b))
* **windows:** restore a visible outer window border ([#862](https://github.com/rajohan/homelab/issues/862)) ([33483bf](https://github.com/rajohan/homelab/commit/33483bfbda087411a57cd0c1509f34dca91897ae))

## [2.0.0-alpha.2](https://github.com/rajohan/homelab/compare/v2.0.0-alpha.1...v2.0.0-alpha.2) (2026-12-20)


### Bug Fixes

* **releases:** bound image metadata and recognize preview-only bumps ([#859](https://github.com/rajohan/homelab/issues/859)) ([79b84f0](https://github.com/rajohan/homelab/commit/79b84f0595636f524060f813be3d81a0192f13ed))

## [2.0.0-alpha.1](https://github.com/rajohan/homelab/compare/v1.18.1...v2.0.0-alpha.1) (2026-12-20)


### ⚠ BREAKING CHANGES

* **updates:** share Compose inputs and require built-in native recipes ([#695](https://github.com/rajohan/homelab/issues/695))
* **database:** retire unused run reviews and conversation model cache ([#649](https://github.com/rajohan/homelab/issues/649))
* **runtime:** coordinate host operations, delegated work and dashboard contracts ([#617](https://github.com/rajohan/homelab/issues/617))
* **database:** consolidate the dashboard baseline and drain expired history per table ([#613](https://github.com/rajohan/homelab/issues/613))

### Features

* **automations:** inspect schedules and their runs in one place ([#790](https://github.com/rajohan/homelab/issues/790)) ([80363a0](https://github.com/rajohan/homelab/commit/80363a0ba54fde5d4c63b73030cce0b010178745))
* **automations:** investigate eight operational events with read access ([#799](https://github.com/rajohan/homelab/issues/799)) ([c128baa](https://github.com/rajohan/homelab/commit/c128baac48a3a83977a2b7831e1fcfbc9126d79e))
* **automations:** preview scheduled runs and simulate trigger matches ([#798](https://github.com/rajohan/homelab/issues/798)) ([33acb81](https://github.com/rajohan/homelab/commit/33acb81e06f35b2c06fd5d486230ae3fea00f6dc))
* **backups:** bring tasks and retained snapshots into one workspace ([#778](https://github.com/rajohan/homelab/issues/778)) ([b7837b2](https://github.com/rajohan/homelab/commit/b7837b27677e28734cdadcf6da9462c9c12e5b34))
* **backups:** run confirmed PBS operations from the dashboard ([#779](https://github.com/rajohan/homelab/issues/779)) ([a8d4bcf](https://github.com/rajohan/homelab/commit/a8d4bcf16ada8570cae74b4fd00c618d8939f570))
* **backups:** separate recovery checks from snapshot verification ([#802](https://github.com/rajohan/homelab/issues/802)) ([1ca89ea](https://github.com/rajohan/homelab/commit/1ca89eaf9199623e5acf6cbb0ca62be497561187))
* **chat:** add slash commands and start a linked goal atomically ([#721](https://github.com/rajohan/homelab/issues/721)) ([3b6a124](https://github.com/rajohan/homelab/commit/3b6a124a23457450f9516aa11f4a7bf9bd78dd01))
* **chat:** guide specialists, inspect changes and manage progress ([#747](https://github.com/rajohan/homelab/issues/747)) ([3e95e63](https://github.com/rajohan/homelab/commit/3e95e633bd04c79d95454dbecd115ef3d35a82e0))
* **chat:** include the full specialist team in channel turns ([#811](https://github.com/rajohan/homelab/issues/811)) ([13cce1d](https://github.com/rajohan/homelab/commit/13cce1de92c3cb50cf7372be15aff62b61d01c0f))
* **chat:** title unnamed conversations and resume the last viewed chat ([#716](https://github.com/rajohan/homelab/issues/716)) ([75274f6](https://github.com/rajohan/homelab/commit/75274f65894f2881e9abcea2571385b8b4e7bb11))
* **dashboard:** align responsive views, operator decisions and specialist controls ([#618](https://github.com/rajohan/homelab/issues/618)) ([edd3d19](https://github.com/rajohan/homelab/commit/edd3d19f69ea719b13bca6a34b97eb32af41c219))
* **dashboard:** connect overview to inventory and keep live logs anchored ([#743](https://github.com/rajohan/homelab/issues/743)) ([d84e42d](https://github.com/rajohan/homelab/commit/d84e42ddb70b034583855d41b59667c6d35eb593))
* **dashboard:** inspect related records without leaving the workspace ([#757](https://github.com/rajohan/homelab/issues/757)) ([d7a3cbd](https://github.com/rajohan/homelab/commit/d7a3cbda12cb1d70d58010595d3965dac8a7bfc2))
* **dashboard:** save and restore private list views across devices ([#809](https://github.com/rajohan/homelab/issues/809)) ([55d33c3](https://github.com/rajohan/homelab/commit/55d33c3b29a511bdbdf72626c06172d6759f8e58))
* **dashboard:** search across services and ask Mira in context ([#795](https://github.com/rajohan/homelab/issues/795)) ([7b2a3a1](https://github.com/rajohan/homelab/commit/7b2a3a1cb2b4428d5e6dcb2b28b9378c8ed9e0a7))
* **dev:** preview component states at responsive sizes ([#736](https://github.com/rajohan/homelab/issues/736)) ([24d555d](https://github.com/rajohan/homelab/commit/24d555d54cfc686d9a250e069ef20983747d4c86))
* **editor:** edit Markdown links and preserve labels on paste ([#717](https://github.com/rajohan/homelab/issues/717)) ([1983c96](https://github.com/rajohan/homelab/commit/1983c9632942a1d33005f0f7f2bfd4d7b98df54d))
* **files:** open chat and email attachments in the shared side panel ([#769](https://github.com/rajohan/homelab/issues/769)) ([031e3a9](https://github.com/rajohan/homelab/commit/031e3a9b0c5d91550cfa9440c7817aa43595eda9))
* **files:** unify attachment previews, uploads and remote browser controls ([#745](https://github.com/rajohan/homelab/issues/745)) ([95f8a4a](https://github.com/rajohan/homelab/commit/95f8a4a0877a13674baca137b8071d7b1f6ce78b))
* **incidents:** explore incident history and rule health ([#780](https://github.com/rajohan/homelab/issues/780)) ([7e255fa](https://github.com/rajohan/homelab/commit/7e255fa0a771322159ea48e2057c8079c9c35050))
* **incidents:** inspect hourly activity and unify chart selection ([#844](https://github.com/rajohan/homelab/issues/844)) ([f18212c](https://github.com/rajohan/homelab/commit/f18212cf7b35e8574a4cb68a562c97a594fbd634))
* **infrastructure:** compare machines, storage, power and applications ([#784](https://github.com/rajohan/homelab/issues/784)) ([18ee109](https://github.com/rajohan/homelab/commit/18ee10993795bc1636ff941ec6b51d0bfc9b95eb))
* **infrastructure:** diagnose service checks and compare availability ([#785](https://github.com/rajohan/homelab/issues/785)) ([90ccd3a](https://github.com/rajohan/homelab/commit/90ccd3a6189b68a0ffa14e7ba010c5248a1236a5))
* **infrastructure:** estimate capacity from measured daily growth ([#808](https://github.com/rajohan/homelab/issues/808)) ([8dc4213](https://github.com/rajohan/homelab/commit/8dc42136ef286c4798058680f486bb5f6dd10aa7))
* **jobs:** follow queue pressure, schedules and run outcomes ([#782](https://github.com/rajohan/homelab/issues/782)) ([3fae302](https://github.com/rajohan/homelab/commit/3fae302af51fa294c72c028e64532dfd370c6247))
* **jobs:** unify run and code history with sortable update lists ([#744](https://github.com/rajohan/homelab/issues/744)) ([3dfe23a](https://github.com/rajohan/homelab/commit/3dfe23acf2a851020d75c51ddebe991e2f411b43))
* **mail:** acknowledge agent reads and scope inbox management ([#771](https://github.com/rajohan/homelab/issues/771)) ([d1d994a](https://github.com/rajohan/homelab/commit/d1d994a3cad64e0c97e0313e2a08a6d29a6a1840))
* **mail:** compose formatted messages and review attachments ([#767](https://github.com/rajohan/homelab/issues/767)) ([6c3b84a](https://github.com/rajohan/homelab/commit/6c3b84a1f600c3363cd717733ca9369714fd4b83))
* **mail:** organize individual messages and scroll the shared mailbox ([#763](https://github.com/rajohan/homelab/issues/763)) ([823a5a8](https://github.com/rajohan/homelab/commit/823a5a8fe3755800521233f6d7d41554859e2ca8))
* **mail:** preview attachments and render safe message content ([#766](https://github.com/rajohan/homelab/issues/766)) ([d41fa98](https://github.com/rajohan/homelab/commit/d41fa98ddb6fb2a66e2ab0834bc97dd11c752603))
* **mail:** search across folders and show unread messages in navigation ([#764](https://github.com/rajohan/homelab/issues/764)) ([61b16a7](https://github.com/rajohan/homelab/commit/61b16a75139a9c6385221ed0bb5baacfe113e60e))
* **mail:** share the native mailbox between Dashboard and authorized agents ([#759](https://github.com/rajohan/homelab/issues/759)) ([7b5f095](https://github.com/rajohan/homelab/commit/7b5f095858ada09571ec2c937bf316bc537913c7))
* **maintenance:** cover all Main dashboard services with confirmed restarts ([#856](https://github.com/rajohan/homelab/issues/856)) ([2d445e2](https://github.com/rajohan/homelab/commit/2d445e2d399acd99194aff41ebf5886f558629fd))
* **maintenance:** inspect dependencies and restart impact by resource ([#801](https://github.com/rajohan/homelab/issues/801)) ([2112562](https://github.com/rajohan/homelab/commit/211256257f7b2613df1087a1ded3190afd7822f4))
* **maintenance:** open scoped windows for disruptive work ([#832](https://github.com/rajohan/homelab/issues/832)) ([fe684c7](https://github.com/rajohan/homelab/commit/fe684c74d4375d8d54615d2ccf9d39f7018ee87d))
* **maintenance:** select services per host and multiple alert rules ([#813](https://github.com/rajohan/homelab/issues/813)) ([7c20150](https://github.com/rajohan/homelab/commit/7c20150f863b68bac0f61156d32b02660a9f13a8))
* **mira:** bind automatic investigations to read-only specialist flows ([#800](https://github.com/rajohan/homelab/issues/800)) ([6e6e907](https://github.com/rajohan/homelab/commit/6e6e90714ca3d3a68474505ef6ff86c8bc28be0a))
* **mira:** compare measured usage by model and specialist ([#805](https://github.com/rajohan/homelab/issues/805)) ([aa90343](https://github.com/rajohan/homelab/commit/aa90343078e08091b71f607d2fc087ff7669ad94))
* **mira:** configure specialist workflows and manage task progress ([#746](https://github.com/rajohan/homelab/issues/746)) ([a1b7dad](https://github.com/rajohan/homelab/commit/a1b7dade6fc4a280020ec76df6724c9593cfde0c))
* **mira:** enforce specialist flows and track work across chat and tasks ([#740](https://github.com/rajohan/homelab/issues/740)) ([c7918c4](https://github.com/rajohan/homelab/commit/c7918c4fc91b4e142043bb69f920c48215ce5374))
* **mira:** inspect effective permissions for assignments and active work ([#803](https://github.com/rajohan/homelab/issues/803)) ([cb45a95](https://github.com/rajohan/homelab/commit/cb45a95162fe2d08dcafdf12c03017b8481ec749))
* **mira:** review exact PBS requests in chat and follow the worker result ([#796](https://github.com/rajohan/homelab/issues/796)) ([c366b48](https://github.com/rajohan/homelab/commit/c366b48e1b8caa9e0587ab7c6f6b5db678cb5680))
* **notifications:** add independent local dashboard sounds ([#722](https://github.com/rajohan/homelab/issues/722)) ([8383edf](https://github.com/rajohan/homelab/commit/8383edffd400868f8c658931e6bf9a47c151a7d8))
* **ops:** carry Edge's route files as host files ([#846](https://github.com/rajohan/homelab/issues/846)) ([7b243b9](https://github.com/rajohan/homelab/commit/7b243b9c93debb83bc33a4182de3ce565f434344))
* **ops:** monitor database and backup size and verify certificate activation ([#615](https://github.com/rajohan/homelab/issues/615)) ([35796dd](https://github.com/rajohan/homelab/commit/35796dde55034e19200e1aa4a80a58af38abae5f))
* **ops:** plan scoped maintenance and recheck affected incidents ([#806](https://github.com/rajohan/homelab/issues/806)) ([ca741d8](https://github.com/rajohan/homelab/commit/ca741d8b6325924eabf0fe27b07f8b43ebb92630))
* **ops:** replace MediaFlow with StremThru as the stream proxy ([#845](https://github.com/rajohan/homelab/issues/845)) ([cb944a1](https://github.com/rajohan/homelab/commit/cb944a1e9c211a10b413b6b3a59e2aceacc6ec94))
* **overview:** compare physical hosts and inspect every meter in place ([#812](https://github.com/rajohan/homelab/issues/812)) ([5e63867](https://github.com/rajohan/homelab/commit/5e638673d75a7e707fc85382713a27ba4b03f1dd))
* **overview:** connect recent changes, incidents and recurring problems ([#797](https://github.com/rajohan/homelab/issues/797)) ([4934a92](https://github.com/rajohan/homelab/commit/4934a9200f7526fcef9f919127067e576e0513fe))
* **releases:** package numbered previews with Release Please ([#853](https://github.com/rajohan/homelab/issues/853)) ([72bec8a](https://github.com/rajohan/homelab/commit/72bec8a225c7ed9e82f54b51ec95a7a0e9cbca60))
* **releases:** verify and deploy exact pre-releases manually ([#854](https://github.com/rajohan/homelab/issues/854)) ([aec7a27](https://github.com/rajohan/homelab/commit/aec7a27c986f6eac14cc80df226b733885993507))
* **reports:** browse and follow up on saved reports ([#781](https://github.com/rajohan/homelab/issues/781)) ([064dd4d](https://github.com/rajohan/homelab/commit/064dd4d6820a6b6ec0748b2bdbc7d092f17a4524))
* **runtime:** coordinate host operations, delegated work and dashboard contracts ([#617](https://github.com/rajohan/homelab/issues/617)) ([4ba8365](https://github.com/rajohan/homelab/commit/4ba8365fb6ce576337f0a7e90658b4b4f46dbb53))
* **security:** refuse direct sources on Edge and log public access ([#847](https://github.com/rajohan/homelab/issues/847)) ([984aee3](https://github.com/rajohan/homelab/commit/984aee327a2f9a5f188c535ac8cadede62c373cf))
* **settings:** bring session access and security history into focus ([#791](https://github.com/rajohan/homelab/issues/791)) ([26418d8](https://github.com/rajohan/homelab/commit/26418d8c8d2e55be95154549b6b7c1d93e343e93))
* **settings:** check integration access from Connections ([#810](https://github.com/rajohan/homelab/issues/810)) ([81fc85a](https://github.com/rajohan/homelab/commit/81fc85a4f652afa0cba08ef19e652295fc305dc6))
* **settings:** connect specialist profiles with their work and review flows ([#792](https://github.com/rajohan/homelab/issues/792)) ([1ec76eb](https://github.com/rajohan/homelab/commit/1ec76ebf055e6e45073cab4499b964380b8d85b9))
* **settings:** manage connected devices, API access and sound previews ([#793](https://github.com/rajohan/homelab/issues/793)) ([73415fc](https://github.com/rajohan/homelab/commit/73415fcb023fa939e87dd7495c36ebf4b3f547c1))
* **ui:** share a black palette and align the Windows wizard ([#718](https://github.com/rajohan/homelab/issues/718)) ([8e50ad0](https://github.com/rajohan/homelab/commit/8e50ad0152c2b5b65ee7103698e97d45f9a15e25))
* **updates:** review packages, restarts and configuration by source ([#783](https://github.com/rajohan/homelab/issues/783)) ([0af3f55](https://github.com/rajohan/homelab/commit/0af3f5553f7c05c75b7c7e1e5965b4c637684ecc))


### Bug Fixes

* **auth:** surface delivery failures and simplify account recovery ([#625](https://github.com/rajohan/homelab/issues/625)) ([d64a660](https://github.com/rajohan/homelab/commit/d64a660861b74711ca59360ff134d738e81fba4b))
* **backend:** separate positioned lines in PDF attachment text ([#826](https://github.com/rajohan/homelab/issues/826)) ([ccc1cd0](https://github.com/rajohan/homelab/commit/ccc1cd000484ab8dae5352800d327b71af954022))
* **backups:** isolate recovery scrolling and align evidence across targets ([#804](https://github.com/rajohan/homelab/issues/804)) ([0ab34ba](https://github.com/rajohan/homelab/commit/0ab34ba5b93c54f9ffe5cffb650467e58fce639b))
* **browser:** detect broken proxy links before starting sessions ([#630](https://github.com/rajohan/homelab/issues/630)) ([0a996fe](https://github.com/rajohan/homelab/commit/0a996fe36e83d697748c6d8e23760b88ebccf441))
* **browser:** dismiss verification with the related download ([#653](https://github.com/rajohan/homelab/issues/653)) ([ffb384c](https://github.com/rajohan/homelab/commit/ffb384cd110e2764a7f674cc77880c6a0860c0be))
* **browser:** distinguish page messages and show full choices ([#711](https://github.com/rajohan/homelab/issues/711)) ([83f7ed2](https://github.com/rajohan/homelab/commit/83f7ed2f43ecf1e58a4f2ef0f9aa52d41ed26cce))
* **browser:** fit tabs to the pane and close background tabs in place ([#650](https://github.com/rajohan/homelab/issues/650)) ([446c970](https://github.com/rajohan/homelab/commit/446c970d40afe2352bb6d6fc7fc86158edcab518))
* **browser:** keep console controls visible in narrow panes ([#651](https://github.com/rajohan/homelab/issues/651)) ([46dfcb8](https://github.com/rajohan/homelab/commit/46dfcb8eb7789766a3891e0e4dbd5a035828cbf5))
* **browser:** keep labels inside annotated pictures and restore focus ([#654](https://github.com/rajohan/homelab/issues/654)) ([4ccfc65](https://github.com/rajohan/homelab/commit/4ccfc65a64538e8bf5b4345c94e2c57490274394))
* **browser:** preserve short swipes and simplify stream parsing ([#652](https://github.com/rajohan/homelab/issues/652)) ([1b8320a](https://github.com/rajohan/homelab/commit/1b8320a9be508d1df986f878a173d57aee43e3c9))
* **browser:** reject clipped text and validate manual paste before sending ([#642](https://github.com/rajohan/homelab/issues/642)) ([14cfa67](https://github.com/rajohan/homelab/commit/14cfa67024ad666893ee78f78ed15df0ca61a1ca))
* **calendar:** keep reminder labels inside the agenda scroll area ([#786](https://github.com/rajohan/homelab/issues/786)) ([bad863b](https://github.com/rajohan/homelab/commit/bad863bcb4a01382444b080e288932840330c5ae))
* **chat:** align file previews and distinguish requested results from saved files ([#819](https://github.com/rajohan/homelab/issues/819)) ([19d8226](https://github.com/rajohan/homelab/commit/19d8226acbaf4171ce4d847cf217d4bb5df45bbf))
* **chat:** align PC sharing eligibility and Windows release status ([#685](https://github.com/rajohan/homelab/issues/685)) ([d55b974](https://github.com/rajohan/homelab/commit/d55b9746bdb5d697698591eb97ed5b89857a1bc8))
* **chat:** align recipients and keep live status trustworthy ([#662](https://github.com/rajohan/homelab/issues/662)) ([068749a](https://github.com/rajohan/homelab/commit/068749a695894e808a82ecb6f4034c0605398904))
* **chat:** cancel pending voice previews and clear delivery notices ([#686](https://github.com/rajohan/homelab/issues/686)) ([012cf06](https://github.com/rajohan/homelab/commit/012cf065d5c9de7ae4567064ca9aac862391b121))
* **chat:** keep older job results current and activity in order ([#657](https://github.com/rajohan/homelab/issues/657)) ([2ea3ff0](https://github.com/rajohan/homelab/commit/2ea3ff0ffb347a8454e8d79d7536e8bb466cd4da))
* **chat:** prevent unintended answers and report memory restores ([#684](https://github.com/rajohan/homelab/issues/684)) ([b57d1c4](https://github.com/rajohan/homelab/commit/b57d1c4f880d5eb6cc2d05d3a0348f2e51c8f34d))
* **chat:** show one retry for computer access failures ([#820](https://github.com/rajohan/homelab/issues/820)) ([85b6c99](https://github.com/rajohan/homelab/commit/85b6c99b63c62ca7580f5b366ec360719e6e10bc))
* **dashboard:** align overview actions and replace peer inspectors ([#754](https://github.com/rajohan/homelab/issues/754)) ([6e10f05](https://github.com/rajohan/homelab/commit/6e10f05da594ad655b2c121b39bd5fa952e7dc40))
* **dashboard:** align the detail pane with the first content row ([#762](https://github.com/rajohan/homelab/issues/762)) ([d42464c](https://github.com/rajohan/homelab/commit/d42464cbc574d23cf8912d060e05918596d5fa6f))
* **dashboard:** expire stale application actions and streamline live views ([#691](https://github.com/rajohan/homelab/issues/691)) ([82c3c72](https://github.com/rajohan/homelab/commit/82c3c72010c5d1aa19ed04d040917de971b859bc))
* **dashboard:** expire storage and host readings during stalled refreshes ([#673](https://github.com/rajohan/homelab/issues/673)) ([10ee7c7](https://github.com/rajohan/homelab/commit/10ee7c76a5a6aee513ef54a3d0df041e9456c28e))
* **dashboard:** keep application confirmations tied to reviewed targets ([#670](https://github.com/rajohan/homelab/issues/670)) ([775f801](https://github.com/rajohan/homelab/commit/775f8014bacbb0a43d8aa09dc9c22f15e0640f67))
* **dashboard:** keep document scrolling and keyboard focus inside previews ([#638](https://github.com/rajohan/homelab/issues/638)) ([be2d987](https://github.com/rajohan/homelab/commit/be2d9877daedc3f788a235bcf167ba0b5f1bcbd1))
* **dashboard:** keep terminal and automation actions on the selected target ([#688](https://github.com/rajohan/homelab/issues/688)) ([f20517f](https://github.com/rajohan/homelab/commit/f20517f311d596d02e93b2176f541f70117c701e))
* **dashboard:** preserve saved times and labels when editing other fields ([#690](https://github.com/rajohan/homelab/issues/690)) ([92f8ed0](https://github.com/rajohan/homelab/commit/92f8ed055d13e9d4323fbc7411c90a78c7590a88))
* **dashboard:** reach list boundaries with the keyboard after resizing ([#621](https://github.com/rajohan/homelab/issues/621)) ([9a7f0ea](https://github.com/rajohan/homelab/commit/9a7f0eabbcf82182615ebe9b784734e9f5b8e618))
* **dashboard:** recover invalid links and contain charts during resize ([#701](https://github.com/rajohan/homelab/issues/701)) ([793606b](https://github.com/rajohan/homelab/commit/793606b928f640bd86d1be8ead72fb9215dd8bf8))
* **dashboard:** restore keyboard focus after closing linked dialogs ([#698](https://github.com/rajohan/homelab/issues/698)) ([bbfbd29](https://github.com/rajohan/homelab/commit/bbfbd2997e827c69829386b38067b725066b1959))
* **dashboard:** return focus to incidents, reports and chat controls ([#700](https://github.com/rajohan/homelab/issues/700)) ([506f2af](https://github.com/rajohan/homelab/commit/506f2af4dfbaf8b5e3c0a82dd8ee1127ed849978))
* **dashboard:** separate status badges from mobile detail actions ([#765](https://github.com/rajohan/homelab/issues/765)) ([8c9e9f4](https://github.com/rajohan/homelab/commit/8c9e9f42ca0bdabc312a7ae4981b3f998a63276d))
* **dashboard:** share Markdown code blocks and fit task and Git actions to narrow panels ([#755](https://github.com/rajohan/homelab/issues/755)) ([88c1517](https://github.com/rajohan/homelab/commit/88c1517fb8808731df628a2c156c80dd62d6359b))
* **dashboard:** show isolated readings and recover missing task details ([#689](https://github.com/rajohan/homelab/issues/689)) ([1f72927](https://github.com/rajohan/homelab/commit/1f72927aa9bdcd0d38c280d86a6d49846e2c55df))
* **dashboard:** show log refresh errors beside the filters ([#676](https://github.com/rajohan/homelab/issues/676)) ([ab4b465](https://github.com/rajohan/homelab/commit/ab4b46546975eb5a0ca67ae075229ab89d00d56b))
* **database:** finish schema transactions before closing the CLI ([#667](https://github.com/rajohan/homelab/issues/667)) ([c90d246](https://github.com/rajohan/homelab/commit/c90d246e14359c46f3816a1d30976d38661ccf05))
* **database:** give the indexed dashboard baseline a distinct revision ([#788](https://github.com/rajohan/homelab/issues/788)) ([a806ab1](https://github.com/rajohan/homelab/commit/a806ab1830095d5d1e41d43614cca356d087e30a))
* **docker:** name the public sign-in directory consistently ([#626](https://github.com/rajohan/homelab/issues/626)) ([2f32186](https://github.com/rajohan/homelab/commit/2f321865111e90c41cc41f39382aa573e2485a39))
* **editor:** avoid deprecated image anchor visibility ([#751](https://github.com/rajohan/homelab/issues/751)) ([392cb60](https://github.com/rajohan/homelab/commit/392cb6008720444d6ea5971d6d0a082e639299d4))
* **editor:** keep image hosts readable before loading ([#681](https://github.com/rajohan/homelab/issues/681)) ([87c04f9](https://github.com/rajohan/homelab/commit/87c04f91f51cd23dc040418e08518f21ecc30b64))
* **editor:** link typed addresses before saving or sending ([#719](https://github.com/rajohan/homelab/issues/719)) ([11657e9](https://github.com/rajohan/homelab/commit/11657e9d18e71449e63ccadf2b46c6dcf89168d2))
* **files:** bound viewer width and keep keyboard navigation inside wide diffs ([#639](https://github.com/rajohan/homelab/issues/639)) ([bdfc60b](https://github.com/rajohan/homelab/commit/bdfc60b17aa1d5ade6da37f3e47a1fcffe162f2a))
* **files:** fill the side panel and stack filters on phones ([#770](https://github.com/rajohan/homelab/issues/770)) ([093c848](https://github.com/rajohan/homelab/commit/093c848031e3e64e38e20002dd86f69bf15704d7))
* **host:** drop the unused Docker prerequisite from DB recovery ([#729](https://github.com/rajohan/homelab/issues/729)) ([e55faf7](https://github.com/rajohan/homelab/commit/e55faf76972aecabc55025390dac78d82e1a047e))
* **host:** keep PVE connected to Sentinel until guests stop ([#732](https://github.com/rajohan/homelab/issues/732)) ([dc76c65](https://github.com/rajohan/homelab/commit/dc76c65ff656ab258b7e69f2f82d5e0bd9409fb6))
* **host:** retain code images against the configured guest version ([#725](https://github.com/rajohan/homelab/issues/725)) ([d906e7c](https://github.com/rajohan/homelab/commit/d906e7cf729b921a8b74a417e64e7756afa50430))
* **host:** retry Sentinel UPS startup while IPv6 becomes available ([#734](https://github.com/rajohan/homelab/issues/734)) ([492d52b](https://github.com/rajohan/homelab/commit/492d52b292efde67cdfe507a7229b0167f6d5200))
* **host:** verify DNS update receipts and rotate extension attempts ([#623](https://github.com/rajohan/homelab/issues/623)) ([445bed6](https://github.com/rajohan/homelab/commit/445bed6fb721c686ea15099a60c974203cbc18ad))
* **host:** wait for the active LAN before daily APT jobs ([#726](https://github.com/rajohan/homelab/issues/726)) ([21e798f](https://github.com/rajohan/homelab/commit/21e798f463323c000b4e9441cf5b3a3e89c519e3))
* **mail:** keep sent threads private to the operator and fit narrow inboxes ([#761](https://github.com/rajohan/homelab/issues/761)) ([f4532e1](https://github.com/rajohan/homelab/commit/f4532e1ac8bfbeeef24f5f89f3efb15fc4620e2e))
* **mail:** request shared verification on opening the inbox ([#831](https://github.com/rajohan/homelab/issues/831)) ([7273200](https://github.com/rajohan/homelab/commit/72732007d9563c8a25ed14631505eec27ef273b2))
* **maintenance:** refresh unavailable services independently of the host report ([#857](https://github.com/rajohan/homelab/issues/857)) ([a6b9b10](https://github.com/rajohan/homelab/commit/a6b9b10e0bc24b5bd2ae222e4c6186634c2d912a))
* **maintenance:** show manual reboots and service restarts without pending updates ([#855](https://github.com/rajohan/homelab/issues/855)) ([2a66254](https://github.com/rajohan/homelab/commit/2a662549e0c7ccee6932473d56ce1d347cf64da3))
* **mira:** bound workspace edits and require pinned Rust checks ([#633](https://github.com/rajohan/homelab/issues/633)) ([f845942](https://github.com/rajohan/homelab/commit/f8459425b200e21911fc85894009bacee9f0b556))
* **mira:** isolate saved source task edits from chat workspaces ([#632](https://github.com/rajohan/homelab/issues/632)) ([fa38df5](https://github.com/rajohan/homelab/commit/fa38df5716edc2ee591a0a8503b1e6265542cd54))
* **mira:** keep automation times stable when editing other fields ([#660](https://github.com/rajohan/homelab/issues/660)) ([dda71fe](https://github.com/rajohan/homelab/commit/dda71fe87f678b9b42b26526e8d39abebbe48fe2))
* **mira:** keep unavailable model and thinking choices visible ([#661](https://github.com/rajohan/homelab/issues/661)) ([4c84eba](https://github.com/rajohan/homelab/commit/4c84ebaae0c2b6eb60c1219d292c5070cfb9b50f))
* **mira:** preserve open assignments and show pending stops ([#658](https://github.com/rajohan/homelab/issues/658)) ([977e1d4](https://github.com/rajohan/homelab/commit/977e1d4594cedb138433f8ad09cdd03f4a15f0f6))
* **mira:** prevent stale specialist drafts from restoring old permissions ([#655](https://github.com/rajohan/homelab/issues/655)) ([cc90536](https://github.com/rajohan/homelab/commit/cc9053609e840eb6929084decb8becf6eb1e6bfe))
* **mira:** require review after a draft changes ([#683](https://github.com/rajohan/homelab/issues/683)) ([1e78c75](https://github.com/rajohan/homelab/commit/1e78c7553b7f98597d7b6dcaf5d3aa4d1eb243aa))
* **mira:** respect paused skills across discovery and reads ([#637](https://github.com/rajohan/homelab/issues/637)) ([1ede067](https://github.com/rajohan/homelab/commit/1ede067f63f7715ccc19f7efb3bb2e13207f9585))
* **mira:** restore and move an archived conversation atomically ([#677](https://github.com/rajohan/homelab/issues/677)) ([a6fa93b](https://github.com/rajohan/homelab/commit/a6fa93bce25e5fde3386d7ab878f60fbf0d634d4))
* **mira:** resume pending task checks after specialist replies ([#707](https://github.com/rajohan/homelab/issues/707)) ([88e7f6d](https://github.com/rajohan/homelab/commit/88e7f6d780d5fc47296187e7f65ef248b3b8ac73))
* **mira:** use the verified custom domain for GitHub commits ([#758](https://github.com/rajohan/homelab/issues/758)) ([d715424](https://github.com/rajohan/homelab/commit/d7154247c73ff69a8d00f4c7fcdf66ada6955ecb))
* **ops:** alert on final worker failures after retries ([#714](https://github.com/rajohan/homelab/issues/714)) ([7437d8c](https://github.com/rajohan/homelab/commit/7437d8c582ef1953c04bd8d1a2a4ea87ded20f99))
* **ops:** bind deployment policy edits to the reviewed configuration ([#656](https://github.com/rajohan/homelab/issues/656)) ([8fc5ffa](https://github.com/rajohan/homelab/commit/8fc5ffaa5487832427f844feeed31871ea4d7068))
* **ops:** detect missing health and resource measurements ([#648](https://github.com/rajohan/homelab/issues/648)) ([bef1627](https://github.com/rajohan/homelab/commit/bef1627c60c2da0976c61971094782ce54888723))
* **ops:** distinguish local AdGuard changes from peer failures ([#703](https://github.com/rajohan/homelab/issues/703)) ([dbeeca1](https://github.com/rajohan/homelab/commit/dbeeca1101c3492746f20c94fd181b9ee2e998e5))
* **ops:** distinguish unfinished host changes from matching files ([#672](https://github.com/rajohan/homelab/issues/672)) ([dae2bcf](https://github.com/rajohan/homelab/commit/dae2bcf1687dc9c8cabf73304528c609139d5c06))
* **ops:** fence worker leases after waits and retire expired restart results ([#737](https://github.com/rajohan/homelab/issues/737)) ([fe842ed](https://github.com/rajohan/homelab/commit/fe842ed347ee9bf2e635d5c2480ed9bdf4432ba1))
* **ops:** include service requirements and reload tools in recovery plans ([#705](https://github.com/rajohan/homelab/issues/705)) ([edb564b](https://github.com/rajohan/homelab/commit/edb564b484e8d7d960d37d14b6abc1753d9fa5a2))
* **ops:** keep Nextcloud backups and updates apart ([#708](https://github.com/rajohan/homelab/issues/708)) ([da726fd](https://github.com/rajohan/homelab/commit/da726fd737947d0868c77724264593222397052c))
* **ops:** keep slow progress writes from interrupting host requests ([#706](https://github.com/rajohan/homelab/issues/706)) ([2b56f1d](https://github.com/rajohan/homelab/commit/2b56f1d8bc92a5cafabe1e2f73be1a401b997910))
* **ops:** report deployment limits and verified recovery accurately ([#620](https://github.com/rajohan/homelab/issues/620)) ([39e839a](https://github.com/rajohan/homelab/commit/39e839a78b1b5eed02bfcf5ef294d35089ac3132))
* **ops:** require restart evidence and list recovery inputs ([#739](https://github.com/rajohan/homelab/issues/739)) ([bf8b369](https://github.com/rajohan/homelab/commit/bf8b3697e725cfe0a20966bd7107e6526ac358b4))
* **ops:** separate queued cancellation from earlier retry failures ([#666](https://github.com/rajohan/homelab/issues/666)) ([4707d56](https://github.com/rajohan/homelab/commit/4707d5654c102ad4259984b1c6cc834b095cbd64))
* **ops:** separate retry timing from completed attempts in worker activity ([#674](https://github.com/rajohan/homelab/issues/674)) ([2544e92](https://github.com/rajohan/homelab/commit/2544e92ec694abae0ffe1fe5cbe63a43d5ed8782))
* **ops:** show the current queue reason and log committed worker outcomes ([#645](https://github.com/rajohan/homelab/issues/645)) ([9d07aa2](https://github.com/rajohan/homelab/commit/9d07aa24d716c311d9510751fb7a09265bf0b9ed))
* **ops:** show the restart scope and block stale confirmations ([#675](https://github.com/rajohan/homelab/issues/675)) ([c41f715](https://github.com/rajohan/homelab/commit/c41f71531c83a22363c8540cfc13d75691583ed6))
* **ops:** surface disk command timeouts and SATA recovery logs ([#728](https://github.com/rajohan/homelab/issues/728)) ([afd2e51](https://github.com/rajohan/homelab/commit/afd2e511a7d49b1b2c890abb4c9f44ae646244f7))
* **ops:** verify release backups and preserve database grants ([#629](https://github.com/rajohan/homelab/issues/629)) ([3a09f37](https://github.com/rajohan/homelab/commit/3a09f372cf2d8b979cdb9bdc37019a9fbfde3533))
* **overview:** combine outage notices and retry affected activity ([#697](https://github.com/rajohan/homelab/issues/697)) ([80d0459](https://github.com/rajohan/homelab/commit/80d045918875e4239cd39109c18581ff4fbad4f4))
* **reports:** bind deletion to the reviewed report and reuse unchanged excerpts ([#687](https://github.com/rajohan/homelab/issues/687)) ([68ef6df](https://github.com/rajohan/homelab/commit/68ef6df3b90b630429cdbfec1b6df16ab239a092))
* **settings:** clarify session selection and stop unavailable account actions ([#693](https://github.com/rajohan/homelab/issues/693)) ([d63d35d](https://github.com/rajohan/homelab/commit/d63d35db3c6214c12fbceefa3c16e7759e2baddc))
* **settings:** disable individual sound switches while muted ([#756](https://github.com/rajohan/homelab/issues/756)) ([c18170e](https://github.com/rajohan/homelab/commit/c18170e27b95f34ed5079f3dc9af23026706ba12))
* **settings:** frame account errors and group expanded permissions ([#858](https://github.com/rajohan/homelab/issues/858)) ([96b55cd](https://github.com/rajohan/homelab/commit/96b55cd37b5f2816e1cbfcd20a20abaf02899cd9))
* **settings:** identify automation accounts and tokens before changes ([#671](https://github.com/rajohan/homelab/issues/671)) ([0ffa7dc](https://github.com/rajohan/homelab/commit/0ffa7dc03c4538bcbd6a2737d09b2474cef6a2e7))
* **settings:** match automation permissions to operator controls ([#678](https://github.com/rajohan/homelab/issues/678)) ([f2bff73](https://github.com/rajohan/homelab/commit/f2bff73010e456aa227d0fdec3e2bee07791535b))
* **tasks:** identify progress authors independently of image permissions ([#680](https://github.com/rajohan/homelab/issues/680)) ([2dfc70f](https://github.com/rajohan/homelab/commit/2dfc70f9eae752dc4312333492258c57f2160dfd))
* **tasks:** keep list order and start the reviewed version ([#679](https://github.com/rajohan/homelab/issues/679)) ([c6243fe](https://github.com/rajohan/homelab/commit/c6243fee19cb17f511ab5bc2b2a50a3fc69a4454))
* **tasks:** record declined and expired restart requests ([#682](https://github.com/rajohan/homelab/issues/682)) ([862a4e3](https://github.com/rajohan/homelab/commit/862a4e3ab638e8feaa48861a1ba31de62c94cde6))
* **ui:** align automation details and simplify saved views and dialogs ([#837](https://github.com/rajohan/homelab/issues/837)) ([32f7040](https://github.com/rajohan/homelab/commit/32f7040301753fa84a6372dd78d67ef3e864205b))
* **ui:** align inspector controls and prevent sort buttons overlapping ([#776](https://github.com/rajohan/homelab/issues/776)) ([8ac6b80](https://github.com/rajohan/homelab/commit/8ac6b807e20c0de69650ec83facd8042665bc119))
* **ui:** align job icons with the first line of each title ([#777](https://github.com/rajohan/homelab/issues/777)) ([8455142](https://github.com/rajohan/homelab/commit/8455142d2c0edbb55d5593c4908b37a2aef824da))
* **ui:** align list filters, sorting and adjacent actions ([#816](https://github.com/rajohan/homelab/issues/816)) ([11fa9a3](https://github.com/rajohan/homelab/commit/11fa9a301a242bbfe77d782b0f8b6c9edfff5fdb))
* **ui:** align mail panels, saved views and report confirmations ([#833](https://github.com/rajohan/homelab/issues/833)) ([71cc338](https://github.com/rajohan/homelab/commit/71cc338863338c81cff2bb5120acad87e070ace4))
* **ui:** align native and managed application readings ([#720](https://github.com/rajohan/homelab/issues/720)) ([7ff7cdd](https://github.com/rajohan/homelab/commit/7ff7cddeb1aaf78560c31f4584d42d1121c59ea3))
* **ui:** align resource and job histories and simplify operations ([#842](https://github.com/rajohan/homelab/issues/842)) ([a0bb7ba](https://github.com/rajohan/homelab/commit/a0bb7bacf7d85373499f108acac36f0ad7c9db1c))
* **ui:** align search, calendar and report actions in narrow views ([#829](https://github.com/rajohan/homelab/issues/829)) ([f797219](https://github.com/rajohan/homelab/commit/f797219a9493f3e1b03460cb687626119f3ce90b))
* **ui:** align service names and keep missing measurements readable ([#821](https://github.com/rajohan/homelab/issues/821)) ([9794204](https://github.com/rajohan/homelab/commit/979420431294d9dd2aacf26df614ddf081409e30))
* **ui:** align skill titles and icons with report links ([#774](https://github.com/rajohan/homelab/issues/774)) ([ada5846](https://github.com/rajohan/homelab/commit/ada5846f631990f9d5ed250ef3299db26a31288b))
* **ui:** fit Windows dialogs and keep confirmation feedback in view ([#641](https://github.com/rajohan/homelab/issues/641)) ([79fe45b](https://github.com/rajohan/homelab/commit/79fe45bb1a26b02aaf7dbe1964f04170abe98127))
* **ui:** give narrow inspector titles and actions room to align ([#818](https://github.com/rajohan/homelab/issues/818)) ([6bf30f0](https://github.com/rajohan/homelab/commit/6bf30f00e8b2cd5ea0ffbb8895a97e1e8c690929))
* **ui:** keep activity lists in view when opening details ([#775](https://github.com/rajohan/homelab/issues/775)) ([b37fd26](https://github.com/rajohan/homelab/commit/b37fd26df96d9fa4879b3fdd42de12e01a3a5e95))
* **ui:** keep backup readings and long detail labels in reach ([#824](https://github.com/rajohan/homelab/issues/824)) ([3b86c1e](https://github.com/rajohan/homelab/commit/3b86c1e365ec7437625d64371bef3e3789bbcdfe))
* **ui:** keep chat history separate and fit file actions to available space ([#830](https://github.com/rajohan/homelab/issues/830)) ([f375888](https://github.com/rajohan/homelab/commit/f3758882f5f5316fcec6e2f7e2e442c10a67f077))
* **ui:** keep confirmation details and focused errors visible ([#704](https://github.com/rajohan/homelab/issues/704)) ([5d44e40](https://github.com/rajohan/homelab/commit/5d44e40dc9ffddddfebd27cf96e592269ef9a6dd))
* **ui:** keep confirmation labels readable in compact panels ([#787](https://github.com/rajohan/homelab/issues/787)) ([f95445b](https://github.com/rajohan/homelab/commit/f95445b46642a027283a19fa383c070e82495f2e))
* **ui:** keep context actions in place and align record labels ([#827](https://github.com/rajohan/homelab/issues/827)) ([da4f153](https://github.com/rajohan/homelab/commit/da4f15318219981eb13450d3995183fc6b75dbdc))
* **ui:** keep focus when switching verification methods ([#753](https://github.com/rajohan/homelab/issues/753)) ([5d589d1](https://github.com/rajohan/homelab/commit/5d589d1194319bfcc0dd95484f29cfaf5b94da9b))
* **ui:** keep header feeds stable when the viewport changes ([#735](https://github.com/rajohan/homelab/issues/735)) ([1260102](https://github.com/rajohan/homelab/commit/126010248eacb2738f2041ee58eb408077177208))
* **ui:** keep menu choices neutral when opened with a pointer ([#768](https://github.com/rajohan/homelab/issues/768)) ([2fd8e4c](https://github.com/rajohan/homelab/commit/2fd8e4c7d1b4b93f9579d2bf3ee9f6e0aba00641))
* **ui:** keep menu search and mobile headings in view ([#815](https://github.com/rajohan/homelab/issues/815)) ([ae80ebb](https://github.com/rajohan/homelab/commit/ae80ebb63a2e27b7fab73ee12e9fa9f829d41665))
* **ui:** keep paired task badges together on narrow screens ([#839](https://github.com/rajohan/homelab/issues/839)) ([9954abc](https://github.com/rajohan/homelab/commit/9954abc216f33fa54bd9570be42cd44eec7817ff))
* **ui:** keep required dialogs open and restore editing after cancellation ([#817](https://github.com/rajohan/homelab/issues/817)) ([5acd419](https://github.com/rajohan/homelab/commit/5acd41981ac2b8273c3038fc6a6934252f52b164))
* **ui:** keep status badges beside compact detail titles ([#838](https://github.com/rajohan/homelab/issues/838)) ([4e31e23](https://github.com/rajohan/homelab/commit/4e31e23d7feb725f1fc6169af0633eac2c1a2cf5))
* **ui:** keep statuses and secondary actions with the right record ([#823](https://github.com/rajohan/homelab/issues/823)) ([69d258b](https://github.com/rajohan/homelab/commit/69d258b04beadab6d4a38df23654df466cc4f7f6))
* **ui:** keep the dashboard footer aligned across pages ([#822](https://github.com/rajohan/homelab/issues/822)) ([9f0a746](https://github.com/rajohan/homelab/commit/9f0a74646ec9729929f450ce70364b98ffde1cfc))
* **ui:** keep undo and editor controls accessible with keyboard and pointer ([#692](https://github.com/rajohan/homelab/issues/692)) ([5d2545f](https://github.com/rajohan/homelab/commit/5d2545f346b510f9cf6f3aca3cebefca715614d6))
* **ui:** keep window frames black and use a transparent setup mark ([#723](https://github.com/rajohan/homelab/issues/723)) ([c5c2a80](https://github.com/rajohan/homelab/commit/c5c2a804c79444ea0557b8f663acaf24673dc0c7))
* **ui:** open Recovery in the inspector and align panel titles and terminal tabs ([#852](https://github.com/rajohan/homelab/issues/852)) ([89f37b1](https://github.com/rajohan/homelab/commit/89f37b192bfad52e0be0ffb49e46b1c5811a82ba))
* **ui:** restore previous filters and show the active sort order ([#840](https://github.com/rajohan/homelab/issues/840)) ([8011dd6](https://github.com/rajohan/homelab/commit/8011dd68ef1de9a83df7ccf9a54afd1fa8c32e63))
* **ui:** restore timeline date lines and fit interruption times on phones ([#843](https://github.com/rajohan/homelab/issues/843)) ([98c937f](https://github.com/rajohan/homelab/commit/98c937fd383f3dfa834ce264cdb8fccb4e6c4782))
* **ui:** return to the opening control and keep narrow actions together ([#825](https://github.com/rajohan/homelab/issues/825)) ([5fab703](https://github.com/rajohan/homelab/commit/5fab703dc428ad32f23bce0af46b19aced7e44b0))
* **ui:** separate inherited model settings from explicit choices ([#841](https://github.com/rajohan/homelab/issues/841)) ([a4c5180](https://github.com/rajohan/homelab/commit/a4c518072ca5f68d56801d09244ff770519f9d52))
* **ui:** share the side panel for editors and center confirmations ([#834](https://github.com/rajohan/homelab/issues/834)) ([f5066e4](https://github.com/rajohan/homelab/commit/f5066e4c891e77a4abebd5bb1eda5e0e1196826a))
* **updates:** recheck verified Samba refusals and explain automatic decisions ([#851](https://github.com/rajohan/homelab/issues/851)) ([d1b4ef2](https://github.com/rajohan/homelab/commit/d1b4ef2656295188d887d2e3bcd219656b7fbf34))
* **windows:** align computer consent deadlines and access receipts ([#634](https://github.com/rajohan/homelab/issues/634)) ([ff9133b](https://github.com/rajohan/homelab/commit/ff9133bc8bece906d1cc1634d30f6530227f7ee7))
* **windows:** clarify tray actions and retain Settings focus ([#710](https://github.com/rajohan/homelab/issues/710)) ([077e645](https://github.com/rajohan/homelab/commit/077e6456d52bf0af0c923ca105e97447c94e9cbc))
* **windows:** keep simultaneous consent checks and pipe replies ordered ([#635](https://github.com/rajohan/homelab/issues/635)) ([671f38e](https://github.com/rajohan/homelab/commit/671f38e1c26016483eecb7f6950b44dfc69dfc21))
* **windows:** report startup failures and reply once to state requests ([#640](https://github.com/rajohan/homelab/issues/640)) ([5f43de0](https://github.com/rajohan/homelab/commit/5f43de0e56e0c8637fc5778412686f457fa44617))


### Performance Improvements

* **auth:** use indexed time ordering for security activity ([#627](https://github.com/rajohan/homelab/issues/627)) ([c4c4d35](https://github.com/rajohan/homelab/commit/c4c4d3526c1f33b52b2db48dc01e76b15438a514))
* **build:** defer dashboard pages and enforce browser size budgets ([#748](https://github.com/rajohan/homelab/issues/748)) ([188d47b](https://github.com/rajohan/homelab/commit/188d47be13df97bcfb650fa804c906cc5bf09138))
* **build:** shrink dashboard scripts and share paged declarations ([#709](https://github.com/rajohan/homelab/issues/709)) ([d158490](https://github.com/rajohan/homelab/commit/d158490125a21d6532964e5ae7c7587fdbfb066e))
* **ci:** avoid unrelated Rust and Windows builds for web views ([#699](https://github.com/rajohan/homelab/issues/699)) ([b41746f](https://github.com/rajohan/homelab/commit/b41746ffb01ed6664c0011bf630f71475fd93d26))
* **ci:** verify stacked merge bases before selecting native jobs ([#750](https://github.com/rajohan/homelab/issues/750)) ([b7df685](https://github.com/rajohan/homelab/commit/b7df6852bae02cd03148a2b34e3f62e52cdd7314))


### Dependencies

* **deps:** refresh locked Rust and Bun dependencies for the dashboard and workers ([#616](https://github.com/rajohan/homelab/issues/616)) ([92f2307](https://github.com/rajohan/homelab/commit/92f23076e22e2d62ada5a50107e596d56567103b))
* **deps:** refresh Rust dependencies and keep skill resource digests ([#850](https://github.com/rajohan/homelab/issues/850)) ([b753654](https://github.com/rajohan/homelab/commit/b7536549bb7c27ba77e025a8afd2790e1b657eaf))
* **deps:** refresh Rust packages, calendar, Codex and lint tooling ([#730](https://github.com/rajohan/homelab/issues/730)) ([7bd3c1b](https://github.com/rajohan/homelab/commit/7bd3c1b44d729e790e027ed5b4a83663ee04047c))
* **deps:** use Bun 1.5 for lint and update frontend and WebView2 packages ([#849](https://github.com/rajohan/homelab/issues/849)) ([88e83a6](https://github.com/rajohan/homelab/commit/88e83a671a3bbf7cb86d66666078b61d42e328d5))


### Code Refactoring

* **database:** consolidate the dashboard baseline and drain expired history per table ([#613](https://github.com/rajohan/homelab/issues/613)) ([02a92e4](https://github.com/rajohan/homelab/commit/02a92e474101030a6f237096f36e31d77a433f90))
* **database:** retire unused run reviews and conversation model cache ([#649](https://github.com/rajohan/homelab/issues/649)) ([19d4a9d](https://github.com/rajohan/homelab/commit/19d4a9d4691dfeb920cef3e324c2e3990fc9e844))
* **updates:** share Compose inputs and require built-in native recipes ([#695](https://github.com/rajohan/homelab/issues/695)) ([77850f0](https://github.com/rajohan/homelab/commit/77850f02b45f82445d47acefd5127f53d8fea088))

## [1.18.1](https://github.com/rajohan/homelab/compare/v1.18.0...v1.18.1) (2026-12-12)


### Bug Fixes

* **mira:** keep saved workspace edits from blocking new workspaces ([#609](https://github.com/rajohan/homelab/issues/609)) ([cb672c7](https://github.com/rajohan/homelab/commit/cb672c74f9f47974768cabf5f240776fee643857))


### Dependencies

* **deps:** update Intent and Bun Canary for lint ([#611](https://github.com/rajohan/homelab/issues/611)) ([4cafc41](https://github.com/rajohan/homelab/commit/4cafc41f2afcd6c59fbdabf14996367643670690))

## [1.18.0](https://github.com/rajohan/homelab/compare/v1.17.0...v1.18.0) (2026-12-12)


### Features

* **ops:** let a release carry the host Compose file ([#608](https://github.com/rajohan/homelab/issues/608)) ([01dd28c](https://github.com/rajohan/homelab/commit/01dd28c319a85771a897858e618dc280732b3e27))


### Bug Fixes

* **browser:** operator sessions, file fields on Windows and the browser menu ([#605](https://github.com/rajohan/homelab/issues/605)) ([a416c5a](https://github.com/rajohan/homelab/commit/a416c5aaec66a3de98a609a2cae07f8e1bd6dd0e))

## [1.17.0](https://github.com/rajohan/homelab/compare/v1.16.2...v1.17.0) (2026-12-12)


### Features

* **browser:** bring diagnostics, image address and Mira's pointer to Windows sessions ([#598](https://github.com/rajohan/homelab/issues/598)) ([6343b48](https://github.com/rajohan/homelab/commit/6343b4807220b7bd377a6edb26e683f25d82e51e))
* **browser:** let Mira work in her own tab of the server browser ([#601](https://github.com/rajohan/homelab/issues/601)) ([f82c943](https://github.com/rajohan/homelab/commit/f82c943894df9ecd618ae342b1145bd9f5c6821b))
* **browser:** one page logic and shared use for both browser hosts ([#602](https://github.com/rajohan/homelab/issues/602)) ([faaf7f8](https://github.com/rajohan/homelab/commit/faaf7f8748a9a32560718da06aa198aa3e4bb15d))
* **browser:** run three server browsers at once and keep a working one awake ([#600](https://github.com/rajohan/homelab/issues/600)) ([279e85c](https://github.com/rajohan/homelab/commit/279e85c80b4fc3a99bbb9b54a20f847e5858cab1))
* **browser:** show the page's console in a panel for both browsers ([#603](https://github.com/rajohan/homelab/issues/603)) ([b516093](https://github.com/rajohan/homelab/commit/b51609372e83fbf74eaa56393ab695f2c613deeb))
* **browser:** stream the server browser as Chromium screencast ([#597](https://github.com/rajohan/homelab/issues/597)) ([8933c58](https://github.com/rajohan/homelab/commit/8933c5867b097e615387aa020c23c5769f5d589b))


### Bug Fixes

* **host:** clear the retry service's failed state when an apply finishes ([#596](https://github.com/rajohan/homelab/issues/596)) ([27f84ed](https://github.com/rajohan/homelab/commit/27f84ed9f056b64cb9a8133abb3c1d025c35539d))


### Dependencies

* **deps:** bump the application-minor-and-patch group with 3 updates ([#594](https://github.com/rajohan/homelab/issues/594)) ([e5b86b9](https://github.com/rajohan/homelab/commit/e5b86b963f929b2c2322090bf9229ecaf39d7d91))

## [1.16.2](https://github.com/rajohan/homelab/compare/v1.16.1...v1.16.2) (2026-12-11)


### Bug Fixes

* **chat:** show the empty Unread view as the other empty states ([#592](https://github.com/rajohan/homelab/issues/592)) ([eff71d8](https://github.com/rajohan/homelab/commit/eff71d811fe94852eca23f2ee365fd3d75f537e4))
* **database:** let the extension unit become postgres ([#588](https://github.com/rajohan/homelab/issues/588)) ([726f162](https://github.com/rajohan/homelab/commit/726f162c5a5d89ad5e46a2432bfe5c35e7068a71))
* **updates:** hold Home Assistant updates while their host's tool is updated ([#589](https://github.com/rajohan/homelab/issues/589)) ([6225225](https://github.com/rajohan/homelab/commit/6225225cae3d061aa8e1583e6af7dac18d0acf3f))
* **updates:** let Home Assistant's Alloy app have an automatic policy ([#590](https://github.com/rajohan/homelab/issues/590)) ([aae9e7b](https://github.com/rajohan/homelab/commit/aae9e7bf386ad8d4c524461726a2bf6175eea353))

## [1.16.1](https://github.com/rajohan/homelab/compare/v1.16.0...v1.16.1) (2026-12-11)


### Bug Fixes

* **database:** update the vector extension when its package is updated ([#584](https://github.com/rajohan/homelab/issues/584)) ([40f9563](https://github.com/rajohan/homelab/commit/40f9563f7f0c19d3a0221f2ef390a3aa531f2591))
* **host:** stop Main's containers at shutdown and give Alloy five seconds to stop ([#580](https://github.com/rajohan/homelab/issues/580)) ([db28ee3](https://github.com/rajohan/homelab/commit/db28ee3a874bb5fb20db44d9a90aaf7d68a0e116))
* **maintenance:** count containerd as restarted while its shims still run earlier files ([#578](https://github.com/rajohan/homelab/issues/578)) ([553c102](https://github.com/rajohan/homelab/commit/553c102a0aa568b644c6573d20bc210613ffd9c1))
* **mira:** give Main code checks 10 GiB of temporary storage ([#582](https://github.com/rajohan/homelab/issues/582)) ([6033d8d](https://github.com/rajohan/homelab/commit/6033d8d383b2520ada98a65d734e90718cd99572))
* **mira:** let agents share a conversation only in a channel's thread ([#587](https://github.com/rajohan/homelab/issues/587)) ([0644640](https://github.com/rajohan/homelab/commit/0644640ed538badf62c81a09e2d3492364ebd408))
* **ui:** align header actions, keep code scrollbars in view and tidy Files ([#586](https://github.com/rajohan/homelab/issues/586)) ([6c24e22](https://github.com/rajohan/homelab/commit/6c24e220dc8e92da552fd698736deda840a5b3a4))
* **updates:** accept Home Assistant's Alloy app, skip phased updates and leave installing to the dashboard ([#577](https://github.com/rajohan/homelab/issues/577)) ([db85c5e](https://github.com/rajohan/homelab/commit/db85c5e81587599c494a491119b048b0344c3e8a))
* **updates:** keep a Docker upgrade on Main from restarting the worker that installs it ([#581](https://github.com/rajohan/homelab/issues/581)) ([90c7c12](https://github.com/rajohan/homelab/commit/90c7c12b3f279f3578801625492b748126d6f9b2))

## [1.16.0](https://github.com/rajohan/homelab/compare/v1.15.0...v1.16.0) (2026-12-11)


### Features

* **mira:** let Main hold several code workspaces and name who holds them ([#561](https://github.com/rajohan/homelab/issues/561)) ([92f4cab](https://github.com/rajohan/homelab/commit/92f4cab836ae31517a9f78e5a830a8ba802f1672))


### Bug Fixes

* **jobs:** remove the schedules of two retired jobs ([#574](https://github.com/rajohan/homelab/issues/574)) ([f2a681b](https://github.com/rajohan/homelab/commit/f2a681b3d435035bc0a031f0683c9ff44f81dada))
* **mira:** name who works and writes, Mira's defaults in Chat settings, one fallback model and a tidier Files page ([#560](https://github.com/rajohan/homelab/issues/560)) ([f0a8ae3](https://github.com/rajohan/homelab/commit/f0a8ae3471ef10001fb35770b165e0908f75c541))
* **mira:** show the attention slot whole, without a scroll of its own ([#558](https://github.com/rajohan/homelab/issues/558)) ([98c10e3](https://github.com/rajohan/homelab/commit/98c10e3b1c8df5b5d8a1177776cac59c5dbb847e))
* **mira:** show the runs list's conversation titles only to runs that may read them ([#563](https://github.com/rajohan/homelab/issues/563)) ([4bdf4c6](https://github.com/rajohan/homelab/commit/4bdf4c6e2724ef1e588701f84565631c9945605c))
* **updates:** follow code-server and refresh APT lists every four hours ([#565](https://github.com/rajohan/homelab/issues/565)) ([aadbeca](https://github.com/rajohan/homelab/commit/aadbecae8f1141899cd2277b59c87a69556096ed))
* **updates:** install Debian revision bumps and Proxmox kernels without manual review ([#564](https://github.com/rajohan/homelab/issues/564)) ([37812de](https://github.com/rajohan/homelab/commit/37812de58110dc6655a1bb332dd56e613d06acce))
* **updates:** keep Home Assistant's Alloy app in step with the repository ([#566](https://github.com/rajohan/homelab/issues/566)) ([3bf4a60](https://github.com/rajohan/homelab/commit/3bf4a60aef1a6cad32e37ba07366773b29d6344c))
* **updates:** keep the PVE exporter's whole Python environment current ([#567](https://github.com/rajohan/homelab/issues/567)) ([98541da](https://github.com/rajohan/homelab/commit/98541dae2a7c1ee2711ea39ae8b3220e91060f00))
* **updates:** let dated package releases update across a new year ([#576](https://github.com/rajohan/homelab/issues/576)) ([b04d502](https://github.com/rajohan/homelab/commit/b04d502756433570139f7ed3ca2deb59f7a00f63))
* **updates:** offer Nextcloud's apps from its app store as updates ([#573](https://github.com/rajohan/homelab/issues/573)) ([bb8bf58](https://github.com/rajohan/homelab/commit/bb8bf58ae30a1f5f6e53e4eed376e12f60de3132))
* **updates:** offer Sentinel's newer bootloader as an update ([#568](https://github.com/rajohan/homelab/issues/568)) ([1fb57b8](https://github.com/rajohan/homelab/commit/1fb57b8966c8be7fc8343bb13af3603392abdfd6))


### Dependencies

* **deps:** bump serde-saphyr ([#570](https://github.com/rajohan/homelab/issues/570)) ([2758f06](https://github.com/rajohan/homelab/commit/2758f065296572efdb8ec47521086748cf74b726))
* **deps:** bump the application-minor-and-patch group across 1 directory with 9 updates ([#572](https://github.com/rajohan/homelab/issues/572)) ([ab14d94](https://github.com/rajohan/homelab/commit/ab14d94f8b70d01ca760e6d25460722ddeff614a))
* **deps:** bump the rust-minor-and-patch group across 1 directory with 4 updates ([#571](https://github.com/rajohan/homelab/issues/571)) ([41a392b](https://github.com/rajohan/homelab/commit/41a392bc368f9055a39017d534457264c4d163f7))
* **deps:** update Impeccable to 4.13.8 and Bun Canary (lint) to 1.4.5-canary.20261210.1 ([#559](https://github.com/rajohan/homelab/issues/559)) ([d07d020](https://github.com/rajohan/homelab/commit/d07d020812761b9a8247bef406edb356dec19295))

## [1.15.0](https://github.com/rajohan/homelab/compare/v1.14.0...v1.15.0) (2026-12-10)


### Features

* **mira:** add a media library with type filters, sources, thumbnails and previews ([#552](https://github.com/rajohan/homelab/issues/552)) ([a389fdc](https://github.com/rajohan/homelab/commit/a389fdc86417ac14f62ee3427f1bc503cb8a3477))
* **mira:** fall back to other models when work cannot run ([#550](https://github.com/rajohan/homelab/issues/550)) ([e8a0593](https://github.com/rajohan/homelab/commit/e8a0593bc29ae3e4d9bd6cb9851c5bb05ebf14ab))
* **mira:** let the operator, Mira and every agent react to messages with emoji ([#548](https://github.com/rajohan/homelab/issues/548)) ([f8b84a6](https://github.com/rajohan/homelab/commit/f8b84a665fd1c6134e43fe62db0bed596a61e55c))
* **mira:** one attention slot on the composer ([#555](https://github.com/rajohan/homelab/issues/555)) ([b20100a](https://github.com/rajohan/homelab/commit/b20100a67a404dc2362b56f01771b158d000dd81))
* **mira:** show unread counts on conversations ([#549](https://github.com/rajohan/homelab/issues/549)) ([80fcee0](https://github.com/rajohan/homelab/commit/80fcee0062fe8a39b8da542075cdfe27908f0806))


### Bug Fixes

* **auth:** name the setting that stops Auth from starting ([#544](https://github.com/rajohan/homelab/issues/544)) ([4db55cf](https://github.com/rajohan/homelab/commit/4db55cfa2067d64886be19d8fcf238363710f663))
* **mira:** bring the suggestion back to an emptied composer and keep @ entries on one line ([#540](https://github.com/rajohan/homelab/issues/540)) ([3a46bb5](https://github.com/rajohan/homelab/commit/3a46bb5419da3015567972f4e5951fd4478c0c6a))
* **mira:** gather a conversation's activity in one block at the bottom ([#543](https://github.com/rajohan/homelab/issues/543)) ([c9cc6ec](https://github.com/rajohan/homelab/commit/c9cc6ecc8182d894c25b4c4c1f084e3357424e68))
* **mira:** pass the turn only to an agent that is not already due to answer ([#539](https://github.com/rajohan/homelab/issues/539)) ([56675b2](https://github.com/rajohan/homelab/commit/56675b233799be64aa3c5b66b8eeb9f2ad057c07))
* **mira:** read Claude's allowance from every window Claude Code reports ([#547](https://github.com/rajohan/homelab/issues/547)) ([2184c96](https://github.com/rajohan/homelab/commit/2184c96099b95d3838a96554069860713bf4f339))
* **mira:** send an agent's question answers back to that agent ([#542](https://github.com/rajohan/homelab/issues/542)) ([43df02b](https://github.com/rajohan/homelab/commit/43df02b90d7e32f89a979700a1c03c5691df4883))
* **overview:** count host configuration and name hovered coverage segments ([#541](https://github.com/rajohan/homelab/issues/541)) ([56128c1](https://github.com/rajohan/homelab/commit/56128c101b8a4e071cb13e567b093b3ecd7e3b5b))
* **releases:** check Auth's configuration before a release stops anything ([#545](https://github.com/rajohan/homelab/issues/545)) ([acf42b1](https://github.com/rajohan/homelab/commit/acf42b13eb0d63377f7183429b8cfd535422a1b3))
* **ui:** spin only the icon on a busy button ([#554](https://github.com/rajohan/homelab/issues/554)) ([94cc2e4](https://github.com/rajohan/homelab/commit/94cc2e4b650a2eea3e59d5b7668ac4a5042fa016))
* **updates:** compare Ubuntu native versions and wait for Nextcloud's rollout ([#553](https://github.com/rajohan/homelab/issues/553)) ([44b8dd9](https://github.com/rajohan/homelab/commit/44b8dd9391d5f42b3b8ac40a267284d4fcf8e126))

## [1.14.0](https://github.com/rajohan/homelab/compare/v1.13.0...v1.14.0) (2026-12-10)


### Features

* **automation:** let machine accounts read agents and delegated assignments ([#522](https://github.com/rajohan/homelab/issues/522)) ([f39984c](https://github.com/rajohan/homelab/commit/f39984cd57b87a77c687cf72bad13aa593620b04))
* **mira:** choose when a conversation's context is compacted ([#525](https://github.com/rajohan/homelab/issues/525)) ([3ffa2c6](https://github.com/rajohan/homelab/commit/3ffa2c618ea5dedf8e562bc25c059d16d7572cad))
* **mira:** continue runs past their screenshot budget on any provider ([#537](https://github.com/rajohan/homelab/issues/537)) ([1a71a19](https://github.com/rajohan/homelab/commit/1a71a196d0feb86315b8571630be17fda71bef3c))
* **mira:** delegate work that runs on its own, for every provider ([#533](https://github.com/rajohan/homelab/issues/533)) ([ecb92af](https://github.com/rajohan/homelab/commit/ecb92afea9d590b939eb7078349166ad9207b8cc))
* **mira:** give installed skills to every provider ([#532](https://github.com/rajohan/homelab/issues/532)) ([8bce5f5](https://github.com/rajohan/homelab/commit/8bce5f5375b7202d2b6a5cdbe1d651e82793d8df))
* **mira:** organise chats by channel and agent, with Mira as team lead ([#529](https://github.com/rajohan/homelab/issues/529)) ([148df43](https://github.com/rajohan/homelab/commit/148df4308aa4d58d84a7a10b7db127203f2fb83d))
* **mira:** run Claude like Codex, with live activity, steering and its own readiness ([#527](https://github.com/rajohan/homelab/issues/527)) ([99b8639](https://github.com/rajohan/homelab/commit/99b8639e7ee7bcb9b3d474770b7632d5922e69ec))
* **mira:** show Claude's allowance in the same quota as ChatGPT's ([#531](https://github.com/rajohan/homelab/issues/531)) ([31fd099](https://github.com/rajohan/homelab/commit/31fd099c5f4963fdb7058e9370996c5adb6ca3a0))
* **mira:** suggest the operator's next message after a reply ([#534](https://github.com/rajohan/homelab/issues/534)) ([de77955](https://github.com/rajohan/homelab/commit/de7795525f1e6aa49a3789ab821014b542777925))
* **mira:** take Claude's models from Claude Code and share call handling ([#530](https://github.com/rajohan/homelab/issues/530)) ([2a9ffaa](https://github.com/rajohan/homelab/commit/2a9ffaaf069c686b5b05900740d8170b8de245f4))
* **mira:** work in the Main checkout through Mira's tools on any provider ([#535](https://github.com/rajohan/homelab/issues/535)) ([174beda](https://github.com/rajohan/homelab/commit/174bedadf8cbe52cfbbe6b9a059913f87a33d80f))


### Bug Fixes

* **maintenance:** restart only what a release changed, and PgBouncer through Proxmox ([#524](https://github.com/rajohan/homelab/issues/524)) ([2489819](https://github.com/rajohan/homelab/commit/248981920cb0c057c4e983e80fc9bc4e013e57d8))
* **mira:** let the history budget follow each model's context window ([#523](https://github.com/rajohan/homelab/issues/523)) ([2c7d272](https://github.com/rajohan/homelab/commit/2c7d272a9d8bda095fc5263d92793312a1395ef5))


### Performance Improvements

* **backend:** send the dashboard only the structured MCP tool result ([#519](https://github.com/rajohan/homelab/issues/519)) ([cc29e04](https://github.com/rajohan/homelab/commit/cc29e042531992d015cc3c12d5a38fe487f4da46))
* **jobs:** keep job counts by state and read recent activity by index ([#520](https://github.com/rajohan/homelab/issues/520)) ([ef0e626](https://github.com/rajohan/homelab/commit/ef0e626caab1874dee9b253915853e339e387991))


### Dependencies

* **deps:** bump Bun Canary for lint ([#521](https://github.com/rajohan/homelab/issues/521)) ([55de154](https://github.com/rajohan/homelab/commit/55de154b4eb1fdf91f2cb7e71c628d8be7539946))

## [1.13.0](https://github.com/rajohan/homelab/compare/v1.12.1...v1.13.0) (2026-12-10)


### Features

* **mira:** add channels with threads, agent threads and folders ([#510](https://github.com/rajohan/homelab/issues/510)) ([e0d444e](https://github.com/rajohan/homelab/commit/e0d444e9cb63e0ee88cf6a63ef2806b936842a1a))
* **mira:** add the Memory review preset to installations that already have automations ([#504](https://github.com/rajohan/homelab/issues/504)) ([fe77096](https://github.com/rajohan/homelab/commit/fe77096b2c4f80dcc1aca495d5e5c896a56c50a4))
* **mira:** address several agents anywhere in a message, and all with [@all](https://github.com/all) ([#509](https://github.com/rajohan/homelab/issues/509)) ([01e1e52](https://github.com/rajohan/homelab/commit/01e1e52d758809bd6c95c6de96a2df0df2f19a5d))
* **mira:** let a delegated agent change tasks, appointments and reports ([#505](https://github.com/rajohan/homelab/issues/505)) ([ae07a47](https://github.com/rajohan/homelab/commit/ae07a47c25abe660cc0f423d9a077ce05dac6082))
* **mira:** let a delegated agent edit in the asking run's code workspace ([#507](https://github.com/rajohan/homelab/issues/507)) ([f601392](https://github.com/rajohan/homelab/commit/f601392e4c59fe2664bd792419f57452f7dbc7d1))
* **mira:** let agents pass the turn to each other in a conversation ([#508](https://github.com/rajohan/homelab/issues/508)) ([c790a0e](https://github.com/rajohan/homelab/commit/c790a0e05c2492c237120930ff210866c72e5492))
* **mira:** suggest and mark agents after @ in the chat composer ([#511](https://github.com/rajohan/homelab/issues/511)) ([3a48444](https://github.com/rajohan/homelab/commit/3a484441db2b39dbba5f4f4eb65eaa3c60d80402))
* **release:** carry a release's environment name changes into the host's Compose file ([#503](https://github.com/rajohan/homelab/issues/503)) ([db58e9d](https://github.com/rajohan/homelab/commit/db58e9d54a6751199282403091a366b28467d55d))


### Bug Fixes

* **mira:** give Claude the run's tools and show it under Connections ([#502](https://github.com/rajohan/homelab/issues/502)) ([aa80393](https://github.com/rajohan/homelab/commit/aa803938f97b10c21a893cc9d7378aed000be3a0))
* **mira:** give Main code checks room to build and retry a busy lease ([#518](https://github.com/rajohan/homelab/issues/518)) ([a3b1464](https://github.com/rajohan/homelab/commit/a3b1464334f0e6a59caede6b153d7d73df8afba1))
* **mira:** keep @ mentions in code blocks from addressing agents, and page threads in a group ([#513](https://github.com/rajohan/homelab/issues/513)) ([58e896a](https://github.com/rajohan/homelab/commit/58e896a4dc00ec8a334e40e5168fb0a7b97ddfb9))
* **mira:** keep loaded conversations in All chats when a new one arrives ([#514](https://github.com/rajohan/homelab/issues/514)) ([5131498](https://github.com/rajohan/homelab/commit/51314985a3436651c50a6b64c179a1b74833cfbf))
* **ui:** give the editor's table scroll wrapper a theme class ([#517](https://github.com/rajohan/homelab/issues/517)) ([98efcff](https://github.com/rajohan/homelab/commit/98efcff974763cee50d36b94c668f5de6ae513b6))
* **ui:** stop the action group rule from restyling the whole page ([#515](https://github.com/rajohan/homelab/issues/515)) ([43341e7](https://github.com/rajohan/homelab/commit/43341e7fe685864dec8f13c9997fd185dcd6e384))


### Performance Improvements

* **backend:** cache hashed assets and gzip them and dashboard JSON ([#516](https://github.com/rajohan/homelab/issues/516)) ([856307d](https://github.com/rajohan/homelab/commit/856307d9994aaf3551f69b534ba9e74ae5723fd1))

## [1.12.1](https://github.com/rajohan/homelab/compare/v1.12.0...v1.12.1) (2026-12-09)


### Bug Fixes

* **database:** stop PgBouncer at once instead of waiting for its clients ([#498](https://github.com/rajohan/homelab/issues/498)) ([0300323](https://github.com/rajohan/homelab/commit/03003239b49575890b654569440cb532b1a29e48))
* **maintenance:** let PackageKit stay connected when Main's bus restarts ([#500](https://github.com/rajohan/homelab/issues/500)) ([3bbd21c](https://github.com/rajohan/homelab/commit/3bbd21c832d22eb48bd3b4060d60959889ad8788))
* **updates:** read an incomplete update inventory again instead of leaving it for a day ([#499](https://github.com/rajohan/homelab/issues/499)) ([37ab78c](https://github.com/rajohan/homelab/commit/37ab78c1420e74182ceac591b8f7066fbffc478a))

## [1.12.0](https://github.com/rajohan/homelab/compare/v1.11.0...v1.12.0) (2026-12-09)


### Features

* **maintenance:** pick the bus recipe on the host and add Edge and Mesh ([#496](https://github.com/rajohan/homelab/issues/496)) ([6598a5f](https://github.com/rajohan/homelab/commit/6598a5f3475cd451106e700343bbcf9783ca97c7))
* **mira:** add specialist agents a conversation can run as ([#487](https://github.com/rajohan/homelab/issues/487)) ([9a0c792](https://github.com/rajohan/homelab/commit/9a0c79243e0cec0d1893dfedf71ac5139828dde3))
* **mira:** address an agent with @Name and show delegated assignments ([#493](https://github.com/rajohan/homelab/issues/493)) ([ae6def2](https://github.com/rajohan/homelab/commit/ae6def2e08c1aea7d88040563a31ee4dec5a8237))
* **mira:** carry the goal and earlier actions into a rebuilt thread ([#481](https://github.com/rajohan/homelab/issues/481)) ([ed1f952](https://github.com/rajohan/homelab/commit/ed1f9522656f4c5c1735ccf7e96825603abf515f))
* **mira:** compact a long conversation the same way for every provider ([#491](https://github.com/rajohan/homelab/issues/491)) ([681a7aa](https://github.com/rajohan/homelab/commit/681a7aa42b8bc4ee164779c193e658ba7379a63e))
* **mira:** find saved memories by meaning as well as by word ([#477](https://github.com/rajohan/homelab/issues/477)) ([ccc602c](https://github.com/rajohan/homelab/commit/ccc602ca875de40a5f5dd7cb782b72a1d7947668))
* **mira:** give Claude runs web search, image input and a thinking level ([#489](https://github.com/rajohan/homelab/issues/489)) ([01cc03c](https://github.com/rajohan/homelab/commit/01cc03c3026e619e97541652bcfaa084e6b7b729))
* **mira:** let Claude runs make images through Codex ([#490](https://github.com/rajohan/homelab/issues/490)) ([3e11be8](https://github.com/rajohan/homelab/commit/3e11be8f2d3e94727e7a05209e31c851de8e1f76))
* **mira:** let Mira delegate an assignment to a specialist agent ([#488](https://github.com/rajohan/homelab/issues/488)) ([4c6ee00](https://github.com/rajohan/homelab/commit/4c6ee0010c3ee5a9049b93d42c0bf26a5bc6e171))
* **mira:** let the operator choose the default model and see what each model can do ([#492](https://github.com/rajohan/homelab/issues/492)) ([c496fd2](https://github.com/rajohan/homelab/commit/c496fd27f791edc0cd9e5f9b26c8c151db5db1c8))
* **mira:** review a conversation for memories once it goes quiet ([#478](https://github.com/rajohan/homelab/issues/478)) ([2707c0e](https://github.com/rajohan/homelab/commit/2707c0e63caff28b620958d90d571993b7a4c136))
* **mira:** run a conversation on Claude through Claude Code ([#485](https://github.com/rajohan/homelab/issues/485)) ([2c6c89d](https://github.com/rajohan/homelab/commit/2c6c89d6dc74f819aac47f0214ef6fabd74e15f0))
* **mira:** show how full the model's context is in the chat ([#480](https://github.com/rajohan/homelab/issues/480)) ([786f87c](https://github.com/rajohan/homelab/commit/786f87c0c27dfb1a2b4d710942b1675a5b35ab49))
* **mira:** tell an open chat when its conversation changed ([#494](https://github.com/rajohan/homelab/issues/494)) ([eee4740](https://github.com/rajohan/homelab/commit/eee47400949590f194f3233ccd588095b1f77d52))


### Bug Fixes

* **updates:** upgrade a package's pinned siblings with it ([#495](https://github.com/rajohan/homelab/issues/495)) ([7277cdc](https://github.com/rajohan/homelab/commit/7277cdcb3c79bcb8364292a567c77484ca6484c8))

## [1.11.0](https://github.com/rajohan/homelab/compare/v1.10.0...v1.11.0) (2026-12-09)


### Features

* **dashboard:** give labelled buttons an icon for what they do ([#473](https://github.com/rajohan/homelab/issues/473)) ([9180a34](https://github.com/rajohan/homelab/commit/9180a346583f131ff876a44abd11d60ee5d39448))
* **desktop:** leave the main window's title bar empty ([#474](https://github.com/rajohan/homelab/issues/474)) ([4bc3f31](https://github.com/rajohan/homelab/commit/4bc3f311321091fca8c4936dcf093471fba7bea8))
* **maintenance:** restart the system bus on DB, Monitor and Nextcloud ([#475](https://github.com/rajohan/homelab/issues/475)) ([735e6ca](https://github.com/rajohan/homelab/commit/735e6caed09918fa29207a4b7825c0e818d6efc5))

## [1.10.0](https://github.com/rajohan/homelab/compare/v1.9.0...v1.10.0) (2026-12-09)


### Features

* **dashboard:** refine the Logs, UPS and Configuration views ([#470](https://github.com/rajohan/homelab/issues/470)) ([3f7a196](https://github.com/rajohan/homelab/commit/3f7a19616c0c6e68c1268744246b39ad3b710628))
* **logging:** keep the method and status of failed requests ([#469](https://github.com/rajohan/homelab/issues/469)) ([e30257e](https://github.com/rajohan/homelab/commit/e30257eaf75cc362c82f1afa8306653d7126183d))


### Bug Fixes

* **desktop:** frame the tray menu before it is shown ([#471](https://github.com/rajohan/homelab/issues/471)) ([19a51f7](https://github.com/rajohan/homelab/commit/19a51f787fcd789898ecbb254c20f87e2609b867))

## [1.9.0](https://github.com/rajohan/homelab/compare/v1.8.0...v1.9.0) (2026-12-08)


### Features

* **infrastructure:** show the UPS with its readings and history ([#464](https://github.com/rajohan/homelab/issues/464)) ([4b49ece](https://github.com/rajohan/homelab/commit/4b49ecefb067d9f7b27ca780272b2b1821591eea))
* **logging:** keep event identifiers as structured metadata in Loki ([#465](https://github.com/rajohan/homelab/issues/465)) ([a02e27c](https://github.com/rajohan/homelab/commit/a02e27cd25553860301ca630d54dc913e04c8d77))
* **logs:** add a Logs page for every host and service ([#467](https://github.com/rajohan/homelab/issues/467)) ([2eb2954](https://github.com/rajohan/homelab/commit/2eb29540ed9fa538613f49cedea00259296e2922))


### Bug Fixes

* **infrastructure:** show the current temperature of NVMe disks ([#462](https://github.com/rajohan/homelab/issues/462)) ([5129ea5](https://github.com/rajohan/homelab/commit/5129ea52d582b2b73ba532c24b23e5462c96a967))


### Dependencies

* **deps:** update Bun Canary lint runtime to 1.4.5-canary.20261208.1 ([#463](https://github.com/rajohan/homelab/issues/463)) ([9c74b67](https://github.com/rajohan/homelab/commit/9c74b672a0258feb01cea38c4303fbe77cee87fd))

## [1.8.0](https://github.com/rajohan/homelab/compare/v1.7.0...v1.8.0) (2026-12-08)


### Features

* **releases:** run the automatic update check after a deployment ([#460](https://github.com/rajohan/homelab/issues/460)) ([a99a174](https://github.com/rajohan/homelab/commit/a99a1743d961ab33628bf3c44aa33d8478637b76))

## [1.7.0](https://github.com/rajohan/homelab/compare/v1.6.0...v1.7.0) (2026-12-08)


### Features

* **updates:** keep Home Assistant's two release programs current ([#455](https://github.com/rajohan/homelab/issues/455)) ([836088f](https://github.com/rajohan/homelab/commit/836088fd1cb956428611bf52aa517322e2523f90))


### Bug Fixes

* **auth:** sign ID tokens with the patched rsa release ([#456](https://github.com/rajohan/homelab/issues/456)) ([ebc417c](https://github.com/rajohan/homelab/commit/ebc417c3d5cd6a6918812b78b8439050902901cd))
* **updates:** load the Compose environment of Docker targets from the host tool ([#458](https://github.com/rajohan/homelab/issues/458)) ([dd774f1](https://github.com/rajohan/homelab/commit/dd774f11c2d6b96d2037fe002e4e93b2f6eccdab))

## [1.6.0](https://github.com/rajohan/homelab/compare/v1.5.0...v1.6.0) (2026-12-08)


### Features

* **host:** install a registered program for the first time ([#452](https://github.com/rajohan/homelab/issues/452)) ([f12ced2](https://github.com/rajohan/homelab/commit/f12ced2273aada1c310532d092c987d3579ee35d))


### Bug Fixes

* **host:** start a guest that stops after Proxmox gives up on its reboot ([#445](https://github.com/rajohan/homelab/issues/445)) ([32b161d](https://github.com/rajohan/homelab/commit/32b161d0c3c157f3c36ea6e0fa0231247c7e7b6b))


### Dependencies

* **deps:** update Bun Canary lint runtime ([#444](https://github.com/rajohan/homelab/issues/444)) ([a3fa46b](https://github.com/rajohan/homelab/commit/a3fa46b846fa61d4760b1f3ec28370c5276d1e68))

## [1.5.0](https://github.com/rajohan/homelab/compare/v1.4.0...v1.5.0) (2026-12-08)


### Features

* **host:** enable, restart and retire units and accounts with the host files ([#431](https://github.com/rajohan/homelab/issues/431)) ([6f00625](https://github.com/rajohan/homelab/commit/6f0062565720c253d0fdd08c3c976b46227e3fd7))
* **host:** keep the remaining Homelab units and drop-ins in the host files ([#421](https://github.com/rajohan/homelab/issues/421)) ([1b8e59a](https://github.com/rajohan/homelab/commit/1b8e59a46bca780a30f4abb824a65343494f285c))
* **host:** keep the service SSH keys and the AdGuard web rules as guarded host files ([#432](https://github.com/rajohan/homelab/issues/432)) ([c11cbee](https://github.com/rajohan/homelab/commit/c11cbeef6cd3b4ee295ae55459b87583031d200d))
* **host:** prepare a rebuilt host with one bootstrap command ([#439](https://github.com/rajohan/homelab/issues/439)) ([a41cff2](https://github.com/rajohan/homelab/commit/a41cff2ccaf72dda9468de3bcb87a5686841e679))
* **host:** replace the database provisioning and backup scripts with host verbs ([#427](https://github.com/rajohan/homelab/issues/427)) ([d127480](https://github.com/rajohan/homelab/commit/d127480f73d9189591d00dc2be14f061cdd76f5f))
* **host:** replace the small host scripts with host tool verbs ([#424](https://github.com/rajohan/homelab/issues/424)) ([338b339](https://github.com/rajohan/homelab/commit/338b3395f1efe6160e496340448c72306f5dc67b))
* **host:** run the backup and recovery jobs as host tool verbs ([#430](https://github.com/rajohan/homelab/issues/430)) ([f955c55](https://github.com/rajohan/homelab/commit/f955c555f40ba1c132c43bf7ef7fa1e27cb5a77a))
* **host:** run the monitoring collectors with homelab-host ([#428](https://github.com/rajohan/homelab/issues/428)) ([263b42a](https://github.com/rajohan/homelab/commit/263b42a29a532bc92d2e0064344cf4c6ff5c1c83))
* **host:** run the network guard and Edge DDNS from homelab-host ([#425](https://github.com/rajohan/homelab/issues/425)) ([80510b2](https://github.com/rajohan/homelab/commit/80510b2d4dff0564ad4024f428968d9ac712b1eb))
* **host:** run the upssched timer handler from homelab-host ([#434](https://github.com/rajohan/homelab/issues/434)) ([5bc14d3](https://github.com/rajohan/homelab/commit/5bc14d3c88a3c7e43320443cf8e4d3ff22a0bded))
* **updates:** keep Sentinel's patched NUT packages under version control and out of APT's reach ([#436](https://github.com/rajohan/homelab/issues/436)) ([5835761](https://github.com/rajohan/homelab/commit/5835761675de0923079cd5a0e7a617073240b619))
* **updates:** read update targets and host inventory from the repository ([#437](https://github.com/rajohan/homelab/issues/437)) ([2fc8eb5](https://github.com/rajohan/homelab/commit/2fc8eb5075fed3c64a291303cca2856c9de8bfd7))
* **updates:** show host configuration drift and confirm changes from the dashboard ([#438](https://github.com/rajohan/homelab/issues/438)) ([9cf487e](https://github.com/rajohan/homelab/commit/9cf487e1d5ba92e22f93db99fa06d2f2b95b99a6))
* **updates:** start Alloy, Loki, Traefik and the smartctl exporter by a stable path ([#433](https://github.com/rajohan/homelab/issues/433)) ([fdeca93](https://github.com/rajohan/homelab/commit/fdeca939a375bcdc51e4299d597e3a790da864cb))


### Bug Fixes

* **updates:** install Debian and Ubuntu kernel updates without manual review ([#422](https://github.com/rajohan/homelab/issues/422)) ([a8ea54e](https://github.com/rajohan/homelab/commit/a8ea54e3c41f83cbaedf2beca3e42432db5ae4d4))

## [1.4.0](https://github.com/rajohan/homelab/compare/v1.3.0...v1.4.0) (2026-12-07)


### Features

* **host:** keep host configuration in the host files ([#416](https://github.com/rajohan/homelab/issues/416)) ([c66ff96](https://github.com/rajohan/homelab/commit/c66ff961babc4df72de63d1a543b9707ef82b8b0))
* **host:** load the Homelab nft tables with the host tool ([#414](https://github.com/rajohan/homelab/issues/414)) ([28fead6](https://github.com/rajohan/homelab/commit/28fead639e713e20e3131f3b3d949a48a60d173e))
* **host:** ship each host's scripts and units with the host tool ([#413](https://github.com/rajohan/homelab/issues/413)) ([6341b99](https://github.com/rajohan/homelab/commit/6341b998268ca2e06e83a6eb89045dbf9f579bb7))
* **updates:** update the host tool through the Updates page ([#411](https://github.com/rajohan/homelab/issues/411)) ([0fdaf65](https://github.com/rajohan/homelab/commit/0fdaf65e27b4261807557379588f9f12c6f55c2b))
* **updates:** update the operator tools on monitor ([#412](https://github.com/rajohan/homelab/issues/412)) ([a1ec873](https://github.com/rajohan/homelab/commit/a1ec873707c53582b09da4eeedfd605017f1d47f))


### Bug Fixes

* **host:** prune dropped secret files and verify the whole Nextcloud dump ([#419](https://github.com/rajohan/homelab/issues/419)) ([f5c7856](https://github.com/rajohan/homelab/commit/f5c7856f309d47360a6c30b3261de8f28784df0b))

## [1.3.0](https://github.com/rajohan/homelab/compare/v1.2.1...v1.3.0) (2026-12-07)


### Features

* **backend:** use aws-lc-rs as the TLS crypto provider ([#410](https://github.com/rajohan/homelab/issues/410)) ([d017800](https://github.com/rajohan/homelab/commit/d017800dec0c7ef4355b748898c23f613f2d0f9e))


### Bug Fixes

* **host:** image cleanup timestamps, empty settings dividers and ring deprecation ([#407](https://github.com/rajohan/homelab/issues/407)) ([6c845f9](https://github.com/rajohan/homelab/commit/6c845f9620a1007fb95cd8ad38df6d2b5a60b8f3))


### Dependencies

* **deps:** bump Bun Canary lint to 1.4.5-canary.20261206.1 ([#408](https://github.com/rajohan/homelab/issues/408)) ([4077ae1](https://github.com/rajohan/homelab/commit/4077ae1101ec9778a27528e31dc2675ec0992cf7))
* **deps:** bump the rust-major group with 2 updates ([#404](https://github.com/rajohan/homelab/issues/404)) ([3b80022](https://github.com/rajohan/homelab/commit/3b8002284b9cd76038d6a3aa57da1089e8b1ff36))
* **deps:** bump the rust-minor-and-patch group across 1 directory with 3 updates ([#405](https://github.com/rajohan/homelab/issues/405)) ([8670648](https://github.com/rajohan/homelab/commit/86706484725bce42295768961cb504531e0adab6))

## [1.2.1](https://github.com/rajohan/homelab/compare/v1.2.0...v1.2.1) (2026-12-07)


### Bug Fixes

* **backend:** start through PgBouncer again and keep the lock timeout ([#403](https://github.com/rajohan/homelab/issues/403)) ([85cca75](https://github.com/rajohan/homelab/commit/85cca75116cb73dd6c04a3ce681bca4b4e140b7c))

## [1.2.0](https://github.com/rajohan/homelab/compare/v1.1.2...v1.2.0) (2026-12-07)


### Features

* **backend:** add numbered schema migrations and structured logging ([#395](https://github.com/rajohan/homelab/issues/395)) ([6026866](https://github.com/rajohan/homelab/commit/6026866ab05207397fca6315d6311cc67ce38d48))
* **logging:** structure the remaining collected diagnostics ([#400](https://github.com/rajohan/homelab/issues/400)) ([0ced791](https://github.com/rajohan/homelab/commit/0ced791b91b6d2766245e0efe5a9b511eece9041))
* **mira:** ask before loading external images in Mira's text ([#392](https://github.com/rajohan/homelab/issues/392)) ([6f5dbd7](https://github.com/rajohan/homelab/commit/6f5dbd733b6ee4b806699d596b7c19b16255ef94))
* **mira:** rank saved memory by relevance and finish conversation deletion ([#397](https://github.com/rajohan/homelab/issues/397)) ([898ecde](https://github.com/rajohan/homelab/commit/898ecdec709564df3e304d4a752687af3000b7e8))


### Bug Fixes

* **backend:** build the dependency check on Windows again ([#399](https://github.com/rajohan/homelab/issues/399)) ([ce01e28](https://github.com/rajohan/homelab/commit/ce01e28daf5fbcf53d775d09dd266002a35a8b9a))
* **backend:** keep Mira runs and worker jobs alive through database stalls ([#385](https://github.com/rajohan/homelab/issues/385)) ([fdf07a0](https://github.com/rajohan/homelab/commit/fdf07a0c3e18182aa6fc0b6d6a7eeff679385599))
* **browser:** limit the connected proxy's internet traffic to web ports ([#390](https://github.com/rajohan/homelab/issues/390)) ([d21b4bc](https://github.com/rajohan/homelab/commit/d21b4bcb254de41b36de430e93cb5b40772a7cf1))
* **browser:** run Chromium with its own sandbox in the browser container ([#394](https://github.com/rajohan/homelab/issues/394)) ([2f1b93c](https://github.com/rajohan/homelab/commit/2f1b93ca915937fffc5612652ecbab351388370a))
* **dashboard:** keep the dashboard and Mira drafts through a dropped session poll ([#387](https://github.com/rajohan/homelab/issues/387)) ([61a5913](https://github.com/rajohan/homelab/commit/61a59139fdb00257bbb308b88c13b0dd70eeff30))
* **editor:** draw image controls outside the link around an image ([#401](https://github.com/rajohan/homelab/issues/401)) ([605b62e](https://github.com/rajohan/homelab/commit/605b62e307401323dbc8283b75d21f603f5e5576))
* **editor:** keep images and formatting when pasting a copy from the editor ([#402](https://github.com/rajohan/homelab/issues/402)) ([458c511](https://github.com/rajohan/homelab/commit/458c511cb43cf6004b872e039c2e4a2cee2995d7))
* **identity:** audit rejected proofs and keep terminals through Auth rate limits ([#386](https://github.com/rajohan/homelab/issues/386)) ([0217ba0](https://github.com/rajohan/homelab/commit/0217ba0d715e497265d477a35e0f70a6f2202438))
* **identity:** require MFA, add CSRF tokens and lock idle terminals ([#398](https://github.com/rajohan/homelab/issues/398)) ([e0ff9cd](https://github.com/rajohan/homelab/commit/e0ff9cd54f6b415fdf88f3bf220aba757fd0bb7a))
* **mira:** let quiet automations finish with an explicit answer ([#396](https://github.com/rajohan/homelab/issues/396)) ([8690493](https://github.com/rajohan/homelab/commit/8690493d3b7d3410e445ce96321f5597a11f1bfa))
* **ops:** report finished jobs as finished and survive a mistyped TZ ([#388](https://github.com/rajohan/homelab/issues/388)) ([3417cfc](https://github.com/rajohan/homelab/commit/3417cfc01ba9a486550c103aa409a2fe827cb2d2))
* **windows:** restore the tray icon after Explorer restarts ([#389](https://github.com/rajohan/homelab/issues/389)) ([1ae538a](https://github.com/rajohan/homelab/commit/1ae538aa711c380547fffb78041cead0cd757044))

## [1.1.2](https://github.com/rajohan/homelab/compare/v1.1.1...v1.1.2) (2026-12-06)


### Bug Fixes

* **browser:** recover Windows rendering and resize Direct and Stream live ([#383](https://github.com/rajohan/homelab/issues/383)) ([a83036e](https://github.com/rajohan/homelab/commit/a83036ebeaa6b2e6e377a198dc5634af8b07683e))

## [1.1.1](https://github.com/rajohan/homelab/compare/v1.1.0...v1.1.1) (2026-12-06)


### Bug Fixes

* **windows:** keep browser sessions alive across delayed frames and align window borders ([#381](https://github.com/rajohan/homelab/issues/381)) ([8f26ec5](https://github.com/rajohan/homelab/commit/8f26ec534a2e5ecac2f17f2e364db9d4ed3fe234))

## [1.1.0](https://github.com/rajohan/homelab/compare/v1.0.9...v1.1.0) (2026-12-06)


### Features

* **dashboard:** add an interactive operator terminal ([#380](https://github.com/rajohan/homelab/issues/380)) ([280dfbb](https://github.com/rajohan/homelab/commit/280dfbbcabe3677d61cf1154cef11c019792ce42))


### Bug Fixes

* **browser:** recover paired PC connections and preserve browser sessions ([#378](https://github.com/rajohan/homelab/issues/378)) ([526b5c4](https://github.com/rajohan/homelab/commit/526b5c420ab398ab54c8bc04d18be5a19a6f3e73))

## [1.0.9](https://github.com/rajohan/homelab/compare/v1.0.8...v1.0.9) (2026-12-05)


### Bug Fixes

* **dashboard:** keep browser controls and infrastructure dialogs stable ([#376](https://github.com/rajohan/homelab/issues/376)) ([4c3f878](https://github.com/rajohan/homelab/commit/4c3f8785e4a03cdd7bdd607389b7a87fe0fd9fe9))

## [1.0.8](https://github.com/rajohan/homelab/compare/v1.0.7...v1.0.8) (2026-12-05)


### Bug Fixes

* **mira:** preserve completed replies, archive task chats and restore inline browsing ([#375](https://github.com/rajohan/homelab/issues/375)) ([02ed6bb](https://github.com/rajohan/homelab/commit/02ed6bb9d67796186fd65da5559256f6980f9af1))


### Dependencies

* **deps:** update Impeccable, Bun Canary and WebView2 Runtime ([#373](https://github.com/rajohan/homelab/issues/373)) ([3bea7f4](https://github.com/rajohan/homelab/commit/3bea7f476711ad80a89ffede8e191594d5a8a3c5))

## [1.0.7](https://github.com/rajohan/homelab/compare/v1.0.6...v1.0.7) (2026-12-05)


### Bug Fixes

* **mira:** restore browser handoff, task recovery and dialog stability ([#370](https://github.com/rajohan/homelab/issues/370)) ([a1b19c4](https://github.com/rajohan/homelab/commit/a1b19c45d3fb12ad94934ce73d99dd9fefa9cf48))

## [1.0.6](https://github.com/rajohan/homelab/compare/v1.0.5...v1.0.6) (2026-12-05)


### Bug Fixes

* **mira:** restore task follow-up, source preparation and Windows controls ([#368](https://github.com/rajohan/homelab/issues/368)) ([1816665](https://github.com/rajohan/homelab/commit/1816665df67a30746659049415bc509ae771e2ff))

## [1.0.5](https://github.com/rajohan/homelab/compare/v1.0.4...v1.0.5) (2026-12-05)


### Bug Fixes

* **operations:** restore Mira browser control, upgrades and host telemetry ([#366](https://github.com/rajohan/homelab/issues/366)) ([3fe367d](https://github.com/rajohan/homelab/commit/3fe367d62b5f3bd0ee993522debbf2850f0f8130))

## [1.0.4](https://github.com/rajohan/homelab/compare/v1.0.3...v1.0.4) (2026-12-05)


### Bug Fixes

* **auth:** verify the packaged sign-in service before publishing ([#362](https://github.com/rajohan/homelab/issues/362)) ([d069694](https://github.com/rajohan/homelab/commit/d0696944040d412975afda68a7cd1d78330d1fcf))

## [1.0.3](https://github.com/rajohan/homelab/compare/v1.0.2...v1.0.3) (2026-12-05)


### Bug Fixes

* **operations:** repair image publishing and update PostgreSQL and Windows support ([#359](https://github.com/rajohan/homelab/issues/359)) ([7136c45](https://github.com/rajohan/homelab/commit/7136c45f882e3f5431416d128bcaa45c0f0db589))

## [1.0.2](https://github.com/rajohan/homelab/compare/v1.0.1...v1.0.2) (2026-12-05)


### Bug Fixes

* **runtime:** restore memory upkeep and restart reporting, streamline releases ([#355](https://github.com/rajohan/homelab/issues/355)) ([185dbd8](https://github.com/rajohan/homelab/commit/185dbd82500195a6bd062a9ff7b5a14c4968d65a))

## [1.0.1](https://github.com/rajohan/homelab/compare/v1.0.0...v1.0.1) (2026-12-04)


### Bug Fixes

* **release:** correct deployment, security key and MCP version handling ([#353](https://github.com/rajohan/homelab/issues/353)) ([f22db11](https://github.com/rajohan/homelab/commit/f22db112432da02dd424d446b48e0418d5c3ec15))


### Dependencies

* **deps:** bump the rust-major group with 2 updates ([#352](https://github.com/rajohan/homelab/issues/352)) ([c1badd4](https://github.com/rajohan/homelab/commit/c1badd46f6c2a8f09cffc380b791b5d5de404be3))

## [1.0.0](https://github.com/rajohan/homelab/compare/v0.38.1...v1.0.0) (2026-12-04)


### ⚠ BREAKING CHANGES

* **backend:** migrate Homelab and Mira to Rust 1.0 ([#342](https://github.com/rajohan/homelab/issues/342))

### Features

* **backend:** migrate Homelab and Mira to Rust 1.0 ([#342](https://github.com/rajohan/homelab/issues/342)) ([a073ab4](https://github.com/rajohan/homelab/commit/a073ab4d96c17d728bff4af30ff1b50e38f57b44))


### Dependencies

* **deps:** update dependencies for the Rust 1.0 release ([#350](https://github.com/rajohan/homelab/issues/350)) ([1b7cb07](https://github.com/rajohan/homelab/commit/1b7cb07938d8f1795c229e8c6b1c0a56a2776277))

## [0.38.1](https://github.com/rajohan/homelab/compare/v0.38.0...v0.38.1) (2026-12-02)


### Bug Fixes

* **ui:** align dashboard controls and clarify pending actions ([#340](https://github.com/rajohan/homelab/issues/340)) ([f92c0b0](https://github.com/rajohan/homelab/commit/f92c0b0e52fe394b8d517b9fc3815e99100d36d5))

## [0.38.0](https://github.com/rajohan/homelab/compare/v0.37.1...v0.38.0) (2026-12-02)


### Features

* **mira:** show subagents and improve software update checks ([#338](https://github.com/rajohan/homelab/issues/338)) ([7de9e9b](https://github.com/rajohan/homelab/commit/7de9e9ba465bbae264c1c087ceb97eef6da0c31f))

## [0.37.1](https://github.com/rajohan/homelab/compare/v0.37.0...v0.37.1) (2026-12-02)


### Bug Fixes

* **mira:** continue source updates in the original task ([#337](https://github.com/rajohan/homelab/issues/337)) ([a4f2f23](https://github.com/rajohan/homelab/commit/a4f2f232c076675d224d3288bf18ac7de08e9695))


### Dependencies

* **deps:** update Impeccable to 4.13.0 ([#335](https://github.com/rajohan/homelab/issues/335)) ([25732a3](https://github.com/rajohan/homelab/commit/25732a34f63dba9a250d72b9cee7857d357fa2c8))

## [0.37.0](https://github.com/rajohan/homelab/compare/v0.36.1...v0.37.0) (2026-12-02)


### Features

* **mira:** run Codex in shared Main workspaces and improve update recovery ([#333](https://github.com/rajohan/homelab/issues/333)) ([9678897](https://github.com/rajohan/homelab/commit/9678897ea6c54f8476f00fbcbce587bd00cc9ed8))

## [0.36.1](https://github.com/rajohan/homelab/compare/v0.36.0...v0.36.1) (2026-11-30)


### Bug Fixes

* **mira:** show tool results, streamline chat files and report current restart needs ([#331](https://github.com/rajohan/homelab/issues/331)) ([49bfa12](https://github.com/rajohan/homelab/commit/49bfa12f0038d2d1bfb90af9a29fde664092921f))

## [0.36.0](https://github.com/rajohan/homelab/compare/v0.35.0...v0.36.0) (2026-11-30)


### Features

* **mira:** restore browser tabs and show chat activity and file changes ([#329](https://github.com/rajohan/homelab/issues/329)) ([9e87b8e](https://github.com/rajohan/homelab/commit/9e87b8e7aff5738faf8a921ff99783f74ca9aeed))

## [0.35.0](https://github.com/rajohan/homelab/compare/v0.34.0...v0.35.0) (2026-11-30)


### Features

* **mira:** keep browser tabs available between chat messages ([#327](https://github.com/rajohan/homelab/issues/327)) ([9666c6d](https://github.com/rajohan/homelab/commit/9666c6d75623b83854c2a57793ee5869cc5a042f))

## [0.34.0](https://github.com/rajohan/homelab/compare/v0.33.1...v0.34.0) (2026-11-30)


### Features

* **mira:** host the chat browser on a paired Windows PC ([#325](https://github.com/rajohan/homelab/issues/325)) ([adab69a](https://github.com/rajohan/homelab/commit/adab69adeadebce6fb50d084862772dcf972f2df))

## [0.33.1](https://github.com/rajohan/homelab/compare/v0.33.0...v0.33.1) (2026-11-29)


### Bug Fixes

* **dashboard:** speed up history sorting and clarify downtime and chat stops ([#323](https://github.com/rajohan/homelab/issues/323)) ([b12f4cf](https://github.com/rajohan/homelab/commit/b12f4cfbcb1da7845d206309d8c387d19a589ae0))

## [0.33.0](https://github.com/rajohan/homelab/compare/v0.32.2...v0.33.0) (2026-11-29)


### Features

* **dashboard:** manage Home Assistant updates and restarts ([#321](https://github.com/rajohan/homelab/issues/321)) ([8af9de5](https://github.com/rajohan/homelab/commit/8af9de58d8df6e9bbe652c262cbd46b429cb9db3))

## [0.32.2](https://github.com/rajohan/homelab/compare/v0.32.1...v0.32.2) (2026-11-29)


### Dependencies

* **deps:** bump drizzle-orm from 1.0.0-rc.5 to 1.0.0-rc.6 ([#314](https://github.com/rajohan/homelab/issues/314)) ([e689a74](https://github.com/rajohan/homelab/commit/e689a749b35689932d7dca5b80dbeda66eb8b359))
* **deps:** refresh application packages and audited dependencies ([#318](https://github.com/rajohan/homelab/issues/318)) ([9a6f39f](https://github.com/rajohan/homelab/commit/9a6f39f443268b5c05e9c6a59de75e8b30836b69))
* **deps:** update Impeccable skill to 4.12.0 ([#316](https://github.com/rajohan/homelab/issues/316)) ([fa8026e](https://github.com/rajohan/homelab/commit/fa8026e7ee151a4a706db7ed3d191950d59a08bb))

## [0.32.1](https://github.com/rajohan/homelab/compare/v0.32.0...v0.32.1) (2026-11-29)


### Bug Fixes

* **dashboard:** recover Sentinel D-Bus, publish YAML pins and restore editor previews ([#310](https://github.com/rajohan/homelab/issues/310)) ([5797958](https://github.com/rajohan/homelab/commit/57979581d9d49a520ce1d3cae39fe8eeb09ad715))

## [0.32.0](https://github.com/rajohan/homelab/compare/v0.31.2...v0.32.0) (2026-11-29)


### Features

* **dashboard:** add shared Markdown editing and fix Proxmox kernel updates ([#308](https://github.com/rajohan/homelab/issues/308)) ([85199ad](https://github.com/rajohan/homelab/commit/85199add4e8138807cdab3a322fe22ceb80ee96e))

## [0.31.2](https://github.com/rajohan/homelab/compare/v0.31.1...v0.31.2) (2026-11-28)


### Bug Fixes

* **ui:** use native scroll indicators on iOS ([#306](https://github.com/rajohan/homelab/issues/306)) ([f36ead0](https://github.com/rajohan/homelab/commit/f36ead0f5c43b44d6db19599c64ad74d6416b126))

## [0.31.1](https://github.com/rajohan/homelab/compare/v0.31.0...v0.31.1) (2026-11-27)


### Bug Fixes

* **updates:** accept stable multi-part APT version upgrades ([#305](https://github.com/rajohan/homelab/issues/305)) ([7ecd46c](https://github.com/rajohan/homelab/commit/7ecd46c8df9165c75244f1b84225c38f86e5f2db))
* **updates:** admit numeric APT packaging revisions ([#303](https://github.com/rajohan/homelab/issues/303)) ([6f4c372](https://github.com/rajohan/homelab/commit/6f4c37214bf04badcdda5426026dd5cfbcae8c03))

## [0.31.0](https://github.com/rajohan/homelab/compare/v0.30.8...v0.31.0) (2026-11-27)


### Features

* **desktop:** add optional Windows startup and align dashboard headings ([#301](https://github.com/rajohan/homelab/issues/301)) ([c0e25e4](https://github.com/rajohan/homelab/commit/c0e25e472802091ee34941ade6ff885fbd40bce4))

## [0.30.8](https://github.com/rajohan/homelab/compare/v0.30.7...v0.30.8) (2026-11-26)


### Bug Fixes

* **ui:** refine mobile job history and clickable table rows ([#299](https://github.com/rajohan/homelab/issues/299)) ([863a32f](https://github.com/rajohan/homelab/commit/863a32f8b883015e99ac3ab5559ecce7442d4a0d))
* **ui:** restore row virtualization in shared tables and scroll lists ([#298](https://github.com/rajohan/homelab/issues/298)) ([efcc3d9](https://github.com/rajohan/homelab/commit/efcc3d9e2e7bb25053a9a15ed1fce7d565f4bb4e))

## [0.30.7](https://github.com/rajohan/homelab/compare/v0.30.6...v0.30.7) (2026-11-26)


### Bug Fixes

* **ui:** stabilize dashboard scrolling and keep table headers full width ([#296](https://github.com/rajohan/homelab/issues/296)) ([9494d58](https://github.com/rajohan/homelab/commit/9494d58a4d8e00b67ba70862a20fa2539c7efcf1))

## [0.30.6](https://github.com/rajohan/homelab/compare/v0.30.5...v0.30.6) (2026-11-26)


### Bug Fixes

* **dashboard:** preserve scroll position during live updates and detail actions ([#294](https://github.com/rajohan/homelab/issues/294)) ([8a7c392](https://github.com/rajohan/homelab/commit/8a7c392f4b6bc72707244a95c3bbcaf6039880b3))

## [0.30.5](https://github.com/rajohan/homelab/compare/v0.30.4...v0.30.5) (2026-11-26)


### Bug Fixes

* **dashboard:** improve notifications and worker activity ([#292](https://github.com/rajohan/homelab/issues/292)) ([7c7caa7](https://github.com/rajohan/homelab/commit/7c7caa7daeb776b9030bd90c2a84f79a01c02eee))

## [0.30.4](https://github.com/rajohan/homelab/compare/v0.30.3...v0.30.4) (2026-11-26)


### Bug Fixes

* **updates:** track the maintained IT-Tools image ([#290](https://github.com/rajohan/homelab/issues/290)) ([e81d42b](https://github.com/rajohan/homelab/commit/e81d42ba870b52f020f98b4aa9e9c2b2c3aa717a))

## [0.30.3](https://github.com/rajohan/homelab/compare/v0.30.2...v0.30.3) (2026-11-26)


### Bug Fixes

* **maintenance:** recover the system bus on Main and retry inventory publication ([#288](https://github.com/rajohan/homelab/issues/288)) ([ac28332](https://github.com/rajohan/homelab/commit/ac28332be920f50050ecacb024257536dbecb209))

## [0.30.2](https://github.com/rajohan/homelab/compare/v0.30.1...v0.30.2) (2026-11-26)


### Bug Fixes

* **mira:** use shared dialogs for Windows updates and screen access ([#286](https://github.com/rajohan/homelab/issues/286)) ([38fea26](https://github.com/rajohan/homelab/commit/38fea2668ebe597a6a948db940370cc06f7deed8))

## [0.30.1](https://github.com/rajohan/homelab/compare/v0.30.0...v0.30.1) (2026-11-26)


### Bug Fixes

* **mira:** align chat headers and integrate Windows updates ([#284](https://github.com/rajohan/homelab/issues/284)) ([eccbeef](https://github.com/rajohan/homelab/commit/eccbeef3e02b92cb618aafc8325788340e44b2c2))

## [0.30.0](https://github.com/rajohan/homelab/compare/v0.29.0...v0.30.0) (2026-11-26)


### Features

* **mira:** improve chat, desktop updates and delegated work ([#282](https://github.com/rajohan/homelab/issues/282)) ([081d976](https://github.com/rajohan/homelab/commit/081d97614da4ca77aaea0734e0ddbd4a752ba17a))

## [0.29.0](https://github.com/rajohan/homelab/compare/v0.28.0...v0.29.0) (2026-11-26)


### Features

* **mira:** integrate browser and computer controls into chat ([#280](https://github.com/rajohan/homelab/issues/280)) ([952d0b1](https://github.com/rajohan/homelab/commit/952d0b12c7d748f7a438d9985d29b04aefe199a9))

## [0.28.0](https://github.com/rajohan/homelab/compare/v0.27.1...v0.28.0) (2026-11-25)


### Features

* **dashboard:** show uptime history and continue host maintenance ([#278](https://github.com/rajohan/homelab/issues/278)) ([a7483bb](https://github.com/rajohan/homelab/commit/a7483bb11a8252dbfb69f7b9bc016c2f192b3016))

## [0.27.1](https://github.com/rajohan/homelab/compare/v0.27.0...v0.27.1) (2026-11-25)


### Bug Fixes

* **maintenance:** verify service restarts and track batch progress ([#276](https://github.com/rajohan/homelab/issues/276)) ([e868e30](https://github.com/rajohan/homelab/commit/e868e30d23fcf01ebf71cb1e156dbfc72372e7f2))

## [0.27.0](https://github.com/rajohan/homelab/compare/v0.26.1...v0.27.0) (2026-11-25)


### Features

* **maintenance:** reconcile fleet restarts and refresh release dependency checks ([#274](https://github.com/rajohan/homelab/issues/274)) ([d0008a5](https://github.com/rajohan/homelab/commit/d0008a56b67df1988514f0e213a1d780dc792511))

## [0.26.1](https://github.com/rajohan/homelab/compare/v0.26.0...v0.26.1) (2026-11-24)


### Bug Fixes

* **updates:** reconcile deployed containers and refresh Impeccable ([#272](https://github.com/rajohan/homelab/issues/272)) ([7b477bd](https://github.com/rajohan/homelab/commit/7b477bd05fcc4152c69db91a7ab2c8687a1a2f3f))

## [0.26.0](https://github.com/rajohan/homelab/compare/v0.25.0...v0.26.0) (2026-11-24)


### Features

* **dashboard:** add calendar reminders, availability history and update checks ([#270](https://github.com/rajohan/homelab/issues/270)) ([6055b20](https://github.com/rajohan/homelab/commit/6055b20fa4b7a4525fcfa0b5ffb0c2e048493244))


### Bug Fixes

* **mira:** keep Daytona qualification stable across dashboard releases ([#269](https://github.com/rajohan/homelab/issues/269)) ([97c6246](https://github.com/rajohan/homelab/commit/97c6246e9690d458fbfba328659168f29fa1999e))

## [0.25.0](https://github.com/rajohan/homelab/compare/v0.24.4...v0.25.0) (2026-11-24)


### Features

* **dashboard:** add a shared calendar and repair service update workflows ([#267](https://github.com/rajohan/homelab/issues/267)) ([d3a21ba](https://github.com/rajohan/homelab/commit/d3a21ba4f5d6e2cb76bcc1d3ce27939d65e289cc))

## [0.24.4](https://github.com/rajohan/homelab/compare/v0.24.3...v0.24.4) (2026-11-24)


### Dependencies

* **deps:** update WebView2 SDK to 1.0.4370.26 ([#265](https://github.com/rajohan/homelab/issues/265)) ([e687398](https://github.com/rajohan/homelab/commit/e687398896dae5aa10c83c2f13bc9fdee158cc65))

## [0.24.3](https://github.com/rajohan/homelab/compare/v0.24.2...v0.24.3) (2026-11-24)


### Bug Fixes

* **mira:** preserve local check results and refine task actions ([#263](https://github.com/rajohan/homelab/issues/263)) ([fda6c06](https://github.com/rajohan/homelab/commit/fda6c067be1bb53ca9e30fabc121e09d46ead482))

## [0.24.2](https://github.com/rajohan/homelab/compare/v0.24.1...v0.24.2) (2026-11-24)


### Bug Fixes

* **dashboard:** restart deleted update tasks and refine job views ([#261](https://github.com/rajohan/homelab/issues/261)) ([d19f397](https://github.com/rajohan/homelab/commit/d19f397655dd52eaf235a39a15a80da845ab98c4))

## [0.24.1](https://github.com/rajohan/homelab/compare/v0.24.0...v0.24.1) (2026-11-23)


### Bug Fixes

* **mira:** run dependency tasks on Main and polish dashboard details ([#259](https://github.com/rajohan/homelab/issues/259)) ([a5a7d6d](https://github.com/rajohan/homelab/commit/a5a7d6dc94de7f6d436ec80f234f0acc459e309b))

## [0.24.0](https://github.com/rajohan/homelab/compare/v0.23.0...v0.24.0) (2026-11-23)


### Features

* **dashboard:** improve maintenance controls and the Mira task board ([#257](https://github.com/rajohan/homelab/issues/257)) ([e3b5eb6](https://github.com/rajohan/homelab/commit/e3b5eb6ad47f4b1251305d95b3c7aaa4332f49fa))


### Dependencies

* **deps:** bump the application-minor-and-patch group with 17 updates ([#254](https://github.com/rajohan/homelab/issues/254)) ([2e88096](https://github.com/rajohan/homelab/commit/2e880961d042599828f0f9a118e381570dfd1267))

## [0.23.0](https://github.com/rajohan/homelab/compare/v0.22.0...v0.23.0) (2026-11-22)


### Features

* **dashboard:** redesign the homelab workspace and shared interface ([#252](https://github.com/rajohan/homelab/issues/252)) ([dd5e168](https://github.com/rajohan/homelab/commit/dd5e16851ff155cdef6a979d89920f2311b02836))

## [0.22.0](https://github.com/rajohan/homelab/compare/v0.21.2...v0.22.0) (2026-11-19)


### Features

* **mira:** preserve browser handover, add chat emoji and handle SSH connection refusals ([#248](https://github.com/rajohan/homelab/issues/248)) ([ffc4c6d](https://github.com/rajohan/homelab/commit/ffc4c6ded02480f477b271605c480977f1df926b))

## [0.21.2](https://github.com/rajohan/homelab/compare/v0.21.1...v0.21.2) (2026-11-19)


### Dependencies

* **deps:** use stable Bun and refresh Homelab source dependencies ([#246](https://github.com/rajohan/homelab/issues/246)) ([19637f4](https://github.com/rajohan/homelab/commit/19637f465a7263d1fd9ac0d20db5a387a5a596e4))

## [0.21.1](https://github.com/rajohan/homelab/compare/v0.21.0...v0.21.1) (2026-11-19)


### Bug Fixes

* **mira:** recover release preflight and improve browser and reviewer tools ([#244](https://github.com/rajohan/homelab/issues/244)) ([b662535](https://github.com/rajohan/homelab/commit/b6625357b458bc3ebbf119781c88b7a7e3d4a13c))

## [0.21.0](https://github.com/rajohan/homelab/compare/v0.20.3...v0.21.0) (2026-11-19)


### Features

* **mira:** share an interactive Chromium browser with native controls ([#243](https://github.com/rajohan/homelab/issues/243)) ([404b98e](https://github.com/rajohan/homelab/commit/404b98e825d2ef43944cd29967aac4f1db030a3d))


### Bug Fixes

* **mira:** preserve diagnosis after failed browser reads ([#241](https://github.com/rajohan/homelab/issues/241)) ([84ea777](https://github.com/rajohan/homelab/commit/84ea777062940124061a69f18913f4e2cd33f679))

## [0.20.3](https://github.com/rajohan/homelab/compare/v0.20.2...v0.20.3) (2026-11-18)


### Bug Fixes

* **mira:** simplify browser sessions and profile handling ([#239](https://github.com/rajohan/homelab/issues/239)) ([79d923a](https://github.com/rajohan/homelab/commit/79d923ae4131709a624f60e9c0a14d2fd08ef5d3))

## [0.20.2](https://github.com/rajohan/homelab/compare/v0.20.1...v0.20.2) (2026-11-18)


### Bug Fixes

* **release:** handle publication delays without false failures ([#237](https://github.com/rajohan/homelab/issues/237)) ([8e58489](https://github.com/rajohan/homelab/commit/8e5848970e2902718ccbd8b41f4330b2bfbf2445))

## [0.20.1](https://github.com/rajohan/homelab/compare/v0.20.0...v0.20.1) (2026-11-18)


### Bug Fixes

* **mira:** simplify access and preserve conversation continuity ([#235](https://github.com/rajohan/homelab/issues/235)) ([2a4c4b1](https://github.com/rajohan/homelab/commit/2a4c4b1db8ab371098aec31b5de466521a0bcb41))

## [0.20.0](https://github.com/rajohan/homelab/compare/v0.19.6...v0.20.0) (2026-11-18)


### Features

* **mira:** enable native images and Impeccable Live ([#233](https://github.com/rajohan/homelab/issues/233)) ([a3d906e](https://github.com/rajohan/homelab/commit/a3d906e679809716e30ca81568c4ca6dda02ab66))

## [0.19.6](https://github.com/rajohan/homelab/compare/v0.19.5...v0.19.6) (2026-11-18)


### Bug Fixes

* **mira:** honor resolved follow-up in automatic reviews ([#231](https://github.com/rajohan/homelab/issues/231)) ([d6e58a5](https://github.com/rajohan/homelab/commit/d6e58a5bc1e7435e9ae1f24a97342b71680910e5))

## [0.19.5](https://github.com/rajohan/homelab/compare/v0.19.4...v0.19.5) (2026-11-17)


### Bug Fixes

* **browser:** allow password entry during human takeover ([#228](https://github.com/rajohan/homelab/issues/228)) ([eb34c48](https://github.com/rajohan/homelab/commit/eb34c48e812a321dd9c02028743f279d1ab2946b))
* **mira:** complete native skills and simplify Codex runtime ([#229](https://github.com/rajohan/homelab/issues/229)) ([1c7400c](https://github.com/rajohan/homelab/commit/1c7400c24c512641865fe17936f3c938d5259c12))

## [0.19.4](https://github.com/rajohan/homelab/compare/v0.19.3...v0.19.4) (2026-11-17)


### Bug Fixes

* **updates:** discover skill and build dependency releases ([#226](https://github.com/rajohan/homelab/issues/226)) ([3f97cf4](https://github.com/rajohan/homelab/commit/3f97cf45f048c7ebe8d3ce6e1b8a44da34a27264))

## [0.19.3](https://github.com/rajohan/homelab/compare/v0.19.2...v0.19.3) (2026-11-17)


### Bug Fixes

* **mira:** correct chat status and add design guidance ([#224](https://github.com/rajohan/homelab/issues/224)) ([1092cd5](https://github.com/rajohan/homelab/commit/1092cd5657157287554f512f75e394f4d34b0a1a))

## [0.19.2](https://github.com/rajohan/homelab/compare/v0.19.1...v0.19.2) (2026-11-17)


### Bug Fixes

* **mira:** stabilize chat rendering and integrate voice controls ([#222](https://github.com/rajohan/homelab/issues/222)) ([5b2f30e](https://github.com/rajohan/homelab/commit/5b2f30ef4c498755707013bd85a0f80ac6a0a545))

## [0.19.1](https://github.com/rajohan/homelab/compare/v0.19.0...v0.19.1) (2026-11-17)


### Bug Fixes

* **homelab:** complete shared-image rollout and finish chat replies promptly ([#220](https://github.com/rajohan/homelab/issues/220)) ([c7c9a45](https://github.com/rajohan/homelab/commit/c7c9a45b9b41835e523c12d41459087f13512a71))

## [0.19.0](https://github.com/rajohan/homelab/compare/v0.18.2...v0.19.0) (2026-11-17)


### Features

* **mira:** simplify delivery and add recoverable chat and voice ([#217](https://github.com/rajohan/homelab/issues/217)) ([1547c4c](https://github.com/rajohan/homelab/commit/1547c4c3cb8e84b6bd57a7f3c096673a19f16a1a))


### Dependencies

* **deps:** bump the application-minor-and-patch group with 10 updates ([#219](https://github.com/rajohan/homelab/issues/219)) ([3eea1d6](https://github.com/rajohan/homelab/commit/3eea1d65a71a5198a3d56afb5592dc6f74d68313))

## [0.18.2](https://github.com/rajohan/homelab/compare/v0.18.1...v0.18.2) (2026-11-16)


### Bug Fixes

* **mira:** compact chat requests and sort run history ([#213](https://github.com/rajohan/homelab/issues/213)) ([b578549](https://github.com/rajohan/homelab/commit/b578549b68f413a4988b74e08ee93a450ca4f836))
* **mira:** honor live permissions for code jobs and tested draft PRs ([#212](https://github.com/rajohan/homelab/issues/212)) ([471adf4](https://github.com/rajohan/homelab/commit/471adf4ce5e6d137aa9389a835fa223c7e01e6de))
* **mira:** remove duplicate dialog close actions ([#214](https://github.com/rajohan/homelab/issues/214)) ([b8caadc](https://github.com/rajohan/homelab/commit/b8caadc397b6d4e288e506ba6dd208c11659e6dc))
* **mira:** run independent chats and automations concurrently ([#216](https://github.com/rajohan/homelab/issues/216)) ([1ece6ad](https://github.com/rajohan/homelab/commit/1ece6adf39190c753a2ce0a27ec1733b371874d0))

## [0.18.1](https://github.com/rajohan/homelab/compare/v0.18.0...v0.18.1) (2026-11-16)


### Bug Fixes

* **mira:** stabilize chat activity and clarify files and provider quotas ([#210](https://github.com/rajohan/homelab/issues/210)) ([2ef2607](https://github.com/rajohan/homelab/commit/2ef26078411ed072dac089a799c9443cd51eb31d))

## [0.18.0](https://github.com/rajohan/homelab/compare/v0.17.0...v0.18.0) (2026-11-16)


### Features

* **mira:** keep approvals and questions in the chat composer ([#206](https://github.com/rajohan/homelab/issues/206)) ([01eb0b5](https://github.com/rajohan/homelab/commit/01eb0b55bcd5fbf94ccc86fd9dc855f1a5f06f5a))


### Bug Fixes

* **mira:** format file previews and share file type icons ([#207](https://github.com/rajohan/homelab/issues/207)) ([e0d58ad](https://github.com/rajohan/homelab/commit/e0d58ad6f599b9c0f52e4e89a2ef3c34ea44651e))
* **mira:** format file previews and share file type icons ([#207](https://github.com/rajohan/homelab/issues/207)) ([96e38b4](https://github.com/rajohan/homelab/commit/96e38b4e76c6b928f426e0a8560f2efc65964ba2))
* **mira:** keep chat activity and attachments complete ([#209](https://github.com/rajohan/homelab/issues/209)) ([f1c0c19](https://github.com/rajohan/homelab/commit/f1c0c196867b2606d7b7aa366cd46c712fc7aae5))


### Dependencies

* **deps:** bump the application-minor-and-patch group with 21 updates ([#205](https://github.com/rajohan/homelab/issues/205)) ([ebe6dea](https://github.com/rajohan/homelab/commit/ebe6deaf15bbd441a955f8a567300fc85d812b7f))

## [0.17.0](https://github.com/rajohan/homelab/compare/v0.16.6...v0.17.0) (2026-11-15)


### Features

* **mira:** add host administration and clarify chat activity ([#203](https://github.com/rajohan/homelab/issues/203)) ([bbf936e](https://github.com/rajohan/homelab/commit/bbf936ea155466b1ee6b857effffd3fcf5170cd9))

## [0.16.6](https://github.com/rajohan/homelab/compare/v0.16.5...v0.16.6) (2026-11-15)


### Bug Fixes

* **mira:** defer context inspection until a new thread has input ([#201](https://github.com/rajohan/homelab/issues/201)) ([4cbd5d8](https://github.com/rajohan/homelab/commit/4cbd5d8e676554d0a41bcb1165f643c8142b38d9))

## [0.16.5](https://github.com/rajohan/homelab/compare/v0.16.4...v0.16.5) (2026-11-15)


### Bug Fixes

* **dashboard:** repair deployment, retention and Mira history ([#199](https://github.com/rajohan/homelab/issues/199)) ([683864e](https://github.com/rajohan/homelab/commit/683864e32c9d4f9096e60da5585c238d50db247c))

## [0.16.4](https://github.com/rajohan/homelab/compare/v0.16.3...v0.16.4) (2026-11-15)


### Bug Fixes

* **mira:** preserve long conversations while retiring visual history ([#196](https://github.com/rajohan/homelab/issues/196)) ([0246cc4](https://github.com/rajohan/homelab/commit/0246cc4006a295e973e905b39fa91c1efe7ff247))
* **updates:** refresh installed dependencies after host jobs ([#198](https://github.com/rajohan/homelab/issues/198)) ([19d8be6](https://github.com/rajohan/homelab/commit/19d8be6124d59d49f52823725dd434f86370d312))

## [0.16.3](https://github.com/rajohan/homelab/compare/v0.16.2...v0.16.3) (2026-11-11)


### Bug Fixes

* **mira:** let chat work continue until finished or stopped ([#194](https://github.com/rajohan/homelab/issues/194)) ([db1aab4](https://github.com/rajohan/homelab/commit/db1aab4f77bbd1eae2b117baee1be09c9a6b958e))

## [0.16.2](https://github.com/rajohan/homelab/compare/v0.16.1...v0.16.2) (2026-11-11)


### Bug Fixes

* **mira:** keep computer work running and improve chat navigation ([#192](https://github.com/rajohan/homelab/issues/192)) ([3742050](https://github.com/rajohan/homelab/commit/3742050cf68f44de79e1b3203efb7bb45e56f949))

## [0.16.1](https://github.com/rajohan/homelab/compare/v0.16.0...v0.16.1) (2026-11-09)


### Dependencies

* **deps:** bump the application-minor-and-patch group with 20 updates ([#188](https://github.com/rajohan/homelab/issues/188)) ([d144d44](https://github.com/rajohan/homelab/commit/d144d440bc8f824fd3dca97e54bdee36fd784434))
* **deps:** use pinned Bun Canary lint and formatting ([#191](https://github.com/rajohan/homelab/issues/191)) ([97cb0d6](https://github.com/rajohan/homelab/commit/97cb0d6df83d8f38a7006abdb65e51f9688da6b7))

## [0.16.0](https://github.com/rajohan/homelab/compare/v0.15.1...v0.16.0) (2026-11-05)


### Features

* **mira:** browse home network sites with chat permissions ([#187](https://github.com/rajohan/homelab/issues/187)) ([fcae202](https://github.com/rajohan/homelab/commit/fcae2028432fb59e6d36f6e1bcc31928184938a5))
* **mira:** search and browse the public web with Chat permissions ([#185](https://github.com/rajohan/homelab/issues/185)) ([a7f7c2a](https://github.com/rajohan/homelab/commit/a7f7c2a7be5fde4a5eb06f31136d8527e6878c65))

## [0.15.1](https://github.com/rajohan/homelab/compare/v0.15.0...v0.15.1) (2026-11-03)


### Bug Fixes

* **mira:** recover game capture and refresh deployed package status ([#183](https://github.com/rajohan/homelab/issues/183)) ([05f4422](https://github.com/rajohan/homelab/commit/05f4422e9f532b4b51f09592fc3a8ab60de6dc2f))

## [0.15.0](https://github.com/rajohan/homelab/compare/v0.14.0...v0.15.0) (2026-11-02)


### Features

* **computer:** add explicitly approved desktop sharing ([#181](https://github.com/rajohan/homelab/issues/181)) ([45e4933](https://github.com/rajohan/homelab/commit/45e49336ec3c07a206601831534f29e7875061a1))
* **computer:** retain conversation access and unify Windows controls ([#179](https://github.com/rajohan/homelab/issues/179)) ([a5cc1a3](https://github.com/rajohan/homelab/commit/a5cc1a3b6c1a419d5c5793f3909bb872b0a06af9))
* **mira:** bundle versioned identity and operating instructions ([#178](https://github.com/rajohan/homelab/issues/178)) ([b0cbd9f](https://github.com/rajohan/homelab/commit/b0cbd9fb1c2f6d25328b1bcdd0294fae6ce0cf21))
* **mira:** continue explicitly requested live assistance ([#182](https://github.com/rajohan/homelab/issues/182)) ([135825d](https://github.com/rajohan/homelab/commit/135825d3dc865b1da3f972a09d8111dd5cb39f00))


### Bug Fixes

* **mira:** support live guidance and separate chat replies ([#176](https://github.com/rajohan/homelab/issues/176)) ([56ece9f](https://github.com/rajohan/homelab/commit/56ece9fcfd55134491fccdb333d230af56ea5ef9))
* **ui:** adapt shared layouts and make navigation collapsible ([#180](https://github.com/rajohan/homelab/issues/180)) ([2d1d804](https://github.com/rajohan/homelab/commit/2d1d8043cebbdd387c179315b10be3aa75b64d83))


### Dependencies

* **deps:** bump the application-minor-and-patch group with 18 updates ([#175](https://github.com/rajohan/homelab/issues/175)) ([fa96403](https://github.com/rajohan/homelab/commit/fa9640377c16fa5f08e08e74f2873735785c4b0c))
* **deps:** bump unpdf from 1.9.1 to 2.1.0 in the application-major group across 1 directory ([#174](https://github.com/rajohan/homelab/issues/174)) ([2b75195](https://github.com/rajohan/homelab/commit/2b75195b7a06d2789fb7b1499d0f883c8a8f86fa))

## [0.14.0](https://github.com/rajohan/homelab/compare/v0.13.0...v0.14.0) (2026-11-01)


### Features

* **mira:** update Main code runtime with Homelab releases ([#173](https://github.com/rajohan/homelab/issues/173)) ([b8257f4](https://github.com/rajohan/homelab/commit/b8257f45147155bb73dc5d816fa46b7914248153))


### Bug Fixes

* **mira:** refresh shared state and remember sign-ins ([#171](https://github.com/rajohan/homelab/issues/171)) ([27c8470](https://github.com/rajohan/homelab/commit/27c8470442e3b9c3ee017b09868e85b657c78fa9))

## [0.13.0](https://github.com/rajohan/homelab/compare/v0.12.0...v0.13.0) (2026-11-01)


### Features

* **dashboard:** support iPhone home-screen installation ([#160](https://github.com/rajohan/homelab/issues/160)) ([788889d](https://github.com/rajohan/homelab/commit/788889dc7cd9ca4d7b4de3bde20ad45cb850dcaf))
* **mira:** add browser tabs to shared Chat controls ([#169](https://github.com/rajohan/homelab/issues/169)) ([2621192](https://github.com/rajohan/homelab/commit/26211921ae9802e3c83ef14017484958e59b87aa))
* **mira:** add isolated local code execution ([#162](https://github.com/rajohan/homelab/issues/162)) ([754f243](https://github.com/rajohan/homelab/commit/754f243bb772d4c2d53cbfa1869e9f769bedb2c4))
* **mira:** add optional automatic task start ([#168](https://github.com/rajohan/homelab/issues/168)) ([1809abe](https://github.com/rajohan/homelab/commit/1809abecd6764e400196fe2d9b69546e64ff256c))
* **mira:** add per-conversation permission modes ([#167](https://github.com/rajohan/homelab/issues/167)) ([c1793d6](https://github.com/rajohan/homelab/commit/c1793d6851fcbe73474c54d6ea7951cb69c881cd))
* **mira:** add subscription model choices to chat and automations ([#157](https://github.com/rajohan/homelab/issues/157)) ([9875338](https://github.com/rajohan/homelab/commit/9875338ac31f2f6fa7f365974c7f905138a48c9c))
* **mira:** choose Main or Daytona for code jobs ([#165](https://github.com/rajohan/homelab/issues/165)) ([7cb64e2](https://github.com/rajohan/homelab/commit/7cb64e20b0a9308b51f8b757aa7795f8df8416a0))
* **mira:** improve the whole repository on Main or Daytona ([#166](https://github.com/rajohan/homelab/issues/166)) ([138d148](https://github.com/rajohan/homelab/commit/138d148267ee08b4be9d767784c5dab6f026fa20))
* **mira:** maintain memory across conversations ([#161](https://github.com/rajohan/homelab/issues/161)) ([82e8fa3](https://github.com/rajohan/homelab/commit/82e8fa358e9566be4fb2ffe344b1d7fcdbc7de5b))
* **mira:** queue reviewed local code checks ([#164](https://github.com/rajohan/homelab/issues/164)) ([31bb47b](https://github.com/rajohan/homelab/commit/31bb47b5d69752d4b026574f23de5da836d47764))
* **mira:** share the dashboard with the Windows app ([#170](https://github.com/rajohan/homelab/issues/170)) ([6f39715](https://github.com/rajohan/homelab/commit/6f39715f0758cf060a08b892e35494b41dc6ee2b))


### Bug Fixes

* **mira:** retrieve earlier context after provider changes ([#163](https://github.com/rajohan/homelab/issues/163)) ([673ddb0](https://github.com/rajohan/homelab/commit/673ddb0bccc8f7fddcfc610bd534f39cebd9984c))

## [0.12.0](https://github.com/rajohan/homelab/compare/v0.11.1...v0.12.0) (2026-10-31)


### Features

* **mira:** steer and resume task work from board changes ([#155](https://github.com/rajohan/homelab/issues/155)) ([bca7fca](https://github.com/rajohan/homelab/commit/bca7fca504c32acd28391795f852ba45d2428be2))


### Bug Fixes

* **mira:** complete browser controls and cutover configuration ([#156](https://github.com/rajohan/homelab/issues/156)) ([932f5a8](https://github.com/rajohan/homelab/commit/932f5a882c3a3bde235cacee4880020d1bba47cb))
* **mira:** guard dialog data while loading ([#153](https://github.com/rajohan/homelab/issues/153)) ([1493771](https://github.com/rajohan/homelab/commit/149377136326a1fe54ff1319ec9532d05d51b96d))

## [0.11.1](https://github.com/rajohan/homelab/compare/v0.11.0...v0.11.1) (2026-10-31)


### Bug Fixes

* **mira:** preserve boundaries between streamed messages ([#152](https://github.com/rajohan/homelab/issues/152)) ([da05dc0](https://github.com/rajohan/homelab/commit/da05dc0863b991d757260de718da27965b2109aa))
* **mira:** use idle cleanup for Daytona jobs ([#150](https://github.com/rajohan/homelab/issues/150)) ([3efebe2](https://github.com/rajohan/homelab/commit/3efebe2da024b7b0e74e558a645ecdfb8f3b2adc))

## [0.11.0](https://github.com/rajohan/homelab/compare/v0.10.1...v0.11.0) (2026-10-31)


### Features

* **releases:** coordinate Auth and Mira deployment ([#149](https://github.com/rajohan/homelab/issues/149)) ([2e1b7a7](https://github.com/rajohan/homelab/commit/2e1b7a74e6f3359c6989b870657c3e365d74c305))


### Bug Fixes

* **mira:** use the private Homelab address in the Windows app ([#147](https://github.com/rajohan/homelab/issues/147)) ([9acd871](https://github.com/rajohan/homelab/commit/9acd87116b016e4f0b286fb88312cfaadcc982a8))

## [0.10.1](https://github.com/rajohan/homelab/compare/v0.10.0...v0.10.1) (2026-10-31)


### Bug Fixes

* **dashboard:** restore chat loading and align Mira UI states ([#145](https://github.com/rajohan/homelab/issues/145)) ([ebd6c66](https://github.com/rajohan/homelab/commit/ebd6c6647946ecff7573dd00faf8a1f9ecdf1adb))

## [0.10.0](https://github.com/rajohan/homelab/compare/v0.9.0...v0.10.0) (2026-10-31)


### Features

* **mira:** add account-owned computer pairing ([#92](https://github.com/rajohan/homelab/issues/92)) ([a13a655](https://github.com/rajohan/homelab/commit/a13a6558388733c0718b8d345c1dbe1eb9c5df40))
* **mira:** add bounded companion command transport ([#100](https://github.com/rajohan/homelab/issues/100)) ([e520e1d](https://github.com/rajohan/homelab/commit/e520e1d517243719e40618bb77231c5a4c0b684e))
* **mira:** add bounded Daytona command and artifact transport ([#76](https://github.com/rajohan/homelab/issues/76)) ([be92850](https://github.com/rajohan/homelab/commit/be92850311308f231f3880fae9b3211ac502bd69))
* **mira:** add bounded Homelab checks in Daytona snapshots ([#79](https://github.com/rajohan/homelab/issues/79)) ([72ba092](https://github.com/rajohan/homelab/commit/72ba092a771f3769f5777841767fd63c8b47bddf))
* **mira:** add bounded native browser downloads ([#139](https://github.com/rajohan/homelab/issues/139)) ([2919a63](https://github.com/rajohan/homelab/commit/2919a63cac0d5905b9a34832248444492663f649))
* **mira:** add durable chat tasks and automation workspace ([#62](https://github.com/rajohan/homelab/issues/62)) ([19120a1](https://github.com/rajohan/homelab/commit/19120a188fa164a633f1d9af129f05b6f50fae5f))
* **mira:** add explicit automatic frontend improvement policy ([#85](https://github.com/rajohan/homelab/issues/85)) ([13a2bbc](https://github.com/rajohan/homelab/commit/13a2bbc0039155cbc0f75f470c83c97be3586f81))
* **mira:** add isolated browser adapter ([#124](https://github.com/rajohan/homelab/issues/124)) ([927588b](https://github.com/rajohan/homelab/commit/927588b75b28f272cde928aeda2d3ae5cba2fced))
* **mira:** add isolated Codex runtime qualification ([#60](https://github.com/rajohan/homelab/issues/60)) ([3201c09](https://github.com/rajohan/homelab/commit/3201c09a26aec6194a52d5564367308cf3cd7f40))
* **mira:** add observed Windows element input ([#121](https://github.com/rajohan/homelab/issues/121)) ([0e398ed](https://github.com/rajohan/homelab/commit/0e398edfa971e1ea2c0c4fa4df184d9696384283))
* **mira:** add optional Windows startup at sign-in ([#112](https://github.com/rajohan/homelab/issues/112)) ([4d23f38](https://github.com/rajohan/homelab/commit/4d23f3846d48e2343e1aad75df54b9cfdc6483f0))
* **mira:** add pause-aware AgentMail integration ([#63](https://github.com/rajohan/homelab/issues/63)) ([ea5e886](https://github.com/rajohan/homelab/commit/ea5e8867447389b08eda7dc9f17cb542c2ec3f56))
* **mira:** add per-user Windows installer ([#108](https://github.com/rajohan/homelab/issues/108)) ([ff08705](https://github.com/rajohan/homelab/commit/ff08705f609e327014dd4b2191e91a34530bf0c4))
* **mira:** add private browser preview and human takeover ([#135](https://github.com/rajohan/homelab/issues/135)) ([5622097](https://github.com/rajohan/homelab/commit/5622097700d4f5ec404b1c9b97928696302f0f2c))
* **mira:** add private computer companion and pairing controls ([#93](https://github.com/rajohan/homelab/issues/93)) ([6761c01](https://github.com/rajohan/homelab/commit/6761c01788e4aa6cd1f29b9a50990fb1eaad7338))
* **mira:** add reviewed Daytona jobs and dashboard ([#77](https://github.com/rajohan/homelab/issues/77)) ([0a575da](https://github.com/rajohan/homelab/commit/0a575da4c704b41a8d9a16176ddd84dfc0af3b0c))
* **mira:** add reviewed email attachments ([#66](https://github.com/rajohan/homelab/issues/66)) ([c865fa8](https://github.com/rajohan/homelab/commit/c865fa80febf7ff9f979b880584c829c68a3583d))
* **mira:** add reviewed GitHub publication adapter ([#82](https://github.com/rajohan/homelab/issues/82)) ([7ebabfc](https://github.com/rajohan/homelab/commit/7ebabfcda52498bd19eefc61e3cc28394185dedb))
* **mira:** add reviewed here.now publishing ([#71](https://github.com/rajohan/homelab/issues/71)) ([aae9709](https://github.com/rajohan/homelab/commit/aae9709c29e1ef24ea0b4ecb74d5a308749be963))
* **mira:** add reviewed mail drafts and durable delivery ([#65](https://github.com/rajohan/homelab/issues/65)) ([1dca7c3](https://github.com/rajohan/homelab/commit/1dca7c3b2cbb4cf8da16e2dbcea935a3919c5c1e))
* **mira:** add reviewed skill catalog and independent controls ([#88](https://github.com/rajohan/homelab/issues/88)) ([233489e](https://github.com/rajohan/homelab/commit/233489e892e4a4f365c0a1de913d6faaee734f5a))
* **mira:** add scoped here.now metadata reads ([#70](https://github.com/rajohan/homelab/issues/70)) ([f576500](https://github.com/rajohan/homelab/commit/f5765001abcd40712dc9e787d21560640a0c4f35))
* **mira:** add scoped Moltbook reads and pause controls ([#69](https://github.com/rajohan/homelab/issues/69)) ([cb7e145](https://github.com/rajohan/homelab/commit/cb7e145b050438e5a6d5c647eac00c2953542b84))
* **mira:** add Windows connection window and system tray ([#107](https://github.com/rajohan/homelab/issues/107)) ([262870b](https://github.com/rajohan/homelab/commit/262870b05294b42c2abc447b82865f3958b68a4e))
* **mira:** add Windows downloads and client update status ([#109](https://github.com/rajohan/homelab/issues/109)) ([bbdc18a](https://github.com/rajohan/homelab/commit/bbdc18ae3a9cc0ee737ce7e77999f6ac07cc4e49))
* **mira:** add Windows local consent host ([#96](https://github.com/rajohan/homelab/issues/96)) ([d7fe84f](https://github.com/rajohan/homelab/commit/d7fe84f8837053e61eddd39dbb08eb76962f5105))
* **mira:** authenticate and verify Windows update downloads ([#110](https://github.com/rajohan/homelab/issues/110)) ([6e03de1](https://github.com/rajohan/homelab/commit/6e03de1945a1c7bdb6f1b8f895ca5726074063fd))
* **mira:** bind browser grants to owned runs ([#129](https://github.com/rajohan/homelab/issues/129)) ([4a3b426](https://github.com/rajohan/homelab/commit/4a3b426213833b355fcce6c202ba2d33cdd24e01))
* **mira:** bind computer access to explicit run permissions ([#94](https://github.com/rajohan/homelab/issues/94)) ([c3007f2](https://github.com/rajohan/homelab/commit/c3007f2b1dac134e546c59f51bf750c1496e7691))
* **mira:** bind local consent to computer sessions ([#97](https://github.com/rajohan/homelab/issues/97)) ([7f56d35](https://github.com/rajohan/homelab/commit/7f56d35645a3eb3245b166fe9486ed105c8c13dc))
* **mira:** compose the installed Windows companion ([#104](https://github.com/rajohan/homelab/issues/104)) ([d1fe92f](https://github.com/rajohan/homelab/commit/d1fe92f82e0b112106b5bfc98af2f46d6bb49d9a))
* **mira:** confirm attachment uploads in browser control ([#138](https://github.com/rajohan/homelab/issues/138)) ([fb74187](https://github.com/rajohan/homelab/commit/fb741872e48e699a52ee19450cbfa3440b008a78))
* **mira:** connect durable browser ownership to Docker recovery ([#132](https://github.com/rajohan/homelab/issues/132)) ([20a122a](https://github.com/rajohan/homelab/commit/20a122ad8da363fd9959e73427b04d6388d0fac1))
* **mira:** connect isolated browser host to chat ([#133](https://github.com/rajohan/homelab/issues/133)) ([40f84a2](https://github.com/rajohan/homelab/commit/40f84a2303293cc7c080e83e6dd58cfdbfe1afd8))
* **mira:** connect the private browser transport ([#126](https://github.com/rajohan/homelab/issues/126)) ([da2e878](https://github.com/rajohan/homelab/commit/da2e878fb03da3964b1913bf88036be0d2d7519c))
* **mira:** contain browser process lifetimes ([#125](https://github.com/rajohan/homelab/issues/125)) ([35eb643](https://github.com/rajohan/homelab/commit/35eb643236e283df95a608590c1160f440564936))
* **mira:** control computer access from Chat ([#103](https://github.com/rajohan/homelab/issues/103)) ([6eee060](https://github.com/rajohan/homelab/commit/6eee0600f2814bd3bcf8bce86ac1cb63b57b11e5))
* **mira:** create owned conversation artifacts ([#72](https://github.com/rajohan/homelab/issues/72)) ([f20ecf5](https://github.com/rajohan/homelab/commit/f20ecf503c469a445b1e0fb9f6253614cad57c1a))
* **mira:** deliver private computer tool results ([#102](https://github.com/rajohan/homelab/issues/102)) ([d4e9900](https://github.com/rajohan/homelab/commit/d4e9900d4baeed699514a4ec91da71efe490fb84))
* **mira:** distribute qualified Windows companion archives ([#105](https://github.com/rajohan/homelab/issues/105)) ([8e1cc0d](https://github.com/rajohan/homelab/commit/8e1cc0def070774837aa58fc6f7d30338c837621))
* **mira:** draft and review replies in existing email threads ([#67](https://github.com/rajohan/homelab/issues/67)) ([876b9d9](https://github.com/rajohan/homelab/commit/876b9d90cdc49740aaba50b4647823daceeef7c4))
* **mira:** enforce local computer consent and view-only access ([#95](https://github.com/rajohan/homelab/issues/95)) ([2b54583](https://github.com/rajohan/homelab/commit/2b54583f00fb5940a37f06a8b60418c25a7ba752))
* **mira:** import selected received email attachments ([#68](https://github.com/rajohan/homelab/issues/68)) ([ade2e10](https://github.com/rajohan/homelab/commit/ade2e100de75594c7e84b36bd5ea089133932c47))
* **mira:** inspect and prepare bounded code edits in Daytona ([#81](https://github.com/rajohan/homelab/issues/81)) ([7def46c](https://github.com/rajohan/homelab/commit/7def46c71c0a9488233600f572ec491d1ab3e259))
* **mira:** inspect GitHub work and source before proposing changes ([#84](https://github.com/rajohan/homelab/issues/84)) ([7cb4e6f](https://github.com/rajohan/homelab/commit/7cb4e6ff277cc3aa9130be38550f1c10fad47518))
* **mira:** isolate browser web access behind verified proxies ([#134](https://github.com/rajohan/homelab/issues/134)) ([35b5365](https://github.com/rajohan/homelab/commit/35b5365af515019efd567f665c0f2d02ce27b0f7))
* **mira:** own computer consent work per connection ([#99](https://github.com/rajohan/homelab/issues/99)) ([3a4ccc8](https://github.com/rajohan/homelab/commit/3a4ccc883e4ddca0bfef1e639c95f3865ddcd78d))
* **mira:** package the isolated browser runtime ([#128](https://github.com/rajohan/homelab/issues/128)) ([6332bcf](https://github.com/rajohan/homelab/commit/6332bcfea864d935401b618bb7eaf480869b6730))
* **mira:** package the supervised Windows computer worker ([#98](https://github.com/rajohan/homelab/issues/98)) ([fade644](https://github.com/rajohan/homelab/commit/fade6447004bfdac0d5fdf52c22b49910c7cba14))
* **mira:** persist owned browser profiles ([#136](https://github.com/rajohan/homelab/issues/136)) ([eb7afab](https://github.com/rajohan/homelab/commit/eb7afabcc58cd962f2b1857e5ca574ee2f9636fa))
* **mira:** qualify bounded Daytona sandbox lifecycle ([#75](https://github.com/rajohan/homelab/issues/75)) ([fdf6e22](https://github.com/rajohan/homelab/commit/fdf6e2220c209cf00c2b170ee9e472f8f2dbdb24))
* **mira:** qualify bounded native computer input ([#90](https://github.com/rajohan/homelab/issues/90)) ([e11b3aa](https://github.com/rajohan/homelab/commit/e11b3aaf068ae6bf3c99a7e174abf7dbe96ecfef))
* **mira:** qualify bounded visual tool responses ([#89](https://github.com/rajohan/homelab/issues/89)) ([f9599a9](https://github.com/rajohan/homelab/commit/f9599a9fb69a83b5facd9b493dc1afc77295eb93))
* **mira:** queue private computer commands once ([#101](https://github.com/rajohan/homelab/issues/101)) ([053ff6b](https://github.com/rajohan/homelab/commit/053ff6b7d40a8af16c3ae8d09be5eb79873fbc47))
* **mira:** queue reviewed GitHub code proposals ([#83](https://github.com/rajohan/homelab/issues/83)) ([a336b22](https://github.com/rajohan/homelab/commit/a336b2299a96f1ef0d6b77ad6604e4d4c4e9f985))
* **mira:** read Moltbook activity and comment threads ([#73](https://github.com/rajohan/homelab/issues/73)) ([5cc6386](https://github.com/rajohan/homelab/commit/5cc6386f4f8df9267101ef35ef09c7ff0449f735))
* **mira:** recover unresolved Daytona cleanup ([#78](https://github.com/rajohan/homelab/issues/78)) ([58acdf3](https://github.com/rajohan/homelab/commit/58acdf30dbdbf4afefbff2d6855f94f771b7cc7f))
* **mira:** review and deliver Moltbook posts and replies ([#74](https://github.com/rajohan/homelab/issues/74)) ([016cee0](https://github.com/rajohan/homelab/commit/016cee0a7b7518684f7e7d2b3d0b9c214176d22b))
* **mira:** run fixed browser worker commands ([#127](https://github.com/rajohan/homelab/issues/127)) ([07c8b56](https://github.com/rajohan/homelab/commit/07c8b567407b9979ca0f85d9c5363b12263274cb))
* **mira:** save confirmed browser downloads in Chat ([#140](https://github.com/rajohan/homelab/issues/140)) ([2618475](https://github.com/rajohan/homelab/commit/2618475755fa192c2698751ff015d7ece11f61f3))
* **mira:** stage approved native browser uploads ([#137](https://github.com/rajohan/homelab/issues/137)) ([b85ee6d](https://github.com/rajohan/homelab/commit/b85ee6dc30a91f2f5b3f4e5cf7bb927c624ff518))
* **mira:** start and continue linked task work ([#64](https://github.com/rajohan/homelab/issues/64)) ([4aca6d3](https://github.com/rajohan/homelab/commit/4aca6d3c432261deeb5bdb935ede1790ed2c11a5))
* **mira:** supervise browser access lifetimes ([#130](https://github.com/rajohan/homelab/issues/130)) ([28d4b47](https://github.com/rajohan/homelab/commit/28d4b47676fd027566906c8251a17c44d8810163))
* **mira:** supervise native computer processes ([#91](https://github.com/rajohan/homelab/issues/91)) ([5d2a18f](https://github.com/rajohan/homelab/commit/5d2a18f5829b48ec8e2da930ed0d1ab4807bbf11))
* **mira:** track durable browser process ownership ([#131](https://github.com/rajohan/homelab/issues/131)) ([46951a7](https://github.com/rajohan/homelab/commit/46951a77c4de6583b9204147bfc680fccd65486e))
* **mira:** update the Windows app from its private pairing ([#111](https://github.com/rajohan/homelab/issues/111)) ([c2d29f2](https://github.com/rajohan/homelab/commit/c2d29f21f0ec5271d8a67b4fecf253678af4bb3c))
* **updates:** add automatic deployment policies ([#142](https://github.com/rajohan/homelab/issues/142)) ([2bd6c42](https://github.com/rajohan/homelab/commit/2bd6c422dc648550ce821d23ad2176d631af937e))
* **updates:** deploy verified Homelab releases ([#141](https://github.com/rajohan/homelab/issues/141)) ([414802c](https://github.com/rajohan/homelab/commit/414802cff30b796e4d76d05ef57a20caedd01dcd))


### Bug Fixes

* honor backup certificate authority configuration ([#144](https://github.com/rajohan/homelab/issues/144)) ([0516ef4](https://github.com/rajohan/homelab/commit/0516ef460e4a36ec22c3218cdf3237d728e3de4b))
* **mira:** allow screenshot completions through private transport ([#115](https://github.com/rajohan/homelab/issues/115)) ([d6d34a9](https://github.com/rajohan/homelab/commit/d6d34a945d497e213c6797cc9e96739f9a6a8d42))
* **mira:** honor the Windows capture metadata contract ([#118](https://github.com/rajohan/homelab/issues/118)) ([89a60ae](https://github.com/rajohan/homelab/commit/89a60ae1c92b96974aebb03bdbe762645504d181))
* **mira:** include the code-mode host in runtime images ([#114](https://github.com/rajohan/homelab/issues/114)) ([e2cfceb](https://github.com/rajohan/homelab/commit/e2cfceb314ff092a75efc5b90581c175ff35aeba))
* **mira:** isolate Windows view-only capture ([#120](https://github.com/rajohan/homelab/issues/120)) ([840d41d](https://github.com/rajohan/homelab/commit/840d41d215b76d41a21521334e03ba8e542a2d99))
* **mira:** qualify private deployment and integration wiring ([#113](https://github.com/rajohan/homelab/issues/113)) ([d7ccdda](https://github.com/rajohan/homelab/commit/d7ccddabf95381aedfaa9814ca4eba8e2b2fb0d2))
* **ui:** pad the favicon and share it with Windows ([#106](https://github.com/rajohan/homelab/issues/106)) ([a2ee17e](https://github.com/rajohan/homelab/commit/a2ee17efd23cd8c9f41854ba8636dcc0e5d75d24))
* **updates:** preserve browser access across release deployments ([#143](https://github.com/rajohan/homelab/issues/143)) ([7dd7e67](https://github.com/rajohan/homelab/commit/7dd7e67dc5706e65e6fc63652cf1959cf020d9c6))


### Dependencies

* **deps:** bump the application-minor-and-patch group across 1 directory with 7 updates ([#86](https://github.com/rajohan/homelab/issues/86)) ([47af9c4](https://github.com/rajohan/homelab/commit/47af9c4b24cde585eb85fd928cbc66175e1a0577))
* **deps:** update eslint-plugin-jsdoc to 65.4.2 ([#117](https://github.com/rajohan/homelab/issues/117)) ([5853197](https://github.com/rajohan/homelab/commit/58531974b7836e25cc9fd0a9aca0d40c2bf771e3))

## [0.9.0](https://github.com/rajohan/homelab/compare/v0.8.1...v0.9.0) (2026-10-23)


### Features

* **dashboard:** organize restarts and constrain modal height ([#58](https://github.com/rajohan/homelab/issues/58)) ([76f53df](https://github.com/rajohan/homelab/commit/76f53df1e7ef2dcc890a6b6955258bf4ba5cfe0a))

## [0.8.1](https://github.com/rajohan/homelab/compare/v0.8.0...v0.8.1) (2026-10-23)


### Bug Fixes

* **dashboard:** complete restart setup and maintenance presentation ([#56](https://github.com/rajohan/homelab/issues/56)) ([723c552](https://github.com/rajohan/homelab/commit/723c552d88d7448eeaa120f1e55a5f409623c43d))

## [0.8.0](https://github.com/rajohan/homelab/compare/v0.7.12...v0.8.0) (2026-10-23)


### Features

* **dashboard:** reserve light-job capacity and improve maintenance visibility ([#54](https://github.com/rajohan/homelab/issues/54)) ([caed6fd](https://github.com/rajohan/homelab/commit/caed6fd90100fe1843c331d022be18ec9f0ea1ae))

## [0.7.12](https://github.com/rajohan/homelab/compare/v0.7.11...v0.7.12) (2026-10-22)


### Bug Fixes

* **deps:** refresh application dependencies and Bun runtime ([319f8cb](https://github.com/rajohan/homelab/commit/319f8cb38d225d939ba78c769e58631dbd060de7))


### Dependencies

* **deps:** update Bun and Drizzle, release dependency updates ([#53](https://github.com/rajohan/homelab/issues/53)) ([76df33d](https://github.com/rajohan/homelab/commit/76df33d3c20a9d72fc9dc6d18bb62accb1a91816))

## [0.7.11](https://github.com/rajohan/homelab/compare/v0.7.10...v0.7.11) (2026-09-28)


### Bug Fixes

* **dashboard:** verify Nextcloud updates through local HTTP ([#46](https://github.com/rajohan/homelab/issues/46)) ([f36e49e](https://github.com/rajohan/homelab/commit/f36e49e19362103a87f90528f8112bedb2aabd5c))

## [0.7.10](https://github.com/rajohan/homelab/compare/v0.7.9...v0.7.10) (2026-09-28)


### Bug Fixes

* **dashboard:** recover update checks and memory-bounded native installs ([#44](https://github.com/rajohan/homelab/issues/44)) ([5b7cf77](https://github.com/rajohan/homelab/commit/5b7cf77dadaaba19f4ee30230d9056d15da51134))

## [0.7.9](https://github.com/rajohan/homelab/compare/v0.7.8...v0.7.9) (2026-09-28)


### Bug Fixes

* **dashboard:** prepare current updates and clean worker notifications ([#42](https://github.com/rajohan/homelab/issues/42)) ([6977c2b](https://github.com/rajohan/homelab/commit/6977c2b17d2d863b7c28c17d15bbbed3b8fb5907))

## [0.7.8](https://github.com/rajohan/homelab/compare/v0.7.7...v0.7.8) (2026-09-23)


### Bug Fixes

* **ui:** restore shared checkbox hover feedback ([#39](https://github.com/rajohan/homelab/issues/39)) ([1950a46](https://github.com/rajohan/homelab/commit/1950a460754e80066c323c499ec42ceb93011797))

## [0.7.7](https://github.com/rajohan/homelab/compare/v0.7.6...v0.7.7) (2026-09-23)


### Bug Fixes

* **dashboard:** align Jackett tracking and selection indicators ([#37](https://github.com/rajohan/homelab/issues/37)) ([9c44afa](https://github.com/rajohan/homelab/commit/9c44afa52968554e6a6fcf3b5b6bb4ff3f37497c))

## [0.7.6](https://github.com/rajohan/homelab/compare/v0.7.5...v0.7.6) (2026-09-22)


### Bug Fixes

* **updates:** wait for readiness and preserve running batches ([#35](https://github.com/rajohan/homelab/issues/35)) ([ff2ed11](https://github.com/rajohan/homelab/commit/ff2ed119e9345d671b82b58a2ee2a00d5b2665b0))

## [0.7.5](https://github.com/rajohan/homelab/compare/v0.7.4...v0.7.5) (2026-09-22)


### Bug Fixes

* **updates:** repair native updates and dashboard controls ([#33](https://github.com/rajohan/homelab/issues/33)) ([29e4007](https://github.com/rajohan/homelab/commit/29e4007b46a2ef4dfe40020b6cc4942da9c24b2a))

## [0.7.4](https://github.com/rajohan/homelab/compare/v0.7.3...v0.7.4) (2026-09-22)


### Bug Fixes

* **updates:** handle recreated Docker targets and direct code overlays ([#31](https://github.com/rajohan/homelab/issues/31)) ([3c6ab48](https://github.com/rajohan/homelab/commit/3c6ab48911974aa9c445a13ea9df1e9d287b084a))

## [0.7.3](https://github.com/rajohan/homelab/compare/v0.7.2...v0.7.3) (2026-09-21)


### Bug Fixes

* **updates:** coordinate namespace dependencies and verify lifecycle operations ([#28](https://github.com/rajohan/homelab/issues/28)) ([3a22802](https://github.com/rajohan/homelab/commit/3a228028dcb6f9cf8094d904bae500c0d17ac991))

## [0.7.2](https://github.com/rajohan/homelab/compare/v0.7.1...v0.7.2) (2026-09-21)


### Bug Fixes

* **updates:** complete native controls and restart reporting ([#26](https://github.com/rajohan/homelab/issues/26)) ([8de1145](https://github.com/rajohan/homelab/commit/8de11458e4d51e9728cfea56b9403174ecf70714))

## [0.7.1](https://github.com/rajohan/homelab/compare/v0.7.0...v0.7.1) (2026-09-21)


### Bug Fixes

* **updates:** package target configuration and qualify native updates ([#23](https://github.com/rajohan/homelab/issues/23)) ([1e9c897](https://github.com/rajohan/homelab/commit/1e9c897df1a94f8064837ea9aba98718523a73b1))

## [0.7.0](https://github.com/rajohan/homelab/compare/v0.6.1...v0.7.0) (2026-09-21)


### Features

* **updates:** verify Docker identity and add bulk native updates ([#21](https://github.com/rajohan/homelab/issues/21)) ([a6c37db](https://github.com/rajohan/homelab/commit/a6c37db2e72d8398e9e4616129b0df05bcf94dea))

## [0.6.1](https://github.com/rajohan/homelab/compare/v0.6.0...v0.6.1) (2026-09-20)


### Bug Fixes

* **updates:** load scoped Compose environment on the target ([#19](https://github.com/rajohan/homelab/issues/19)) ([544cb01](https://github.com/rajohan/homelab/commit/544cb012ad3963da0550deea4ae6cd4e3d6fb009))

## [0.6.0](https://github.com/rajohan/homelab/compare/v0.5.0...v0.6.0) (2026-09-20)


### Features

* **updates:** add controlled software and automatic updates ([#17](https://github.com/rajohan/homelab/issues/17)) ([99610f1](https://github.com/rajohan/homelab/commit/99610f10ea97f0fe6dac4e179d1c7c2399338223))

## [0.5.0](https://github.com/rajohan/homelab/compare/v0.4.0...v0.5.0) (2026-09-20)


### Features

* **dashboard:** add operations overview and monitoring inventories ([#15](https://github.com/rajohan/homelab/issues/15)) ([544efcc](https://github.com/rajohan/homelab/commit/544efccc0fe2efc402227934c1c2495b3e8dcc49))

## [0.4.0](https://github.com/rajohan/homelab/compare/v0.3.0...v0.4.0) (2026-09-19)


### Features

* **dashboard:** add application operations and notification inbox ([#13](https://github.com/rajohan/homelab/issues/13)) ([ccb2c18](https://github.com/rajohan/homelab/commit/ccb2c18c647f7369051229497d91709660344929))

## [0.3.0](https://github.com/rajohan/homelab/compare/v0.2.0...v0.3.0) (2026-09-18)


### Features

* **dashboard:** add infrastructure observability and live resource views ([#11](https://github.com/rajohan/homelab/issues/11)) ([9b23093](https://github.com/rajohan/homelab/commit/9b230935884a4b09de75e0da81a102c3d3041f45))

## [0.2.0](https://github.com/rajohan/homelab/compare/v0.1.2...v0.2.0) (2026-09-17)


### Features

* **dashboard:** add background jobs and automation access ([#9](https://github.com/rajohan/homelab/issues/9)) ([e45a342](https://github.com/rajohan/homelab/commit/e45a342618b9f1f2ba601052af9145e92cffefe2))

## [0.1.2](https://github.com/rajohan/homelab/compare/v0.1.1...v0.1.2) (2026-09-16)


### Bug Fixes

* **auth:** refine verification UI and seamless app logout ([#7](https://github.com/rajohan/homelab/issues/7)) ([c22b0fe](https://github.com/rajohan/homelab/commit/c22b0fe941ea0d8f39a48154b6a5c1f3e2740235))

## [0.1.1](https://github.com/rajohan/homelab/compare/v0.1.0...v0.1.1) (2026-09-16)


### Bug Fixes

* **auth:** polish production sign-out and account verification ([#5](https://github.com/rajohan/homelab/issues/5)) ([d622076](https://github.com/rajohan/homelab/commit/d622076ff65675b1c2628c658774727a48653e79))

## 0.1.0 (2026-09-16)


### Features

* **auth:** implement identity service and account security settings ([#3](https://github.com/rajohan/homelab/issues/3)) ([789ca09](https://github.com/rajohan/homelab/commit/789ca09616fc3f7efd7faeffb596518a33b3379f))
* create modular Homelab foundation ([08a1444](https://github.com/rajohan/homelab/commit/08a1444ca3b376afa94d07600067eab928561170))


### Bug Fixes

* **foundation:** complete strict tooling and repository conventions ([#2](https://github.com/rajohan/homelab/issues/2)) ([13666f2](https://github.com/rajohan/homelab/commit/13666f2f12a38d04ab362c82f012f97566bcbdf9))
