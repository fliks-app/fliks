# Changelog

## [7.10.0](https://github.com/fliks-app/fliks/compare/v7.9.0...v7.10.0) (2027-01-02)


### Features

* **appletv:** add live tv with guide and recordings ([#3894](https://github.com/fliks-app/fliks/issues/3894)) ([f36ab33](https://github.com/fliks-app/fliks/commit/f36ab333f430781c588610548a9a70b67034a421))
* **appletv:** listen to podcasts and audiobooks ([#3893](https://github.com/fliks-app/fliks/issues/3893)) ([b31c547](https://github.com/fliks-app/fliks/commit/b31c54716c7bc9c737ead0d02b705e49a8027bb4))
* **auth:** reset a forgotten password by e-mail ([#3852](https://github.com/fliks-app/fliks/issues/3852)) ([3e42105](https://github.com/fliks-app/fliks/commit/3e42105fbcfd4e7bc363c5e9e5fc7bf76e18f514))
* **email:** choose between Gmail and a mail server ([#3877](https://github.com/fliks-app/fliks/issues/3877)) ([0fdbb2c](https://github.com/fliks-app/fliks/commit/0fdbb2c9a1632df12faed314110002d268547a97))
* **email:** send mail from a connected Gmail account ([#3865](https://github.com/fliks-app/fliks/issues/3865)) ([5af93c7](https://github.com/fliks-app/fliks/commit/5af93c7dcb57f92689e514884ca182c27ac43129))
* **home:** arrange the home zones on the home itself ([#3890](https://github.com/fliks-app/fliks/issues/3890)) ([6f9a245](https://github.com/fliks-app/fliks/commit/6f9a2458653ffb01e1127ee4eacbcf2619c5485c))
* **libraries:** offer to delete the folders with the library ([#3881](https://github.com/fliks-app/fliks/issues/3881)) ([7041237](https://github.com/fliks-app/fliks/commit/7041237b97ef0ba911c37b1c6b1da121d864c981))
* **libraries:** scan every folder when creating a library ([#3882](https://github.com/fliks-app/fliks/issues/3882)) ([d907ab4](https://github.com/fliks-app/fliks/commit/d907ab4cc4d3ffe19e5de76b23fabb6dc3ac97d5))
* **plugins:** let a plugin report a problem to the health checks ([#3874](https://github.com/fliks-app/fliks/issues/3874)) ([38f8c16](https://github.com/fliks-app/fliks/commit/38f8c16710c47f9b6185eb020041670fea7f3e4f))
* **search:** rain popcorn when searching for popcorn ([#3889](https://github.com/fliks-app/fliks/issues/3889)) ([9ce101f](https://github.com/fliks-app/fliks/commit/9ce101fcff126d6fe471e91c3f4d13c2d2add8cf))
* **server:** let a share guest read books, comics and lyrics ([#3860](https://github.com/fliks-app/fliks/issues/3860)) ([17fb41b](https://github.com/fliks-app/fliks/commit/17fb41b504b204d38fd8ace8bd4f830e9b77b48f))
* **server:** manage shares, and receive and open them as a member ([#3864](https://github.com/fliks-app/fliks/issues/3864)) ([1f2ac1e](https://github.com/fliks-app/fliks/commit/1f2ac1e2329a2c7f0c8846dcd71a80a215fa4a26))
* **server:** share playback, viewer limits and guest stop ([#3859](https://github.com/fliks-app/fliks/issues/3859)) ([875fa50](https://github.com/fliks-app/fliks/commit/875fa50ae794f855636e5c0cc01633ed57eb8e7b))
* **server:** share tokens, rights and the open and content routes ([#3856](https://github.com/fliks-app/fliks/issues/3856)) ([0870301](https://github.com/fliks-app/fliks/commit/087030123f9bb949462a2c7f362c5f38e11b466c))
* **settings:** one settings area and phone navigation ([#3849](https://github.com/fliks-app/fliks/issues/3849)) ([7c69385](https://github.com/fliks-app/fliks/commit/7c69385c9423e1fcef70c13ac1a0a6220440254b))
* **settings:** show a connection test that passed with a warning ([#3876](https://github.com/fliks-app/fliks/issues/3876)) ([898ed10](https://github.com/fliks-app/fliks/commit/898ed10723b2d73c4b2a8f5559f64b48a63b83e6))
* **share:** add the share pages and the share side of playback ([#3861](https://github.com/fliks-app/fliks/issues/3861)) ([d9ff194](https://github.com/fliks-app/fliks/commit/d9ff19440f8264a7492cc5ffcdfd764815e68ed0))
* **share:** replace recommend with a share dialog, lists and limits ([#3857](https://github.com/fliks-app/fliks/issues/3857)) ([f4eb05d](https://github.com/fliks-app/fliks/commit/f4eb05dcfc60249e66d3e50ce69fbf8f0d4fa8f0))
* **tasks:** retry OCR, sync and intro detection, chain sprites ([#3885](https://github.com/fliks-app/fliks/issues/3885)) ([06e1a0a](https://github.com/fliks-app/fliks/commit/06e1a0ada3f6dff7c208df81283957bcc2fb4ccd)), refs [#2462](https://github.com/fliks-app/fliks/issues/2462)
* **tv:** hold a row and move it with the remote to reorder ([#3887](https://github.com/fliks-app/fliks/issues/3887)) ([be906ca](https://github.com/fliks-app/fliks/commit/be906cac9bce2991e48ea6a8a947ef15306fdcb3))
* **workers:** run sprites, fingerprints and subtitle ocr on remote workers ([#3892](https://github.com/fliks-app/fliks/issues/3892)) ([eabba58](https://github.com/fliks-app/fliks/commit/eabba58ac5c7cbf7c4d0e9375f9c8ff98b83ffda))


### Bug Fixes

* **acquisition:** say when unavailable providers can be asked again ([#3871](https://github.com/fliks-app/fliks/issues/3871)) ([5640564](https://github.com/fliks-app/fliks/commit/5640564b80bdabc902f86aa791b8f06b2740d0ae))
* **card-actions:** remove the global key listeners on destroy ([#3891](https://github.com/fliks-app/fliks/issues/3891)) ([27e7f29](https://github.com/fliks-app/fliks/commit/27e7f29801cb7fa88d99d56e3391a4126ca33499))
* **client:** dialogs on old WebViews and accurate privacy texts ([#3850](https://github.com/fliks-app/fliks/issues/3850)) ([b524799](https://github.com/fliks-app/fliks/commit/b52479957b18ce7dbbdf8c4362b1061fba00d96e))
* **client:** keep the offline signal quiet when the app is reopened ([#3878](https://github.com/fliks-app/fliks/issues/3878)) ([ed33efe](https://github.com/fliks-app/fliks/commit/ed33efea528bf4e90f5cb9b89daa2ecdb186cc6e))
* **client:** let a lone connected account card fill the row ([#3845](https://github.com/fliks-app/fliks/issues/3845)) ([8465f70](https://github.com/fliks-app/fliks/commit/8465f70ab1e37a0c379be8b29c1e47cc3f39be30))
* **client:** show one error, not two, when the passkey password is wrong ([#3843](https://github.com/fliks-app/fliks/issues/3843)) ([66b258a](https://github.com/fliks-app/fliks/commit/66b258af32983c4e10a0306f654db0e3030049c5))
* **email:** translate the answer of a sent test message ([#3880](https://github.com/fliks-app/fliks/issues/3880)) ([91df43e](https://github.com/fliks-app/fliks/commit/91df43eef3f237ec8a35cab78368d704cc3817d4))
* **ingest:** keep imports, rescans and moves right on a slow disk ([#3886](https://github.com/fliks-app/fliks/issues/3886)) ([ffcf219](https://github.com/fliks-app/fliks/commit/ffcf219b3881cc7050df24db5db6e52125f6989e))
* **livetv:** warn when a recording has no free tuner ([#3883](https://github.com/fliks-app/fliks/issues/3883)) ([e268ac9](https://github.com/fliks-app/fliks/commit/e268ac93c3f1c150f1aa9d119922d5f34b1f5c43)), refs [#3607](https://github.com/fliks-app/fliks/issues/3607)
* **requests:** show whether an approval follows new seasons ([#3846](https://github.com/fliks-app/fliks/issues/3846)) ([b70ab3e](https://github.com/fliks-app/fliks/commit/b70ab3e5a06646c3589068ad96db8e454410e7ce))
* **server-app:** restart only when postgres has really stopped ([#3872](https://github.com/fliks-app/fliks/issues/3872)) ([3bf12ed](https://github.com/fliks-app/fliks/commit/3bf12edccf6d1305abb4a7a5fd829cb00289666b))
* stop clients and server apps giving up on a slow disk ([#3884](https://github.com/fliks-app/fliks/issues/3884)) ([07a555d](https://github.com/fliks-app/fliks/commit/07a555d7847b60ab67d3fdfe49f52141c4c9f44b))

## [7.9.0](https://github.com/fliks-app/fliks/compare/v7.8.0...v7.9.0) (2026-12-30)


### Features

* **appletv:** give the queue its own panel, with reorder and a player list ([#3815](https://github.com/fliks-app/fliks/issues/3815)) ([b49cbe5](https://github.com/fliks-app/fliks/commit/b49cbe529c3db36e139e19dd4ff90e4c7fe51701))
* **appletv:** play the account video queue ([#3780](https://github.com/fliks-app/fliks/issues/3780)) ([4422a2b](https://github.com/fliks-app/fliks/commit/4422a2bfa3c7689b28f5b26891e1386c3cfe4a42))
* **box:** leave video conversion off on a Raspberry Pi 4 ([#3735](https://github.com/fliks-app/fliks/issues/3735)) ([1710541](https://github.com/fliks-app/fliks/commit/1710541ffa026ebbb97e4f834ee44a5503452e9f))
* **box:** leave video conversion off on a Raspberry Pi 5 ([#3822](https://github.com/fliks-app/fliks/issues/3822)) ([cc69e8c](https://github.com/fliks-app/fliks/commit/cc69e8ce8863c1eacdd019abc6137aa683f216f0))
* **client:** add a whole collection to the queue or a list ([#3785](https://github.com/fliks-app/fliks/issues/3785)) ([05def51](https://github.com/fliks-app/fliks/commit/05def5137560a0c938db809448bc28486f50cbf2))
* **client:** add films, series and episodes to the account video queue ([#3779](https://github.com/fliks-app/fliks/issues/3779)) ([3718740](https://github.com/fliks-app/fliks/commit/37187408e759eb54aa5b3f5afdb9604f9805ec72))
* **client:** keep the queue in its panel and restyle toast buttons ([#3825](https://github.com/fliks-app/fliks/issues/3825)) ([a337b5e](https://github.com/fliks-app/fliks/commit/a337b5e9ff3430ad0560a565255ae8e57cdc4fbf))
* **client:** move the queue to a top bar button with its own panel ([#3812](https://github.com/fliks-app/fliks/issues/3812)) ([45af056](https://github.com/fliks-app/fliks/commit/45af056220ae9aa44d4d98b107befe24c80201de))
* **client:** offer the queue as a home zone, hidden by default ([#3814](https://github.com/fliks-app/fliks/issues/3814)) ([d6cd301](https://github.com/fliks-app/fliks/commit/d6cd3018b04f321b344a71a25b864921daca103f))
* **client:** play a liked film from the home row ([#3792](https://github.com/fliks-app/fliks/issues/3792)) ([9c17d18](https://github.com/fliks-app/fliks/commit/9c17d1888262d2ba0bb66f610614d2a492943495))
* **client:** show the video queue in its playlist page and on home ([#3783](https://github.com/fliks-app/fliks/issues/3783)) ([713e688](https://github.com/fliks-app/fliks/commit/713e688464bb2026ae491035efefba4ba062bdb8))
* **devices:** let a new device be the server, set up from the phone ([#3721](https://github.com/fliks-app/fliks/issues/3721)) ([003599b](https://github.com/fliks-app/fliks/commit/003599b57e9dee0b14fcd4ebdba756d462c7b35d))
* **devices:** set up a new device with a single code ([#3800](https://github.com/fliks-app/fliks/issues/3800)) ([c7bc263](https://github.com/fliks-app/fliks/commit/c7bc263ed4aa6ae8198fd84cbb77d828409add5a))
* **devices:** set up a new Fliks device from the phone over bluetooth ([#3710](https://github.com/fliks-app/fliks/issues/3710)) ([94c8160](https://github.com/fliks-app/fliks/commit/94c8160d139f579324d77345914041ef24bdac9f))
* **livetv:** import finished recordings and apply rule retention ([#3725](https://github.com/fliks-app/fliks/issues/3725)) ([eaa6e31](https://github.com/fliks-app/fliks/commit/eaa6e3168d014fd00e42d43ad9e9429be98eacd1))
* **livetv:** record live channels on a schedule and by rules ([#3722](https://github.com/fliks-app/fliks/issues/3722)) ([95541fe](https://github.com/fliks-app/fliks/commit/95541fe3ffd0acfbbaa144292d65b4cc26aaf0f6))
* **livetv:** record programmes and series from the client ([#3723](https://github.com/fliks-app/fliks/issues/3723)) ([1598cd0](https://github.com/fliks-app/fliks/commit/1598cd0ab858b721310329bfa8dd5ace3a891fc8))
* **media-detail:** replace the header badges with plain text ([#3772](https://github.com/fliks-app/fliks/issues/3772)) ([76dc097](https://github.com/fliks-app/fliks/commit/76dc09749465bf6d050b1c6c759effb4437038ca))
* **player:** let the account queue decide what plays next ([#3786](https://github.com/fliks-app/fliks/issues/3786)) ([6ac46dd](https://github.com/fliks-app/fliks/commit/6ac46dd8d967cc6d7f06fed75e5e819d17bc70a9))
* **player:** switch the open player when another device sends a video ([#3775](https://github.com/fliks-app/fliks/issues/3775)) ([a65f89d](https://github.com/fliks-app/fliks/commit/a65f89dd4c743a6ce82b2e7bbbff24a11a55a567))
* **playlists:** add a collection to a playlist, keep the box's queue current ([#3789](https://github.com/fliks-app/fliks/issues/3789)) ([b4ea8ea](https://github.com/fliks-app/fliks/commit/b4ea8eaad319509b931ea3371fc9ec9b542f8d4c))
* **playlists:** add the account video queue ([#3781](https://github.com/fliks-app/fliks/issues/3781)) ([021d51b](https://github.com/fliks-app/fliks/commit/021d51b917088a40436eb00b7f9f8ab379a54c0f))
* **remote:** use the phone as the keyboard and remote of the TV ([#3752](https://github.com/fliks-app/fliks/issues/3752)) ([a7741f9](https://github.com/fliks-app/fliks/commit/a7741f9d5186ae8682b8ea5e0a413c39d2f91227))
* **server:** add db-start, a setup code and a browse root ([#3716](https://github.com/fliks-app/fliks/issues/3716)) ([3ff3f1d](https://github.com/fliks-app/fliks/commit/3ff3f1d4854ec58902e26c1dc72b4077218945fd))
* **server:** add large backdrops, held remote commands and hero fields ([#3736](https://github.com/fliks-app/fliks/issues/3736)) ([15327cb](https://github.com/fliks-app/fliks/commit/15327cb463d21074afa3e2ad84aa8791a6f3ebc6))
* sign a TV box in for someone else and follow how it is doing ([#3738](https://github.com/fliks-app/fliks/issues/3738)) ([a3deef1](https://github.com/fliks-app/fliks/commit/a3deef12a79351494d56cab65b35a9ca58d2bf04))
* **social:** say whether a liked title has a file ([#3791](https://github.com/fliks-app/fliks/issues/3791)) ([ab06691](https://github.com/fliks-app/fliks/commit/ab06691325e3c7c11e33585ea62d433a725c6421))
* **streaming:** add a video conversion setting ([#3714](https://github.com/fliks-app/fliks/issues/3714)) ([52639f3](https://github.com/fliks-app/fliks/commit/52639f3b8ebb9ba5be3b70f561d5697b36f19ac7))
* **system:** relay Fliks Box updates to the boxes of a server ([#3718](https://github.com/fliks-app/fliks/issues/3718)) ([50b3ffd](https://github.com/fliks-app/fliks/commit/50b3ffd7f22d94193c57c6b14d7191b2a667ac8b))
* tell every download on one line, as the server does it ([#3771](https://github.com/fliks-app/fliks/issues/3771)) ([80ec96b](https://github.com/fliks-app/fliks/commit/80ec96bca1a41243003cd6d233dab76a0d01703e))
* **whats-new:** add the 7.9.0 notes ([#3840](https://github.com/fliks-app/fliks/issues/3840)) ([d9aecf5](https://github.com/fliks-app/fliks/commit/d9aecf5da933c1ad77f0e01e31f0188022131329))
* **windows:** build the server app for Windows on ARM ([#3810](https://github.com/fliks-app/fliks/issues/3810)) ([4a6bc0c](https://github.com/fliks-app/fliks/commit/4a6bc0cb8f5a742c913384ba2e5486cbd77b7edf))


### Bug Fixes

* **appletv:** load the new file when a remote load finds a player up ([#3790](https://github.com/fliks-app/fliks/issues/3790)) ([1fceeef](https://github.com/fliks-app/fliks/commit/1fceeefb4ba2a9001a1505c2376ba74e873222bd))
* **appletv:** protect the next title's position and the queue's writes ([#3823](https://github.com/fliks-app/fliks/issues/3823)) ([dca3190](https://github.com/fliks-app/fliks/commit/dca319011c9ebf3df7f23672ace65f9c8b056775))
* **auth:** give a new pair when a refresh answer was lost ([#3717](https://github.com/fliks-app/fliks/issues/3717)) ([9f89b07](https://github.com/fliks-app/fliks/commit/9f89b0752fe31da719ebaeffe7b688720b0aa7dd))
* **boxes:** close the findings of the box sign-in review ([#3740](https://github.com/fliks-app/fliks/issues/3740)) ([4de2936](https://github.com/fliks-app/fliks/commit/4de2936ab1dd311d7134acfa54b8c7b7ea69810e))
* **box:** give a saved database up only when it was really tried ([#3732](https://github.com/fliks-app/fliks/issues/3732)) ([22fd14f](https://github.com/fliks-app/fliks/commit/22fd14f50d6ce76047449d0ef020eb4f40b66bc8))
* **box:** let the database of a box find localhost ([#3727](https://github.com/fliks-app/fliks/issues/3727)) ([bfbab7b](https://github.com/fliks-app/fliks/commit/bfbab7b6777242ba0b31264af685719c1e280593))
* **client:** correct account switch leaks and client bugs since 7.7.2 ([#3757](https://github.com/fliks-app/fliks/issues/3757)) ([d5110ac](https://github.com/fliks-app/fliks/commit/d5110ac3060ccd9a13f2aa5c7ceafd44ab7c3578))
* **client:** date saved positions in server time and close remote gaps ([#3827](https://github.com/fliks-app/fliks/issues/3827)) ([ecc1ae4](https://github.com/fliks-app/fliks/commit/ecc1ae4af1892689b02006772ebf58979b4b4efd))
* **client:** keep where a downloaded book was left on another device ([#3763](https://github.com/fliks-app/fliks/issues/3763)) ([f5e22cc](https://github.com/fliks-app/fliks/commit/f5e22cc4513e7ff102d069079c198d2cba953fa3))
* **client:** make the offline signal fit every screen ([#3754](https://github.com/fliks-app/fliks/issues/3754)) ([ae48091](https://github.com/fliks-app/fliks/commit/ae4809142908766599dbe878e6421144f56654c7))
* **client:** repair queue, poster, setup and recording defects found before 7.9.0 ([#3828](https://github.com/fliks-app/fliks/issues/3828)) ([f4afc8e](https://github.com/fliks-app/fliks/commit/f4afc8edb3bfcaa7547be5f89eab5f480b61f6ed))
* **client:** stop the audio player and reader from losing positions ([#3759](https://github.com/fliks-app/fliks/issues/3759)) ([6216ea3](https://github.com/fliks-app/fliks/commit/6216ea3dfc62fc7b53eb515e589a81f3c40f0477))
* **desktop:** ignore a previous file's events after a load ([#3811](https://github.com/fliks-app/fliks/issues/3811)) ([146ceeb](https://github.com/fliks-app/fliks/commit/146ceeb8260f5a355f15ee7bab2bc151cc71d7ba))
* **desktop:** keep the subtitle background with a shadow edge ([#3737](https://github.com/fliks-app/fliks/issues/3737)) ([825a840](https://github.com/fliks-app/fliks/commit/825a8403c811d9dda6d16c4da220da32ceabb4a7))
* **desktop:** keep the video visible after a page reload on Linux ([#3832](https://github.com/fliks-app/fliks/issues/3832)) ([b06df13](https://github.com/fliks-app/fliks/commit/b06df135f43c4b9cdf106e91f05dd46fa9056e65))
* **desktop:** stop a load from hanging on the Windows player ([#3808](https://github.com/fliks-app/fliks/issues/3808)) ([d4fecb6](https://github.com/fliks-app/fliks/commit/d4fecb6a743da3dbdc5298cdda7bfeb2b3568ec4))
* **library:** give the tabs their room back on iOS ([#3809](https://github.com/fliks-app/fliks/issues/3809)) ([5e23af3](https://github.com/fliks-app/fliks/commit/5e23af310cafa6f91d89959b152a141e69926d0d))
* **library:** keep the grid still when a search opens and closes ([#3824](https://github.com/fliks-app/fliks/issues/3824)) ([171a2c2](https://github.com/fliks-app/fliks/commit/171a2c27e727a83d8977e6f8d3e38a020688699c))
* **livetv:** compare group restrictions the same way everywhere ([#3766](https://github.com/fliks-app/fliks/issues/3766)) ([7821fbe](https://github.com/fliks-app/fliks/commit/7821fbeab107de30fae1230d1d689dd694751b07))
* **livetv:** keep cleared recordings under their rule and retention ([#3829](https://github.com/fliks-app/fliks/issues/3829)) ([606a01a](https://github.com/fliks-app/fliks/commit/606a01a72bd6be470915a963bdd4a596ae00b50c))
* **media-detail:** restore the video, audio and subtitle selects ([#3826](https://github.com/fliks-app/fliks/issues/3826)) ([92804f0](https://github.com/fliks-app/fliks/commit/92804f0be7a0f4178711b7d27e6a82560c90028c))
* **player:** hide the skip-intro button until the video starts ([#3770](https://github.com/fliks-app/fliks/issues/3770)) ([d058a7c](https://github.com/fliks-app/fliks/commit/d058a7cf543aec1274d06e7e1d23dbd3a5176738))
* **player:** keep sound to the end of a film, engine 1.57.1 ([#3729](https://github.com/fliks-app/fliks/issues/3729)) ([9f8dfa9](https://github.com/fliks-app/fliks/commit/9f8dfa9aec634b82835185c582d9dbb8742b3496))
* **player:** keep the playback position true across loads and casts ([#3760](https://github.com/fliks-app/fliks/issues/3760)) ([e869141](https://github.com/fliks-app/fliks/commit/e8691411736ccd8dd3d567113dca4c64eefc0f16))
* **player:** make airplay start reliably and outlive the player page ([#3816](https://github.com/fliks-app/fliks/issues/3816)) ([d1204e2](https://github.com/fliks-app/fliks/commit/d1204e2d130b2210f7490b9d58b9cb23548996d1))
* **player:** start films with subtitles right away, engine 1.58.3 ([#3838](https://github.com/fliks-app/fliks/issues/3838)) ([1d47c66](https://github.com/fliks-app/fliks/commit/1d47c663b116ac21ae17aeab92453375af6deafc))
* **player:** turned videos upright with engine 1.56.1 ([#3728](https://github.com/fliks-app/fliks/issues/3728)) ([50dc16b](https://github.com/fliks-app/fliks/commit/50dc16b095efe672f0b44a6c2a0090a81f91811e))
* **remote:** forget the TV of another account and ignore a wrong clock ([#3768](https://github.com/fliks-app/fliks/issues/3768)) ([2408e52](https://github.com/fliks-app/fliks/commit/2408e520cbd1f4592502abdfd618b9a4415b41a8))
* **requests:** make the import that follows an approval reliable ([#3834](https://github.com/fliks-app/fliks/issues/3834)) ([5f034ea](https://github.com/fliks-app/fliks/commit/5f034ea8b8e10c71a1ca75b068e6475bca3dca7c))
* **restore:** refuse a cut backup and finish a committed restore ([#3762](https://github.com/fliks-app/fliks/issues/3762)) ([2ed094b](https://github.com/fliks-app/fliks/commit/2ed094bbbb88048fa6514a3031e9ac4ef23a89e1))
* **search:** rank a library search by relevance ([#3821](https://github.com/fliks-app/fliks/issues/3821)) ([b298518](https://github.com/fliks-app/fliks/commit/b298518a93f65c8514a8b41c5184e52de3e1ff16))
* **server:** bound the letterboxd import and keep newer user state ([#3761](https://github.com/fliks-app/fliks/issues/3761)) ([0ff22dd](https://github.com/fliks-app/fliks/commit/0ff22dd86f16ef04424485b14df9844bf94e2ab4))
* **server:** filter likes by library before the limit, and history by library ([#3719](https://github.com/fliks-app/fliks/issues/3719)) ([44217ed](https://github.com/fliks-app/fliks/commit/44217ed79d866175652890081e8fbecbe50b86de))
* **server:** query the renamed item tables in two runtime statements ([#3758](https://github.com/fliks-app/fliks/issues/3758)) ([589e415](https://github.com/fliks-app/fliks/commit/589e415af18eedc1ce9df8070aa3809fe7072174))
* **server:** rank searches by title and count codes on their own ([#3831](https://github.com/fliks-app/fliks/issues/3831)) ([440cd14](https://github.com/fliks-app/fliks/commit/440cd14360ed0c37144ca2f259624a3455286327))
* **tasks:** lock a child task's media and file before its parent ([#3733](https://github.com/fliks-app/fliks/issues/3733)) ([40422c3](https://github.com/fliks-app/fliks/commit/40422c3d382741859c0a9bcf1439fadf6b2738f8))
* **toast:** show a repeated success or info toast every time ([#3836](https://github.com/fliks-app/fliks/issues/3836)) ([741442f](https://github.com/fliks-app/fliks/commit/741442f3db380c83daf1ed9b29cbd0106bb3c165))
* **tv:** run on Chromium 76 and 79 (Tizen 6.0, webOS 6) ([#3774](https://github.com/fliks-app/fliks/issues/3774)) ([a2019d7](https://github.com/fliks-app/fliks/commit/a2019d7cbfebf7404b88c2165a55ad88744df0a2))


### Performance Improvements

* **client:** keep lists and title pages smooth on slow devices ([#3773](https://github.com/fliks-app/fliks/issues/3773)) ([2c91f5f](https://github.com/fliks-app/fliks/commit/2c91f5f008114e1c6cbd35a61ffcf2668b05f609))
* **client:** keep the icon set out of the start-up bundle ([#3765](https://github.com/fliks-app/fliks/issues/3765)) ([ffcbe91](https://github.com/fliks-app/fliks/commit/ffcbe91bc89cfccc775115b9986245d7e6091cc7))
* **requests:** answer an approval before the title is imported ([#3830](https://github.com/fliks-app/fliks/issues/3830)) ([c92139e](https://github.com/fliks-app/fliks/commit/c92139ef373a9f91f5f18ea5b85382bd9ecfa99f))
* **server:** make a new private database without forced writes ([#3734](https://github.com/fliks-app/fliks/issues/3734)) ([45b254b](https://github.com/fliks-app/fliks/commit/45b254be4aa628b3d9c07b8f360562948dbd79da))

## [7.8.0](https://github.com/fliks-app/fliks/compare/v7.7.2...v7.8.0) (2026-12-23)


### Features

* **android:** publish Android TV home screen rows ([#3673](https://github.com/fliks-app/fliks/issues/3673)) ([8452e08](https://github.com/fliks-app/fliks/commit/8452e087c0eb4ee7c1f556c7dacbf4b2182fe65f))
* **android:** say how far a download is and what holds it ([#3650](https://github.com/fliks-app/fliks/issues/3650)) ([9489189](https://github.com/fliks-app/fliks/commit/948918923268bc341eab0bc0c1d1d686dd11f760))
* **auth:** sign in with passkeys ([#3626](https://github.com/fliks-app/fliks/issues/3626)) ([139d473](https://github.com/fliks-app/fliks/commit/139d473a1d03eb3e35d26f96bdf8b13768c7af26))
* **desktop:** play an unfinished download up to its present end ([#3638](https://github.com/fliks-app/fliks/issues/3638)) ([031fdc4](https://github.com/fliks-app/fliks/commit/031fdc4b7b36632ff955dbe6cf89f8d0496f590c))
* **desktop:** show the downloads in the taskbar, the tray and a notification ([#3666](https://github.com/fliks-app/fliks/issues/3666)) ([2604f1b](https://github.com/fliks-app/fliks/commit/2604f1b66c79d56bf99d08c91a0b60c72ec8502f))
* **downloads:** add the "ready to leave" picker ([#3659](https://github.com/fliks-app/fliks/issues/3659)) ([0b69787](https://github.com/fliks-app/fliks/commit/0b697878b73866da11eeca436293fa1b4cb328a0))
* **downloads:** fill older downloads from a timeline route ([#3648](https://github.com/fliks-app/fliks/issues/3648)) ([3d2b386](https://github.com/fliks-app/fliks/commit/3d2b3869aed7aa5211a8d28c503e3c0bc37700c3))
* **downloads:** queue a download the server did not answer ([#3652](https://github.com/fliks-app/fliks/issues/3652)) ([989ec7a](https://github.com/fliks-app/fliks/commit/989ec7ac566892c161167adbfa985716bec31853))
* **downloads:** rework the downloads header and give phone rows more width ([#3679](https://github.com/fliks-app/fliks/issues/3679)) ([b05bf50](https://github.com/fliks-app/fliks/commit/b05bf5001569fa269689f8681628fa8ac648e126))
* **downloads:** sections on the page, free up space, remove once watched ([#3660](https://github.com/fliks-app/fliks/issues/3660)) ([0cc1514](https://github.com/fliks-app/fliks/commit/0cc1514ae9c42f800fd5a1b831c1c29017663973))
* **downloads:** show a download's state the same way everywhere ([#3658](https://github.com/fliks-app/fliks/issues/3658)) ([ec62e33](https://github.com/fliks-app/fliks/commit/ec62e33e4e287cd111e6aa8d8f8f73ebafbd7dd2))
* **importers:** import a user's own Letterboxd export ([#3692](https://github.com/fliks-app/fliks/issues/3692)) ([9d1e320](https://github.com/fliks-app/fliks/commit/9d1e320c7dee5ca3c36fcb26d52a261ab7a743c7))
* **ios:** play the unfinished copy of a stopped download ([#3662](https://github.com/fliks-app/fliks/issues/3662)) ([f87d66e](https://github.com/fliks-app/fliks/commit/f87d66ecac9ceda3577b33bf7ef6dd4a509ee316))
* **ios:** report download progress, carry on partial copies, wait out restarts ([#3651](https://github.com/fliks-app/fliks/issues/3651)) ([fbfb242](https://github.com/fliks-app/fliks/commit/fbfb242e438452064a8e6879d14c9deacbf9d644))
* **ios:** show the time left and a pause button on the download card ([#3695](https://github.com/fliks-app/fliks/issues/3695)) ([316db03](https://github.com/fliks-app/fliks/commit/316db037ff978e59e03636dd63d5a780afa3d68c))
* **livetv:** share a provider connection between viewers ([#3712](https://github.com/fliks-app/fliks/issues/3712)) ([158bfc3](https://github.com/fliks-app/fliks/commit/158bfc3fb58d53dcf1f2edb1caf8310e594e2576))
* **lyrics:** retry misses through a scheduled task ([#3674](https://github.com/fliks-app/fliks/issues/3674)) ([8dbd17a](https://github.com/fliks-app/fliks/commit/8dbd17a413d4acd525210ae53b57950bccb9353d))
* **media-servers:** import emby and jellyfin favorites as likes ([#3691](https://github.com/fliks-app/fliks/issues/3691)) ([7f91346](https://github.com/fliks-app/fliks/commit/7f91346628edeb273918ae3014db4712393bfe2a))
* **media-servers:** import watch history from jellyfin and plex ([#3675](https://github.com/fliks-app/fliks/issues/3675)) ([6e81a5d](https://github.com/fliks-app/fliks/commit/6e81a5d0d34e11159171aa7989499131e5a9e0a5))
* **notifications:** add an Apprise connection type ([#3624](https://github.com/fliks-app/fliks/issues/3624)) ([486e6c2](https://github.com/fliks-app/fliks/commit/486e6c27a42e28cf5031b7bafaf2ea3d33638643))
* **offline:** home and library from the downloads while the server is away ([#3647](https://github.com/fliks-app/fliks/issues/3647)) ([232edc6](https://github.com/fliks-app/fliks/commit/232edc64780d3fff3736d4915184774ea32b0c2d))
* **offline:** one connection state and an app-wide offline mode ([#3637](https://github.com/fliks-app/fliks/issues/3637)) ([2cefb12](https://github.com/fliks-app/fliks/commit/2cefb1232a73b927421197eef575c3c0e0f93ddb))
* **optimize:** re-encode HDR10+ and Dolby Vision files to HEVC ([#3694](https://github.com/fliks-app/fliks/issues/3694)) ([2375643](https://github.com/fliks-app/fliks/commit/23756432c29bde52c3fbf8beed9ba98575cb1997))
* **player:** play a download while it is still downloading ([#3649](https://github.com/fliks-app/fliks/issues/3649)) ([362a3b1](https://github.com/fliks-app/fliks/commit/362a3b1f5283a451c54b6b2817d0a43bd3f9626b))
* **plugins:** send live plays and take watchlists of linked users ([#3686](https://github.com/fliks-app/fliks/issues/3686)) ([07b4a44](https://github.com/fliks-app/fliks/commit/07b4a44ad501ec092bf64acaf923e1e18e1110ef))
* **ratings:** keep a user's own ratings for every media type ([#3682](https://github.com/fliks-app/fliks/issues/3682)) ([5634ada](https://github.com/fliks-app/fliks/commit/5634adaa0a61a348ed0b98b0cbd7fb4ae78e71c5))
* **tvos:** add a Top Shelf with continue watching and recently added ([#3681](https://github.com/fliks-app/fliks/issues/3681)) ([4a3dd3c](https://github.com/fliks-app/fliks/commit/4a3dd3cee60971cb2d67be665a0815f6b681fb30))
* **tvos:** add the related title rows to the detail pages ([#3677](https://github.com/fliks-app/fliks/issues/3677)) ([f978535](https://github.com/fliks-app/fliks/commit/f978535588ab6ae742bf7f6bcaf8bb159e040654))
* **vega:** add the fire tv shell app for vega os ([#3702](https://github.com/fliks-app/fliks/issues/3702)) ([c036f1b](https://github.com/fliks-app/fliks/commit/c036f1bc07dd7e8c9c73e5786af669e8cab51678)), refs [#3603](https://github.com/fliks-app/fliks/issues/3603)
* **whats-new:** add the downloads and offline notes for 7.8.0 ([#3711](https://github.com/fliks-app/fliks/issues/3711)) ([39e0d53](https://github.com/fliks-app/fliks/commit/39e0d535989f2be5b7f25697d5097df705fb7c6b))
* **whats-new:** add the passkeys note for 7.8.0 ([#3707](https://github.com/fliks-app/fliks/issues/3707)) ([68dc8f4](https://github.com/fliks-app/fliks/commit/68dc8f411ceae82c9c97b972771f0874a8ca60b3))


### Bug Fixes

* **account:** show the full passkey dates and move the actions to a menu ([#3705](https://github.com/fliks-app/fliks/issues/3705)) ([4db95b4](https://github.com/fliks-app/fliks/commit/4db95b4dfd4e5ac7b3b2ac9eee3b3a9206a55929))
* **android:** disable picture-in-picture on TV ([#3688](https://github.com/fliks-app/fliks/issues/3688)) ([7795d42](https://github.com/fliks-app/fliks/commit/7795d421d8f0170a3556744c492d031ed673be8d))
* **desktop:** take over where an unfinished copy stops ([#3657](https://github.com/fliks-app/fliks/issues/3657)) ([ebddc6e](https://github.com/fliks-app/fliks/commit/ebddc6e039f16c120a97c907777ee199431beb0f))
* **downloads:** ask the server why a video transfer was turned down ([#3665](https://github.com/fliks-app/fliks/issues/3665)) ([3ec0977](https://github.com/fliks-app/fliks/commit/3ec09771f9ee6a7940e5bf2c81bb9d6ddaef3453))
* **downloads:** drop an unreadable local copy, read stored keys at once ([#3687](https://github.com/fliks-app/fliks/issues/3687)) ([7cf8bbd](https://github.com/fliks-app/fliks/commit/7cf8bbd939412a46959e0dc2a1ee051e3d5af67f))
* **downloads:** end an Android transfer on a full disk ([#3689](https://github.com/fliks-app/fliks/issues/3689)) ([5f4755e](https://github.com/fliks-app/fliks/commit/5f4755e60bd077ba22b2e1991674c41bc763af00))
* **downloads:** give series and album titles the card width on a phone ([#3685](https://github.com/fliks-app/fliks/issues/3685)) ([f329c43](https://github.com/fliks-app/fliks/commit/f329c43e32054b21dc6873c4a3b026383def4bf1))
* **downloads:** keep a rewatched download, resume offline, label undo ([#3663](https://github.com/fliks-app/fliks/issues/3663)) ([6dfdf2b](https://github.com/fliks-app/fliks/commit/6dfdf2b9017a70a0616b077467ce570f5983f604))
* **downloads:** keep the download list out of the WebView storage ([#3683](https://github.com/fliks-app/fliks/issues/3683)) ([607f8d1](https://github.com/fliks-app/fliks/commit/607f8d19bb1eac1efcf0e13c3bb024fbc8ba7aa9))
* **downloads:** keep the original file as asked ([#3668](https://github.com/fliks-app/fliks/issues/3668)) ([0bbcc4b](https://github.com/fliks-app/fliks/commit/0bbcc4b5300045b08543a4934c2124c9b5595017))
* **downloads:** leave the trip list some room on a short screen ([#3680](https://github.com/fliks-app/fliks/issues/3680)) ([94c0740](https://github.com/fliks-app/fliks/commit/94c0740747c1c86d0b9a55a15342336a83294114))
* **downloads:** let the transport say whether it keeps the original file ([#3669](https://github.com/fliks-app/fliks/issues/3669)) ([b485f93](https://github.com/fliks-app/fliks/commit/b485f93286a961f817aaa06c46727b9ef960a153))
* **downloads:** name a full disk, keep the trip button in view ([#3672](https://github.com/fliks-app/fliks/issues/3672)) ([e2fd61d](https://github.com/fliks-app/fliks/commit/e2fd61df18c8ad924cc846dd42c1bf0d309c3920))
* **downloads:** offer "original" only where the platform keeps the file ([#3671](https://github.com/fliks-app/fliks/issues/3671)) ([81e59c2](https://github.com/fliks-app/fliks/commit/81e59c2d695370ba96ffc442dd7e6bb80b380e27))
* **downloads:** pass the lint and i18n checks ([#3690](https://github.com/fliks-app/fliks/issues/3690)) ([6d7706d](https://github.com/fliks-app/fliks/commit/6d7706d820c1e69e7d1f39d66c7763a56ad6986c))
* **downloads:** put pause all in the menu and close the gap above the queue ([#3700](https://github.com/fliks-app/fliks/issues/3700)) ([15b625f](https://github.com/fliks-app/fliks/commit/15b625f2c84d71135269a69c774a2caa31f1c917))
* **downloads:** repair ios downloads refused on their subtitle playlists ([#3635](https://github.com/fliks-app/fliks/issues/3635)) ([dcf9dee](https://github.com/fliks-app/fliks/commit/dcf9dee35641ec8344052def3f9f0779987a85f6))
* **downloads:** start a running download again after a reload or restart ([#3664](https://github.com/fliks-app/fliks/issues/3664)) ([c4e9349](https://github.com/fliks-app/fliks/commit/c4e9349b164443aa84e8013349f8ce44bf88af7a))
* **downloads:** start over when the server drops the download session ([#3656](https://github.com/fliks-app/fliks/issues/3656)) ([57dd366](https://github.com/fliks-app/fliks/commit/57dd36626267985cb65d0e5d452f03f58fdacb53))
* **downloads:** transfer on a network Android has not validated ([#3698](https://github.com/fliks-app/fliks/issues/3698)) ([b883828](https://github.com/fliks-app/fliks/commit/b8838283a0f45a02a73b4af4feea044dcc5d400f))
* **engine:** stop the spinner on a resume or quality change ([#3713](https://github.com/fliks-app/fliks/issues/3713)) ([a389449](https://github.com/fliks-app/fliks/commit/a38944963a07afa0cbafca6e1886a61a1a941400))
* **ios:** end a seek sent to a failed item ([#3661](https://github.com/fliks-app/fliks/issues/3661)) ([fbf154a](https://github.com/fliks-app/fliks/commit/fbf154ad516c6878a89a2a2ccaf29d52ae9e53f4))
* **ios:** give the download queue one persisted owner ([#3642](https://github.com/fliks-app/fliks/issues/3642)) ([f3e91e9](https://github.com/fliks-app/fliks/commit/f3e91e931cf480f3eb5cb2bc76366b5530d5f351))
* **ios:** offer the partial copy while the server is stopped ([#3667](https://github.com/fliks-app/fliks/issues/3667)) ([3c4d623](https://github.com/fliks-app/fliks/commit/3c4d6237427f3500dba475b8ca951f295e49db91))
* **livetv:** accept new fields in the engine's live attempt event ([#3709](https://github.com/fliks-app/fliks/issues/3709)) ([5aafe20](https://github.com/fliks-app/fliks/commit/5aafe20c8d694b2cce5c7e33df703d2ca523c7e4))
* **offline:** a server that answers without its event stream stays online ([#3639](https://github.com/fliks-app/fliks/issues/3639)) ([7c9828f](https://github.com/fliks-app/fliks/commit/7c9828f0c5a017276c91511989a670c747af2aa9))
* **offline:** redial a silent server every 5 s while on screen ([#3644](https://github.com/fliks-app/fliks/issues/3644)) ([e804743](https://github.com/fliks-app/fliks/commit/e80474336934e76ca7c2f498db588832481236c5))
* **playback:** put markers and chapters on the session clock ([#3653](https://github.com/fliks-app/fliks/issues/3653)) ([c27e518](https://github.com/fliks-app/fliks/commit/c27e518e21aed7c5e2b8dfdcbd152042314236ee))
* **player:** end on the error card when nothing of a copy plays ([#3654](https://github.com/fliks-app/fliks/issues/3654)) ([1e7cc84](https://github.com/fliks-app/fliks/commit/1e7cc8457784b2d022bc9436de15838fc529b78f))
* **player:** keep watched through Next, play a download through refusals ([#3640](https://github.com/fliks-app/fliks/issues/3640)) ([6830194](https://github.com/fliks-app/fliks/commit/68301947b11cf1d92c2a5c422fb353cefc408ef9))
* **player:** move a local copy to the stream with the viewer's picks ([#3645](https://github.com/fliks-app/fliks/issues/3645)) ([9c88d84](https://github.com/fliks-app/fliks/commit/9c88d844ea9a105630a028aeb496fa055406874c))
* **player:** no spinner over a playing video, start downloads at once ([#3636](https://github.com/fliks-app/fliks/issues/3636)) ([b12019f](https://github.com/fliks-app/fliks/commit/b12019f85472aea234b4ddca32daf5d58fa34c9f))
* **player:** release the seek bar when the engine says the seek landed ([#3655](https://github.com/fliks-app/fliks/issues/3655)) ([3d79076](https://github.com/fliks-app/fliks/commit/3d79076004a2ed279b6644894f25790886e22e5d))
* **player:** wait for the network instead of ending on the error card ([#3641](https://github.com/fliks-app/fliks/issues/3641)) ([3e46150](https://github.com/fliks-app/fliks/commit/3e46150e1283513cfdb2cf6920bfc73921f51987))
* **stream:** drop an unused import ([#3693](https://github.com/fliks-app/fliks/issues/3693)) ([c3f2d85](https://github.com/fliks-app/fliks/commit/c3f2d85e1b558dd231670758641719a0b64de689))
* **tv:** play and handle back on fire tv vega devices ([#3701](https://github.com/fliks-app/fliks/issues/3701)) ([ff9e1d2](https://github.com/fliks-app/fliks/commit/ff9e1d20cf68ab28df075e985e45c8056c426e9e))

## [7.7.2](https://github.com/fliks-app/fliks/compare/v7.7.1...v7.7.2) (2026-12-18)


### Features

* **subtitles:** convert an embedded ASS track to an SRT sidecar ([#3602](https://github.com/fliks-app/fliks/issues/3602)) ([ec8fc0f](https://github.com/fliks-app/fliks/commit/ec8fc0f003661b33f230143bace490b8cac09b15))


### Bug Fixes

* **desktop:** show bitmap subtitles right after a seek ([#3600](https://github.com/fliks-app/fliks/issues/3600)) ([2a41c4c](https://github.com/fliks-app/fliks/commit/2a41c4c6a6e1ee142b377f2c7cf8d7818102035a))
* **desktop:** start mpv on Windows again ([#3618](https://github.com/fliks-app/fliks/issues/3618)) ([3312667](https://github.com/fliks-app/fliks/commit/33126670491a709f20458d0e16a4e201bb794d8d))
* **desktop:** stop macOS crashes when the lid closes ([#3598](https://github.com/fliks-app/fliks/issues/3598)) ([f8a1859](https://github.com/fliks-app/fliks/commit/f8a18594e93093bc53796ba117701f59c32a46cc))
* **downloads:** show the subtitles of downloaded videos on desktop, bitmap tracks too ([#3595](https://github.com/fliks-app/fliks/issues/3595)) ([986f171](https://github.com/fliks-app/fliks/commit/986f171b21f5e965eca3b812b9d2ce78f1302630))
* **i18n:** make library hints media-agnostic ([#3609](https://github.com/fliks-app/fliks/issues/3609)) ([a27e79c](https://github.com/fliks-app/fliks/commit/a27e79cc38377dfbcc301524be64266bc30b1b1c))
* **library:** stop the page from growing on a Safari bounce at the bottom ([#3617](https://github.com/fliks-app/fliks/issues/3617)) ([cb9075f](https://github.com/fliks-app/fliks/commit/cb9075f44bd701e7aa1bcf22e5f181c8c78d3ce0))
* **lyrics:** keep the lyrics toggle while editing and say when a track has none ([#3610](https://github.com/fliks-app/fliks/issues/3610)) ([ff1f96f](https://github.com/fliks-app/fliks/commit/ff1f96f7d64380f4dcdb96608322de72ef681184))
* **music:** ignore accents when pairing a file with a track by title ([#3611](https://github.com/fliks-app/fliks/issues/3611)) ([f65f95e](https://github.com/fliks-app/fliks/commit/f65f95e127c75ec8342e445874dc96e2b6c911b2))
* **player:** offer the next episode when a download plays offline ([#3596](https://github.com/fliks-app/fliks/issues/3596)) ([76bdcf4](https://github.com/fliks-app/fliks/commit/76bdcf4a526543f46154b983c5a44a74fb6206fe))
* **player:** play downloads again on the web ([#3599](https://github.com/fliks-app/fliks/issues/3599)) ([ceacc00](https://github.com/fliks-app/fliks/commit/ceacc00bba36a72593457d85429830124f0d687c))
* **providers:** bundle the latest provider releases ([#3613](https://github.com/fliks-app/fliks/issues/3613)) ([72319f0](https://github.com/fliks-app/fliks/commit/72319f08a7c88f403f948271bff786f03b920264))
* **subtitles:** keep a converted SRT tied to its own track ([#3622](https://github.com/fliks-app/fliks/issues/3622)) ([e35908f](https://github.com/fliks-app/fliks/commit/e35908f267ad8c651db2935bbc0e158405c34314))
* **subtitles:** keep converted SRTs and save download subtitles as they land ([#3619](https://github.com/fliks-app/fliks/issues/3619)) ([2d10663](https://github.com/fliks-app/fliks/commit/2d106631ce1b4c37f0055041b027986e5edc84b8))
* **tasks:** answer the queued row even when the task already started ([#3616](https://github.com/fliks-app/fliks/issues/3616)) ([44d45a2](https://github.com/fliks-app/fliks/commit/44d45a2cdeecbad57b3a0519ede538b1d3c6516b))
* **windows:** keep tray alive on stop and main process live during tray menu ([#3621](https://github.com/fliks-app/fliks/issues/3621)) ([f5522a3](https://github.com/fliks-app/fliks/commit/f5522a3190aaf5acf28d75f239e455fd7cef93af))
* **windows:** make the server tray update and restart work, with a progress window ([#3620](https://github.com/fliks-app/fliks/issues/3620)) ([200308c](https://github.com/fliks-app/fliks/commit/200308ce1c73265cd9547ac9c864e644aa0ce645))

## [7.7.1](https://github.com/fliks-app/fliks/compare/v7.7.0...v7.7.1) (2026-12-17)


### Bug Fixes

* **home:** serve the series next-up episode from the server ([#3593](https://github.com/fliks-app/fliks/issues/3593)) ([9e80710](https://github.com/fliks-app/fliks/commit/9e80710665d4a3082d8ac0911a7fa2ca649b511f))
* **mobile:** open each notification once and smooth the launch screen ([#3590](https://github.com/fliks-app/fliks/issues/3590)) ([769478c](https://github.com/fliks-app/fliks/commit/769478cb7a5e7bb63e4057d5df1ad34ddc199deb))
* **requests:** keep long titles clear of the card menu on mobile ([#3589](https://github.com/fliks-app/fliks/issues/3589)) ([d667c5f](https://github.com/fliks-app/fliks/commit/d667c5f12958975b26ab373316753b69f9d00772))
* **whats-new:** remember seen notes locally when the server is offline ([#3591](https://github.com/fliks-app/fliks/issues/3591)) ([49fcacd](https://github.com/fliks-app/fliks/commit/49fcacdabce2cab7a1bf253131fad9020706be39))

## [7.7.0](https://github.com/fliks-app/fliks/compare/v7.6.0...v7.7.0) (2026-12-16)


### Features

* **admin:** move api keys under advanced and rename sso to oauth ([#3474](https://github.com/fliks-app/fliks/issues/3474)) ([94fae20](https://github.com/fliks-app/fliks/commit/94fae207992e2bfab3a418dd255bd6f40eced0e0))
* **appearance:** add seasonal themes for holidays ([#3581](https://github.com/fliks-app/fliks/issues/3581)) ([e0ff3e5](https://github.com/fliks-app/fliks/commit/e0ff3e5b5cea1c24c315fda518e111671f15e2cf))
* **appearance:** more christmas snow and 7.7.0 what's new notes ([#3586](https://github.com/fliks-app/fliks/issues/3586)) ([539da29](https://github.com/fliks-app/fliks/commit/539da29b9a6eb874c4f9bce666c914681286c477))
* **appletv:** burn in styled subtitles when the server decides to ([#3479](https://github.com/fliks-app/fliks/issues/3479)) ([ac1dbf8](https://github.com/fliks-app/fliks/commit/ac1dbf81e9214a8f08aa69f244132fc59086cffd))
* **audio-player:** give the lyrics the room on large screens ([#3521](https://github.com/fliks-app/fliks/issues/3521)) ([c2d13f1](https://github.com/fliks-app/fliks/commit/c2d13f145afedd8f4c4316dc9412a8a383a9796e))
* **catalog:** add artist and person catalog routes keyed by provider id ([#3541](https://github.com/fliks-app/fliks/issues/3541)) ([1f64551](https://github.com/fliks-app/fliks/commit/1f64551f89f2fff191053e61f1fed009ff0793cb))
* **catalog:** split library pages from catalog pages in the client ([#3538](https://github.com/fliks-app/fliks/issues/3538)) ([3570c1c](https://github.com/fliks-app/fliks/commit/3570c1cebc30bc843be299bc91d0ff42470c9ee0))
* **comics:** read cbt and image-only epub as comic issues ([#3500](https://github.com/fliks-app/fliks/issues/3500)) ([0ee49cc](https://github.com/fliks-app/fliks/commit/0ee49cc1447e2ae151dc0b935f28702b72810a25)), closes [#3492](https://github.com/fliks-app/fliks/issues/3492)
* **comics:** show a cover per issue on the volume page ([#3496](https://github.com/fliks-app/fliks/issues/3496)) ([4b21fe9](https://github.com/fliks-app/fliks/commit/4b21fe9338e9bc2fa96d579726c12ab3e972ac5a))
* **karaoke:** sing a song in one gesture ([#3518](https://github.com/fliks-app/fliks/issues/3518)) ([5bf74d3](https://github.com/fliks-app/fliks/commit/5bf74d3f450d509b5fa9cf863ccffb7f6b753f11))
* **libraries:** group library settings by media type ([#3579](https://github.com/fliks-app/fliks/issues/3579)) ([1d838f8](https://github.com/fliks-app/fliks/commit/1d838f8222c0779db0c16b52a191301a8b497fae))
* **library-scan:** read music albums from their files ([#3525](https://github.com/fliks-app/fliks/issues/3525)) ([705b2d9](https://github.com/fliks-app/fliks/commit/705b2d96534fc2f1df3251bbed8b7f86de9dc156))
* **library-watch:** watch every kind of library ([#3528](https://github.com/fliks-app/fliks/issues/3528)) ([57221f8](https://github.com/fliks-app/fliks/commit/57221f8ec8da11fc14ddeebd4a01e9f32398e042))
* **library:** breadcrumb for picked genres and collections ([#3494](https://github.com/fliks-app/fliks/issues/3494)) ([3c12545](https://github.com/fliks-app/fliks/commit/3c125452fe158c9ea071b7b3ad816577c461ee7d))
* **library:** fold the hero into a full-page search on phones ([#3503](https://github.com/fliks-app/fliks/issues/3503)) ([d877b76](https://github.com/fliks-app/fliks/commit/d877b76042a77f9a6dc5cb50e7a7ef1d15ed1f5c))
* **library:** hide the rating badge on library cards ([#3502](https://github.com/fliks-app/fliks/issues/3502)) ([f6f00b7](https://github.com/fliks-app/fliks/commit/f6f00b779995c655d44b96fe81e488f981b7943f))
* **music-import:** identify albums from their file ids ([#3527](https://github.com/fliks-app/fliks/issues/3527)) ([c898594](https://github.com/fliks-app/fliks/commit/c898594f3b0b58545a34223e0e7c91428867f228))
* **music:** discovery providers order, shared provider-order and artist-row ([#3564](https://github.com/fliks-app/fliks/issues/3564)) ([dfa9993](https://github.com/fliks-app/fliks/commit/dfa9993152d879d4098045464df20cad7a7b98cb))
* **music:** load the next page of tracks and artists on scroll ([#3534](https://github.com/fliks-app/fliks/issues/3534)) ([0be3bfd](https://github.com/fliks-app/fliks/commit/0be3bfd21c9ef14793711183cb8a8366c4bfa910))
* **music:** search the library and the catalog in one request ([#3507](https://github.com/fliks-app/fliks/issues/3507)) ([0f876f5](https://github.com/fliks-app/fliks/commit/0f876f545e8d578feae393b16df32891278140e7))
* **music:** serve top tracks, similar artists and trends from discovery plugins ([#3562](https://github.com/fliks-app/fliks/issues/3562)) ([6de0cfa](https://github.com/fliks-app/fliks/commit/6de0cfaabc76a48796dae88f86ffa36003a029f7))
* **music:** tabbed artist page ([#3547](https://github.com/fliks-app/fliks/issues/3547)) ([fd022e2](https://github.com/fliks-app/fliks/commit/fd022e21a93c2b165e991abdf1f1b6b1adae8579))
* **nav:** move problems from the rail foot into the user menu ([#3576](https://github.com/fliks-app/fliks/issues/3576)) ([947ca0e](https://github.com/fliks-app/fliks/commit/947ca0e550cee6d247414d3d54604cbf17d23126))
* **nav:** open the icon rail from a topbar burger on touch widths ([#3582](https://github.com/fliks-app/fliks/issues/3582)) ([598150b](https://github.com/fliks-app/fliks/commit/598150bffb9d7911ef54203e2c48b35e11cb3f29))
* one acquisition state across pages and a unified library header ([#3493](https://github.com/fliks-app/fliks/issues/3493)) ([3d4a97f](https://github.com/fliks-app/fliks/commit/3d4a97ffc9332ddd352632071d61714b98825244))
* **player:** keep the skip pill up and count down to the next episode ([#3532](https://github.com/fliks-app/fliks/issues/3532)) ([80ca48a](https://github.com/fliks-app/fliks/commit/80ca48a8b2d3d5cd8ce91a1fc20a3994f3f1fb0e))
* **player:** split video and controls across a half-folded screen ([#3498](https://github.com/fliks-app/fliks/issues/3498)) ([37fd521](https://github.com/fliks-app/fliks/commit/37fd5215750f2f1ae593ebec0ab3a9eb2b4c743b))
* **playlists:** match the playlist pages to the album page ([#3499](https://github.com/fliks-app/fliks/issues/3499)) ([a7c802f](https://github.com/fliks-app/fliks/commit/a7c802f3663d38424d884a2f54b90aba62bf1722))
* **problems:** give problem reports their own page and player entry ([#3565](https://github.com/fliks-app/fliks/issues/3565)) ([2e7dba9](https://github.com/fliks-app/fliks/commit/2e7dba99c02474957b5b92b75ec2fb5825396878))
* **problems:** show the reported title as the report dialog subtitle ([#3585](https://github.com/fliks-app/fliks/issues/3585)) ([18d1dd7](https://github.com/fliks-app/fliks/commit/18d1dd7ae253fdd57d5961beea6d3986d6a1a74c))
* **scroller:** show row arrows on hover anywhere over the row ([#3487](https://github.com/fliks-app/fliks/issues/3487)) ([859e185](https://github.com/fliks-app/fliks/commit/859e1855094ce0d444d3a37d456079bde75c6578))
* **search:** merge music library and catalog into one list per kind ([#3577](https://github.com/fliks-app/fliks/issues/3577)) ([fd88e4a](https://github.com/fliks-app/fliks/commit/fd88e4ad143d76adae5e41fff83e2df3da714bc5))
* **streaming:** opt-in burn-in of styled subtitles ([#3477](https://github.com/fliks-app/fliks/issues/3477)) ([2311017](https://github.com/fliks-app/fliks/commit/231101753221a839899fa39bb2065471e455ef98))


### Bug Fixes

* **android:** size embedded ASS cues to the picture and drop drawing events ([#3483](https://github.com/fliks-app/fliks/issues/3483)) ([1cfdea2](https://github.com/fliks-app/fliks/commit/1cfdea28ac12e8d09fce9d4f26af87e5fd6ea0d9))
* **android:** stack top and bottom subtitles in one wrapped block ([#3482](https://github.com/fliks-app/fliks/issues/3482)) ([7e61eb8](https://github.com/fliks-app/fliks/commit/7e61eb81e1854c20f96537e0ed6cbc03abd32b60))
* **auth:** keep oidc starts out of the per-address login budget ([#3558](https://github.com/fliks-app/fliks/issues/3558)) ([52ffac8](https://github.com/fliks-app/fliks/commit/52ffac8fb80d980419b2539fb7d3c7b4faebb1fe))
* **catalog:** load the artist card and its discography separately ([#3556](https://github.com/fliks-app/fliks/issues/3556)) ([011618b](https://github.com/fliks-app/fliks/commit/011618b0b7b4a5149c130afcc93f76e6c723d4c0))
* **catalog:** validate snapshot reads and record the person and artist marks ([#3545](https://github.com/fliks-app/fliks/issues/3545)) ([07b6538](https://github.com/fliks-app/fliks/commit/07b653806c2e1a2c67a99ef7fd2932a32dc0a3d9))
* **ci:** check out the amazon store images in the amazon job ([#3468](https://github.com/fliks-app/fliks/issues/3468)) ([e2bf0ad](https://github.com/fliks-app/fliks/commit/e2bf0ad660bee0d7e594a3fbe581193c62e14712))
* **dashboard:** drop the needs-attention kpi card ([#3472](https://github.com/fliks-app/fliks/issues/3472)) ([ac70853](https://github.com/fliks-app/fliks/commit/ac70853dd4e01c94960956a4fd4131ad4b090259))
* **db:** renumber the music title squash migration to 1525 ([#3568](https://github.com/fliks-app/fliks/issues/3568)) ([d9d7b15](https://github.com/fliks-app/fliks/commit/d9d7b155eaf036eb4d61735c2a752febf0057167))
* **desktop:** draw embedded subtitles from the container in direct play ([#3478](https://github.com/fliks-app/fliks/issues/3478)) ([225fa29](https://github.com/fliks-app/fliks/commit/225fa29ccc7e893b5a69561be8f5ce90770efcef))
* **hero-carousel:** align the phone hero with the title page ([#3504](https://github.com/fliks-app/fliks/issues/3504)) ([d78f06e](https://github.com/fliks-app/fliks/commit/d78f06ed37e74495ea2bdbb80ee5826ba6c1822c))
* **karaoke:** align late lyrics when no worker separates ([#3520](https://github.com/fliks-app/fliks/issues/3520)) ([ead761e](https://github.com/fliks-app/fliks/commit/ead761e07f9403620338dabc6b85774437f9e99e))
* **karaoke:** review fixes of the music search and sing requests ([#3560](https://github.com/fliks-app/fliks/issues/3560)) ([2bab5ed](https://github.com/fliks-app/fliks/commit/2bab5ed113f19dab890937b81000852b967e195b))
* **layout:** keep the rail footer and page ends above the bottom system bar ([#3484](https://github.com/fliks-app/fliks/issues/3484)) ([a5e3118](https://github.com/fliks-app/fliks/commit/a5e3118dfa8f2a1519bfaf9cb77390f2730e18d8))
* **library:** hide the collections tab when the library has no movies or series ([#3559](https://github.com/fliks-app/fliks/issues/3559)) ([3349286](https://github.com/fliks-app/fliks/commit/334928611ca6a8c50043ddfa2d157f190259302a))
* **library:** stop the page from shifting sideways ([#3530](https://github.com/fliks-app/fliks/issues/3530)) ([ac122d7](https://github.com/fliks-app/fliks/commit/ac122d7718d6b4a7afbfdebee046db6fc740cda5))
* **metadata:** explicit search walk, music search order and degraded header ([#3540](https://github.com/fliks-app/fliks/issues/3540)) ([ea52206](https://github.com/fliks-app/fliks/commit/ea52206ea905014b690a6bff873bbf174137e350))
* **music:** join the held album when a transferred track names no release ([#3537](https://github.com/fliks-app/fliks/issues/3537)) ([4021e2f](https://github.com/fliks-app/fliks/commit/4021e2f13ec6d5b874a7611d1f0e541d5352ef72))
* **music:** resolve provider tracks by artist, shared resolve guard, review fixes ([#3571](https://github.com/fliks-app/fliks/issues/3571)) ([9ec737a](https://github.com/fliks-app/fliks/commit/9ec737af1ba732a745c484c08d958411463a4cca))
* **music:** review fixes of the discovery providers ([#3573](https://github.com/fliks-app/fliks/issues/3573)) ([b355a8c](https://github.com/fliks-app/fliks/commit/b355a8c74cc65d41499c0ed0dfda3791b92e5760))
* **persons:** count failed refreshes as attempts, honour late locks ([#3544](https://github.com/fliks-app/fliks/issues/3544)) ([8f0f18e](https://github.com/fliks-app/fliks/commit/8f0f18eb3657be27a5de836d1eedae96cc08f055))
* **player:** fall back to the server on a damaged file and show why in QoE ([#3533](https://github.com/fliks-app/fliks/issues/3533)) ([8e80753](https://github.com/fliks-app/fliks/commit/8e80753feb96a52a7554ebd191b2127c05504112))
* **plugins:** accept plugin ids up to 2048 bytes ([#3580](https://github.com/fliks-app/fliks/issues/3580)) ([8459f5e](https://github.com/fliks-app/fliks/commit/8459f5e6d4034d6a429268196b8e902b31e5cb8e))
* **plugins:** refuse a namespace idPattern that cannot compile at install ([#3578](https://github.com/fliks-app/fliks/issues/3578)) ([c210103](https://github.com/fliks-app/fliks/commit/c2101034b37dfa2c0089da4ce284c6f0e6ac67fb))
* **plugins:** set the music discovery floor to 7.7.0 ([#3570](https://github.com/fliks-app/fliks/issues/3570)) ([433615b](https://github.com/fliks-app/fliks/commit/433615ba89979b8ebd3fdaaec8a30b7311eedd4d))
* **popover-menu:** fit a flyout's whole content on screen ([#3497](https://github.com/fliks-app/fliks/issues/3497)) ([55f7b3c](https://github.com/fliks-app/fliks/commit/55f7b3c2f5775d8ca391b651ea349035af79026b))
* **problems:** clear corrupt file reports and no empty generated subtitles ([#3561](https://github.com/fliks-app/fliks/issues/3561)) ([c4bc692](https://github.com/fliks-app/fliks/commit/c4bc69228f7044578a8ff0337f600f70736aa28a))
* **providers:** bundle the latest book, music, artwork and mapping providers ([#3471](https://github.com/fliks-app/fliks/issues/3471)) ([94d5622](https://github.com/fliks-app/fliks/commit/94d5622b9517d6170666e812a21bb499e59be7db))
* **providers:** bundle the latest provider releases ([#3575](https://github.com/fliks-app/fliks/issues/3575)) ([6ef8a3c](https://github.com/fliks-app/fliks/commit/6ef8a3c11ea635eafc211cf77951be493719bea0))
* **providers:** bundle tmdb 1.8.0 and tvdb 1.7.0 ([#3470](https://github.com/fliks-app/fliks/issues/3470)) ([f1c84bb](https://github.com/fliks-app/fliks/commit/f1c84bb6ebe461b60e2ef7aefe4d2c7c5675741c))
* **push:** say a requested title is available, not ready to watch ([#3535](https://github.com/fliks-app/fliks/issues/3535)) ([236c875](https://github.com/fliks-app/fliks/commit/236c8750eb9e6036a0c6d454221a73d2f2b3fe8b))
* **pwa:** show the update overlay only when a reload follows ([#3485](https://github.com/fliks-app/fliks/issues/3485)) ([a5d9caa](https://github.com/fliks-app/fliks/commit/a5d9caa0ca67bf57d11d658d4d716df0e4002207))
* **reader:** keep image pages of a pdf out of the dark theme ([#3488](https://github.com/fliks-app/fliks/issues/3488)) ([3a91330](https://github.com/fliks-app/fliks/commit/3a91330daa9051c983f301398be22b4e9d7fc1f3))
* **requests:** stop asking title-state about comics and podcasts ([#3495](https://github.com/fliks-app/fliks/issues/3495)) ([3d06e80](https://github.com/fliks-app/fliks/commit/3d06e80d5c797ac272ecd3a1e557e9c14ef8c228)), closes [#3490](https://github.com/fliks-app/fliks/issues/3490)
* **search:** show music albums like the other search cards and find them by artist ([#3583](https://github.com/fliks-app/fliks/issues/3583)) ([17f3e5a](https://github.com/fliks-app/fliks/commit/17f3e5a8045a2fce64c54657c3e28cbc4694bd24))
* **store:** push every amazon listing image from store/ ([#3466](https://github.com/fliks-app/fliks/issues/3466)) ([dc7cbf8](https://github.com/fliks-app/fliks/commit/dc7cbf8aa0687b60cacbeaad18471ac596da07e8))
* **streaming:** keep surround as e-ac3 on tvs that take only stereo opus ([#3501](https://github.com/fliks-app/fliks/issues/3501)) ([50c9cf3](https://github.com/fliks-app/fliks/commit/50c9cf32d51146b65d2ac73812fda8350409e401))
* **subtitles:** refuse an ocr run while its task is still active ([#3489](https://github.com/fliks-app/fliks/issues/3489)) ([5287fdf](https://github.com/fliks-app/fliks/commit/5287fdfe061198726117a5a6443eb58c7e3ff0d7))
* **tasks:** stop reattach from restarting a body that just ended ([#3531](https://github.com/fliks-app/fliks/issues/3531)) ([7a07997](https://github.com/fliks-app/fliks/commit/7a0799784ca78266ebbf6344339445e1d4f7f8cf))
* **test:** remove three sources of intermittent test failures ([#3546](https://github.com/fliks-app/fliks/issues/3546)) ([93b918b](https://github.com/fliks-app/fliks/commit/93b918bb8bca25fd578f30fb544c7541d29301f7))
* **tv:** TV player sizing, karaoke mix in settings and scroller fixes ([#3526](https://github.com/fliks-app/fliks/issues/3526)) ([5f319bb](https://github.com/fliks-app/fliks/commit/5f319bb345b3ef30329a91646eb5969929301c99))
* **webos:** ship a downlevelled stylesheet for TVs before Chromium 111 ([#3519](https://github.com/fliks-app/fliks/issues/3519)) ([0774775](https://github.com/fliks-app/fliks/commit/07747755e91fb0639ea28389f6b77a7639374956))
* **whats-new:** wait for the pending update while a worker controls the page ([#3486](https://github.com/fliks-app/fliks/issues/3486)) ([4c58cf1](https://github.com/fliks-app/fliks/commit/4c58cf1603ed382b4212d527ea4cc7f31ad3d15e))

## [7.6.0](https://github.com/fliks-app/fliks/compare/v7.5.2...v7.6.0) (2026-12-09)


### Features

* **appletv:** connect to a server in one step from the setup screen ([#3462](https://github.com/fliks-app/fliks/issues/3462)) ([1c9ac78](https://github.com/fliks-app/fliks/commit/1c9ac7891d29b1e5c55ac4881ce714dd048b0e7e))
* **optimize-queue:** engine 1.49 pause reasons, hardware hand-back, not-ready ([#3417](https://github.com/fliks-app/fliks/issues/3417)) ([d276dea](https://github.com/fliks-app/fliks/commit/d276deaee0d1d5cda02977fd0b7e2957aca5966c))
* **plugins:** let a provider find the work of a given kind ([#3458](https://github.com/fliks-app/fliks/issues/3458)) ([cca2e7e](https://github.com/fliks-app/fliks/commit/cca2e7efa9d2a47594eccb348a0b3b744e09a962))


### Bug Fixes

* **activity:** keep an open history group's rows during a refresh ([#3441](https://github.com/fliks-app/fliks/issues/3441)) ([82f148a](https://github.com/fliks-app/fliks/commit/82f148abdddc3d42eaf1a9a2de886d321e6ed249))
* **android:** slide on-screen subtitles when the player controls toggle ([#3465](https://github.com/fliks-app/fliks/issues/3465)) ([f865b3e](https://github.com/fliks-app/fliks/commit/f865b3e09072c6ce9bdfa3878a7200aaa2a73a64))
* **appletv:** lay the media detail and the pages out beside the navigation rail ([#3420](https://github.com/fliks-app/fliks/issues/3420)) ([8fbc8f4](https://github.com/fliks-app/fliks/commit/8fbc8f48adb0173f449f02b3abfd1d004884e75a))
* **books:** accept the isbn a scan names as a relink id ([#3443](https://github.com/fliks-app/fliks/issues/3443)) ([f55b435](https://github.com/fliks-app/fliks/commit/f55b43511922465d50bce4698bf22a0e99eff4e0)), closes [#3440](https://github.com/fliks-app/fliks/issues/3440)
* bulk task feedback and dropped provider ids ([#3423](https://github.com/fliks-app/fliks/issues/3423)) ([c9251c3](https://github.com/fliks-app/fliks/commit/c9251c3a790b5a5aaceeb917ecf337788e2360c1))
* **deps:** flaky subtitle sync test and grouped capacitor updates ([#3442](https://github.com/fliks-app/fliks/issues/3442)) ([227df9a](https://github.com/fliks-app/fliks/commit/227df9aa3c1cb23c16ebe69cce5ada7696083ff1))
* **i18n:** keep french punctuation off the start of a line ([#3460](https://github.com/fliks-app/fliks/issues/3460)) ([8836840](https://github.com/fliks-app/fliks/commit/88368407280fed715c9e669b10a0798eb09e6e28))
* **ingest:** relink a video by the imdb id its scan names ([#3452](https://github.com/fliks-app/fliks/issues/3452)) ([df8e30e](https://github.com/fliks-app/fliks/commit/df8e30e20dc4c9907b179e364ce9a225b3efd323))
* **media-detail:** place the request controls in the hero and hide them once available ([#3424](https://github.com/fliks-app/fliks/issues/3424)) ([0928dbe](https://github.com/fliks-app/fliks/commit/0928dbefcf4c6f344472dfdc22bd93f81a672f58))
* **optimize-queue:** keep workers alive, surface waits and failures, fix the ETA ([#3415](https://github.com/fliks-app/fliks/issues/3415)) ([17544fa](https://github.com/fliks-app/fliks/commit/17544fa016712737ccc0868f9bc208393893d38c))
* **optimize-queue:** let a manual retry plan the GPU again after a hand-back ([#3421](https://github.com/fliks-app/fliks/issues/3421)) ([41bdd59](https://github.com/fliks-app/fliks/commit/41bdd59742cf28f848d8ba3f325ea546e49ab195))
* **popover-menu:** remove a closing sheet when its page is cached ([#3455](https://github.com/fliks-app/fliks/issues/3455)) ([f00fccf](https://github.com/fliks-app/fliks/commit/f00fccfd9cecd6bd55f22f5b5a69cf6aaeb76b17))
* **server:** egress -0, party start notice in the room, settle after a delete ([#3418](https://github.com/fliks-app/fliks/issues/3418)) ([6c6743b](https://github.com/fliks-app/fliks/commit/6c6743b71645852a84b71788583b5a00172a2b26))
* **store:** retake the web screenshots edge to edge and in french ([#3457](https://github.com/fliks-app/fliks/issues/3457)) ([62e0edb](https://github.com/fliks-app/fliks/commit/62e0edb471f077ca025311bb5954291fb63beb57))
* **subtitles:** convert ass to srt with the engine's parser ([#3464](https://github.com/fliks-app/fliks/issues/3464)) ([184603c](https://github.com/fliks-app/fliks/commit/184603c2d4b8be3f6f88ac2e1d5afca3bf2d0e6a))
* **subtitles:** keep converted cues free of empty lines and ass drawings ([#3461](https://github.com/fliks-app/fliks/issues/3461)) ([6c9fcc6](https://github.com/fliks-app/fliks/commit/6c9fcc67fb291ae926df8b14e38ae395ca726191)), closes [#3459](https://github.com/fliks-app/fliks/issues/3459)

## [7.5.2](https://github.com/fliks-app/fliks/compare/v7.5.1...v7.5.2) (2026-12-07)


### Features

* **acquisition:** clearer download status on the media page and a grouped downloads queue ([#3385](https://github.com/fliks-app/fliks/issues/3385)) ([c25437b](https://github.com/fliks-app/fliks/commit/c25437b37e9f03c4e6c402d09222d1d20d58d925))
* **engine:** raise a task's tracked engine jobs by id when it is lifted ([#3402](https://github.com/fliks-app/fliks/issues/3402)) ([2b1d612](https://github.com/fliks-app/fliks/commit/2b1d61248dbb338daaa3be442ce9f493e58b62a0))
* **engine:** submit attended work at high priority for the playback hold ([#3394](https://github.com/fliks-app/fliks/issues/3394)) ([3f9d07d](https://github.com/fliks-app/fliks/commit/3f9d07dd46f6a1dde73fc08373cc8d463559be65))
* **history:** split the watch history into video, music and books tabs ([#3393](https://github.com/fliks-app/fliks/issues/3393)) ([bea6a12](https://github.com/fliks-app/fliks/commit/bea6a1250720fa1cbf9b948c17d48e28a6163a87))
* **metadata:** read series from TVDB first by default ([#3404](https://github.com/fliks-app/fliks/issues/3404)) ([50cb65d](https://github.com/fliks-app/fliks/commit/50cb65dfe3d07732719e18cc3436da486017ff3b))
* **music:** album and track monitoring like series, music ux pass ([#3391](https://github.com/fliks-app/fliks/issues/3391)) ([8bccacb](https://github.com/fliks-app/fliks/commit/8bccacb65e7ea52dd78a77e66c031e66c949fb94))
* **search:** show the movie/series badge on library results ([#3387](https://github.com/fliks-app/fliks/issues/3387)) ([60dd614](https://github.com/fliks-app/fliks/commit/60dd6148f72a9561c34b60e1ca78af770aff03b2))


### Bug Fixes

* **acquisition:** clearer request rows, season pack wording and transfer details ([#3398](https://github.com/fliks-app/fliks/issues/3398)) ([8727416](https://github.com/fliks-app/fliks/commit/8727416f29d47bf21a934a09cf6275ffcc1d286d))
* **acquisition:** search and match specials by every name releases give them ([#3386](https://github.com/fliks-app/fliks/issues/3386)) ([bc5947f](https://github.com/fliks-app/fliks/commit/bc5947f9e3c4cabae164ab61577c35947493116b))
* **card-actions:** open the card menu on the platform long-press ([#3411](https://github.com/fliks-app/fliks/issues/3411)) ([b44d6eb](https://github.com/fliks-app/fliks/commit/b44d6eb2460404449235f28779639a458c89f7f2))
* **client:** open every native select through the app picker ([#3396](https://github.com/fliks-app/fliks/issues/3396)) ([1d3193b](https://github.com/fliks-app/fliks/commit/1d3193b0b26623088e55edd94934fb3d7ee63c73))
* **dashboard:** round the top of every stacked bar, whatever segment tops it ([#3392](https://github.com/fliks-app/fliks/issues/3392)) ([f15e398](https://github.com/fliks-app/fliks/commit/f15e398ecfb6594e2a6c13d533bed74adacf9d6d))
* **engine:** bump the engine to 1.48.1 ([#3408](https://github.com/fliks-app/fliks/issues/3408)) ([d686885](https://github.com/fliks-app/fliks/commit/d686885836e18acd06fcbf89f051973b7e53dcd3))
* **health:** flag a folder unmounted only after two probe timeouts in a row ([#3400](https://github.com/fliks-app/fliks/issues/3400)) ([5ab39d9](https://github.com/fliks-app/fliks/commit/5ab39d955ad85652615215c6151d047c7d14fc8d))
* **i18n:** rename the acquisition queue page to activity ([#3390](https://github.com/fliks-app/fliks/issues/3390)) ([1840d95](https://github.com/fliks-app/fliks/commit/1840d95fdeeda5b27f2e5514d31e91d36ba6e59b))
* **i18n:** reword the dashboard and playback quality strings ([#3399](https://github.com/fliks-app/fliks/issues/3399)) ([9ffad59](https://github.com/fliks-app/fliks/commit/9ffad59bbba97bb611e26625e0598920ba8be88d))
* **layout:** right-align the update button when no cast picker shows ([#3381](https://github.com/fliks-app/fliks/issues/3381)) ([e9dabd0](https://github.com/fliks-app/fliks/commit/e9dabd0caae9db99788484ca7f30851bf57a8e79))
* **media-detail:** move the edit row into the metadata submenu ([#3382](https://github.com/fliks-app/fliks/issues/3382)) ([f660238](https://github.com/fliks-app/fliks/commit/f660238d817c07016c3ad1f6b0da9dccbe72a347))
* **nav-rail:** keep the user menu whole past the rail edge ([#3401](https://github.com/fliks-app/fliks/issues/3401)) ([8ee5cf6](https://github.com/fliks-app/fliks/commit/8ee5cf6b79e100eccb3db8f1078e147c0482cc9c))
* **optimize:** leave a truncated file alone instead of rewriting its duration ([#3395](https://github.com/fliks-app/fliks/issues/3395)) ([db8d0c2](https://github.com/fliks-app/fliks/commit/db8d0c2ab79c30cc3c2056b9567b0b088ec50581))
* **optimize:** show queue estimates per level as wrapping tiles ([#3407](https://github.com/fliks-app/fliks/issues/3407)) ([c1b2a76](https://github.com/fliks-app/fliks/commit/c1b2a76ef6f4a0ffe209f4168adcb7ca5946a6fb))
* **player:** back off a recovery whose fresh session dies, route a lost node through it ([#3384](https://github.com/fliks-app/fliks/issues/3384)) ([c9dca73](https://github.com/fliks-app/fliks/commit/c9dca732b4399b2b1b6b92186dee0ab5feb81fdc))
* **requests:** confirm a deletion request approval instead of the add dialog ([#3379](https://github.com/fliks-app/fliks/issues/3379)) ([81c2c61](https://github.com/fliks-app/fliks/commit/81c2c614947bbb61ca3670bf824ce461272fb4fa))
* **scene:** map TVDB and absolute anime numbering onto the library ([#3403](https://github.com/fliks-app/fliks/issues/3403)) ([c0bccc9](https://github.com/fliks-app/fliks/commit/c0bccc9263eac5a3959d57627a5c31111927dff4))
* **sse:** mint an event ticket on the web so an expired cookie refreshes ([#3405](https://github.com/fliks-app/fliks/issues/3405)) ([e0e2dc7](https://github.com/fliks-app/fliks/commit/e0e2dc7214e177bd102e2ae5acae652a4186cfc0))
* **wanted:** say a title without a quality profile is never searched ([#3389](https://github.com/fliks-app/fliks/issues/3389)) ([a010221](https://github.com/fliks-app/fliks/commit/a0102214ef93c5f25ad7c98b787605f43e3aeba4))


### Miscellaneous Chores

* release 7.5.2 ([#3397](https://github.com/fliks-app/fliks/issues/3397)) ([6631dd3](https://github.com/fliks-app/fliks/commit/6631dd34c4ec6ff0ae2b0821a1c49301e925507f))

## [7.5.1](https://github.com/fliks-app/fliks/compare/v7.5.0...v7.5.1) (2026-12-04)


### Features

* **client:** offline bar above the dock and card status icons ([#3356](https://github.com/fliks-app/fliks/issues/3356)) ([ae87f6e](https://github.com/fliks-app/fliks/commit/ae87f6ec38c8a9e70d4c37ef795eef184ce025e6))
* **client:** resume button with built-in progress and roomier library rows ([#3355](https://github.com/fliks-app/fliks/issues/3355)) ([f3d3983](https://github.com/fliks-app/fliks/commit/f3d3983353e54de28cd458ffa1fc2ef6aa095df2))
* **dashboard:** count background jobs and GPU work on the transcoder tile ([#3367](https://github.com/fliks-app/fliks/issues/3367)) ([628fb64](https://github.com/fliks-app/fliks/commit/628fb64b01846c0df13840b9b98f4e5e5a6f9ddd))
* **optimize:** one machine per worker token, HTTP workers read from their worker URL, pages rework ([#3376](https://github.com/fliks-app/fliks/issues/3376)) ([dc542e6](https://github.com/fliks-app/fliks/commit/dc542e6c0307056e7a9e18861e55c4bab77141a8))


### Bug Fixes

* **acquisition:** pad the stepper above the status row divider ([#3372](https://github.com/fliks-app/fliks/issues/3372)) ([3ad290e](https://github.com/fliks-app/fliks/commit/3ad290e07c1a84ee10bc052139c78dc8a1ecf9e0))
* **acquisition:** search non-Latin originals under their English title ([#3370](https://github.com/fliks-app/fliks/issues/3370)) ([486bd37](https://github.com/fliks-app/fliks/commit/486bd37e0834f823b3d121746e1f3d7b590846c6))
* **activity:** move optimization out of the live list and quiet its rows ([#3358](https://github.com/fliks-app/fliks/issues/3358)) ([8adb2c2](https://github.com/fliks-app/fliks/commit/8adb2c2802ffb302e08f928091e9bd74169a6917))
* **activity:** show only the device kind on a running task ([#3362](https://github.com/fliks-app/fliks/issues/3362)) ([ccd7202](https://github.com/fliks-app/fliks/commit/ccd7202e533dc79373e2899204d65e9deeaebcaa))
* **client:** give boxed tabs the radius concentric with their box ([#3366](https://github.com/fliks-app/fliks/issues/3366)) ([229a691](https://github.com/fliks-app/fliks/commit/229a6913da93b09b8664fbc83d5f6239bf757cc1))
* **client:** keep top-left card badges clear of the watched button ([#3363](https://github.com/fliks-app/fliks/issues/3363)) ([1828c6b](https://github.com/fliks-app/fliks/commit/1828c6b0d7e0556a09992f7a923bae65966507b9))
* **client:** land server updates in one reload before the what's new notes ([#3378](https://github.com/fliks-app/fliks/issues/3378)) ([495a452](https://github.com/fliks-app/fliks/commit/495a452403a200cae513ac33a743cc793acae177))
* **client:** route lucide icon classes through the class input ([#3350](https://github.com/fliks-app/fliks/issues/3350)) ([f26a78f](https://github.com/fliks-app/fliks/commit/f26a78f0695c743fa15510a33a4c05f31ca40638))
* **client:** stop nested modal headers from doubling their padding ([#3361](https://github.com/fliks-app/fliks/issues/3361)) ([96202be](https://github.com/fliks-app/fliks/commit/96202bec11f9176382289f7c8a9c18179464834a))
* **dashboard:** read transcode reason flags from the stored objects ([#3359](https://github.com/fliks-app/fliks/issues/3359)) ([05c96db](https://github.com/fliks-app/fliks/commit/05c96db15ff27da409fd181ee3962390b3c2b6fa))
* **dashboard:** trim the transcoder tile and the server strip ([#3375](https://github.com/fliks-app/fliks/issues/3375)) ([ac9c0a7](https://github.com/fliks-app/fliks/commit/ac9c0a71676c096fa95c62472456a8a18d9561fc))
* **desktop:** skip the single-instance lock in the Mac App Store build ([#3369](https://github.com/fliks-app/fliks/issues/3369)) ([bf63354](https://github.com/fliks-app/fliks/commit/bf6335409e333eec3860abf408eae34d9fbc362b))
* **dev:** keep every table when re-baselining the dev database ([#3354](https://github.com/fliks-app/fliks/issues/3354)) ([6c2beb9](https://github.com/fliks-app/fliks/commit/6c2beb983ef8f999cd84677a0c6c822f905af1ad))
* **engine:** bump to 1.44.1 so karaoke no longer exhausts memory ([#3374](https://github.com/fliks-app/fliks/issues/3374)) ([73c2ab2](https://github.com/fliks-app/fliks/commit/73c2ab2ab51f2aaaf55c7b19f5d1ca1006a710ee))
* **ingest:** detect sparse files with SEEK_HOLE instead of st_blocks ([#3351](https://github.com/fliks-app/fliks/issues/3351)) ([634bfe5](https://github.com/fliks-app/fliks/commit/634bfe58d6e803f6f5167fc9a2b9aefa0e9dfb41))
* **karaoke:** clarify the aligner labels and move GPU setup to the docs ([#3368](https://github.com/fliks-app/fliks/issues/3368)) ([8969e2b](https://github.com/fliks-app/fliks/commit/8969e2b2fdb295fae20f86eff08e36868a940744))
* **media-card:** reserve the two-line caption only inside a virtual grid ([#3364](https://github.com/fliks-app/fliks/issues/3364)) ([abc1dde](https://github.com/fliks-app/fliks/commit/abc1dde6ea22c95608454ebcc6401ebba0630b94))
* **media-detail:** hide the eye-off icon on a season with every file on disk ([#3377](https://github.com/fliks-app/fliks/issues/3377)) ([d6c3825](https://github.com/fliks-app/fliks/commit/d6c38259c6189f9e9ffc7f969bee19cc52f99b3d))
* **media-detail:** keep empty modal hosts out of the page column gap ([#3365](https://github.com/fliks-app/fliks/issues/3365)) ([ab1ac0d](https://github.com/fliks-app/fliks/commit/ab1ac0dfbc96a886ab866d86d7cd6c6c10c04a3a))
* **player:** recover cleanly after hours in the background ([#3353](https://github.com/fliks-app/fliks/issues/3353)) ([7fc7893](https://github.com/fliks-app/fliks/commit/7fc7893cbcf68db85aee467529297c1408206c8c))
* **player:** tell a slow or dropped direct play from an undecodable file ([#3371](https://github.com/fliks-app/fliks/issues/3371)) ([a76cafb](https://github.com/fliks-app/fliks/commit/a76cafbe252c5de2b0a7d2d092a637e72d87c762))
* **subtitles:** space the cards of the stats tab ([#3360](https://github.com/fliks-app/fliks/issues/3360)) ([bdbced7](https://github.com/fliks-app/fliks/commit/bdbced7cfdb95ba831b9c59adbc2a89fb1788c4f))

## [7.5.0](https://github.com/fliks-app/fliks/compare/v7.4.0...v7.5.0) (2026-12-02)


### Features

* acquisition rows shared by every kind, and replacing a download in flight ([#3258](https://github.com/fliks-app/fliks/issues/3258)) ([2fa2b41](https://github.com/fliks-app/fliks/commit/2fa2b41ec97155394ff20bfcbdc326108495fbe7))
* **activity:** add the unified activity page ([#3270](https://github.com/fliks-app/fliks/issues/3270)) ([6bb1cad](https://github.com/fliks-app/fliks/commit/6bb1cad79c5a4295ec382989163103f18718d32c))
* **android:** update the sideload APK from the GitHub release ([#3242](https://github.com/fliks-app/fliks/issues/3242)) ([a42aabf](https://github.com/fliks-app/fliks/commit/a42aabf56919baf402d9a883e82583e91dec1496))
* **appletv:** reopen on stream.reload and show playback_node_unavailable ([#3280](https://github.com/fliks-app/fliks/issues/3280)) ([48d1db1](https://github.com/fliks-app/fliks/commit/48d1db1cff09bad70c8f7941e75285206c85bed6))
* **client:** lift cards and tables off the page background ([#3329](https://github.com/fliks-app/fliks/issues/3329)) ([2c7cb0b](https://github.com/fliks-app/fliks/commit/2c7cb0b575b4b2f0f3daec8f8639183a1206ce00))
* **client:** open subtitle generation from audio in a dialog ([#3255](https://github.com/fliks-app/fliks/issues/3255)) ([4d16bbb](https://github.com/fliks-app/fliks/commit/4d16bbb88b5d39b6637b9d13a2205e958a2a89f6))
* **dashboard:** add transcoder load, media egress and outside-home blocks ([#3300](https://github.com/fliks-app/fliks/issues/3300)) ([643a140](https://github.com/fliks-app/fliks/commit/643a140121f5b919a0fa8d5c0af76b9342a853b4))
* **dashboard:** rebuild the admin dashboard page and its attention list ([#3289](https://github.com/fliks-app/fliks/issues/3289)) ([0d2ac89](https://github.com/fliks-app/fliks/commit/0d2ac893bccfe2039a750b2893a9cd024e2873cf))
* **downloads:** retry 503 and restart on download_restart on android and ios ([#3279](https://github.com/fliks-app/fliks/issues/3279)) ([51dc39b](https://github.com/fliks-app/fliks/commit/51dc39b920c7808f8223990fef117f28150f7fad))
* **downloads:** survive a relocated pinned session on web and desktop ([#3278](https://github.com/fliks-app/fliks/issues/3278)) ([1330cc2](https://github.com/fliks-app/fliks/commit/1330cc29fe0fcca9b52073ea5242cf3ce3517f30))
* **libraries:** add the watched-folder settings and the watch activity origin ([#3291](https://github.com/fliks-app/fliks/issues/3291)) ([a0ab4bc](https://github.com/fliks-app/fliks/commit/a0ab4bc4bce5ea260275e7256c4ab4a36eaf8ecb))
* **libraries:** import files copied into watched library folders ([#3306](https://github.com/fliks-app/fliks/issues/3306)) ([131084b](https://github.com/fliks-app/fliks/commit/131084b08e56ce7f7a1c35917278f74db167bf6f))
* **libraries:** show the libraries as a table with size and order ([#3287](https://github.com/fliks-app/fliks/issues/3287)) ([275594d](https://github.com/fliks-app/fliks/commit/275594dce9f2a05bd957fd075686f4b2150238ca))
* **optimize:** run optimize and karaoke on tasks with encode, step and fact tables ([#3261](https://github.com/fliks-app/fliks/issues/3261)) ([81ef499](https://github.com/fliks-app/fliks/commit/81ef499f2f402039af76859030901d589543e53c))
* **optimize:** set each device's job limit and GPU pause on the worker cards ([#3335](https://github.com/fliks-app/fliks/issues/3335)) ([6e354f4](https://github.com/fliks-app/fliks/commit/6e354f4eeba761adfc3c4b0d865c2ec02f23bbbe))
* **optimize:** show the episode code next to the title in the queue ([#3333](https://github.com/fliks-app/fliks/issues/3333)) ([5dd1712](https://github.com/fliks-app/fliks/commit/5dd17120b92cba6c523891249c66d37fb9b96a7f))
* **playback:** add playback node tokens, node token and nodes config push ([#3290](https://github.com/fliks-app/fliks/issues/3290)) ([bade83f](https://github.com/fliks-app/fliks/commit/bade83fe8bacb28dec3b8f2873cdad336c0b32b1))
* **playback:** offer node updates, relay node state and surface nodes in the admin views ([#3296](https://github.com/fliks-app/fliks/issues/3296)) ([6783f61](https://github.com/fliks-app/fliks/commit/6783f61298347d9921741a4e680fbd26fda89bc1))
* **playback:** run playback sessions on remote engine nodes ([#3274](https://github.com/fliks-app/fliks/issues/3274)) ([948bdf4](https://github.com/fliks-app/fliks/commit/948bdf43ce8efe212831e6997744c4cde63c646a))
* **playback:** send the burn-in source to the engine instead of a built filter ([#3299](https://github.com/fliks-app/fliks/issues/3299)) ([e8afa0c](https://github.com/fliks-app/fliks/commit/e8afa0c1bdaa1e805e8855fed78e435843457593))
* **plugins:** add library-ingest-from host functions with an ingest origin ([#3253](https://github.com/fliks-app/fliks/issues/3253)) ([6ae310a](https://github.com/fliks-app/fliks/commit/6ae310a0e27f86861326a070aa67eaffd26485ce))
* **plugins:** split the plugins page into installed and catalogue tabs ([#3268](https://github.com/fliks-app/fliks/issues/3268)) ([45ebeff](https://github.com/fliks-app/fliks/commit/45ebeff6926f81f5884cbc60ca5154c9e41998ce))
* **settings:** move the ffmpeg budget to the engine page ([#3272](https://github.com/fliks-app/fliks/issues/3272)) ([5825338](https://github.com/fliks-app/fliks/commit/5825338238feba08d6c0f99d76febaaa9837c977))
* **system:** add dashboard server data (qoe history, filesystems, health checks) ([#3295](https://github.com/fliks-app/fliks/issues/3295)) ([046f898](https://github.com/fliks-app/fliks/commit/046f89877213306971ebab2b95a19708f0e32b62))
* **system:** count media egress and expose engine load to the dashboard ([#3305](https://github.com/fliks-app/fliks/issues/3305)) ([f24d37d](https://github.com/fliks-app/fliks/commit/f24d37dfeb6df6a637d5f6ecd86a9ccc342af10a))
* **tasks:** add the unified task table, dispatcher and /api/tasks ([#3256](https://github.com/fliks-app/fliks/issues/3256)) ([fa0ce15](https://github.com/fliks-app/fliks/commit/fa0ce1565c019109cd19bdaaea0253d8666b4a88))
* **tasks:** move the book, subtitle, lyrics and send queues onto the task table ([#3263](https://github.com/fliks-app/fliks/issues/3263)) ([f6a0596](https://github.com/fliks-app/fliks/commit/f6a0596a88f7aa3d89bc47277a3f07c0d0c56397))
* **tasks:** move the import family onto the task table ([#3264](https://github.com/fliks-app/fliks/issues/3264)) ([4b99428](https://github.com/fliks-app/fliks/commit/4b99428f9e5f2b9d1ec8a21cd8fa6d4639464a68))
* **tasks:** move the media and engine kinds onto the task table ([#3259](https://github.com/fliks-app/fliks/issues/3259)) ([f2aa432](https://github.com/fliks-app/fliks/commit/f2aa43265adf22b9295f88be7f47cf30c38f5063))
* **tasks:** move the scheduler family onto the task table ([#3262](https://github.com/fliks-app/fliks/issues/3262)) ([281c3ba](https://github.com/fliks-app/fliks/commit/281c3bab1afe20935a95d0d1d51a983a3af93948))
* **updater:** show each app only the release notes of its own changes ([#3249](https://github.com/fliks-app/fliks/issues/3249)) ([f6b4a7f](https://github.com/fliks-app/fliks/commit/f6b4a7f9c02ecf50cd71d8d2b77304ddba75f5f0))


### Bug Fixes

* **acquisition:** name the codes a provider adds to a sweep answer ([#3343](https://github.com/fliks-app/fliks/issues/3343)) ([a5c7790](https://github.com/fliks-app/fliks/commit/a5c77909658ab9f57c74c699e5aeb8c1c643959a))
* **acquisition:** replace a queue row only for its own want ([#3344](https://github.com/fliks-app/fliks/issues/3344)) ([b6ad011](https://github.com/fliks-app/fliks/commit/b6ad011950edf132919cbb2789ff513eff36a75b))
* **acquisition:** replace exactly the queue row the client names ([#3341](https://github.com/fliks-app/fliks/issues/3341)) ([4e467be](https://github.com/fliks-app/fliks/commit/4e467be784cb3e2a66c99740f741f3159abb1cd4))
* **activity:** align task rows whatever their action buttons ([#3337](https://github.com/fliks-app/fliks/issues/3337)) ([288babd](https://github.com/fliks-app/fliks/commit/288babdbf6cf5540405d773e36b180f54fc07fbc))
* **admin:** tidy the dashboard and admin pages before 7.5.0 ([#3327](https://github.com/fliks-app/fliks/issues/3327)) ([2765d27](https://github.com/fliks-app/fliks/commit/2765d27a93a4dd83e7eff598279660470cb25ca5))
* **android:** ask to sign in on the phone when Android Auto has no session ([#3323](https://github.com/fliks-app/fliks/issues/3323)) ([5f9f4e0](https://github.com/fliks-app/fliks/commit/5f9f4e06d1daf096bd71f3b64738e3de229bfe3e))
* **android:** drop a stale download requeue and reset its retry budget ([#3316](https://github.com/fliks-app/fliks/issues/3316)) ([5019d5e](https://github.com/fliks-app/fliks/commit/5019d5e40c5b4e29a1add69dae2c56608d2b716e))
* **android:** keep a paused download paused across its relocation requeue ([#3317](https://github.com/fliks-app/fliks/issues/3317)) ([bb1244a](https://github.com/fliks-app/fliks/commit/bb1244ac31955267ad3c2321f3192762b9598cd9))
* **android:** stop declaring the app to Android Auto ([#3339](https://github.com/fliks-app/fliks/issues/3339)) ([d9e8a04](https://github.com/fliks-app/fliks/commit/d9e8a048769273ba9a323ec4657088a5745cf971)), closes [#3338](https://github.com/fliks-app/fliks/issues/3338)
* **ci:** match wire exemptions to real diffs and guard migration numbers ([#3334](https://github.com/fliks-app/fliks/issues/3334)) ([2fd9de0](https://github.com/fliks-app/fliks/commit/2fd9de0777960c0b8ac3b69b0d2a72ff2474503d))
* **ci:** skip the amazon upload while the previous edit is in REVIEW ([#3239](https://github.com/fliks-app/fliks/issues/3239)) ([8bff571](https://github.com/fliks-app/fliks/commit/8bff57135715c88f8289b161b6c2c8185e90e4c1))
* **client-smoke:** own the smoke database and prove each route landed ([#3336](https://github.com/fliks-app/fliks/issues/3336)) ([d3110ff](https://github.com/fliks-app/fliks/commit/d3110ff00a5696c6e32e550da8d8f57e83a7cf7a))
* **client:** activity page review fixes (links, device, refresh, i18n) ([#3307](https://github.com/fliks-app/fliks/issues/3307)) ([7d0c3c7](https://github.com/fliks-app/fliks/commit/7d0c3c74fba0ffb0b0e5c754ba4354456d22091b))
* **client:** build the visible cards when a scroller's list is swapped ([#3252](https://github.com/fliks-app/fliks/issues/3252)) ([b92796a](https://github.com/fliks-app/fliks/commit/b92796a2764e1d470a0dfffcb371616af8ba7f68))
* **client:** no toast on a failed release search, pad the modal error on mobile ([#3244](https://github.com/fliks-app/fliks/issues/3244)) ([b7e28a0](https://github.com/fliks-app/fliks/commit/b7e28a019fdcb4627e27e7fd1283303a306b2a9f))
* **client:** wrap long error codes in the update banner ([#3245](https://github.com/fliks-app/fliks/issues/3245)) ([f5923a8](https://github.com/fliks-app/fliks/commit/f5923a8955d80843ee5853c26ed15a5bfe0d1279))
* **dashboard:** address the client review of the dashboard rebuild ([#3297](https://github.com/fliks-app/fliks/issues/3297)) ([49473b2](https://github.com/fliks-app/fliks/commit/49473b276e301acedb55ff46647d111d5ae8b96a))
* **dashboard:** address the review of the load and egress blocks ([#3309](https://github.com/fliks-app/fliks/issues/3309)) ([1fc4fc7](https://github.com/fliks-app/fliks/commit/1fc4fc7734f52c8736ddd5adf5b8c90555daa6de))
* **dashboard:** gate the dashboard routes in their API services ([5056dde](https://github.com/fliks-app/fliks/commit/5056dde4762d611497f1bdbabebc9480a571a456))
* **dashboard:** refresh the attention list with the dashboard reload ([#3298](https://github.com/fliks-app/fliks/issues/3298)) ([ae25bcc](https://github.com/fliks-app/fliks/commit/ae25bcc85f5fb5ec55671a01b9f33b9b7d0a8701))
* **dashboard:** run the device quality table flush with its card ([#3332](https://github.com/fliks-app/fliks/issues/3332)) ([a0c70b8](https://github.com/fliks-app/fliks/commit/a0c70b876bd67a020fcac08241b77dd6e5fc0deb))
* **dashboard:** single disk probe in stats, slim qoe history rows, cover handler logic ([#3301](https://github.com/fliks-app/fliks/issues/3301)) ([08a6859](https://github.com/fliks-app/fliks/commit/08a6859db8936151531fc085b4c2d8f9851aaee7))
* **downloads:** cap android restarts, requeue 503 after Retry-After, iOS requeue delay ([#3288](https://github.com/fliks-app/fliks/issues/3288)) ([14d5e8f](https://github.com/fliks-app/fliks/commit/14d5e8f1e672065dfc8c7f7346708d0b26478a9b))
* **downloads:** detect download_restart in a string body, wait per request ([#3284](https://github.com/fliks-app/fliks/issues/3284)) ([42386b4](https://github.com/fliks-app/fliks/commit/42386b432fcac1a38bc5ac6a699775b904797032))
* **engine:** show the engine's own automatic ffmpeg budget ([#3275](https://github.com/fliks-app/fliks/issues/3275)) ([5f6d0eb](https://github.com/fliks-app/fliks/commit/5f6d0eb8cf2264d09d9d684e4041c6b20b556fbf))
* **images:** reload the image key ring between parity scenarios ([#3342](https://github.com/fliks-app/fliks/issues/3342)) ([8ea400d](https://github.com/fliks-app/fliks/commit/8ea400d5b72cbcb78d2a81813270d4fd53ca754e))
* **ingest:** give every orphan group its own import key ([#3292](https://github.com/fliks-app/fliks/issues/3292)) ([e554917](https://github.com/fliks-app/fliks/commit/e55491741b7e838401e5c3e768abf01d11b5cd1c))
* **ingest:** link a retried album import to the album the first one created ([#3324](https://github.com/fliks-app/fliks/issues/3324)) ([470c339](https://github.com/fliks-app/fliks/commit/470c3398e71dfee8e6783e354c0f52908847fd01))
* **libraries:** close the review findings of the watched folders ([#3314](https://github.com/fliks-app/fliks/issues/3314)) ([d9cbd39](https://github.com/fliks-app/fliks/commit/d9cbd39175efcabfba48f6f0220d660dfe8882df))
* **migrations:** number the media files index migration above playback-nodes ([a4d4455](https://github.com/fliks-app/fliks/commit/a4d4455a4c45b12d6934b2cc4a361c7c67b61ea0))
* **playback:** answer 410 when the engine revokes a reservation while it opens ([#3303](https://github.com/fliks-app/fliks/issues/3303)) ([f08bdec](https://github.com/fliks-app/fliks/commit/f08bdec445d266fe01f2cbc6a93c3842afc23357))
* **playback:** renumber the node migration above main's and satisfy clippy ([9298076](https://github.com/fliks-app/fliks/commit/929807604b424a0f389306a4f6feb82b2a0ce548))
* **plugins:** close a plugin connection whose reset leaves a pending cancel ([#3346](https://github.com/fliks-app/fliks/issues/3346)) ([454ecb5](https://github.com/fliks-app/fliks/commit/454ecb541d1ccc543dc64ef220fdd43f312eea98))
* **plugins:** run the task dispatcher in the SDK harness ([#3347](https://github.com/fliks-app/fliks/issues/3347)) ([60b9e1c](https://github.com/fliks-app/fliks/commit/60b9e1c775a650093de778cb8c9329215bc6dc6d))
* **presence:** lock the node-lost test sink through lock_clean ([7b9085e](https://github.com/fliks-app/fliks/commit/7b9085e69759983a7f7591e85dd5f8ea6d7f9281))
* **qoe:** key devices without version numbers in summary and struggling check ([#3302](https://github.com/fliks-app/fliks/issues/3302)) ([1d6e9d1](https://github.com/fliks-app/fliks/commit/1d6e9d15b65ae253a1241800fc49674ac716d7bd))
* **queue:** ask workers for a new hello when optimize settings change ([#3271](https://github.com/fliks-app/fliks/issues/3271)) ([9251d60](https://github.com/fliks-app/fliks/commit/9251d603efac44b55b36418fe816932721e8f25d))
* **settings:** move API key creation into a modal and fix readability ([#3251](https://github.com/fliks-app/fliks/issues/3251)) ([491c780](https://github.com/fliks-app/fliks/commit/491c780186168d8564679f73d346237b477e4546))
* **subtitles:** open the provider breaker on an off-origin redirect ([#3266](https://github.com/fliks-app/fliks/issues/3266)) ([c4e4876](https://github.com/fliks-app/fliks/commit/c4e4876d8167cf5bb9fb3c312fb48e836568924a))
* **subtitles:** reach supersubtitles on feliratok.eu ([#3265](https://github.com/fliks-app/fliks/issues/3265)) ([a620517](https://github.com/fliks-app/fliks/commit/a620517789a7805814a53a19130d752d2981ce03))
* **tasks:** close the watch and import review findings on titles, ends and counts ([#3325](https://github.com/fliks-app/fliks/issues/3325)) ([fa7dfe6](https://github.com/fliks-app/fliks/commit/fa7dfe6878423adfbbb5cf7740de3c293117dd79))
* **tasks:** keep the 7.4.0 compatibility projections and close wire gaps ([#3308](https://github.com/fliks-app/fliks/issues/3308)) ([5338e1a](https://github.com/fliks-app/fliks/commit/5338e1aaa913aba71c084316b9140ede5b2e27d1))
* **tasks:** list unlisted rows nowhere in the commands projection, error on failed syncs only ([#3340](https://github.com/fliks-app/fliks/issues/3340)) ([c11d50d](https://github.com/fliks-app/fliks/commit/c11d50d06ea4a2d1fe84252036ae0c7e75841241))
* **tasks:** review fixes of the import family on tasks ([#3322](https://github.com/fliks-app/fliks/issues/3322)) ([42eb860](https://github.com/fliks-app/fliks/commit/42eb8601df4b90138df1662b59e8980eaba1f680))
* **tasks:** route worker stop, retry and interrupt through the lease path ([#3312](https://github.com/fliks-app/fliks/issues/3312)) ([e2dd3c4](https://github.com/fliks-app/fliks/commit/e2dd3c4c71e50e27c48dc77010d1815b41c3451a))
* **tasks:** split store reads and preserve empty-page totals ([#3294](https://github.com/fliks-app/fliks/issues/3294)) ([1d057bf](https://github.com/fliks-app/fliks/commit/1d057bfa76b406198ff1f29c74eee19f7266f0f6))
* **tasks:** worker errors as keys, cancelled facts, restore gate, client fixes ([#3326](https://github.com/fliks-app/fliks/issues/3326)) ([c48736d](https://github.com/fliks-app/fliks/commit/c48736d8c6f284e7fa63a0728cabd379e410c3cb))

## [7.4.0](https://github.com/fliks-app/fliks/compare/v7.3.1...v7.4.0) (2026-11-30)


### Features

* **abs:** serve the Audiobookshelf API to the official apps ([#3145](https://github.com/fliks-app/fliks/issues/3145)) ([9f4b776](https://github.com/fliks-app/fliks/commit/9f4b776fe31cfa497a786c9a8efe7c64c9819cb9))
* **access:** add parental controls and per-role and per-user limits ([#3144](https://github.com/fliks-app/fliks/issues/3144)) ([5eb9527](https://github.com/fliks-app/fliks/commit/5eb9527238f90279c3976874985b7c05e5f771ee))
* **acquisition:** journal every search and transfer, live searching state ([#3113](https://github.com/fliks-app/fliks/issues/3113)) ([9e7e247](https://github.com/fliks-app/fliks/commit/9e7e2471c7ff9dcb1bf6cf9feb357439a037c420))
* **acquisition:** show why a title or unit has no file and what comes next ([#3114](https://github.com/fliks-app/fliks/issues/3114)) ([b2c9109](https://github.com/fliks-app/fliks/commit/b2c91099bcd7efb5f20640a8532b9b95f435f6f1))
* **api-keys:** make API keys system objects managed by admins ([#3160](https://github.com/fliks-app/fliks/issues/3160)) ([4746071](https://github.com/fliks-app/fliks/commit/474607147c9241ba97b2c32dcabd36d401320909))
* **api-keys:** scoped API keys for external services, server and client ([#3120](https://github.com/fliks-app/fliks/issues/3120)) ([8515306](https://github.com/fliks-app/fliks/commit/85153066d6f63eba9bbd97b3597e08bf50d95a2a))
* **appletv:** show the capacity refusal card and the content rating badge ([#3150](https://github.com/fliks-app/fliks/issues/3150)) ([da40e39](https://github.com/fliks-app/fliks/commit/da40e3958e0f48557c3416c7a0cc49a0c8aed00d))
* **books:** follow and add whole book series ([#3124](https://github.com/fliks-app/fliks/issues/3124)) ([80291e5](https://github.com/fliks-app/fliks/commit/80291e52315feb8b7db64e1daadf031cde14dc74))
* **collections:** one collection mechanism for every kind ([#3208](https://github.com/fliks-app/fliks/issues/3208)) ([a054f04](https://github.com/fliks-app/fliks/commit/a054f04bb0ef49d563b0091c58673e3a871bcb83))
* **detail-hero:** put the synopsis before the acquisition card ([#3207](https://github.com/fliks-app/fliks/issues/3207)) ([e0fb39f](https://github.com/fliks-app/fliks/commit/e0fb39f46b2b8d40d3a98724a514b7c6236f8a38))
* **focus:** replace the focus ring with a filled focus on controls ([#3231](https://github.com/fliks-app/fliks/issues/3231)) ([ddcad7e](https://github.com/fliks-app/fliks/commit/ddcad7e1418d1536550f339fa746d34ffbf4e228))
* **images:** key every emitted image URL and provider artwork ([#3222](https://github.com/fliks-app/fliks/issues/3222)) ([002be4c](https://github.com/fliks-app/fliks/commit/002be4c216f1fd57fa09748666c2c1a0b6a805b2))
* **images:** stable unguessable keys in every image URL ([#3221](https://github.com/fliks-app/fliks/issues/3221)) ([5aff0aa](https://github.com/fliks-app/fliks/commit/5aff0aac15bd2172046089c303270b66df7a37e2))
* **karaoke:** prepare a session's upcoming queue on the server while on stage ([#3131](https://github.com/fliks-app/fliks/issues/3131)) ([d1cf119](https://github.com/fliks-app/fliks/commit/d1cf11992b53b2700db20729bebd491eeb32efb3))
* **karaoke:** show key, range and outdated steps, and nudge lyrics timing ([#3110](https://github.com/fliks-app/fliks/issues/3110)) ([c1ba7c5](https://github.com/fliks-app/fliks/commit/c1ba7c56167f49a0dd0570c8568a9c7b30925222))
* **karaoke:** stamp every karaoke result and redo the outdated ones ([#3109](https://github.com/fliks-app/fliks/issues/3109)) ([94cf04a](https://github.com/fliks-app/fliks/commit/94cf04a64d58d18923ceada1108d819f67a51ee7))
* **library:** filter movies and series by origin, people and file traits ([#3206](https://github.com/fliks-app/fliks/issues/3206)) ([56ef2e2](https://github.com/fliks-app/fliks/commit/56ef2e2d627f9029499b3d33d5eac74fc62d1862)), closes [#3197](https://github.com/fliks-app/fliks/issues/3197)
* **media:** add the podcast kind ([#3149](https://github.com/fliks-app/fliks/issues/3149)) ([a84bb36](https://github.com/fliks-app/fliks/commit/a84bb361e969a1795a8dfc3a89e6ac9ebbff3c64))
* **metadata:** edit and lock the metadata of every media level ([#3118](https://github.com/fliks-app/fliks/issues/3118)) ([c0d3315](https://github.com/fliks-app/fliks/commit/c0d3315f340a0edf04320e94d29a4ba30eb6f14e))
* **music:** crossfade between tracks on web, Android, iOS and Cast ([#3126](https://github.com/fliks-app/fliks/issues/3126)) ([67250fb](https://github.com/fliks-app/fliks/commit/67250fb8dcedde66c5c2da525ccd9783d066b3f8))
* **music:** move crossfade and volume levelling to the playback settings ([#3155](https://github.com/fliks-app/fliks/issues/3155)) ([f87c34b](https://github.com/fliks-app/fliks/commit/f87c34b45ed6a5565a04d6e266b9020c0f478b46))
* **music:** switch tracks at the crossfade start and end the shown track there ([#3182](https://github.com/fliks-app/fliks/issues/3182)) ([a59e16e](https://github.com/fliks-app/fliks/commit/a59e16e0f567f88416f78a832d6b6fe20e7089ce))
* **ops:** metrics endpoint, server branding and per-plugin update policy ([#3130](https://github.com/fliks-app/fliks/issues/3130)) ([5b6093c](https://github.com/fliks-app/fliks/commit/5b6093c4f1ba8530553e22606f077c6d7197489e))
* **optimize:** link queue titles to their media and clarify job labels ([#3090](https://github.com/fliks-app/fliks/issues/3090)) ([1764647](https://github.com/fliks-app/fliks/commit/1764647796d20dc6c113135b2a86fed9dfa4335e))
* **optimize:** pick a series episode as the sample file ([#3095](https://github.com/fliks-app/fliks/issues/3095)) ([1988f7e](https://github.com/fliks-app/fliks/commit/1988f7e0a778d927efb99ff6c9a94d8dd47c3197))
* **optimize:** recompress a file already in the target codec when listed ([#3093](https://github.com/fliks-app/fliks/issues/3093)) ([0de80a5](https://github.com/fliks-app/fliks/commit/0de80a5596ba23beb998af89942576ad6cd92319))
* **optimize:** show what each queue job does to its file ([#3089](https://github.com/fliks-app/fliks/issues/3089)) ([74fd2fc](https://github.com/fliks-app/fliks/commit/74fd2fc9a59697f086e6c5946e67908dea3c38cb))
* **optimize:** show where a job runs and what its encode saved ([#3101](https://github.com/fliks-app/fliks/issues/3101)) ([775475c](https://github.com/fliks-app/fliks/commit/775475c3072003e74c4bfa5a1bf88eda566ae187))
* **optimize:** show why an encode fell back to the cpu ([#3226](https://github.com/fliks-app/fliks/issues/3226)) ([0bcc1f2](https://github.com/fliks-app/fliks/commit/0bcc1f2f577df9d95c1a10b614ce24937936e4c2)), closes [#3219](https://github.com/fliks-app/fliks/issues/3219)
* **playback:** enforce account stream, transcode and download limits ([#3148](https://github.com/fliks-app/fliks/issues/3148)) ([52583c4](https://github.com/fliks-app/fliks/commit/52583c4c4c1c51e4e8ffc6c847772b576e04e6c7))
* **player:** add a chapter panel with sprite thumbnails and intro and credits rows ([#3129](https://github.com/fliks-app/fliks/issues/3129)) ([5686015](https://github.com/fliks-app/fliks/commit/5686015ce406193a22a745afec40c4b99fa2b2e9))
* **player:** add a setting to keep the player out of the camera cutout ([#3125](https://github.com/fliks-app/fliks/issues/3125)) ([e713ecd](https://github.com/fliks-app/fliks/commit/e713ecd41047ba98970165b398520b545f1b2475))
* **player:** speed test seeds ABR and chapter panel fixes ([#3136](https://github.com/fliks-app/fliks/issues/3136)) ([4928002](https://github.com/fliks-app/fliks/commit/492800254e41ba1573130055df8e17f6c0bd3d90))
* **plugins:** add watched sync host calls, consent table and connected accounts ([#3134](https://github.com/fliks-app/fliks/issues/3134)) ([78fe3eb](https://github.com/fliks-app/fliks/commit/78fe3eb11951dd558ab2d05551b60cdadd07843f))
* **plugins:** let a provider plugin serve its own images ([#3218](https://github.com/fliks-app/fliks/issues/3218)) ([9376580](https://github.com/fliks-app/fliks/commit/9376580e7b75a3050dd7aff13bff9f62d55d4883)), closes [#3193](https://github.com/fliks-app/fliks/issues/3193)
* **plugins:** search installed and catalogue plugins on one page ([#3183](https://github.com/fliks-app/fliks/issues/3183)) ([9cc1041](https://github.com/fliks-app/fliks/commit/9cc1041a03122d331491961ee0ddd848a0cd7e07))
* **plugins:** show the permissions of a catalogue plugin before install ([#3188](https://github.com/fliks-app/fliks/issues/3188)) ([354c02d](https://github.com/fliks-app/fliks/commit/354c02d750593f4fa0e06caa6c2370e7c82be2d5))
* **plugins:** upload and download actions on form config pages ([#3175](https://github.com/fliks-app/fliks/issues/3175)) ([36f8fd7](https://github.com/fliks-app/fliks/commit/36f8fd7509e91f7f379581f46789186cf9ccfb73))
* **podcasts:** follow shows, refresh episodes and retention ([#3153](https://github.com/fliks-app/fliks/issues/3153)) ([6bc14b8](https://github.com/fliks-app/fliks/commit/6bc14b82f08904e25cf74c83cd6249c92c8edd0c))
* **quick-connect:** copy the pairing code on click ([#3119](https://github.com/fliks-app/fliks/issues/3119)) ([18741d6](https://github.com/fliks-app/fliks/commit/18741d6ef9461858d04b1218d8f0dfa536bf24cc))
* **requests:** route every add through a request ([#3102](https://github.com/fliks-app/fliks/issues/3102)) ([df6efa9](https://github.com/fliks-app/fliks/commit/df6efa9a9cce35767e7708337397b41b5a4d57a4))
* **search:** page the search page grids ([#3213](https://github.com/fliks-app/fliks/issues/3213)) ([fd067e2](https://github.com/fliks-app/fliks/commit/fd067e27b751e99faea04f3ac2c80b5e07574788))
* **subtitles:** generate subtitles from the audio track with the engine ([#3133](https://github.com/fliks-app/fliks/issues/3133)) ([4d2743b](https://github.com/fliks-app/fliks/commit/4d2743bca28f94564bef7953646cd13a4a8770e5))
* **subtitles:** run the OCR of every image track again from the settings ([#3079](https://github.com/fliks-app/fliks/issues/3079)) ([51d90d4](https://github.com/fliks-app/fliks/commit/51d90d4238e8d97a04c88bc71f9300e66a75ae3e))
* **sync:** store episode external ids and expose them on watch-play ([#3151](https://github.com/fliks-app/fliks/issues/3151)) ([8cea86b](https://github.com/fliks-app/fliks/commit/8cea86bcf5d3faa048f4481f9b376aab4544f26f))
* **tv:** edit native sliders with Enter on the remote ([#3167](https://github.com/fliks-app/fliks/issues/3167)) ([2194626](https://github.com/fliks-app/fliks/commit/21946263b89ec2e3d692903501fd0680b749ff17))
* **tvos:** crossfade between music tracks ([#3229](https://github.com/fliks-app/fliks/issues/3229)) ([ddcb2f7](https://github.com/fliks-app/fliks/commit/ddcb2f74cda971bd324c7821f88c6c616bdf8a6a))


### Bug Fixes

* **abs:** one login token per user, session expiry and replay fixes ([#3147](https://github.com/fliks-app/fliks/issues/3147)) ([f7e0097](https://github.com/fliks-app/fliks/commit/f7e00973c7eaab140f17c294794bac3ebd84025b))
* **acquisition:** close review 1 of the status journal on the server ([#3116](https://github.com/fliks-app/fliks/issues/3116)) ([4cca18e](https://github.com/fliks-app/fliks/commit/4cca18e2f90f2c9ac39982c6f2da1517c003b7a7))
* **acquisition:** close the final verification findings of the status feature ([#3122](https://github.com/fliks-app/fliks/issues/3122)) ([cd0dd6c](https://github.com/fliks-app/fliks/commit/cd0dd6cdf73492c608aad35a1b64e0204bf7e975))
* **acquisition:** keep an empty failed list in the lastSearch wire ([#3180](https://github.com/fliks-app/fliks/issues/3180)) ([4014aaf](https://github.com/fliks-app/fliks/commit/4014aaf332e272c7116e8e4304b5d3d003844454))
* **acquisition:** let a release search outlive the 15 s API timeout ([#3186](https://github.com/fliks-app/fliks/issues/3186)) ([11aeb78](https://github.com/fliks-app/fliks/commit/11aeb7899d5f279f649d24a9213e488dce0066c9))
* **acquisition:** reject an unnumbered release for an episode target ([#3096](https://github.com/fliks-app/fliks/issues/3096)) ([1b2e3c9](https://github.com/fliks-app/fliks/commit/1b2e3c9e7878eb19d01e9497033595fe4758b83f))
* **android:** swap players at a crossfade instead of seeking back ([#3179](https://github.com/fliks-app/fliks/issues/3179)) ([69dcc04](https://github.com/fliks-app/fliks/commit/69dcc04a9ed9a3be350820a41e0d4eca57b518af))
* **appletv:** send the device identity on playback-info ([#3170](https://github.com/fliks-app/fliks/issues/3170)) ([36f5143](https://github.com/fliks-app/fliks/commit/36f514355fa31233329385314a4eb9adc9a4e27e))
* **artwork:** read sidecar art of an existing media at a rescan ([#3217](https://github.com/fliks-app/fliks/issues/3217)) ([42c6f99](https://github.com/fliks-app/fliks/commit/42c6f99e491e44e678af7a3d19bf1358b5457ebb)), closes [#3194](https://github.com/fliks-app/fliks/issues/3194)
* **audit:** close the 7.4.0 audit findings on the server and client ([#3236](https://github.com/fliks-app/fliks/issues/3236)) ([1f7de75](https://github.com/fliks-app/fliks/commit/1f7de75baab6cd13f1f02992da6ad55aaaaff48e))
* **books:** preview book hits of every provider the search returns ([#3210](https://github.com/fliks-app/fliks/issues/3210)) ([a0e7edb](https://github.com/fliks-app/fliks/commit/a0e7edb8a5a75630b1edf811e5332eec631e4e86))
* **books:** route library gates through visibility, keep dns outages transient ([#3157](https://github.com/fliks-app/fliks/issues/3157)) ([f43f3bc](https://github.com/fliks-app/fliks/commit/f43f3bc75086c157eae08f7ed722d37cca9921f3))
* **cast:** send absolute artwork URLs and keep Android queue covers server-relative ([#3201](https://github.com/fliks-app/fliks/issues/3201)) ([b16d1de](https://github.com/fliks-app/fliks/commit/b16d1de2a8c1046b03b2f82ba5dc9b7b6d8ce14d))
* **client:** close the final parity gaps in the client ([#3171](https://github.com/fliks-app/fliks/issues/3171)) ([aa37dbe](https://github.com/fliks-app/fliks/commit/aa37dbe19928dffc638921a1ebbb04bcaa730281))
* **client:** offline detail state, broken images and unknown checklist steps ([#3169](https://github.com/fliks-app/fliks/issues/3169)) ([ad1ac6d](https://github.com/fliks-app/fliks/commit/ad1ac6dfe9b8a2d085d308222543d34b4d8ca387))
* **client:** probe an mpv 403 for the limit code and toast failed plugin exports ([#3172](https://github.com/fliks-app/fliks/issues/3172)) ([836fede](https://github.com/fliks-app/fliks/commit/836fede6b37fe0a370dd39098039a0276fef940a))
* **device:** keep the tablet layout while the soft keyboard is open ([#3199](https://github.com/fliks-app/fliks/issues/3199)) ([35d15d4](https://github.com/fliks-app/fliks/commit/35d15d4142db2f5ddf074051994d031ab5937bfd))
* **engine:** bump the engine to 1.35.3 ([#3216](https://github.com/fliks-app/fliks/issues/3216)) ([7c36012](https://github.com/fliks-app/fliks/commit/7c36012f59ed58b7b86e76f40d2554e25dbb0715))
* **events:** cache scoped hub recipients and bound the queue, one abs login row ([#3154](https://github.com/fliks-app/fliks/issues/3154)) ([fe7f17e](https://github.com/fliks-app/fliks/commit/fe7f17e296b2e369925092d3051537596705581b))
* **events:** scope content-naming broadcasts to users who may see the media ([#3146](https://github.com/fliks-app/fliks/issues/3146)) ([a47e812](https://github.com/fliks-app/fliks/commit/a47e8120cafd1d222b99f8acf353461f5cf98af5))
* **images:** allow private image hosts for plugins with network.internal ([#3214](https://github.com/fliks-app/fliks/issues/3214)) ([fbdf536](https://github.com/fliks-app/fliks/commit/fbdf5367f707c9f839822fb22a9b445ad37fe57a)), closes [#3193](https://github.com/fliks-app/fliks/issues/3193)
* **images:** image keys test pass ([#3228](https://github.com/fliks-app/fliks/issues/3228)) ([a1c8e1d](https://github.com/fliks-app/fliks/commit/a1c8e1d856a5ee9035cbce3be542138cbc265bdb))
* **images:** size landscape poster thumbnails from the card height ([#3202](https://github.com/fliks-app/fliks/issues/3202)) ([0996823](https://github.com/fliks-app/fliks/commit/0996823d38c21c56d53922b3ed49edd99f482329)), closes [#3192](https://github.com/fliks-app/fliks/issues/3192)
* **karaoke:** close the leftovers of the karaoke audit ([#3112](https://github.com/fliks-app/fliks/issues/3112)) ([7be6ad8](https://github.com/fliks-app/fliks/commit/7be6ad8b29f911a7c82e0abcf360e650d3fcf210))
* **karaoke:** drop needless borrows of the aligner model list ([#3108](https://github.com/fliks-app/fliks/issues/3108)) ([1828a19](https://github.com/fliks-app/fliks/commit/1828a19af712d3754a1dc1908af5acdfcc0c1ed3))
* **karaoke:** fix the client findings of the karaoke audit ([#3107](https://github.com/fliks-app/fliks/issues/3107)) ([89a1322](https://github.com/fliks-app/fliks/commit/89a13224db5eeb45074c8cc91abc23f92a97634d))
* **karaoke:** fix the server findings of the karaoke audit ([#3106](https://github.com/fliks-app/fliks/issues/3106)) ([2cf0fbd](https://github.com/fliks-app/fliks/commit/2cf0fbdaccc64c125d57c012cd7b84afd662d767))
* **layout:** drop the dock height while the soft keyboard hides the dock ([#3230](https://github.com/fliks-app/fliks/issues/3230)) ([b4e7855](https://github.com/fliks-app/fliks/commit/b4e78558f08faf4683f0136cb293327da3219a70))
* **layout:** reserve the cast button's space in the docked top bar ([#3098](https://github.com/fliks-app/fliks/issues/3098)) ([3d8e157](https://github.com/fliks-app/fliks/commit/3d8e157a032b2af2440f2dbe117084203377a7ae))
* **libraries:** size disk space in fragment-size blocks ([#3099](https://github.com/fliks-app/fliks/issues/3099)) ([7feb431](https://github.com/fliks-app/fliks/commit/7feb4317a5456cf5505f956d58f2162b5af61954))
* **limits:** meter raw downloads at the token mint and retry 429 on every platform ([#3152](https://github.com/fliks-app/fliks/issues/3152)) ([48e771e](https://github.com/fliks-app/fliks/commit/48e771e8fa3ff140763888f17ffe6245fb82566c))
* **live-tv:** anchor live segments on the playlist in the web player ([#3104](https://github.com/fliks-app/fliks/issues/3104)) ([ff49c9b](https://github.com/fliks-app/fliks/commit/ff49c9bb1d1fd4f07cf72269f2cf816545978947))
* **livetv:** bump the engine to 1.30.7 and send it the probed bit depth ([#3088](https://github.com/fliks-app/fliks/issues/3088)) ([1b62568](https://github.com/fliks-app/fliks/commit/1b62568a749d2aed8cbd0e6964969c629735e0c0))
* **media-detail:** open the season files group as a regular submenu ([#3127](https://github.com/fliks-app/fliks/issues/3127)) ([98d71fe](https://github.com/fliks-app/fliks/commit/98d71fed9c75c4c0e5852e82a129358a71e788eb))
* **media-detail:** show the subtitle picker before the modal is opened ([#3092](https://github.com/fliks-app/fliks/issues/3092)) ([cc32c95](https://github.com/fliks-app/fliks/commit/cc32c9500b0ce637125557f1cfb95582e7157063))
* **media:** keep the transaction usable when an external id is lost to a race ([#3141](https://github.com/fliks-app/fliks/issues/3141)) ([2facdf2](https://github.com/fliks-app/fliks/commit/2facdf227404abe7d2a2eb3c320c1a4e1342227f))
* **metadata:** lock persons in id order when merging departments ([#3142](https://github.com/fliks-app/fliks/issues/3142)) ([acf96f5](https://github.com/fliks-app/fliks/commit/acf96f5beae5a280e3b802d345e0edaa6f772538))
* **metadata:** reset NOT NULL list columns when identify drops the old identity ([#3200](https://github.com/fliks-app/fliks/issues/3200)) ([54a2597](https://github.com/fliks-app/fliks/commit/54a25977c8e34ec4d98795c47088f44a971a90f3))
* **migrations:** give the job diff migration its own version ([#3091](https://github.com/fliks-app/fliks/issues/3091)) ([6d8f5f8](https://github.com/fliks-app/fliks/commit/6d8f5f8f663c9562b495c8e989c8fb61e0a8591e))
* **misc:** prune stale episode ids, meter raw downloads at the mint, probe the refused url ([#3156](https://github.com/fliks-app/fliks/issues/3156)) ([4348975](https://github.com/fliks-app/fliks/commit/4348975dc54e191e354a6a6ad7620466c88373ca))
* **music:** make the crossfade audible and stop it crashing on iOS ([#3227](https://github.com/fliks-app/fliks/issues/3227)) ([5d37c33](https://github.com/fliks-app/fliks/commit/5d37c33c30d3620e9edcd06bc6b626febceb60c1))
* **nav-rail:** center the logo on the rail icon column ([#3105](https://github.com/fliks-app/fliks/issues/3105)) ([611e885](https://github.com/fliks-app/fliks/commit/611e885ee3600c8595fbdad9cf37f3bb249aa7d8))
* **ocr:** bump the engine to 1.30.6 to keep subtitles replaced with no gap ([#3081](https://github.com/fliks-app/fliks/issues/3081)) ([51e8f1f](https://github.com/fliks-app/fliks/commit/51e8f1fb84329a264e3169f6239e12ee310fe61c))
* **ops:** harden metrics, branding and plugin update policy after review ([#3135](https://github.com/fliks-app/fliks/issues/3135)) ([5aba589](https://github.com/fliks-app/fliks/commit/5aba58967a082a01eafe25caed2cf92337cb355e))
* **optimize:** route encodes to remote hardware and allow per-worker caps ([#3220](https://github.com/fliks-app/fliks/issues/3220)) ([dab0ff7](https://github.com/fliks-app/fliks/commit/dab0ff79d9136ad20aff9c630fb5f0018a828a5d)), closes [#3219](https://github.com/fliks-app/fliks/issues/3219)
* **parity:** give the keyless grace row's id back to the settings sequence ([#3234](https://github.com/fliks-app/fliks/issues/3234)) ([6773358](https://github.com/fliks-app/fliks/commit/6773358565a95a694b8fadf98e683dc3e58aa454))
* **player:** harden the speed test and chapter thumbnails after review ([#3138](https://github.com/fliks-app/fliks/issues/3138)) ([c42059b](https://github.com/fliks-app/fliks/commit/c42059b0b86a437a36dbb7ae8a2a8e6cffbb805f))
* **plugins:** harden watched sync after review ([#3139](https://github.com/fliks-app/fliks/issues/3139)) ([26437b6](https://github.com/fliks-app/fliks/commit/26437b660d194e3980af8f1a303424b36c18ac26))
* **plugins:** keep ingest-request as released and add library-ingest-episode ([#3164](https://github.com/fliks-app/fliks/issues/3164)) ([425b0b0](https://github.com/fliks-app/fliks/commit/425b0b01583c1701a0802ae7d353ed3d8c4f7b34))
* **podcasts:** pair ingests by item id, adopt local files, scope the sweep to the episode ([#3158](https://github.com/fliks-app/fliks/issues/3158)) ([e4d8209](https://github.com/fliks-app/fliks/commit/e4d820977c0deff20a644c6a7168ee5893a9ba47))
* **requests:** reserve the poster height on TVs without aspect-ratio ([#3087](https://github.com/fliks-app/fliks/issues/3087)) ([7685af1](https://github.com/fliks-app/fliks/commit/7685af1fd7c3049ec56445869909d75808ce6af9))
* restore the follow toggle labels and read zip entries without type bits ([#3121](https://github.com/fliks-app/fliks/issues/3121)) ([eac8d12](https://github.com/fliks-app/fliks/commit/eac8d12e84a865f372dd5895f2fe0e23d81bab14))
* **review:** close the residuals of the parity fix PRs ([#3143](https://github.com/fliks-app/fliks/issues/3143)) ([573dc32](https://github.com/fliks-app/fliks/commit/573dc32126b546a1c2576321d6f07335a59aa12f))
* **route-reuse:** keep the shell cached so reattached pages keep a live outlet ([#3084](https://github.com/fliks-app/fliks/issues/3084)) ([6b6ca23](https://github.com/fliks-app/fliks/commit/6b6ca23a05350dcff2dbcd3f2149d5f737b24314))
* **server:** absorb podcast episodes, scope event locks, gate podcast import ([#3165](https://github.com/fliks-app/fliks/issues/3165)) ([5f658f3](https://github.com/fliks-app/fliks/commit/5f658f307780129bc68916de12501ec735faab97))
* **server:** close the final-verification gaps in resolve, kobo, abs, users and plugins ([#3173](https://github.com/fliks-app/fliks/issues/3173)) ([62415cb](https://github.com/fliks-app/fliks/commit/62415cb4687f59910e326a0edcb9e9ac85efb392))
* **setup-checklist:** count the enabled relay and hide done steps ([#3080](https://github.com/fliks-app/fliks/issues/3080)) ([6bdb79b](https://github.com/fliks-app/fliks/commit/6bdb79b552f6d48c748ea40707ce04fc24213ba4))
* **subtitles:** explain what the auto-sync toggle aligns and when ([#3086](https://github.com/fliks-app/fliks/issues/3086)) ([b96acaf](https://github.com/fliks-app/fliks/commit/b96acaf1c967ca43b97a2e92f13ec84457a0d1c8))
* **subtitles:** repair the transcription card and harden the run after review ([#3140](https://github.com/fliks-app/fliks/issues/3140)) ([ef649ba](https://github.com/fliks-app/fliks/commit/ef649ba6aebfe60ca9ba671c44ac8893dd1deb07))
* **tv:** give the music player covers a height on Chromium 85 ([#3224](https://github.com/fliks-app/fliks/issues/3224)) ([f6c4f86](https://github.com/fliks-app/fliks/commit/f6c4f86053e6beba050ef44eaea5e5da5d76cd9f))
* **tv:** music playback, subtitle switch and focus fixes on Tizen ([#3223](https://github.com/fliks-app/fliks/issues/3223)) ([05d53d2](https://github.com/fliks-app/fliks/commit/05d53d2408fcf325e19fe5826610165e842d17b1))
* **tvos:** await every load fetch before surfacing a media error ([#3233](https://github.com/fliks-app/fliks/issues/3233)) ([fe229da](https://github.com/fliks-app/fliks/commit/fe229da31b0c1ff50d9f5540adfeb20665bf5bb3))
* **view-transition:** let a rebuilt card take over its poster stamp ([#3189](https://github.com/fliks-app/fliks/issues/3189)) ([3028655](https://github.com/fliks-app/fliks/commit/30286556dd48dd35d5c300d278fd39f04382ca83))


### Performance Improvements

* **nav-rail:** open the collapsed rail with composited transforms ([#3232](https://github.com/fliks-app/fliks/issues/3232)) ([7097efe](https://github.com/fliks-app/fliks/commit/7097efe7aa6b125ca86348e4dfa8e7652dc95865))


### Miscellaneous Chores

* **release:** release 7.3.2 ([#3083](https://github.com/fliks-app/fliks/issues/3083)) ([5165f5f](https://github.com/fliks-app/fliks/commit/5165f5f89e3e9544dc0cd079bfc809d02ae3ae03))

## [7.3.1](https://github.com/fliks-app/fliks/compare/v7.3.0...v7.3.1) (2026-11-26)


### Features

* **system:** open error details from failure badges ([#3066](https://github.com/fliks-app/fliks/issues/3066)) ([7ce131d](https://github.com/fliks-app/fliks/commit/7ce131d4dc0c5b0319216f29308c66ac02d63121))


### Bug Fixes

* **ios:** app store sign-in, clearer login errors and entry screen history ([#3063](https://github.com/fliks-app/fliks/issues/3063)) ([f579841](https://github.com/fliks-app/fliks/commit/f5798414e2be5f58688e893b6c5f830ecd2875ec)), closes [#3061](https://github.com/fliks-app/fliks/issues/3061)
* **library-optimize:** apply button, saved profile on reload, boot rescan of stale probes ([#3060](https://github.com/fliks-app/fliks/issues/3060)) ([7a7bfb0](https://github.com/fliks-app/fliks/commit/7a7bfb0b9620b5897feae8df24d41a0ff1d3d379))
* **naming:** drop dots at both ends of a formatted name ([#3065](https://github.com/fliks-app/fliks/issues/3065)) ([f9e8648](https://github.com/fliks-app/fliks/commit/f9e864847eb1be43c690340c45d5c15e7cd39c3a))
* **navbar:** set the hero chrome as the outlet inserts the page ([#3064](https://github.com/fliks-app/fliks/issues/3064)) ([6006ef2](https://github.com/fliks-app/fliks/commit/6006ef23f53588896adc86889b5a216420495712))


### Miscellaneous Chores

* **release:** release 7.3.1 ([#3068](https://github.com/fliks-app/fliks/issues/3068)) ([ca20c73](https://github.com/fliks-app/fliks/commit/ca20c73e9f43153dd61e2be92b4303dd1a5800f1))

## [7.3.0](https://github.com/fliks-app/fliks/compare/v7.2.1...v7.3.0) (2026-11-25)


### Features

* **desktop:** add a general settings page with a quit-on-close option ([#3045](https://github.com/fliks-app/fliks/issues/3045)) ([887252f](https://github.com/fliks-app/fliks/commit/887252fc1247422199acf23e0d8a7661caabe414))
* **home:** offer notifications from a home banner on desktop and mobile ([#3049](https://github.com/fliks-app/fliks/issues/3049)) ([a82c622](https://github.com/fliks-app/fliks/commit/a82c62222001712964f94f6bc7c6fa16d0cfe47e))
* **libraries:** require an icon and a color on every library ([#3054](https://github.com/fliks-app/fliks/issues/3054)) ([1d3f0f1](https://github.com/fliks-app/fliks/commit/1d3f0f1c152e0cabc0a505c3cbf4fd81d9401c8e))
* **system:** show the server's LAN URLs on native installs ([#3052](https://github.com/fliks-app/fliks/issues/3052)) ([f976864](https://github.com/fliks-app/fliks/commit/f97686413158a6f0c59bdc59968b58133395474c))
* **whats-new:** show the what's-new modal on phones and tablets ([#3043](https://github.com/fliks-app/fliks/issues/3043)) ([5d82c01](https://github.com/fliks-app/fliks/commit/5d82c0161ce36702d6d87088b0b5d4ccde6cb7c0))


### Bug Fixes

* **boot:** serve the client during boot and block it with a starting modal ([#3057](https://github.com/fliks-app/fliks/issues/3057)) ([8840b2a](https://github.com/fliks-app/fliks/commit/8840b2a8e83f94ac906d150cac6b853f5142e60c))
* **client:** keep the carousel focus ring whole and square the rail entries ([#3053](https://github.com/fliks-app/fliks/issues/3053)) ([2d9d154](https://github.com/fliks-app/fliks/commit/2d9d1542d10373961379645ec2d8a27062b5888a))
* **desktop:** let the setup page reach a server before it is saved ([#3047](https://github.com/fliks-app/fliks/issues/3047)) ([2e96b8a](https://github.com/fliks-app/fliks/commit/2e96b8ac9dd1f15d9383366e37f4fd666ef82c31))
* **hero-carousel:** resolve the shown series again when home comes back ([#3058](https://github.com/fliks-app/fliks/issues/3058)) ([5f7bcb2](https://github.com/fliks-app/fliks/commit/5f7bcb2ec9c626bd9fd149454db4c1dc7c489f1c))
* **hero-carousel:** show the text title on phones instead of the logo ([#3042](https://github.com/fliks-app/fliks/issues/3042)) ([86ac499](https://github.com/fliks-app/fliks/commit/86ac499dc37ef4133d56f7031511ab0609e450a7))
* **i18n:** say the user list setting applies at sign-in ([#3056](https://github.com/fliks-app/fliks/issues/3056)) ([1e3bc9a](https://github.com/fliks-app/fliks/commit/1e3bc9ad1301bf4b59a58539b11371a7dd1e94b2))
* **i18n:** show the seconds unit on the throttle threshold label ([#3055](https://github.com/fliks-app/fliks/issues/3055)) ([723fb19](https://github.com/fliks-app/fliks/commit/723fb1919280a4d7cfaa83ccd388b0b31dbbbee3))
* **player-bar:** keep the mini-player under the libraries sheet ([#3040](https://github.com/fliks-app/fliks/issues/3040)) ([68435b1](https://github.com/fliks-app/fliks/commit/68435b144680355cac1416a06d5f7af1bcca34d9))
* **player:** close the player when a media ends with nothing next ([#3046](https://github.com/fliks-app/fliks/issues/3046)) ([082d12c](https://github.com/fliks-app/fliks/commit/082d12ce458f449b8866ad570b62c145c75a2a1b))
* **player:** list stats for nerds below the watch-together actions ([#3051](https://github.com/fliks-app/fliks/issues/3051)) ([e494cb7](https://github.com/fliks-app/fliks/commit/e494cb7a578b63e83090b94bf68b2f0aaa7ea227))
* **player:** load the media of a bare /watch/&lt;fileId&gt; link ([#3044](https://github.com/fliks-app/fliks/issues/3044)) ([5b57a78](https://github.com/fliks-app/fliks/commit/5b57a78b4f981ddcb042cfbad02dea7e06853a5e))
* **player:** size the native surface from the container's layout box ([#3048](https://github.com/fliks-app/fliks/issues/3048)) ([9cceb6a](https://github.com/fliks-app/fliks/commit/9cceb6a75bc818cbb33fc1cef324ed1fad51121a))
* **settings-drawer:** scroll the whole rail column and keep its background ([#3050](https://github.com/fliks-app/fliks/issues/3050)) ([46b6371](https://github.com/fliks-app/fliks/commit/46b6371d48715a87165becd555e6a48edae40944))

## [7.2.1](https://github.com/fliks-app/fliks/compare/v7.2.0...v7.2.1) (2026-11-24)


### Bug Fixes

* **docker:** build fliks-server on the engine's Ubuntu 26.04 base ([#3027](https://github.com/fliks-app/fliks/issues/3027)) ([ec309e2](https://github.com/fliks-app/fliks/commit/ec309e29f03b17911ff94151535d6894aaede794))
* **paths:** handle Windows drive and UNC paths in the server ([#3028](https://github.com/fliks-app/fliks/issues/3028)) ([dfef58d](https://github.com/fliks-app/fliks/commit/dfef58d031d26fcf76fbed075a8edb0cf634eb2e))
* **player-bar:** keep the play toggle visible on the floating bar ([#3034](https://github.com/fliks-app/fliks/issues/3034)) ([01f1230](https://github.com/fliks-app/fliks/commit/01f1230e5f227ff20cd463960a0264a40d455f8b))
* **plugins:** a provider's feed asks the core to acquire instead of grabbing ([#3029](https://github.com/fliks-app/fliks/issues/3029)) ([295fc9a](https://github.com/fliks-app/fliks/commit/295fc9a50476bebae7b6d85d0f0515aab0acf885))

## [7.2.0](https://github.com/fliks-app/fliks/compare/v7.1.0...v7.2.0) (2026-11-24)


### Features

* **acquisition:** last search outcome, cooldown retry and request.changed frame ([#2906](https://github.com/fliks-app/fliks/issues/2906)) ([62748c6](https://github.com/fliks-app/fliks/commit/62748c6f8f413fb684f53a1b0fef17545eff345b))
* **app-settings:** give library order its own section on the home settings ([#3015](https://github.com/fliks-app/fliks/issues/3015)) ([b6be665](https://github.com/fliks-app/fliks/commit/b6be665d5fb2900187933f558344fa9fa79a62af))
* **auth:** let admins turn the account picker off and rework the login page ([#2978](https://github.com/fliks-app/fliks/issues/2978)) ([6840ebd](https://github.com/fliks-app/fliks/commit/6840ebdd5dba8cd86bf82d05cb8e7e907f26aa79))
* **auth:** mint a download token for offline downloads, wire the pinned revive TTL ([#2946](https://github.com/fliks-app/fliks/issues/2946)) ([f6d5819](https://github.com/fliks-app/fliks/commit/f6d581937d89283b54a229bdb962444b6cb02d9c))
* **client:** left navigation rail and home hero carousel ([#2968](https://github.com/fliks-app/fliks/issues/2968)) ([a93694e](https://github.com/fliks-app/fliks/commit/a93694e4efaa340f2decc24fe518d148bdd95c29))
* **client:** member and admin screens, request allowance, search shortcuts ([#2903](https://github.com/fliks-app/fliks/issues/2903)) ([009b339](https://github.com/fliks-app/fliks/commit/009b339ec8057f022fbb32df2b7703f3600dadb6))
* **client:** merge queue, history and wanted into one activity page ([#2992](https://github.com/fliks-app/fliks/issues/2992)) ([326a4c7](https://github.com/fliks-app/fliks/commit/326a4c72f286edb5491cdbefa82c6f2c161f11ea))
* **client:** one heartbeat, X-Fliks-Client everywhere, refused commands and burn-in ([#2952](https://github.com/fliks-app/fliks/issues/2952)) ([c3d3af2](https://github.com/fliks-app/fliks/commit/c3d3af202b06059034ff7bfcfa714f289a3dec95))
* **client:** open every modal as a bottom sheet on phones ([#2929](https://github.com/fliks-app/fliks/issues/2929)) ([2f53cdc](https://github.com/fliks-app/fliks/commit/2f53cdcb34024c700952206d400004d8fe232efc))
* **client:** open the TV rail with Back on a top-level page ([#2975](https://github.com/fliks-app/fliks/issues/2975)) ([5df3f26](https://github.com/fliks-app/fliks/commit/5df3f26675ffc743cf9c36531f3e9f9a41c5a9b5))
* **client:** report a problem and a Problems view on Requests ([#2949](https://github.com/fliks-app/fliks/issues/2949)) ([3c4be2f](https://github.com/fliks-app/fliks/commit/3c4be2f310a35f03e173beebe4b16ae93cacd530))
* **downloads:** native downloads run on a file-bound download token ([#2950](https://github.com/fliks-app/fliks/issues/2950)) ([3c7f888](https://github.com/fliks-app/fliks/commit/3c7f8886aa1ee65313b5b96b1d1f7aa7dd830e9d))
* **first-run:** seed default profiles, shared empty and failed states ([#2886](https://github.com/fliks-app/fliks/issues/2886)) ([ad570da](https://github.com/fliks-app/fliks/commit/ad570da5fb1ec2aee1216bb0ececf09f488a2f52))
* **health:** checks job, system problems and admin overview with library tiles ([#2930](https://github.com/fliks-app/fliks/issues/2930)) ([2c20f75](https://github.com/fliks-app/fliks/commit/2c20f759dc3702a9da66c44ca9a22a5d6c184f68))
* **health:** systemAttention in /api/counts and health.issue through push ([#2933](https://github.com/fliks-app/fliks/issues/2933)) ([4769a81](https://github.com/fliks-app/fliks/commit/4769a8190515ce8160a8792d92e1a860b02a0a74))
* **home:** slide rail cards in after their row on the first load ([#3019](https://github.com/fliks-app/fliks/issues/3019)) ([d4f2837](https://github.com/fliks-app/fliks/commit/d4f2837a2f93b5d515de773da2bece992e176cd7))
* **images:** serve provider artwork through the server ([#3005](https://github.com/fliks-app/fliks/issues/3005)) ([2232bc8](https://github.com/fliks-app/fliks/commit/2232bc825fb1f1a48369abb817a9188af8ea0e58)), closes [#3000](https://github.com/fliks-app/fliks/issues/3000)
* **live-tv:** shared volume, one recovery controller, windowed zap list ([#2942](https://github.com/fliks-app/fliks/issues/2942)) ([ab18399](https://github.com/fliks-app/fliks/commit/ab18399c539b456caff5a4d9a16a4184f9b32a69))
* **media-detail:** fold series monitoring into one submenu ([#3008](https://github.com/fliks-app/fliks/issues/3008)) ([077505e](https://github.com/fliks-app/fliks/commit/077505e38aeb1ce28210ce77e38957f4f35df917))
* **media-detail:** list seasons in a side column on wide screens ([#2980](https://github.com/fliks-app/fliks/issues/2980)) ([bb009ac](https://github.com/fliks-app/fliks/commit/bb009acab58c43fc265cc324876e61e383e490ff))
* **media:** derive a series' monitoring from its seasons ([#2984](https://github.com/fliks-app/fliks/issues/2984)) ([281ba03](https://github.com/fliks-app/fliks/commit/281ba03ccf8b84fb57ee60200746bec38c2f5b27))
* **mobile:** keychain session vault, android heartbeat, resilient downloads ([#2944](https://github.com/fliks-app/fliks/issues/2944)) ([dd246cb](https://github.com/fliks-app/fliks/commit/dd246cbeb06573d0ece39f3a1d73de01a6c6c924))
* **player:** the playback output owns the session id ([#2932](https://github.com/fliks-app/fliks/issues/2932)) ([7bb1e71](https://github.com/fliks-app/fliks/commit/7bb1e71b9b7f8477bb6d7800b3ec2b8b1b5272e5))
* **plugins:** ingest contract v2 with per-file refusals, link transfer and release labels ([#2934](https://github.com/fliks-app/fliks/issues/2934)) ([e555b00](https://github.com/fliks-app/fliks/commit/e555b00f69802d8452de20d3b4ed9c6a3912aff9))
* **problems:** report a problem with a media and follow it to a fix ([#2889](https://github.com/fliks-app/fliks/issues/2889)) ([e3f5aa9](https://github.com/fliks-app/fliks/commit/e3f5aa90317148478cfb4c5421f49261b91aaf18))
* **remote:** sessionless command acknowledgement and lastCmdRefused ([#2935](https://github.com/fliks-app/fliks/issues/2935)) ([dcbc93e](https://github.com/fliks-app/fliks/commit/dcbc93e969936117e3cc1fda8c36667818406106))
* **requests:** follow a request, decline reasons and approve all ([#2883](https://github.com/fliks-app/fliks/issues/2883)) ([c79eefa](https://github.com/fliks-app/fliks/commit/c79eefaabe91fa1bd4d55e8045cb41f8312564b0))
* **search:** fold accents in every search, people in global search, year parsing ([#2925](https://github.com/fliks-app/fliks/issues/2925)) ([03168ab](https://github.com/fliks-app/fliks/commit/03168ab11a582f1b6eb2d290c231435a792aa625))
* **server:** connect to postgres as a non-superuser role ([#2896](https://github.com/fliks-app/fliks/issues/2896)) ([15e5a53](https://github.com/fliks-app/fliks/commit/15e5a537e26d641f13a9d4609063785a0490e773))
* **settings:** map the users an import could not match to a Fliks account ([#2947](https://github.com/fliks-app/fliks/issues/2947)) ([d85034b](https://github.com/fliks-app/fliks/commit/d85034b48574db8b1d96cd06d046d8ca9b29ca9e))
* **streaming:** admin engine settings, live field order and playback info cleanups ([#2928](https://github.com/fliks-app/fliks/issues/2928)) ([d496256](https://github.com/fliks-app/fliks/commit/d4962560c5d2ddb916e198d3e02c623824cbd7e2))
* **toast:** restyle toasts as compact pills with enter and leave animations ([#3021](https://github.com/fliks-app/fliks/issues/3021)) ([feba454](https://github.com/fliks-app/fliks/commit/feba454d5990d40a55cf135343c2e7dfac146598))
* **tvos:** left navigation rail and home hero carousel ([#2974](https://github.com/fliks-app/fliks/issues/2974)) ([5d4ad5c](https://github.com/fliks-app/fliks/commit/5d4ad5cc2016478742999226c8be424f74289248))


### Bug Fixes

* **android:** skip the google-services task in debug builds ([#2976](https://github.com/fliks-app/fliks/issues/2976)) ([c5c70cc](https://github.com/fliks-app/fliks/commit/c5c70cc57d235e6a284eaa62d7172c0488a66668))
* **appletv:** resume from the server's start position unless the caller names one ([#2854](https://github.com/fliks-app/fliks/issues/2854)) ([927ab17](https://github.com/fliks-app/fliks/commit/927ab179a3426188e6e44470247437298a1e0a87))
* **auth:** credentials, throttles and remote control hardening ([#2897](https://github.com/fliks-app/fliks/issues/2897)) ([38992ed](https://github.com/fliks-app/fliks/commit/38992ed6be3134a0a7ab99aa816e17ae5cbd71a6))
* **auth:** keep released apps working and close the review gaps of the auth batch ([#2939](https://github.com/fliks-app/fliks/issues/2939)) ([532c837](https://github.com/fliks-app/fliks/commit/532c837ca77c4f853c7599084ee7432e9ef9f076))
* **background:** start the hero shade at the rail edge and fade it smoothly ([#2988](https://github.com/fliks-app/fliks/issues/2988)) ([976ded7](https://github.com/fliks-app/fliks/commit/976ded7c71544555636a31a4f436df7da46048b3))
* **backup:** restore plugin schemas under their own logins ([#2880](https://github.com/fliks-app/fliks/issues/2880)) ([ef4743c](https://github.com/fliks-app/fliks/commit/ef4743c5fdd3cd721203a7db2883d45d03c6ac59))
* **backup:** restore pre-release dumps, screen before stopping, hold the instance lock ([#2888](https://github.com/fliks-app/fliks/issues/2888)) ([115a513](https://github.com/fliks-app/fliks/commit/115a513c5637d6301c613b4ece207b9826b83ffd))
* **ci:** enforce the wire-break label and lint added lines against the merge base ([#2936](https://github.com/fliks-app/fliks/issues/2936)) ([2da2f94](https://github.com/fliks-app/fliks/commit/2da2f94aa4f32f594cbdb0208b3c003a03d905a2))
* **client:** cache the home hero carousel like the other rows ([#2972](https://github.com/fliks-app/fliks/issues/2972)) ([5f07f6c](https://github.com/fliks-app/fliks/commit/5f07f6cde35a26bfd2feeb50cafd78561978d459))
* **client:** close the client gaps of the audit verification ([#2958](https://github.com/fliks-app/fliks/issues/2958)) ([14293b1](https://github.com/fliks-app/fliks/commit/14293b1d9cf3ad7902b6bdaaa01f0b37f0d1a1a9))
* **client:** close the review R2 findings of the event stream rework ([#2895](https://github.com/fliks-app/fliks/issues/2895)) ([ae45e79](https://github.com/fliks-app/fliks/commit/ae45e79486737200cdcd02838c985c9c0b6c3f69))
* **client:** keep the service worker update path and the R3 runtime findings ([#2905](https://github.com/fliks-app/fliks/issues/2905)) ([5f88cb0](https://github.com/fliks-app/fliks/commit/5f88cb00d8c0e5a53b9a656179b5939b7a2fc959))
* **client:** libraries in the phone dock and TV row, a11y and i18n hygiene ([#2867](https://github.com/fliks-app/fliks/issues/2867)) ([492de1e](https://github.com/fliks-app/fliks/commit/492de1e0833af0313a4e08d13ec3ecaf1b51e7ce))
* **client:** move switch server under the login card ([#2979](https://github.com/fliks-app/fliks/issues/2979)) ([00b5ad9](https://github.com/fliks-app/fliks/commit/00b5ad96965422f5b720c0cd5ad2b579b4240ddc))
* **client:** one surface for the dock and its libraries sheet ([#2981](https://github.com/fliks-app/fliks/issues/2981)) ([530756b](https://github.com/fliks-app/fliks/commit/530756bf0487f7ed7b07b4d1033e612a019e6770))
* **client:** run eslint in ci, one tv floor, wheel listener on tv only ([#2856](https://github.com/fliks-app/fliks/issues/2856)) ([72af04c](https://github.com/fliks-app/fliks/commit/72af04c02f423ea7eb372aac1da382cd13c1771c))
* **client:** show a failed state on settings pages and resume readers from progression ([#2846](https://github.com/fliks-app/fliks/issues/2846)) ([0a1f370](https://github.com/fliks-app/fliks/commit/0a1f370d97be657a6cfcba87d59134a307939112))
* **client:** tizen CSP without unsafe-eval, TV scrollbar and focus ring ([#2965](https://github.com/fliks-app/fliks/issues/2965)) ([d69a746](https://github.com/fliks-app/fliks/commit/d69a7462d50543ddcb0842a38bf51340115d1b78))
* **container:** confine the comic archive child and name the upgrade fixes ([#2894](https://github.com/fliks-app/fliks/issues/2894)) ([40156e0](https://github.com/fliks-app/fliks/commit/40156e0ee520c6c14ec9ad5d2732ca820c0967de))
* **container:** run as 568:0, answer liveness during boot, bound the drain ([#2877](https://github.com/fliks-app/fliks/issues/2877)) ([d1eb435](https://github.com/fliks-app/fliks/commit/d1eb4354516bedf684bed6bbadd0b3fbae879f95))
* **csp:** allow the provider plugins' image hosts in img-src ([#3002](https://github.com/fliks-app/fliks/issues/3002)) ([6d64e88](https://github.com/fliks-app/fliks/commit/6d64e8861a02d529bfa64a0adda9d65c2b14f541)), closes [#3000](https://github.com/fliks-app/fliks/issues/3000)
* **data:** keep rows users touched and harden the plugin core-fk drop ([#2873](https://github.com/fliks-app/fliks/issues/2873)) ([ecea6a1](https://github.com/fliks-app/fliks/commit/ecea6a173870244ab0bb14f771e7a018420b39d0))
* **data:** merge duplicate episodes, fold username case, add missing FKs ([#2959](https://github.com/fliks-app/fliks/issues/2959)) ([01c549f](https://github.com/fliks-app/fliks/commit/01c549fc16a1cdf3a5eee4cc07014544034c3206))
* **desktop:** harden downloads, entitlements, env overrides and the IPC surface ([#2858](https://github.com/fliks-app/fliks/issues/2858)) ([bf357ca](https://github.com/fliks-app/fliks/commit/bf357cadd67dd0762517a874944fb427d8a05598))
* **desktop:** pin server certificates once, for Chromium and mpv ([#2857](https://github.com/fliks-app/fliks/issues/2857)) ([e4e4345](https://github.com/fliks-app/fliks/commit/e4e4345692d6bf26f604ecc13a103f9ef0510ff2))
* **desktop:** tighten the self-signed server trust and the host app password reset ([#2871](https://github.com/fliks-app/fliks/issues/2871)) ([953ad78](https://github.com/fliks-app/fliks/commit/953ad78790bf8641c6add69369994b4afd345518))
* **dev:** keep the dev server lock out of the mounted sources ([#2973](https://github.com/fliks-app/fliks/issues/2973)) ([7ba4564](https://github.com/fliks-app/fliks/commit/7ba4564a678c6359bd20224f89ad5e7d3fabbfab))
* **durable:** durable post-import markers, orphan engine jobs, party positions ([#2924](https://github.com/fliks-app/fliks/issues/2924)) ([f1f5a6c](https://github.com/fliks-app/fliks/commit/f1f5a6c7a24c3bfa21f653702fb6901d5a3053c7))
* **engine:** bump the engine to 1.29.1 ([#2851](https://github.com/fliks-app/fliks/issues/2851)) ([bf63ac5](https://github.com/fliks-app/fliks/commit/bf63ac535e7fb656b2729d3a45534beb885e76be))
* **flows:** R3b fixes for sweep, requests, problems, push, ingest, party, boot ([#2940](https://github.com/fliks-app/fliks/issues/2940)) ([cdf19ef](https://github.com/fliks-app/fliks/commit/cdf19ef4e1166dc913a5f7893c12ba796490e9b2))
* green main after the audit batches (client route gates, parity, flakes) ([#2953](https://github.com/fliks-app/fliks/issues/2953)) ([7290239](https://github.com/fliks-app/fliks/commit/7290239869bfd09ae0c81d69100110db98047271))
* **host:** scram auth and a clean stop for the bundled postgres ([#2864](https://github.com/fliks-app/fliks/issues/2864)) ([030dfcd](https://github.com/fliks-app/fliks/commit/030dfcd78e14dd67d286167662ab67c5dab0a14e))
* **infra:** db-role skips extension members, plugin health stays degraded, lock and seccomp fixes ([#2937](https://github.com/fliks-app/fliks/issues/2937)) ([b1c37e4](https://github.com/fliks-app/fliks/commit/b1c37e40fe467627ac5c73ca67171b2cff888fa9))
* **ingest:** keep a download import from landing files with no row ([#2853](https://github.com/fliks-app/fliks/issues/2853)) ([368ae61](https://github.com/fliks-app/fliks/commit/368ae612fbd3799899fdb5ab4700a0b2196c521f))
* **ingest:** stop reading movie names as episodes in the orphan scan ([#3001](https://github.com/fliks-app/fliks/issues/3001)) ([71bded5](https://github.com/fliks-app/fliks/commit/71bded54d2f7aa913de7723ed4e7831cd5d7b3d0)), closes [#2997](https://github.com/fliks-app/fliks/issues/2997)
* **library:** drop the empty scroll on a short library page ([#3009](https://github.com/fliks-app/fliks/issues/3009)) ([be05975](https://github.com/fliks-app/fliks/commit/be059751f0ee2f18fff7e2aee1035fe539e2a6df))
* **livetv:** end viewers on lost access, per-channel guide shift, lineup re-key ([#2898](https://github.com/fliks-app/fliks/issues/2898)) ([cdabe8d](https://github.com/fliks-app/fliks/commit/cdabe8d6fe5ee9e5f896dccea31abff442312c8b))
* **livetv:** keep the released guide shape, un-shift stored rows, close the review findings ([#2922](https://github.com/fliks-app/fliks/issues/2922)) ([f3c06d6](https://github.com/fliks-app/fliks/commit/f3c06d636c3d0d64859f156271967b5c9e896630))
* **media-detail:** reserve the season thumbnail height on the Tizen TV ([#3013](https://github.com/fliks-app/fliks/issues/3013)) ([5e501ec](https://github.com/fliks-app/fliks/commit/5e501ecee17b3af0972eec3f1bcfecaf6d31d90e))
* **media-detail:** resolve season thumbnails and show a placeholder ([#2995](https://github.com/fliks-app/fliks/issues/2995)) ([ffcc125](https://github.com/fliks-app/fliks/commit/ffcc125835787b8dfd58fe338962d7551d403f0b))
* **media:** keep reading state on relay, gate previews, fold persons safely ([#2923](https://github.com/fliks-app/fliks/issues/2923)) ([6395655](https://github.com/fliks-app/fliks/commit/63956554118814b8f6ef90eb818f03788b1a2ea2))
* **media:** keep what users touched when a refresh or identify drops episodes ([#2868](https://github.com/fliks-app/fliks/issues/2868)) ([d9da48c](https://github.com/fliks-app/fliks/commit/d9da48c4ef759801fc1d80c1c0c6acdea407157b))
* **metadata:** gate routes on media read, map import failures, refresh per provider ([#2901](https://github.com/fliks-app/fliks/issues/2901)) ([6e15abe](https://github.com/fliks-app/fliks/commit/6e15abed84855d698aad541c40fdb095ba74d936))
* **music:** page subsonic lists first, one album tag rule, folder-mode aliases ([#2882](https://github.com/fliks-app/fliks/issues/2882)) ([9acd65f](https://github.com/fliks-app/fliks/commit/9acd65f219cdf9281cbcb4272690934f3c5dc21c))
* **nav-rail:** draw the more flyout like the rail and drop the drawer edge ([#2982](https://github.com/fliks-app/fliks/issues/2982)) ([e8df705](https://github.com/fliks-app/fliks/commit/e8df705f5292091b9d65b5ea36e976c768ea90c7))
* **nav-rail:** keep the sidebar blur on low-memory tablets ([#3018](https://github.com/fliks-app/fliks/issues/3018)) ([594dd36](https://github.com/fliks-app/fliks/commit/594dd362fce49d5a724f0862b3ee18665b3f4f45))
* **nav-rail:** leave room between the header and the first entry ([#2977](https://github.com/fliks-app/fliks/issues/2977)) ([65e9dca](https://github.com/fliks-app/fliks/commit/65e9dca23da033b69969873081207576260d9499))
* **nav-rail:** list only the overflow libraries under the more menu ([#3017](https://github.com/fliks-app/fliks/issues/3017)) ([a0a5fe8](https://github.com/fliks-app/fliks/commit/a0a5fe87a7631bb5d4b03db1bd42b7a050b016cf))
* **nav-rail:** slide the footer divider with the mini-player morph ([#3020](https://github.com/fliks-app/fliks/issues/3020)) ([33da377](https://github.com/fliks-app/fliks/commit/33da377d97a1b4360ff4fa54674a01a579a497a6))
* **nav-rail:** touch rail, back to home and instant rail at cold start ([#2991](https://github.com/fliks-app/fliks/issues/2991)) ([28af398](https://github.com/fliks-app/fliks/commit/28af39849407365073d1f55519d05112abc28677))
* **outbound:** vet translation endpoints, keep tokens across the https upgrade ([#2927](https://github.com/fliks-app/fliks/issues/2927)) ([f2cc917](https://github.com/fliks-app/fliks/commit/f2cc9171da43d17ad2d4daeaaea00af1391242a8))
* **player:** anchor the floating cues to the measured controls bar ([#3012](https://github.com/fliks-app/fliks/issues/3012)) ([ec8a415](https://github.com/fliks-app/fliks/commit/ec8a415e5c055accbca0ad0fc71c4afad224e5fc)), closes [#2999](https://github.com/fliks-app/fliks/issues/2999)
* **player:** cancel the launch when the player is left ([#2891](https://github.com/fliks-app/fliks/issues/2891)) ([e3854a4](https://github.com/fliks-app/fliks/commit/e3854a431c8644e1de5331f11aff8d290f727768))
* **plugins:** forbid foreign keys from plugin schemas into core ([#2866](https://github.com/fliks-app/fliks/issues/2866)) ([e1b357d](https://github.com/fliks-app/fliks/commit/e1b357dec0a3d4a810cbbf493e47adda2f29adef))
* **plugins:** recover, bound and gate the plugin host lifecycle ([#2893](https://github.com/fliks-app/fliks/issues/2893)) ([e0fd21f](https://github.com/fliks-app/fliks/commit/e0fd21f727c6368a46d979735aa38da2b0ded987))
* **plugins:** reserve the fliks id, check the host floor, keep signers, count event lag ([#2961](https://github.com/fliks-app/fliks/issues/2961)) ([0b8e1ee](https://github.com/fliks-app/fliks/commit/0b8e1ee8d7af3670bd71a0a95d2097efd8be1d1f))
* **plugins:** run export, import and data usage under the plugin login ([#2870](https://github.com/fliks-app/fliks/issues/2870)) ([5beed5f](https://github.com/fliks-app/fliks/commit/5beed5f0d5b569e7ca339d968691e28fb452eefe))
* **providers:** pin tmdb and tvdb 1.0.1 in the bundled lock ([#2859](https://github.com/fliks-app/fliks/issues/2859)) ([dbe8713](https://github.com/fliks-app/fliks/commit/dbe871382527e703f16981a656888a7a7f60caea))
* **providers:** pin tvdb 1.0.2 in the bundled lock ([#2865](https://github.com/fliks-app/fliks/issues/2865)) ([56e6583](https://github.com/fliks-app/fliks/commit/56e6583c77f219e30b571d181a6e36b6e24ed72d))
* **push:** group season packs, expire sessions, report delivery status ([#2899](https://github.com/fliks-app/fliks/issues/2899)) ([df30d0f](https://github.com/fliks-app/fliks/commit/df30d0f9d934f3dbc8312588dde79623366b23a3))
* **reading:** arbitrate stale Kobo and KOReader writes, split m4b parts, reader items ([#2884](https://github.com/fliks-app/fliks/issues/2884)) ([291f2f8](https://github.com/fliks-app/fliks/commit/291f2f8ac23e687119ea6f8de55d553a57409ce1))
* **release:** parse WEB, WEB.DL, hdcam and hdts and keep every title on a table row ([#2849](https://github.com/fliks-app/fliks/issues/2849)) ([d595b31](https://github.com/fliks-app/fliks/commit/d595b312d8526e191da18c8312482e2d7387bda5))
* **restore:** refuse plain files below postgres 17, hold the instance lock ([#2910](https://github.com/fliks-app/fliks/issues/2910)) ([1ed9ee4](https://github.com/fliks-app/fliks/commit/1ed9ee43b6dd473aed90bfde9fecc14cbfddd9ea))
* review findings of the hotfix and wave 0 PRs ([#2862](https://github.com/fliks-app/fliks/issues/2862)) ([6b1827e](https://github.com/fliks-app/fliks/commit/6b1827e1c4bf34a9a33990c01b991916223f0a34))
* **review:** close the R3 findings of first-run, list payloads and player loader ([#2921](https://github.com/fliks-app/fliks/issues/2921)) ([f39fc77](https://github.com/fliks-app/fliks/commit/f39fc77711a5556ef42d3337d64a02c29c1fd056))
* **security:** make plugin code and host settings admin-only ([#2848](https://github.com/fliks-app/fliks/issues/2848)) ([b972cde](https://github.com/fliks-app/fliks/commit/b972cde8a26b9c48af8a153d91800665b2f56364))
* **server:** close the review findings of the floor, secrets and core fixes ([#2872](https://github.com/fliks-app/fliks/issues/2872)) ([cafc799](https://github.com/fliks-app/fliks/commit/cafc79931e477f32039bcc11c7683ed3740c16ba))
* **server:** close the review gaps of the one-door refactor ([#2900](https://github.com/fliks-app/fliks/issues/2900)) ([98a50b0](https://github.com/fliks-app/fliks/commit/98a50b08af96c69e303694cd9b0ee3d7999b2e13))
* **server:** floor orphan matches, bound the nfo reader, send one import notification ([#2855](https://github.com/fliks-app/fliks/issues/2855)) ([774cf51](https://github.com/fliks-app/fliks/commit/774cf5134b848ebefdb06f235db3776f5abd097c))
* **server:** fold search text before the tsquery, page people, drop unresolvable burn-in ([#2941](https://github.com/fliks-app/fliks/issues/2941)) ([857f874](https://github.com/fliks-app/fliks/commit/857f874f27749b3571424b78475952d4ece7cf23))
* **server:** keep the secrets in the conf dir under a non-root uid ([#2863](https://github.com/fliks-app/fliks/issues/2863)) ([423031a](https://github.com/fliks-app/fliks/commit/423031a651716e9df0c947e9989052a1c49ccd90))
* **server:** log panics and internal errors, keep ERROR lines in the ring ([#2860](https://github.com/fliks-app/fliks/issues/2860)) ([3fac157](https://github.com/fliks-app/fliks/commit/3fac1573ffe535057abc85bcc99f31437edd847b))
* **server:** log the silent guards of the audit floor and fail the ones that lose work ([#2861](https://github.com/fliks-app/fliks/issues/2861)) ([19a0559](https://github.com/fliks-app/fliks/commit/19a05597de82c7f81f6314affd5846d4a6f41a87))
* **server:** normalise migration line endings, bound reopen announcements and disk calls ([#2957](https://github.com/fliks-app/fliks/issues/2957)) ([6f90e6a](https://github.com/fliks-app/fliks/commit/6f90e6abc8af4e2e3cced97ee0f890c4a23a0f87))
* **server:** plugin role status from the snapshot, parity ignores at any depth ([#2954](https://github.com/fliks-app/fliks/issues/2954)) ([24173a2](https://github.com/fliks-app/fliks/commit/24173a2d2a58dfc8305956aca8d16410f21cf41d))
* **spatial-nav:** step down from the season card to the first episode ([#3016](https://github.com/fliks-app/fliks/issues/3016)) ([f0da2c5](https://github.com/fliks-app/fliks/commit/f0da2c596b2c565c7f044a639cd2021848916517))
* **stream:** reload the playing session when the engine falls back from hardware ([#2945](https://github.com/fliks-app/fliks/issues/2945)) ([787431c](https://github.com/fliks-app/fliks/commit/787431c723c27b699e72ecc12b255b7011817003))
* **tv:** keep the OK press that raises the keyboard from submitting its form ([#3003](https://github.com/fliks-app/fliks/issues/3003)) ([f18b507](https://github.com/fliks-app/fliks/commit/f18b507e1768fa0c09fe23073f78a970710fabc3))
* **tvos:** answer a refused remote command instead of leaving the controller to time out ([#2956](https://github.com/fliks-app/fliks/issues/2956)) ([4ffa977](https://github.com/fliks-app/fliks/commit/4ffa977281cf2352cfc523c4b756fca33a4cb776))
* **tvos:** bind session state to the account, log diagnostics, fix playback and screens ([#2878](https://github.com/fliks-app/fliks/issues/2878)) ([015644c](https://github.com/fliks-app/fliks/commit/015644ce5b56fb62c1ec3a3a47f36bb327f48a68))
* **tvos:** scope sessions and settings to the account, fix superseded starts and decode drops ([#2885](https://github.com/fliks-app/fliks/issues/2885)) ([7cc841d](https://github.com/fliks-app/fliks/commit/7cc841dddfbe04cb844f24b6880bd9f795de04b9))
* **tvos:** shade the hero from the rail edge with a smooth ellipse ([#2989](https://github.com/fliks-app/fliks/issues/2989)) ([5097f3b](https://github.com/fliks-app/fliks/commit/5097f3bddbd6e4cd55ce460585fd5184a84a2cf4))
* **tvos:** steady backdrop across pages and home closing cards ([#2985](https://github.com/fliks-app/fliks/issues/2985)) ([bc1b4eb](https://github.com/fliks-app/fliks/commit/bc1b4eb31829e44b8fd4b9397048a40f6b3d8754))
* **view-transition:** morph back from an episode to its series page ([#3010](https://github.com/fliks-app/fliks/issues/3010)) ([1e4a90c](https://github.com/fliks-app/fliks/commit/1e4a90cdc755a47a307ca0cba4a16720294fe8e8))


### Performance Improvements

* **client:** merge plugin translations without re-cloning at boot ([#2987](https://github.com/fliks-app/fliks/issues/2987)) ([d58c09c](https://github.com/fliks-app/fliks/commit/d58c09c30c9003625c32487f0344fabd31f0fc60))
* **client:** render icons from shared data instead of one component each ([#2969](https://github.com/fliks-app/fliks/issues/2969)) ([8273ba1](https://github.com/fliks-app/fliks/commit/8273ba19e427ca7ef6a224f9eec98b125bb9107d))
* **client:** shell diet and runtime caches ([#2890](https://github.com/fliks-app/fliks/issues/2890)) ([a264a47](https://github.com/fliks-app/fliks/commit/a264a47774bce773409d91710276c05d20b72e97))
* **client:** slim the initial bundle and let the chunk optimizer merge main ([#2986](https://github.com/fliks-app/fliks/issues/2986)) ([4845eb8](https://github.com/fliks-app/fliks/commit/4845eb8af2466cbbdedbd3a885c0b2902dd31fff))
* **client:** stop daisyUI's not-prose selector restyling whole subtrees ([#2994](https://github.com/fliks-app/fliks/issues/2994)) ([046bccd](https://github.com/fliks-app/fliks/commit/046bccdb2cc0de747be6f4685ac34efa5507d0c4)), closes [#2993](https://github.com/fliks-app/fliks/issues/2993)
* **ingest:** defer crop detection out of the library scan ([#3006](https://github.com/fliks-app/fliks/issues/3006)) ([89e86c7](https://github.com/fliks-app/fliks/commit/89e86c7330048829a12fa3dd43e67a52b199a9bd))
* **media-detail:** smooth the first and uncached detail page opens ([#2996](https://github.com/fliks-app/fliks/issues/2996)) ([a074d51](https://github.com/fliks-app/fliks/commit/a074d514811ff059298f96d5cf83b7cc26f48ef0))
* slim list payloads and cut redundant work on hot paths ([#2892](https://github.com/fliks-app/fliks/issues/2892)) ([847cc28](https://github.com/fliks-app/fliks/commit/847cc287ccdd2d323de69a022c165b7b3d8395ef))

## [7.1.0](https://github.com/fliks-app/fliks/compare/v7.0.1...v7.1.0) (2026-11-21)


### Features

* **android:** add a libre build flavor without Google services ([#2836](https://github.com/fliks-app/fliks/issues/2836)) ([fb3a118](https://github.com/fliks-app/fliks/commit/fb3a11897d8303809032d9f2b37c5841d009fcd0))
* **android:** add native push through FCM and the relay ([#2812](https://github.com/fliks-app/fliks/issues/2812)) ([f257e95](https://github.com/fliks-app/fliks/commit/f257e95c8d9d12e6c55732f07e2e158b025d3057))
* **appletv:** show the notification event as an in-app toast ([#2804](https://github.com/fliks-app/fliks/issues/2804)) ([7d5ea6b](https://github.com/fliks-app/fliks/commit/7d5ea6be26face550d7e8afe55177d616c24dcfe))
* **desktop:** add background mode, tray, notifications and badge ([#2810](https://github.com/fliks-app/fliks/issues/2810)) ([cd0ecc9](https://github.com/fliks-app/fliks/commit/cd0ecc950c639e4c895c67246a82933635a38c99))
* **desktop:** build the macOS libmpv from source as an LGPL static dylib ([#2832](https://github.com/fliks-app/fliks/issues/2832)) ([6a7ed71](https://github.com/fliks-app/fliks/commit/6a7ed71cd38bf11f8652c6a7a96926d8c9e707c6))
* **desktop:** macOS shell and Mac App Store build ([#2835](https://github.com/fliks-app/fliks/issues/2835)) ([5abbd53](https://github.com/fliks-app/fliks/commit/5abbd5304846632b006d7499356cebd24570ad65))
* **desktop:** ship the licences of the macOS media libraries ([#2838](https://github.com/fliks-app/fliks/issues/2838)) ([816fd84](https://github.com/fliks-app/fliks/commit/816fd84622b7ae34461d1fc7fe083a213e0d4f9a))
* **desktop:** single-window macOS player with live full screen ([#2839](https://github.com/fliks-app/fliks/issues/2839)) ([45a419a](https://github.com/fliks-app/fliks/commit/45a419a1ce747466ddce0ce1abc433ccbb97bf35))
* **ios:** add native push with a notification service extension ([#2813](https://github.com/fliks-app/fliks/issues/2813)) ([27eed93](https://github.com/fliks-app/fliks/commit/27eed9313090ef28a88bea8c6efb52063574d735))
* **player:** aim TV direct-play seeks at a source keyframe ([#2827](https://github.com/fliks-app/fliks/issues/2827)) ([80eac44](https://github.com/fliks-app/fliks/commit/80eac44c8f9e87203a86501f7409e3826bc7c21a))
* **plugins:** add the notify.users host import and the notify:users scope ([#2805](https://github.com/fliks-app/fliks/issues/2805)) ([87e06fc](https://github.com/fliks-app/fliks/commit/87e06fc456a53da3872fae46e0bb268d3107f9cb))
* **push:** add the client side of push notifications ([#2806](https://github.com/fliks-app/fliks/issues/2806)) ([6c08338](https://github.com/fliks-app/fliks/commit/6c08338d995e4a8b29a95602c902ca64bd00aaae))
* **push:** add the push notification pipeline and the Fliks Relay connection ([#2801](https://github.com/fliks-app/fliks/issues/2801)) ([bd4ace6](https://github.com/fliks-app/fliks/commit/bd4ace6fabf73f0ff8864017b65bad04d2a2a7ae))
* **push:** ask the notification permission in context, not at launch ([#2821](https://github.com/fliks-app/fliks/issues/2821)) ([94fea6c](https://github.com/fliks-app/fliks/commit/94fea6c6e1dd3e2271d8a6865baf27ef99843bac))
* **push:** say what an action button did once it succeeds ([#2834](https://github.com/fliks-app/fliks/issues/2834)) ([7b4d43f](https://github.com/fliks-app/fliks/commit/7b4d43f8232484c9a699c7aaf5008aa1a0c58edd))
* **push:** version the relay api list and honour the plaintext version ([#2823](https://github.com/fliks-app/fliks/issues/2823)) ([371da36](https://github.com/fliks-app/fliks/commit/371da366fbb59fd4ff5088343aead49ba7c47110))


### Bug Fixes

* **android:** harden native push after review ([#2814](https://github.com/fliks-app/fliks/issues/2814)) ([7c78770](https://github.com/fliks-app/fliks/commit/7c7877068255959b5c314ae45dbe7387c14a6d30))
* **android:** use the Fliks mark as the notification icon ([#2820](https://github.com/fliks-app/fliks/issues/2820)) ([a97e7ad](https://github.com/fliks-app/fliks/commit/a97e7ada43d73de5a1bad4272461b34d3cb36aad))
* **appletv:** show the notification toast above covers and harden the stream ([#2807](https://github.com/fliks-app/fliks/issues/2807)) ([0cd7e56](https://github.com/fliks-app/fliks/commit/0cd7e56ef25f01ecf0c4121dfc5b403d9ae488ca))
* **client:** show a not-found page for unknown in-app URLs ([#2822](https://github.com/fliks-app/fliks/issues/2822)) ([b2d8400](https://github.com/fliks-app/fliks/commit/b2d840067ee097276a1d7fbaf7c709364d7b007a))
* **ios:** harden push actions, image download and replay checks ([#2815](https://github.com/fliks-app/fliks/issues/2815)) ([e346e5b](https://github.com/fliks-app/fliks/commit/e346e5b5c0d1a2824bc8848008a02e551ec474b7))
* **ios:** keep the app as the notification center delegate ([#2833](https://github.com/fliks-app/fliks/issues/2833)) ([d92026c](https://github.com/fliks-app/fliks/commit/d92026c2f7e3b05b3f05f9ad7a18a6ae6100e102))
* **layout:** reserve the sidebar scrollbar gutter ([#2842](https://github.com/fliks-app/fliks/issues/2842)) ([d0e08ce](https://github.com/fliks-app/fliks/commit/d0e08ce5d4cd20b1e7921458b5762e8280b6518a))
* **player:** wake the hidden bar on the first arrow, seek on the next ([#2826](https://github.com/fliks-app/fliks/issues/2826)) ([f2bd260](https://github.com/fliks-app/fliks/commit/f2bd2606fc8288bbb0d78f0dae2bd333c4eb30bb))
* **push:** accept web push endpoints of non-stable chromium builds ([#2840](https://github.com/fliks-app/fliks/issues/2840)) ([0dbad4b](https://github.com/fliks-app/fliks/commit/0dbad4bb9c8400ae96c53aa559b6be9b4f2d491b))
* **push:** harden the push client and add the desktop notification seam ([#2808](https://github.com/fliks-app/fliks/issues/2808)) ([6811b60](https://github.com/fliks-app/fliks/commit/6811b60993dfa38ad6d5c465c558591a516a800c))
* **push:** open a tapped notification on a cold start ([#2819](https://github.com/fliks-app/fliks/issues/2819)) ([d06265b](https://github.com/fliks-app/fliks/commit/d06265b3291b73862e7f5545b9a58d60860109db))
* **push:** point the server and the apps at the deployed relay host ([#2818](https://github.com/fliks-app/fliks/issues/2818)) ([0aa3c81](https://github.com/fliks-app/fliks/commit/0aa3c81c99d0da2b11affea9de3050d330b4be80))
* **release:** reject releases whose name opens with another title ([#2828](https://github.com/fliks-app/fliks/issues/2828)) ([13d2ad8](https://github.com/fliks-app/fliks/commit/13d2ad8f3f8d9aadf6d2e1f76c573b3e12176353))
* **setup:** connect from one button that probes then switches ([#2825](https://github.com/fliks-app/fliks/issues/2825)) ([4c5cb72](https://github.com/fliks-app/fliks/commit/4c5cb72672e0d6f65e6da9abeb18c088b3123421))
* **spatial-nav:** reach the episode row from the season controls on TV ([#2803](https://github.com/fliks-app/fliks/issues/2803)) ([764a959](https://github.com/fliks-app/fliks/commit/764a959630d313e352a52a0a951d686f32423a6d))
* split plugin updates from the source refresh, fix admin texts and Shift+S ([#2811](https://github.com/fliks-app/fliks/issues/2811)) ([93f5254](https://github.com/fliks-app/fliks/commit/93f5254c96b2f385f5461a53e9154dfbf00462f8))

## [7.0.1](https://github.com/fliks-app/fliks/compare/v7.0.0...v7.0.1) (2026-11-19)


### Bug Fixes

* **whats-new:** ship the release notes in the docker image ([#2799](https://github.com/fliks-app/fliks/issues/2799)) ([8d93bb2](https://github.com/fliks-app/fliks/commit/8d93bb2362cf89e21a23742b7cbded5b08582d91))

## [7.0.0](https://github.com/fliks-app/fliks/compare/v6.0.2...v7.0.0) (2026-11-19)


### ⚠ BREAKING CHANGES

* **music:** the provider WIT interface gains recording-releases, so bundled provider archives are stale until providers.lock is bumped.

### Features

* **account:** move continue-across-devices setting to the account settings ([#2584](https://github.com/fliks-app/fliks/issues/2584)) ([ae83fad](https://github.com/fliks-app/fliks/commit/ae83fad9983d14b959536e8103257ef4b91a9b5f))
* **acquisition:** files submenu, album want profiles and menu polish ([#2571](https://github.com/fliks-app/fliks/issues/2571)) ([4626d9f](https://github.com/fliks-app/fliks/commit/4626d9f4e2db0d28c98582df1b601e3e156679cd))
* **acquisition:** several download providers in the client ([#2550](https://github.com/fliks-app/fliks/issues/2550)) ([19dff47](https://github.com/fliks-app/fliks/commit/19dff47c90becaf30b601498d46fd030003eff63))
* **album:** pick the audio profile and tracks on add, refresh fills missing tracks ([#2582](https://github.com/fliks-app/fliks/issues/2582)) ([229d897](https://github.com/fliks-app/fliks/commit/229d8974cbb9ebf31664af82ffdd064d49940f62))
* **album:** rework the album page on phones, menu in the navbar ([#2569](https://github.com/fliks-app/fliks/issues/2569)) ([07f5181](https://github.com/fliks-app/fliks/commit/07f51813100029bd369f8c730dd8f50f488b48d7))
* **album:** show other versions in the shared scroller, folding section ([#2754](https://github.com/fliks-app/fliks/issues/2754)) ([0be1cef](https://github.com/fliks-app/fliks/commit/0be1cef0e85d7307ccaa18fc68cfc1654a7648ee))
* **android:** apply remote shuffle and repeat on the native music player ([#2783](https://github.com/fliks-app/fliks/issues/2783)) ([37dbf2f](https://github.com/fliks-app/fliks/commit/37dbf2fdcf57a17036d63ee47ed4f2187d442d82))
* **api:** filter media by the kinds a client declares ([#2512](https://github.com/fliks-app/fliks/issues/2512)) ([526ca76](https://github.com/fliks-app/fliks/commit/526ca7662b5e0f2b2f1050f4e64654000293ea1b))
* **appletv:** add karaoke view with stems, scoring and duets ([#2518](https://github.com/fliks-app/fliks/issues/2518)) ([4e88742](https://github.com/fliks-app/fliks/commit/4e887420fc33a6a26effcf79bcc459225d0aaa1a))
* **appletv:** connect karaoke to the party relay, add key change, calibration and CD+G ([#2525](https://github.com/fliks-app/fliks/issues/2525)) ([216f5ad](https://github.com/fliks-app/fliks/commit/216f5ada9244aab5c0cbca278b23f11e7955389c))
* **appletv:** play music on Apple TV with queue, lyrics and listen together ([#2506](https://github.com/fliks-app/fliks/issues/2506)) ([343c0f7](https://github.com/fliks-app/fliks/commit/343c0f7b66e6e624092d04d471dc67bc1d8ae9e4))
* **appletv:** yield the account session when another device takes it over ([#2560](https://github.com/fliks-app/fliks/issues/2560)) ([002600d](https://github.com/fliks-app/fliks/commit/002600d4d7d44bbdb8ad096c7b4446634c9cd5a8))
* **audio-player:** lay the TV music player out for the couch ([#2751](https://github.com/fliks-app/fliks/issues/2751)) ([44c0146](https://github.com/fliks-app/fliks/commit/44c0146089a795670058d59348184e0ee707d71e))
* **audio-player:** show the listen-here button on TV only ([#2767](https://github.com/fliks-app/fliks/issues/2767)) ([1e769d1](https://github.com/fliks-app/fliks/commit/1e769d1fe26eb094591399aba87029737c595fcc))
* **books:** set a book's series by hand ([#2647](https://github.com/fliks-app/fliks/issues/2647)) ([0327796](https://github.com/fliks-app/fliks/commit/0327796e775b5a3e961fe8241f36624ca0a5866c))
* **cast-overlay:** show the episode number in the observed session bar ([#2664](https://github.com/fliks-app/fliks/issues/2664)) ([9d8b8e1](https://github.com/fliks-app/fliks/commit/9d8b8e17bc03c3ff73c674c330a26bec682c5822))
* **cast-overlay:** show the episode number next to the series title ([#2665](https://github.com/fliks-app/fliks/issues/2665)) ([2b7c228](https://github.com/fliks-app/fliks/commit/2b7c22859484fefaa4bf48cedf81e1e9cf04da2f))
* **cast:** one playback model for video and music, music and karaoke on the receiver ([#2734](https://github.com/fliks-app/fliks/issues/2734)) ([0b86121](https://github.com/fliks-app/fliks/commit/0b861219b38e2951908cecc10fe14a46c566e52c))
* **client:** name an iPhone by its model when iOS withholds its name ([#2759](https://github.com/fliks-app/fliks/issues/2759)) ([95b90bc](https://github.com/fliks-app/fliks/commit/95b90bc60812a856e5ba54f696be3bd5f04af360))
* **client:** show what's new once per version on desktop and web ([#2764](https://github.com/fliks-app/fliks/issues/2764)) ([eca82a2](https://github.com/fliks-app/fliks/commit/eca82a2613750e2e47534e8351bde9af2e86a48d))
* **ios:** carplay audio ([#2561](https://github.com/fliks-app/fliks/issues/2561)) ([ac785fa](https://github.com/fliks-app/fliks/commit/ac785fa3a4a5dc6e777b5fcd05359017d70ca7a8))
* **ios:** control a remote device from the lock screen, fix the generic device name ([#2594](https://github.com/fliks-app/fliks/issues/2594)) ([d5c27c6](https://github.com/fliks-app/fliks/commit/d5c27c696c0c54c369090551ef3eb02fda48eb4d))
* **ios:** move the app to the UIScene lifecycle ([#2490](https://github.com/fliks-app/fliks/issues/2490)) ([bc623d2](https://github.com/fliks-app/fliks/commit/bc623d2ed56dc75f58c3a7552e3bad2cf0d442b4))
* **karaoke:** add a quality lyrics aligner setting ([#2712](https://github.com/fliks-app/fliks/issues/2712)) ([a954745](https://github.com/fliks-app/fliks/commit/a954745475cabcb6a2df04976593259c2b72b9ee))
* **karaoke:** add queue auto-advance, tvOS singer queue, cast stems and cd+g view ([#2528](https://github.com/fliks-app/fliks/issues/2528)) ([7b0ce85](https://github.com/fliks-app/fliks/commit/7b0ce852a8bc724c121fec77fd3449480d7ef027))
* **karaoke:** add the karaoke view, phone mics over a party relay and key change ([#2517](https://github.com/fliks-app/fliks/issues/2517)) ([88ab5e3](https://github.com/fliks-app/fliks/commit/88ab5e3d8728d7bbcc9f9c7d81547eabb9c319a7))
* **karaoke:** add the singer queue over party track proposals ([#2526](https://github.com/fliks-app/fliks/issues/2526)) ([e67c314](https://github.com/fliks-app/fliks/commit/e67c314d7859f8db3140442ca52ea4627aeb0cc9))
* **karaoke:** cast lyrics, native stems, ultrastar stems and cdg graphics ([#2521](https://github.com/fliks-app/fliks/issues/2521)) ([58325b3](https://github.com/fliks-app/fliks/commit/58325b32e119225d3f4c034388043b0159e701c9))
* **karaoke:** dim guessed backing words ([#2711](https://github.com/fliks-app/fliks/issues/2711)) ([92c03a3](https://github.com/fliks-app/fliks/commit/92c03a39c8fa10b5944d17468973028256a038f6))
* **karaoke:** let the background pass run on the CPU and show its state ([#2714](https://github.com/fliks-app/fliks/issues/2714)) ([c85a956](https://github.com/fliks-app/fliks/commit/c85a956b740163bf574f303e4b28c381610a76bd))
* **karaoke:** overlapping voices, singer marks, group lines and key control ([#2682](https://github.com/fliks-app/fliks/issues/2682)) ([15935cc](https://github.com/fliks-app/fliks/commit/15935cc5a16203683e396ba700c50ce3eddbdf81))
* **karaoke:** per-cue notes, pitch lane rework and fullscreen player ([#2680](https://github.com/fliks-app/fliks/issues/2680)) ([19f29f6](https://github.com/fliks-app/fliks/commit/19f29f6717b2483425f7e6788921c1143b383f3d))
* **karaoke:** run Separate on the verified providers, engine 1.19.0 for Windows ML ([#2519](https://github.com/fliks-app/fliks/issues/2519)) ([e11f3b3](https://github.com/fliks-app/fliks/commit/e11f3b3cc19a0741138e44fbdf947b6848386594))
* **karaoke:** separate tracks on optimization workers ([#2716](https://github.com/fliks-app/fliks/issues/2716)) ([3b4f400](https://github.com/fliks-app/fliks/commit/3b4f400110dc2c35d15b82eeb6c63c1293d6eeb9))
* **karaoke:** stems, generated lyrics and reference melody on engine 1.18.0 ([#2510](https://github.com/fliks-app/fliks/issues/2510)) ([fe05d1f](https://github.com/fliks-app/fliks/commit/fe05d1f02d1728701c4f3d53dc673a9726aaa6d3))
* **karaoke:** ultrastar import, stems for shells, scoring and queue core ([#2513](https://github.com/fliks-app/fliks/issues/2513)) ([fc6c409](https://github.com/fliks-app/fliks/commit/fc6c4098531d87d6e6fffdcc298f5d23402acba2))
* **karaoke:** use the Windows ML runtime of the machine, ship none of Microsoft's ([#2529](https://github.com/fliks-app/fliks/issues/2529)) ([68fa4f0](https://github.com/fliks-app/fliks/commit/68fa4f05aec961925933d74d94cde47ed4c22ffe))
* **karaoke:** verify directml by default ([#2530](https://github.com/fliks-app/fliks/issues/2530)) ([597ffec](https://github.com/fliks-app/fliks/commit/597ffecc3435b00bffd1484a151172cc5eb586d7))
* **kinds:** declare book and comic for requests without X-Fliks-Kinds ([#2545](https://github.com/fliks-app/fliks/issues/2545)) ([cebbda6](https://github.com/fliks-app/fliks/commit/cebbda67f9ed97a4704943ae0c03a423a82c4717))
* **lyrics:** reorder and disable lyrics providers from a drag list ([#2547](https://github.com/fliks-app/fliks/issues/2547)) ([aa78820](https://github.com/fliks-app/fliks/commit/aa78820a3e7e7f8b12260c729c8b01ea685d82db))
* **media:** search right away when a media is added directly ([#2698](https://github.com/fliks-app/fliks/issues/2698)) ([e98cadd](https://github.com/fliks-app/fliks/commit/e98cadd187dbaa3db4ff2f4198b4c77520e5ea8b))
* **music-player:** open the player out of one shared now-playing bar ([#2732](https://github.com/fliks-app/fliks/issues/2732)) ([7ef4c94](https://github.com/fliks-app/fliks/commit/7ef4c94fcbaf01c6cd58a378c961c076fc2644f8))
* **music-player:** redesign the player, drop star ratings and manual lyrics resync ([#2552](https://github.com/fliks-app/fliks/issues/2552)) ([02675db](https://github.com/fliks-app/fliks/commit/02675dbb2bae4f6862c416d99810b42132798f83))
* **music:** acquire albums with a metadata profile, naming scopes and a Lidarr import ([#2496](https://github.com/fliks-app/fliks/issues/2496)) ([ed4a612](https://github.com/fliks-app/fliks/commit/ed4a612ad100a525a918b65ffb6c2eacad260b51))
* **music:** add the album kind, music schema and provider record contract ([#2487](https://github.com/fliks-app/fliks/issues/2487)) ([7ba03e7](https://github.com/fliks-app/fliks/commit/7ba03e7e6048f778c16765459c4f0861a905638e))
* **music:** album add preview with tracklist and a popular list on the artist page ([#2672](https://github.com/fliks-app/fliks/issues/2672)) ([1b23d2a](https://github.com/fliks-app/fliks/commit/1b23d2a13c48bebf234fcc928a56a19243f2d91a))
* **music:** album and artist pages, music views, player music mode and the read wire ([#2492](https://github.com/fliks-app/fliks/issues/2492)) ([207c778](https://github.com/fliks-app/fliks/commit/207c77824a4f5e8a6127b141afeded5b62c9331b))
* **music:** ingest, identify and apply albums, with per-host limits for provider plugins ([#2488](https://github.com/fliks-app/fliks/issues/2488)) ([55535ea](https://github.com/fliks-app/fliks/commit/55535eacc06248b348cc778a9093f020c1f37d0f))
* **music:** keep tracks, albums, playlists and artists on the device ([#2575](https://github.com/fliks-app/fliks/issues/2575)) ([c667c84](https://github.com/fliks-app/fliks/commit/c667c84d2ab2c3d27febbda1d46cbb170531b98e))
* **music:** lyrics with sync, editing, providers and a lyrics-provider export ([#2501](https://github.com/fliks-app/fliks/issues/2501)) ([00d0244](https://github.com/fliks-app/fliks/commit/00d0244cb409edae2622467f45efbfc9c7c1dffd))
* **music:** offer the Files menu on each album track ([#2681](https://github.com/fliks-app/fliks/issues/2681)) ([67f4bca](https://github.com/fliks-app/fliks/commit/67f4bca61d3526bcffdbffaa8bff2acf1036d735))
* **music:** one album per MusicBrainz release ([#2699](https://github.com/fliks-app/fliks/issues/2699)) ([b936c41](https://github.com/fliks-app/fliks/commit/b936c41cfa003d684b0112b633c1dab6d71cf50c))
* **music:** play music and audiobooks natively on Android and iOS ([#2499](https://github.com/fliks-app/fliks/issues/2499)) ([0a6ba05](https://github.com/fliks-app/fliks/commit/0a6ba0532c08e53c8abdfbc3284cd7300ef16754))
* **music:** play transcoded tracks on the native players ([#2537](https://github.com/fliks-app/fliks/issues/2537)) ([9360583](https://github.com/fliks-app/fliks/commit/936058304887ca8e866b6077c753debf5db89cb1))
* **music:** request tracks of an album and place them on the edition that holds them ([#2693](https://github.com/fliks-app/fliks/issues/2693)) ([b7ee62c](https://github.com/fliks-app/fliks/commit/b7ee62cf83b903c8bc8597eb5ca44467fe2b578d))
* **music:** show the week's trends in the music search tab ([#2678](https://github.com/fliks-app/fliks/issues/2678)) ([294ead5](https://github.com/fliks-app/fliks/commit/294ead5164fc648e9f63db1842dac00fea64ccbd))
* **music:** smart playlists, m3u and tracks in watch parties ([#2498](https://github.com/fliks-app/fliks/issues/2498)) ([f27a53e](https://github.com/fliks-app/fliks/commit/f27a53e369d26a874951d89bea8b15256623c495))
* **music:** spotify-style mini player, album playback controls and track download states ([#2581](https://github.com/fliks-app/fliks/issues/2581)) ([b759771](https://github.com/fliks-app/fliks/commit/b759771be97d7e04fece9d75e0c0bc6d92f963ad))
* **music:** spotify-style search, album page and karaoke entry ([#2713](https://github.com/fliks-app/fliks/issues/2713)) ([3696e38](https://github.com/fliks-app/fliks/commit/3696e382f494fbfc10769fc5b624e4533a3955e4))
* **optimize:** add the tracking page, item actions, global settings and playable track choice ([#2472](https://github.com/fliks-app/fliks/issues/2472)) ([39aa287](https://github.com/fliks-app/fliks/commit/39aa287d1b7929f24897488c94e884881c6e3739))
* **optimizer:** add optimize profiles, difference computation and preview ([#2466](https://github.com/fliks-app/fliks/issues/2466)) ([886fce6](https://github.com/fliks-app/fliks/commit/886fce6335b2c8c18a69bb32faaca76282661967))
* **optimizer:** add the job queue, worker routes and queueing api ([#2465](https://github.com/fliks-app/fliks/issues/2465)) ([79c42d9](https://github.com/fliks-app/fliks/commit/79c42d9d96446f7365dbe31a50ed3a970ce99fe9))
* **optimizer:** add the jobs, profiles and client codecs schema ([#2463](https://github.com/fliks-app/fliks/issues/2463)) ([29246df](https://github.com/fliks-app/fliks/commit/29246df963fd48e4617095a387e37463339973b1))
* **optimizer:** add the optimization profiles list, editor and library tab ([#2469](https://github.com/fliks-app/fliks/issues/2469)) ([e24f4c4](https://github.com/fliks-app/fliks/commit/e24f4c4a04e500c43438a0a24eac19802eeab648))
* **optimizer:** add the per-file preview route ([#2468](https://github.com/fliks-app/fliks/issues/2468)) ([96e7ef5](https://github.com/fliks-app/fliks/commit/96e7ef5931af921d356375cadb74d41500e599a6))
* **optimizer:** commit staged outputs, recover, restore and purge the trash ([#2467](https://github.com/fliks-app/fliks/issues/2467)) ([7c336e3](https://github.com/fliks-app/fliks/commit/7c336e3f5d5f38b2d093d31d1414328a273d93d0))
* **optimizer:** queue new files by profile age and schedule source verification ([#2473](https://github.com/fliks-app/fliks/issues/2473)) ([81d2d45](https://github.com/fliks-app/fliks/commit/81d2d452cb256a1e7e4c46d57d7f08420411c48b))
* **optimizer:** serve remote workers with tokens, read grants and resumable output upload ([#2477](https://github.com/fliks-app/fliks/issues/2477)) ([67c3f78](https://github.com/fliks-app/fliks/commit/67c3f7891b0221b9761f15abc1e4a91f2307442c))
* **optimizer:** wire queueing to engine plans and add the queue control api ([#2470](https://github.com/fliks-app/fliks/issues/2470)) ([68756b6](https://github.com/fliks-app/fliks/commit/68756b6bca1dcdf357fc1588d5613ae4e72aff72))
* **optimize:** several GPUs per engine, per-device reserve and device names ([#2480](https://github.com/fliks-app/fliks/issues/2480)) ([1df604e](https://github.com/fliks-app/fliks/commit/1df604e19e079b9ef583b5778be9a6f9ba113308))
* **party:** make the programme the one queue, singers included ([#2729](https://github.com/fliks-app/fliks/issues/2729)) ([1557eff](https://github.com/fliks-app/fliks/commit/1557effa3d1fa9e6877f03c581cbb20e4157b323))
* **party:** start a party from the video and music players ([#2724](https://github.com/fliks-app/fliks/issues/2724)) ([1dd4635](https://github.com/fliks-app/fliks/commit/1dd4635c58ceded92afa4b0b26cc18b23175c9aa))
* **playback:** add releaseDate to the continue-watching row ([#2573](https://github.com/fliks-app/fliks/issues/2573)) ([0ac12b7](https://github.com/fliks-app/fliks/commit/0ac12b775c04a5089259e8e836c7cf97bba8503a))
* **player:** offer play here in the remote view and drop the transfer button ([#2662](https://github.com/fliks-app/fliks/issues/2662)) ([09a3280](https://github.com/fliks-app/fliks/commit/09a32806b0bc1f0f2ae383e4511ffc2e28fe8528))
* **playlist:** reuse the shared hero on the playlist page ([#2608](https://github.com/fliks-app/fliks/issues/2608)) ([59d6233](https://github.com/fliks-app/fliks/commit/59d6233626a51e1a1cd5e42f41d23a2d1c8f9d56))
* **plugins:** acquisition providers with sources, order and request arbitration ([#2548](https://github.com/fliks-app/fliks/issues/2548)) ([66f2841](https://github.com/fliks-app/fliks/commit/66f2841974ac449e68dcff6fcd4083465f9c23ba))
* **plugins:** add acquisition-in-flight host import ([#2551](https://github.com/fliks-app/fliks/issues/2551)) ([7b9c618](https://github.com/fliks-app/fliks/commit/7b9c61890cfdecbdfdbe88eb109326214c4a67f7))
* **plugins:** bundle musicbrainz 0.3.0 ([#2502](https://github.com/fliks-app/fliks/issues/2502)) ([7ea4dd5](https://github.com/fliks-app/fliks/commit/7ea4dd5e488c380a187da6d2a9ff162d18d75258))
* **plugins:** core-driven acquisition sweep across providers ([#2553](https://github.com/fliks-app/fliks/issues/2553)) ([ef2bbab](https://github.com/fliks-app/fliks/commit/ef2bbabe548ec1c08fb4779b40752fd168aeb74b))
* **plugins:** core-owned acquisition queue and history ([#2556](https://github.com/fliks-app/fliks/issues/2556)) ([51cd6b3](https://github.com/fliks-app/fliks/commit/51cd6b30f4e92f862cebc8bf2d42291c26516db8))
* **plugins:** hardcode the project default API keys ([#2489](https://github.com/fliks-app/fliks/issues/2489)) ([5058a37](https://github.com/fliks-app/fliks/commit/5058a3727e94ad685f0417236b9b14be0e04284f))
* **plugins:** let an unsigned archive replace a signed plugin when unsigned installs are allowed ([#2707](https://github.com/fliks-app/fliks/issues/2707)) ([f4f2743](https://github.com/fliks-app/fliks/commit/f4f27435af895670f25057b9b8156cc8b36ca6dd))
* **plugins:** plugin rows by category and a full detail page ([#2549](https://github.com/fliks-app/fliks/issues/2549)) ([cf9ac65](https://github.com/fliks-app/fliks/commit/cf9ac6549d089224988c114bf45e8f6471a5e48b))
* **remote-picker:** a take-back button under the playing device instead of a volume slider ([#2768](https://github.com/fliks-app/fliks/issues/2768)) ([cfc5156](https://github.com/fliks-app/fliks/commit/cfc51562812b51e7f4130a79dd4d456f6bfe6e6e))
* **remote:** gate controls and transfers on the target's declared actions ([#2613](https://github.com/fliks-app/fliks/issues/2613)) ([ae0315c](https://github.com/fliks-app/fliks/commit/ae0315c914a7a7398c58668871b8b6df78ec0287))
* **remote:** keep the video player open as the view of the new owner on takeover ([#2656](https://github.com/fliks-app/fliks/issues/2656)) ([2523d69](https://github.com/fliks-app/fliks/commit/2523d6914b7ac8a566621eff2a2e63368603ed7c))
* **remote:** make an open video view follow the item its owner plays ([#2658](https://github.com/fliks-app/fliks/issues/2658)) ([df8fb48](https://github.com/fliks-app/fliks/commit/df8fb4816b612e399eefffee0a3cdc5a2d68cfc0))
* **remote:** open the video player on the observed session from the bar ([#2652](https://github.com/fliks-app/fliks/issues/2652)) ([98f88cc](https://github.com/fliks-app/fliks/commit/98f88cc457e00437dbd999feae93d89f8eedb906))
* **remote:** send plays to the device that owns the account session ([#2765](https://github.com/fliks-app/fliks/issues/2765)) ([e07c774](https://github.com/fliks-app/fliks/commit/e07c774ac9247823477e9d864589964b87ff26fe))
* **requests:** exclude genres from auto-approval rules ([#2715](https://github.com/fliks-app/fliks/issues/2715)) ([e80891d](https://github.com/fliks-app/fliks/commit/e80891d505e5e38b637ba5101fe49532728111b7)), closes [#2694](https://github.com/fliks-app/fliks/issues/2694)
* **search:** cache and cut provider searches, search artists and recordings, mark hit state ([#2536](https://github.com/fliks-app/fliks/issues/2536)) ([12136b0](https://github.com/fliks-app/fliks/commit/12136b0efd0bb34dc920182eac493993d57c37b8))
* **search:** one type selector with members and a movies/series split ([#2667](https://github.com/fliks-app/fliks/issues/2667)) ([c30db39](https://github.com/fliks-app/fliks/commit/c30db3971c3c2cfdaddcdce24c0226d5d1767607))
* **search:** two zones with music like video, one add dialog, no greyed absent items ([#2539](https://github.com/fliks-app/fliks/issues/2539)) ([56376f8](https://github.com/fliks-app/fliks/commit/56376f8ea22b7b44f920b75f08471c014170443b))
* **session:** account session foundation, claim and epoch on the server ([#2554](https://github.com/fliks-app/fliks/issues/2554)) ([b400dd1](https://github.com/fliks-app/fliks/commit/b400dd12bbaca70708022269e279f0569a6afc1f))
* **session:** control and take over audio playback across devices ([#2558](https://github.com/fliks-app/fliks/issues/2558)) ([b370f89](https://github.com/fliks-app/fliks/commit/b370f8979a9871471714c5d6316fcf618013ca29))
* **session:** follow and take over the account playback from any device ([#2557](https://github.com/fliks-app/fliks/issues/2557)) ([07604f8](https://github.com/fliks-app/fliks/commit/07604f8d37d9e9b0c7809dae7dfdb8e669105ccd))
* **session:** one surface per account on the client ([#2596](https://github.com/fliks-app/fliks/issues/2596)) ([4a7453c](https://github.com/fliks-app/fliks/commit/4a7453c959cb9d8ac4c16392255e3331e9240f04))
* **session:** resume books and comics on another device ([#2568](https://github.com/fliks-app/fliks/issues/2568)) ([a043930](https://github.com/fliks-app/fliks/commit/a0439307dbc7a2087a2193fab879b90c92240a50))
* **session:** show the Cast receiver as the session owner, start the session on a picked Cast device ([#2771](https://github.com/fliks-app/fliks/issues/2771)) ([01482ac](https://github.com/fliks-app/fliks/commit/01482acec27ad2b809779c50564fa847b06cc08a))
* **session:** show the playing device as a chip with a device card and volume ([#2589](https://github.com/fliks-app/fliks/issues/2589)) ([095be25](https://github.com/fliks-app/fliks/commit/095be25a9f10917c9ac25e8265796f87d026f1ac))
* **session:** stop the old device silently when a playback is handed over on purpose ([#2590](https://github.com/fliks-app/fliks/issues/2590)) ([61d5d49](https://github.com/fliks-app/fliks/commit/61d5d4900372521adc36fee6db2d57c826801ccb))
* **session:** transfer the account session and resume it from a cold start ([#2564](https://github.com/fliks-app/fliks/issues/2564)) ([b123095](https://github.com/fliks-app/fliks/commit/b1230954c2ecf81d332b4462d87ddbafda6fc1b3))
* **subsonic:** serve lyrics and smart playlists, add the lyrics settings page ([#2511](https://github.com/fliks-app/fliks/issues/2511)) ([36aec8a](https://github.com/fliks-app/fliks/commit/36aec8ad95676b2058e668ed1b8207a3ce4c8535))
* **subsonic:** serve the OpenSubsonic API on subsonic app passwords ([#2494](https://github.com/fliks-app/fliks/issues/2494)) ([d163f7d](https://github.com/fliks-app/fliks/commit/d163f7dd8def88f65aa7c954b9aef0a5b4047f5e))
* **tv:** dock the now-playing bar in the navbar ([#2745](https://github.com/fliks-app/fliks/issues/2745)) ([0dd4172](https://github.com/fliks-app/fliks/commit/0dd4172e25e3aa3cc9ea59678c5ef9e72108aa50))
* **tv:** follow another device's playback from the TV ([#2747](https://github.com/fliks-app/fliks/issues/2747)) ([ae89da9](https://github.com/fliks-app/fliks/commit/ae89da9f34e53ea9b2fe1cfad01e86544062e1bc))
* **whats-new:** keep seen notes per account and add an opt-out ([#2773](https://github.com/fliks-app/fliks/issues/2773)) ([c1d2a26](https://github.com/fliks-app/fliks/commit/c1d2a26a303be2a424dfeb20dbf721480fe82d4a))


### Bug Fixes

* **acquisition:** fix the core review findings of the provider batches ([#2562](https://github.com/fliks-app/fliks/issues/2562)) ([40eab57](https://github.com/fliks-app/fliks/commit/40eab5799bd327da8667d43b3b20b35b28db97c0))
* **add-dialog:** hide a profile select that offers a single choice ([#2676](https://github.com/fliks-app/fliks/issues/2676)) ([eed7c26](https://github.com/fliks-app/fliks/commit/eed7c268f63b83817a0b32f115f08e4a117a3967))
* **album:** keep the hero actions on one line ([#2753](https://github.com/fliks-app/fliks/issues/2753)) ([7ea99f9](https://github.com/fliks-app/fliks/commit/7ea99f93b3c20c17821df9d1f07436623f6e3762))
* **android:** exclude offline media and image cache from cloud backup ([#2645](https://github.com/fliks-app/fliks/issues/2645)) ([d32864a](https://github.com/fliks-app/fliks/commit/d32864a322ad94b179c4661b43f343c6be186c16))
* **android:** keep the native face until its command ack beat has gone out ([#2622](https://github.com/fliks-app/fliks/issues/2622)) ([38da3fb](https://github.com/fliks-app/fliks/commit/38da3fbd623c9d30130b24706587ce1d6b3418f2))
* **android:** open a new session when the native player returns to a track ([#2756](https://github.com/fliks-app/fliks/issues/2756)) ([cac4c37](https://github.com/fliks-app/fliks/commit/cac4c37897fd49dd43e6989860557ba016046e21))
* **android:** regenerate capacitor settings from the client folder ([#2578](https://github.com/fliks-app/fliks/issues/2578)) ([c9216ac](https://github.com/fliks-app/fliks/commit/c9216ac5dbb1c5628a3214d75a745b45d288723d))
* **android:** shorten Auto tabs, translate them and group discs and search ([#2504](https://github.com/fliks-app/fliks/issues/2504)) ([0d72b53](https://github.com/fliks-app/fliks/commit/0d72b531372b9a0d5199f980de7f208a42c63e5e))
* **android:** stop stem seek storm that chops karaoke audio ([#2718](https://github.com/fliks-app/fliks/issues/2718)) ([6a3372d](https://github.com/fliks-app/fliks/commit/6a3372d6e9122338f2e170dcced22ee55507c5a2))
* **appletv:** ack a remote load from the player it starts, name the box by its model ([#2609](https://github.com/fliks-app/fliks/issues/2609)) ([ba74f56](https://github.com/fliks-app/fliks/commit/ba74f5651eae5b661efd685fd96965f44ca3b050))
* **appletv:** clear the superseded alert on a new playback, route audio loads to the music player ([#2566](https://github.com/fliks-app/fliks/issues/2566)) ([ca6e345](https://github.com/fliks-app/fliks/commit/ca6e345fd18c084d5e464b0c7697f751b3ad8305))
* **appletv:** declare the album kind to the server ([#2515](https://github.com/fliks-app/fliks/issues/2515)) ([218b058](https://github.com/fliks-app/fliks/commit/218b058f96fcf8f3d201972a008be38b5900eeb3))
* **appletv:** keep the queue rows inside their sheet and room between album tiles ([#2523](https://github.com/fliks-app/fliks/issues/2523)) ([323bd46](https://github.com/fliks-app/fliks/commit/323bd46404bbeafcba5efaf89acaff98e6be8ca2))
* **appletv:** read albums as one release and make the Apple TV a music remote target ([#2758](https://github.com/fliks-app/fliks/issues/2758)) ([4624af9](https://github.com/fliks-app/fliks/commit/4624af9fb0bb01266ae0c04f1bdb9f6c3203ddcc))
* **appletv:** stop the music when another device takes the session ([#2762](https://github.com/fliks-app/fliks/issues/2762)) ([01092a8](https://github.com/fliks-app/fliks/commit/01092a84afd9a0886fbb6440777bc2f42e3a57fb))
* **audio-player:** hide the volume control on touch devices ([#2663](https://github.com/fliks-app/fliks/issues/2663)) ([5b294ae](https://github.com/fliks-app/fliks/commit/5b294aece035894fe37cbabb79fa402f5a8fe038))
* **audio-player:** keep the adopted native session when the previous one is lost ([#2635](https://github.com/fliks-app/fliks/issues/2635)) ([e19b127](https://github.com/fliks-app/fliks/commit/e19b1270ad14b4010c23af43831efead77cd7ac5))
* **audio-player:** stop the mini player flashing back before it leaves ([#2591](https://github.com/fliks-app/fliks/issues/2591)) ([a650d58](https://github.com/fliks-app/fliks/commit/a650d58b90f4813d289ad50cf1c84852941d1c54))
* **audio:** play downloaded tracks with the native players ([#2733](https://github.com/fliks-app/fliks/issues/2733)) ([76400dd](https://github.com/fliks-app/fliks/commit/76400dd7adeb90966b74f8a560f66fef4ac289a9))
* **auth:** stop toasting a failed token refresh ([#2750](https://github.com/fliks-app/fliks/issues/2750)) ([26b33e2](https://github.com/fliks-app/fliks/commit/26b33e2048f49e5953b991f7a1304f7f5a119fb8))
* **auto:** log why a car browse request fails ([#2781](https://github.com/fliks-app/fliks/issues/2781)) ([0207920](https://github.com/fliks-app/fliks/commit/02079204c40937c6b84f4f870811f2bdfc82f3b7))
* **auto:** read an album as its one release in Android Auto and CarPlay ([#2777](https://github.com/fliks-app/fliks/issues/2777)) ([9279785](https://github.com/fliks-app/fliks/commit/927978599b38f50e89580e70fcae765468d821cf))
* **bottom-sheet:** share the page scroll lock across nested sheets ([#2660](https://github.com/fliks-app/fliks/issues/2660)) ([2ecf3df](https://github.com/fliks-app/fliks/commit/2ecf3df3d1d645bb3a8cf99e4e5e00da289fef85))
* **car:** publish the Android Auto queue, localize CarPlay, show now playing progress ([#2779](https://github.com/fliks-app/fliks/issues/2779)) ([0384dc9](https://github.com/fliks-app/fliks/commit/0384dc96872edfe095fa93a961925f22c3d2892a))
* **cast-overlay:** drop play here and transfer buttons from the audio strip ([#2619](https://github.com/fliks-app/fliks/issues/2619)) ([5cb7544](https://github.com/fliks-app/fliks/commit/5cb7544a8d9497e896ef5883e307242bca211a39))
* **cast:** hold the start time while a LOAD replaces the media ([#2741](https://github.com/fliks-app/fliks/issues/2741)) ([de28fc3](https://github.com/fliks-app/fliks/commit/de28fc3e6b2781dfb8a890f622ccdcbe6669d547))
* **cast:** keep a paused account session paused when it resumes on a receiver ([#2780](https://github.com/fliks-app/fliks/issues/2780)) ([9467072](https://github.com/fliks-app/fliks/commit/94670720cd7bc3ee7515e12640a05a9d4dcca3bc))
* **cast:** leave the Cast device when another device takes the session ([#2778](https://github.com/fliks-app/fliks/issues/2778)) ([4e7a37d](https://github.com/fliks-app/fliks/commit/4e7a37d52ac569d3dfbebaf2d8071bda6429b4f8))
* **cast:** stop the receiver when another device takes the account session ([#2776](https://github.com/fliks-app/fliks/issues/2776)) ([81d6629](https://github.com/fliks-app/fliks/commit/81d66299fe7e292b9d2c558fdbd6a5dcf0ec803a))
* **ci:** build libarchive with GCC 14+ on the ubuntu-26.04 runners ([#2683](https://github.com/fliks-app/fliks/issues/2683)) ([64f8b8b](https://github.com/fliks-app/fliks/commit/64f8b8bf1f0e56944384794617e8be17767afccf))
* **client:** align continue-anywhere resume, refusals, version gates, session resets ([#2636](https://github.com/fliks-app/fliks/issues/2636)) ([c59d5db](https://github.com/fliks-app/fliks/commit/c59d5db0f7f1410bfb6d12348fab3346325c7804))
* **client:** detect video formats on every platform, one profile per device ([#2541](https://github.com/fliks-app/fliks/issues/2541)) ([12620eb](https://github.com/fliks-app/fliks/commit/12620eb9fdea04b016c81951109d24f954ea55f7))
* **client:** device names, remote bar room, kept selection, idle chip opens the picker ([#2600](https://github.com/fliks-app/fliks/issues/2600)) ([41ac88d](https://github.com/fliks-app/fliks/commit/41ac88dce3e40599dc044c5eb497acc6fa6c6d13))
* **client:** direct play audio in the browser, bump engine to 1.21.2 ([#2538](https://github.com/fliks-app/fliks/issues/2538)) ([23eff7b](https://github.com/fliks-app/fliks/commit/23eff7b92e207dc3e172d599440e46c5db06ba6e))
* **client:** gate reads of routes an older server lacks on its version ([#2621](https://github.com/fliks-app/fliks/issues/2621)) ([d19f0b7](https://github.com/fliks-app/fliks/commit/d19f0b7b20bc59d8d70d18d72842deb9f78e8943))
* **client:** keep a restored selection, claim a paused resume when the track is skipped ([#2606](https://github.com/fliks-app/fliks/issues/2606)) ([4895a59](https://github.com/fliks-app/fliks/commit/4895a59e0a54f3ee6472be9383070cace38e2084))
* **client:** keep albums off watched toggles, per-kind placeholder, quiet closed toasts ([#2508](https://github.com/fliks-app/fliks/issues/2508)) ([044ed27](https://github.com/fliks-app/fliks/commit/044ed27b2a1e1f1d23ce3fc7bf239d7a5a770e1b))
* **client:** keep the ios remote loop off another app's audio, hold skips against stale reports ([#2607](https://github.com/fliks-app/fliks/issues/2607)) ([7743130](https://github.com/fliks-app/fliks/commit/77431302de7e0047f335fd24f240b6100df0c06d))
* **client:** make the ios remote lock screen release real, resume on shouldResume, restore volume ([#2605](https://github.com/fliks-app/fliks/issues/2605)) ([24f25fd](https://github.com/fliks-app/fliks/commit/24f25fddb41079c09f4d68889478bd73f69147f9))
* **client:** match the native face by device, hold tab nonces without Web Locks ([#2611](https://github.com/fliks-app/fliks/issues/2611)) ([e1a6f34](https://github.com/fliks-app/fliks/commit/e1a6f34b7862b5e92b7e690daf4a396b1eb8a9e3))
* **client:** name a mobile app device by its model alone ([#2757](https://github.com/fliks-app/fliks/issues/2757)) ([5424d81](https://github.com/fliks-app/fliks/commit/5424d817d094db31271035606a0c8b47f4535de3))
* **client:** release the volume keys during an interruption, keep the lock screen between episodes ([#2610](https://github.com/fliks-app/fliks/issues/2610)) ([d5d798f](https://github.com/fliks-app/fliks/commit/d5d798fa06887be4925ed896a35b92ba3582841b))
* **client:** repair session routing, cast takeover and output-bar state ([#2790](https://github.com/fliks-app/fliks/issues/2790)) ([a4c8cc9](https://github.com/fliks-app/fliks/commit/a4c8cc9e025d1edaa63a2f7ed3a3c6c8850a5d49))
* **client:** reset lyrics scroll on track change and re-anchor clocks on resume ([#2686](https://github.com/fliks-app/fliks/issues/2686)) ([3979048](https://github.com/fliks-app/fliks/commit/3979048ed860dbf24a103ab7905b323db5048ec9))
* **client:** selection rule across parked gaps, remote bar at 375 px, review follow-ups ([#2603](https://github.com/fliks-app/fliks/issues/2603)) ([8e749a6](https://github.com/fliks-app/fliks/commit/8e749a6bfb64c540357b12e13774690053641e80))
* **client:** stop probing unknown audio MIMEs and stop the session after Shaka teardown ([#2740](https://github.com/fliks-app/fliks/issues/2740)) ([5770f92](https://github.com/fliks-app/fliks/commit/5770f921eb057e1feecf7cd53639102c4c082534))
* **client:** v7 review findings on karaoke, add dialog, version gates and i18n ([#2782](https://github.com/fliks-app/fliks/issues/2782)) ([f75b477](https://github.com/fliks-app/fliks/commit/f75b4778f7438edd73299698880fc12fe312df58))
* **desktop:** show an honest update progress and announce the restart ([#2772](https://github.com/fliks-app/fliks/issues/2772)) ([9e7de8a](https://github.com/fliks-app/fliks/commit/9e7de8a4b1cff0e4b2ae50aff50e862be1286ad2))
* **dev:** build the dev engine with the karaoke feature ([#2679](https://github.com/fliks-app/fliks/issues/2679)) ([1b751ff](https://github.com/fliks-app/fliks/commit/1b751ff78005b45e125937a1f30adc5e3d0b0f97))
* **dev:** keep the login tokens out of the dev-plugin output ([#2710](https://github.com/fliks-app/fliks/issues/2710)) ([d10adaf](https://github.com/fliks-app/fliks/commit/d10adaf3c421186e8da5d2466d7108aff254b8e1))
* **i18n:** rename the French watch party label to Regarder à plusieurs ([#2723](https://github.com/fliks-app/fliks/issues/2723)) ([96c662c](https://github.com/fliks-app/fliks/commit/96c662cf186db1e6d6b530c393db1c4d26457170))
* **i18n:** restore the book series and no_results keys ([#2655](https://github.com/fliks-app/fliks/issues/2655)) ([d69b790](https://github.com/fliks-app/fliks/commit/d69b790f39d5f0dcf28301693e590c32c733f554))
* **ingest:** relink series by folder and lift the JSON cap on relink routes ([#2486](https://github.com/fliks-app/fliks/issues/2486)) ([edc9a60](https://github.com/fliks-app/fliks/commit/edc9a60723fa4843698a503b772270d22771f73a))
* **ios:** accept the 201 of playback-info in native audio ([#2503](https://github.com/fliks-app/fliks/issues/2503)) ([81864c5](https://github.com/fliks-app/fliks/commit/81864c52882758984df81eebce546cdcb7085f83))
* **ios:** capture the karaoke mic natively so the music is not interrupted ([#2721](https://github.com/fliks-app/fliks/issues/2721)) ([ef4cd07](https://github.com/fliks-app/fliks/commit/ef4cd07c000debe6c90967f3a71d2d11bbc9b0c1))
* **ios:** drop the carplay search template that crashes the app ([#2563](https://github.com/fliks-app/fliks/issues/2563)) ([0844209](https://github.com/fliks-app/fliks/commit/0844209c018383753548323e2d4e5e334c8d567e))
* **ios:** keep the remote lock screen alive and correct across stop, calls and volume keys ([#2602](https://github.com/fliks-app/fliks/issues/2602)) ([a2f5878](https://github.com/fliks-app/fliks/commit/a2f58784ec8d4653d88039a999aa3b3ceb33a846))
* **ios:** run the iPad WebView in mobile content mode ([#2520](https://github.com/fliks-app/fliks/issues/2520)) ([8da00c6](https://github.com/fliks-app/fliks/commit/8da00c62b670a45977b16c3aecdfd128b8565478))
* **karaoke:** cancel speaker echo from the Android microphone ([#2720](https://github.com/fliks-app/fliks/issues/2720)) ([7a7f069](https://github.com/fliks-app/fliks/commit/7a7f06987f26c88b95d9badd9dccd35ecc91f064))
* **karaoke:** end a held word with its note ([#2689](https://github.com/fliks-app/fliks/issues/2689)) ([5945301](https://github.com/fliks-app/fliks/commit/5945301a7f58575fd790d55a6edb6b1569084bae))
* **karaoke:** fix the final review findings of karaoke and the native players ([#2543](https://github.com/fliks-app/fliks/issues/2543)) ([7d5a928](https://github.com/fliks-app/fliks/commit/7d5a9289e6d944a3931d65597337748c887812a9))
* **karaoke:** float scores at the top right on short screens ([#2719](https://github.com/fliks-app/fliks/issues/2719)) ([8c2a513](https://github.com/fliks-app/fliks/commit/8c2a5139e80759b1d6475dea033fbd7dbcdf2390))
* **karaoke:** keep the mic on when the track changes ([#2722](https://github.com/fliks-app/fliks/issues/2722)) ([fab6f4c](https://github.com/fliks-app/fliks/commit/fab6f4c562507a132cef97fb2bc003be00ac0954))
* **karaoke:** keep the stem mix in sync between remote devices ([#2726](https://github.com/fliks-app/fliks/issues/2726)) ([5f7acfa](https://github.com/fliks-app/fliks/commit/5f7acfa32d80a65cafd98b28b009e7bc8b9757e3))
* **karaoke:** line-synced sources follow the audio, key scoring and short-screen layout ([#2685](https://github.com/fliks-app/fliks/issues/2685)) ([32a4c73](https://github.com/fliks-app/fliks/commit/32a4c73b10077f7b82308d9bd4865d13c8b8e9f3))
* **karaoke:** list only detected GPU providers and skip clear licence acceptance ([#2546](https://github.com/fliks-app/fliks/issues/2546)) ([ab5aba3](https://github.com/fliks-app/fliks/commit/ab5aba358a3fc373bf0fa3508d2f59fd1468c80e))
* **karaoke:** review of the karaoke core ([#2514](https://github.com/fliks-app/fliks/issues/2514)) ([d7af2f7](https://github.com/fliks-app/fliks/commit/d7af2f7bc9246f3596f3b186a4fd9463a62f4212))
* **karaoke:** reword the preparation hint ([#2704](https://github.com/fliks-app/fliks/issues/2704)) ([6d443aa](https://github.com/fliks-app/fliks/commit/6d443aae09cfeb78113476fe74493b7c3162cf61))
* **karaoke:** show an indeterminate bar until the engine reports a progress ([#2696](https://github.com/fliks-app/fliks/issues/2696)) ([59f70ad](https://github.com/fliks-app/fliks/commit/59f70ad64b20ccbd2c447a82544ce7839a651f3a))
* **lyrics:** fix the F5 review findings on limits, providers and sidecars ([#2507](https://github.com/fliks-app/fliks/issues/2507)) ([51e1ca5](https://github.com/fliks-app/fliks/commit/51e1ca5ddd2fc8eb8761a248b9e89b12f36978e8))
* **music-player:** hide the cover while lyrics are shown on phones ([#2532](https://github.com/fliks-app/fliks/issues/2532)) ([038f6eb](https://github.com/fliks-app/fliks/commit/038f6eb65ed9b784c19533b44ef22df51aa40af7))
* **music-player:** let the desktop queue take the full height ([#2725](https://github.com/fliks-app/fliks/issues/2725)) ([d9e01bd](https://github.com/fliks-app/fliks/commit/d9e01bdab5b9056594213bb4ec2dc98c582599f9))
* **music:** add to the queue of a selected device instead of replacing it ([#2796](https://github.com/fliks-app/fliks/issues/2796)) ([e4bacd3](https://github.com/fliks-app/fliks/commit/e4bacd3552c5a894a2ac5c1c44475d15c069c90e))
* **music:** fix the F2 review findings on absorb, identify, gates and matching ([#2493](https://github.com/fliks-app/fliks/issues/2493)) ([45828e1](https://github.com/fliks-app/fliks/commit/45828e11d2ccd3efe5a512a8e90bdbf9fc60a043))
* **music:** fix the F3 review findings on acquisition, playlists and tags ([#2509](https://github.com/fliks-app/fliks/issues/2509)) ([6c03155](https://github.com/fliks-app/fliks/commit/6c03155709453ca6304177264a0a7c4748c2a302))
* **music:** fix the F8 review findings on native playback sessions and tokens ([#2500](https://github.com/fliks-app/fliks/issues/2500)) ([fc8f35b](https://github.com/fliks-app/fliks/commit/fc8f35bac83c473e94a0faa1fb2e17d6b822dc37))
* **music:** flip a provider track once it is added ([#2697](https://github.com/fliks-app/fliks/issues/2697)) ([4328eca](https://github.com/fliks-app/fliks/commit/4328eca294ebc8da4c6e565b0463d46b89c8900e))
* **music:** identify albums from the few tracks the files hold ([#2531](https://github.com/fliks-app/fliks/issues/2531)) ([76e2641](https://github.com/fliks-app/fliks/commit/76e26416042d2e00df2a4bd89dca148b7a817051))
* **music:** offer add or request on track rows, like movies and series ([#2677](https://github.com/fliks-app/fliks/issues/2677)) ([ef9bd7d](https://github.com/fliks-app/fliks/commit/ef9bd7de388de31e39d6458b69935be7c44dbac0))
* **music:** play an album from its card and center it in mixed rows ([#2769](https://github.com/fliks-app/fliks/issues/2769)) ([37a28f0](https://github.com/fliks-app/fliks/commit/37a28f0ea33cc6da3e0011438b6ac1d513276105))
* **music:** resolve an id-less artist credit to the identified artist of that name ([#2761](https://github.com/fliks-app/fliks/issues/2761)) ([5857812](https://github.com/fliks-app/fliks/commit/585781241e2861e2201912abd1b136fb85611de0))
* **music:** reuse the shared hero, person and card parts on the music pages ([#2505](https://github.com/fliks-app/fliks/issues/2505)) ([ccdb434](https://github.com/fliks-app/fliks/commit/ccdb434bf0ef440ce8024a61f204891c84d522e3))
* **music:** review findings of the v7 music backend ([#2787](https://github.com/fliks-app/fliks/issues/2787)) ([153adc5](https://github.com/fliks-app/fliks/commit/153adc5de253bee4e9193a0154995463f7f09eb1))
* **music:** size album cards like the other media cards ([#2533](https://github.com/fliks-app/fliks/issues/2533)) ([81e33ed](https://github.com/fliks-app/fliks/commit/81e33ed8ec712a52cdea8e5b5cbbfb0477f2d1fd))
* **native:** exclude device id from android backups, keep ios lock screen across episodes ([#2639](https://github.com/fliks-app/fliks/issues/2639)) ([075561b](https://github.com/fliks-app/fliks/commit/075561b59c706e4a6a38e1f4eceb901ce7f2c78a))
* **native:** harden token refresh, queue handoff and tvOS/iOS audio state ([#2786](https://github.com/fliks-app/fliks/issues/2786)) ([3eea583](https://github.com/fliks-app/fliks/commit/3eea58386787c4395e635baaaac08bf35bde9ea2))
* **optimize:** lease codec-less jobs to the cpu device, bump engine to 1.15.4 ([#2484](https://github.com/fliks-app/fliks/issues/2484)) ([9d30541](https://github.com/fliks-app/fliks/commit/9d305416afffb46e7c8fa04cd201afe4c4e47ad2))
* **optimize:** live workers only, an Optimization menu section and text fixes ([#2485](https://github.com/fliks-app/fliks/issues/2485)) ([1508443](https://github.com/fliks-app/fliks/commit/15084438e5ce0d16f0afa1b4d27c60e23d824a6c))
* **optimizer:** apply the R3 review of the library optimizer ([#2475](https://github.com/fliks-app/fliks/issues/2475)) ([970bc01](https://github.com/fliks-app/fliks/commit/970bc0120af1d51b5596eabcb58076450c5697ad))
* **optimizer:** harden remote workers (leases, upload, grants) and document Windows and macOS setup ([#2478](https://github.com/fliks-app/fliks/issues/2478)) ([b0d15bd](https://github.com/fliks-app/fliks/commit/b0d15bd6f3b40e01577fe787c21d018aebb9ac81))
* **optimizer:** harden the commit swap, restore journal and OCR rows ([#2471](https://github.com/fliks-app/fliks/issues/2471)) ([88f929e](https://github.com/fliks-app/fliks/commit/88f929ed142d7cf18af1e7d81c1747429dbe96bc))
* **optimizer:** harden trash, restore, token and language paths, and karaoke state ([#2784](https://github.com/fliks-app/fliks/issues/2784)) ([932953e](https://github.com/fliks-app/fliks/commit/932953e04b3a16f7bb6cf50d8de189812c0f3841))
* **optimizer:** review hard-linked new files without an age limit ([#2474](https://github.com/fliks-app/fliks/issues/2474)) ([16e8c84](https://github.com/fliks-app/fliks/commit/16e8c84d9148a514876d78ce1d76766329d24583))
* **party:** drop the voice pagehide listener when the service is destroyed ([#2674](https://github.com/fliks-app/fliks/issues/2674)) ([a328881](https://github.com/fliks-app/fliks/commit/a32888135a71cf7f058262020219936be69ecf57))
* **party:** keep the party playing when a track ends ([#2730](https://github.com/fliks-app/fliks/issues/2730)) ([e1976d2](https://github.com/fliks-app/fliks/commit/e1976d22c7084e3607e94a1147c87168e85642ed))
* **playback:** address items by id instead of the ambiguous media pair ([#2522](https://github.com/fliks-app/fliks/issues/2522)) ([61d9020](https://github.com/fliks-app/fliks/commit/61d902060c7bd097d504caa7b6ced9deadb508e0))
* **player:** drop the player's error toasts, translate ambiguous_item ([#2728](https://github.com/fliks-app/fliks/issues/2728)) ([da105a5](https://github.com/fliks-app/fliks/commit/da105a5c14fba682f468b61aad447cb00ee558aa)), closes [#2623](https://github.com/fliks-app/fliks/issues/2623)
* **player:** karaoke stage, lyrics and landscape layout on small screens ([#2717](https://github.com/fliks-app/fliks/issues/2717)) ([db66e32](https://github.com/fliks-app/fliks/commit/db66e32707b2c59fcc8863f09e17926b85ae96ab))
* **player:** keep segment timestamps instead of realigning them on the playlist ([#2646](https://github.com/fliks-app/fliks/issues/2646)) ([34a00aa](https://github.com/fliks-app/fliks/commit/34a00aad0189b3188bee31ded6bdc4083939dc45))
* **player:** report the receiver's play state in the beat while casting ([#2774](https://github.com/fliks-app/fliks/issues/2774)) ([e2f5624](https://github.com/fliks-app/fliks/commit/e2f56241ba5a7409245641fb05cf49afa79413a6))
* **playlists:** plugin sync only manages the rows it created ([#2793](https://github.com/fliks-app/fliks/issues/2793)) ([1a09e47](https://github.com/fliks-app/fliks/commit/1a09e4776c92f25fdf72871372588dd6fae139d8))
* **plugin-sdk:** report a core version the template's fliks range allows ([#2797](https://github.com/fliks-app/fliks/issues/2797)) ([220bf8b](https://github.com/fliks-app/fliks/commit/220bf8b1f6de25af0f7118c446249611cbd4e068))
* **plugins:** do not claim a scheduled call whose key is still running ([#2798](https://github.com/fliks-app/fliks/issues/2798)) ([1c96e52](https://github.com/fliks-app/fliks/commit/1c96e525c57ccc8c0cd41daa6e6432804e5cb2a7))
* **plugins:** drop a provider's metadata snapshots when its code changes ([#2702](https://github.com/fliks-app/fliks/issues/2702)) ([f291e2b](https://github.com/fliks-app/fliks/commit/f291e2b5beee63122639fd7f416c895582b54d47))
* **plugins:** harden the queue, in-flight check and subsonic throttle ([#2785](https://github.com/fliks-app/fliks/issues/2785)) ([d402920](https://github.com/fliks-app/fliks/commit/d40292096053d1a88161976311bf27c8513cabbe))
* **plugins:** keep the unsigned dev trust path out of release builds ([#2727](https://github.com/fliks-app/fliks/issues/2727)) ([90318af](https://github.com/fliks-app/fliks/commit/90318af679b3d4a5e10ba561929c81eb28afe3a8)), closes [#2669](https://github.com/fliks-app/fliks/issues/2669)
* **plugins:** let an unsigned local build replace an official provider ([#2709](https://github.com/fliks-app/fliks/issues/2709)) ([d4128b0](https://github.com/fliks-app/fliks/commit/d4128b08b3afd4b2927c3446ebdaef93e65edc1c))
* **plugins:** wait for the rate-limit slot instead of failing music searches ([#2668](https://github.com/fliks-app/fliks/issues/2668)) ([071bd0a](https://github.com/fliks-app/fliks/commit/071bd0a6f8c9f971fb82ddd52252e7e1bb46bd65))
* **qoe:** attribute stalls behind a dropped segment wait to the server ([#2641](https://github.com/fliks-app/fliks/issues/2641)) ([e4dbef2](https://github.com/fliks-app/fliks/commit/e4dbef293876b806c556ffe770fd087195f6f9b5))
* **qoe:** judge startup, fallbacks and unmeasured playbacks in the health verdict ([#2744](https://github.com/fliks-app/fliks/issues/2744)) ([45bfa89](https://github.com/fliks-app/fliks/commit/45bfa89d375ac1f33499020031e45e58ca1d77cb))
* **release:** show absent release columns as a dash, no language for an untagged album ([#2576](https://github.com/fliks-app/fliks/issues/2576)) ([6d5e0df](https://github.com/fliks-app/fliks/commit/6d5e0df7993af9d0bbe2e63c66967841979de384))
* **remote-picker:** drop the stop controlling control from the device menu ([#2661](https://github.com/fliks-app/fliks/issues/2661)) ([ec3f53b](https://github.com/fliks-app/fliks/commit/ec3f53bd1ca730b92af49876d78469c28dbed2f1))
* **remote:** count only a 404 as offline, settle tab nonces, free the iOS session on user starts ([#2614](https://github.com/fliks-app/fliks/issues/2614)) ([5be43d5](https://github.com/fliks-app/fliks/commit/5be43d5477c1bce334f013a880266087f7700eec))
* **remote:** decide a load from the target's actions and held item ([#2616](https://github.com/fliks-app/fliks/issues/2616)) ([29eb965](https://github.com/fliks-app/fliks/commit/29eb965f3d7d74de5ec8d96c25ce3cf4d87a5967))
* **remote:** decide a resume from the account row, restore refused sends safely ([#2617](https://github.com/fliks-app/fliks/issues/2617)) ([6bda771](https://github.com/fliks-app/fliks/commit/6bda7712d3ca9fa4dfb326afddbf6a3f834582d9))
* **remote:** drive a selected device that plays music from the music player ([#2788](https://github.com/fliks-app/fliks/issues/2788)) ([d69960c](https://github.com/fliks-app/fliks/commit/d69960c2115b50669e8802820e7d9a628f74d589))
* **remote:** end the load ping-pong, ack a pause once, route album plays to the target ([#2644](https://github.com/fliks-app/fliks/issues/2644)) ([33850f8](https://github.com/fliks-app/fliks/commit/33850f8e23dc8a0de641cda28e398d58aa945402))
* **remote:** guard mute, audio, subtitle and quality by declared actions ([#2638](https://github.com/fliks-app/fliks/issues/2638)) ([2e9c88c](https://github.com/fliks-app/fliks/commit/2e9c88c6511d9e2918504a7338ce48355b045522))
* **remote:** guard the video hand-over to a view and let it return to this device ([#2657](https://github.com/fliks-app/fliks/issues/2657)) ([70aad96](https://github.com/fliks-app/fliks/commit/70aad96a5ed2b1c93bd6b7fd864a0f33612377bd))
* **remote:** hand over the native face's commands, declare its actions, resolve both ways ([#2612](https://github.com/fliks-app/fliks/issues/2612)) ([48ebf53](https://github.com/fliks-app/fliks/commit/48ebf530c4e63ef5f2710d2c26e261dd45c0da38))
* **remote:** hide the bar on an idle output, drop the duplicate device row ([#2653](https://github.com/fliks-app/fliks/issues/2653)) ([0bcb5bd](https://github.com/fliks-app/fliks/commit/0bcb5bdd08b29dffe1fada677969ac29d9978559))
* **remote:** hold resume on the account row, beat without registering ([#2615](https://github.com/fliks-app/fliks/issues/2615)) ([b891c50](https://github.com/fliks-app/fliks/commit/b891c50a443e6516e67fd025a3a22f1c8f8231d7))
* **remote:** ingest every remote.state frame and beat once per applied command ([#2795](https://github.com/fliks-app/fliks/issues/2795)) ([b6f48fa](https://github.com/fliks-app/fliks/commit/b6f48faaec427b97123e4a78230ae9282e624b18))
* **remote:** keep a released native face's commands until the web stream reconnects ([#2620](https://github.com/fliks-app/fliks/issues/2620)) ([9fa0ef6](https://github.com/fliks-app/fliks/commit/9fa0ef69ecfc54e1a993402ead4b8eeeeab7b214))
* **remote:** keep the full player across a takeover, tidy the device sheet ([#2650](https://github.com/fliks-app/fliks/issues/2650)) ([0b10814](https://github.com/fliks-app/fliks/commit/0b108143fd3e8c1b50cf2a3bc41b3309971b1d4b))
* **remote:** keep the video view open on takeover and drop the confirmation ([#2659](https://github.com/fliks-app/fliks/issues/2659)) ([d2e934b](https://github.com/fliks-app/fliks/commit/d2e934b00b83bdab68a0aad409d409130edcd04c))
* **remote:** park released commands by their own expiry and scope resume to the device row ([#2637](https://github.com/fliks-app/fliks/issues/2637)) ([3bfd011](https://github.com/fliks-app/fliks/commit/3bfd0114f7b2012f22c83b2158336a20caf4e633))
* **remote:** report the target's volume in the targets listing ([#2651](https://github.com/fliks-app/fliks/issues/2651)) ([376ff96](https://github.com/fliks-app/fliks/commit/376ff963f8eafe2a1ccb448f86524fb3be37899c))
* **remote:** resolve the kind of a load that omits it ([#2640](https://github.com/fliks-app/fliks/issues/2640)) ([e4ce38a](https://github.com/fliks-app/fliks/commit/e4ce38a19625b88149c5c1d8424320a94969119a))
* **remote:** route to live streams, decide resume from the holding row, announce action changes ([#2618](https://github.com/fliks-app/fliks/issues/2618)) ([f6386aa](https://github.com/fliks-app/fliks/commit/f6386aaf6975898e86ff075fb95c7a3fa70101f9))
* **remote:** show a newly controlled target's card at once ([#2749](https://github.com/fliks-app/fliks/issues/2749)) ([d9cb343](https://github.com/fliks-app/fliks/commit/d9cb343db5a499b48781b7d382ed3e48ad9d13ad))
* **remote:** show and drive the queue of a selected device ([#2792](https://github.com/fliks-app/fliks/issues/2792)) ([5b320b8](https://github.com/fliks-app/fliks/commit/5b320b893e82f84a31cb18916611879e77751da7))
* **remote:** supersede the session owner when taking playback back ([#2666](https://github.com/fliks-app/fliks/issues/2666)) ([04165bf](https://github.com/fliks-app/fliks/commit/04165bfa878f49f88fc3d297ed7ac5965dd443bb))
* **remote:** sync track, likes, queue and rate across remote surfaces ([#2648](https://github.com/fliks-app/fliks/issues/2648)) ([d753852](https://github.com/fliks-app/fliks/commit/d7538524d38d62834325f7c5fde4e2560b86d40c))
* **remote:** watch the session owner instead of selecting it; audio player remote view tidy ([#2763](https://github.com/fliks-app/fliks/issues/2763)) ([1286b73](https://github.com/fliks-app/fliks/commit/1286b73e7cbb2d5714c680a42a9d053e93240595))
* **review:** item addressing, search cache, want-recording and device profile fixes ([#2544](https://github.com/fliks-app/fliks/issues/2544)) ([c5154ba](https://github.com/fliks-app/fliks/commit/c5154ba9a1af673266950378e394899f5b5756fa))
* **search:** flip the tracks of a provider hit once they are added ([#2703](https://github.com/fliks-app/fliks/issues/2703)) ([dbb33d1](https://github.com/fliks-app/fliks/commit/dbb33d1bdfe8759a7ef2cc8916a033c12adf2b46))
* **search:** show a first page of the provider artists and tracks too ([#2542](https://github.com/fliks-app/fliks/issues/2542)) ([60ea2d0](https://github.com/fliks-app/fliks/commit/60ea2d0efea366f66f3e031e676eaa43ad9d6175))
* **server:** finish the v7 review leftovers ([#2794](https://github.com/fliks-app/fliks/issues/2794)) ([3b232c6](https://github.com/fliks-app/fliks/commit/3b232c65be156044cb56fe5518220f978c1038a3))
* **server:** harden account session, remote attribution and party programme ([#2789](https://github.com/fliks-app/fliks/issues/2789)) ([2a61731](https://github.com/fliks-app/fliks/commit/2a61731a784ed526f5c104436c4c45c1af49b90d))
* **session:** client fixes from the continue-everywhere reviews ([#2570](https://github.com/fliks-app/fliks/issues/2570)) ([d71aa4d](https://github.com/fliks-app/fliks/commit/d71aa4dfd373d43f79bd2280bb70810ebf364efe))
* **session:** client fixes from the second continue-everywhere reviews ([#2574](https://github.com/fliks-app/fliks/issues/2574)) ([731c0a4](https://github.com/fliks-app/fliks/commit/731c0a4b512e9847102fbcf41f0333ecd9b682dc))
* **session:** correct the server defects found in the continue-everywhere reviews ([#2572](https://github.com/fliks-app/fliks/issues/2572)) ([3dc73fa](https://github.com/fliks-app/fliks/commit/3dc73fa32434a1af14299b02ee9e8980c0c5d9d1))
* **session:** keep a backgrounded Android player live, reachable and unlisted when idle ([#2601](https://github.com/fliks-app/fliks/issues/2601)) ([1fd7747](https://github.com/fliks-app/fliks/commit/1fd77475a042a57c4a5e104b17107fa93fbcf184))
* **session:** keep a remote session position moving while its owner has not reported ([#2588](https://github.com/fliks-app/fliks/issues/2588)) ([7283877](https://github.com/fliks-app/fliks/commit/7283877d82dd07c5ce2f1dd6688f637d5b9bbfec))
* **session:** keep a starting local player and a paused remote surface visible ([#2598](https://github.com/fliks-app/fliks/issues/2598)) ([a342020](https://github.com/fliks-app/fliks/commit/a3420200e88ef7cce93c88d53200aaee1146d25f))
* **session:** keep a superseded sid superseded after a reader save, test pass ([#2583](https://github.com/fliks-app/fliks/issues/2583)) ([d8b1674](https://github.com/fliks-app/fliks/commit/d8b167493caf7357b38aec3066ec11ee45f90ca8))
* **session:** keep one live surface per account across completion and resume ([#2593](https://github.com/fliks-app/fliks/issues/2593)) ([7c3d2dc](https://github.com/fliks-app/fliks/commit/7c3d2dcb3d8d4cf868f314bc48924a87d9f046ea))
* **session:** keep party and revived sessions out of the claim, stop re-reading scope ([#2559](https://github.com/fliks-app/fliks/issues/2559)) ([24fc927](https://github.com/fliks-app/fliks/commit/24fc927d5c3039ee0468d3d8f33813e56ad6fd4a))
* **session:** keep the owner across stream reconnects and show the live remote on connect ([#2595](https://github.com/fliks-app/fliks/issues/2595)) ([1a25d8f](https://github.com/fliks-app/fliks/commit/1a25d8f5a713b464f815c37da158c4245bd71468))
* **session:** keep the take-back row enabled while controlling a remote target ([#2580](https://github.com/fliks-app/fliks/issues/2580)) ([3fce190](https://github.com/fliks-app/fliks/commit/3fce190106f9fba2d6a457c609c885faa50f450f))
* **session:** keep the video hand-over, switch picker target instead of transferring ([#2599](https://github.com/fliks-app/fliks/issues/2599)) ([96cf743](https://github.com/fliks-app/fliks/commit/96cf7431d76b504d2960115805f6c48cc7d3de52))
* **session:** observe a second live tab, scope beat identities to the user ([#2604](https://github.com/fliks-app/fliks/issues/2604)) ([3ff578c](https://github.com/fliks-app/fliks/commit/3ff578cc1bb00876aad756b7db2fd4223d22520d))
* **session:** recognise this device across reloads and play remote audio in the classic player ([#2585](https://github.com/fliks-app/fliks/issues/2585)) ([c689f2e](https://github.com/fliks-app/fliks/commit/c689f2e4be9b091c1dacbbe49d8f0e771f0b357a))
* **session:** second round of server review fixes for continue-everywhere ([#2579](https://github.com/fliks-app/fliks/issues/2579)) ([2c3528b](https://github.com/fliks-app/fliks/commit/2c3528b0a57641d71fb3bb3e52ba8f2da7c52e04))
* **session:** supersede a second tab, resolve native beats, announce lapsed handoffs ([#2597](https://github.com/fliks-app/fliks/issues/2597)) ([a96fb80](https://github.com/fliks-app/fliks/commit/a96fb8066432b53bb56c29a39fb9a7025d347046))
* **subsonic:** fix the F7a review findings on playlists, stream credentials and throttle ([#2497](https://github.com/fliks-app/fliks/issues/2497)) ([791dabd](https://github.com/fliks-app/fliks/commit/791dabd77968f6b37fb540f838ad18dcac5d5d70))
* **tv:** keep the focused field above the android tv keyboard ([#2752](https://github.com/fliks-app/fliks/issues/2752)) ([4890426](https://github.com/fliks-app/fliks/commit/4890426715749c0784afa499427d5761e15c9f51))
* **webos:** music playback, karaoke and the TV full player on webOS ([#2742](https://github.com/fliks-app/fliks/issues/2742)) ([0d036fe](https://github.com/fliks-app/fliks/commit/0d036fe4b8cc1190b96c84d0109a80cef3f420fc))
* **webos:** play raw MKV directly, keep the picked audio, step failed direct play to a remux ([#2743](https://github.com/fliks-app/fliks/issues/2743)) ([7b30cc3](https://github.com/fliks-app/fliks/commit/7b30cc3a2ea7ee58d87f12eba14dca22a960c55b))
* **webos:** switch audio by reload, stable track ids, keep the focus and the session across it ([#2748](https://github.com/fliks-app/fliks/issues/2748)) ([50d7d5d](https://github.com/fliks-app/fliks/commit/50d7d5d1de7fa8f0cb548e1f78167f6557cda1fe))


### Performance Improvements

* **lyrics:** paint the sung word in the frame loop, without change detection ([#2692](https://github.com/fliks-app/fliks/issues/2692)) ([b7395f5](https://github.com/fliks-app/fliks/commit/b7395f5da0f377eacdff697fd42dc6cb146a40af))
* speed up boot, page loads and playback start end to end ([#2687](https://github.com/fliks-app/fliks/issues/2687)) ([22452ab](https://github.com/fliks-app/fliks/commit/22452ab267730e909a048c4f11a95b63817a53b1))

## [6.0.2](https://github.com/fliks-app/fliks/compare/v6.0.1...v6.0.2) (2026-11-07)


### Bug Fixes

* **server:** quiet slow-statement warnings during migrations ([#2457](https://github.com/fliks-app/fliks/issues/2457)) ([6c3f37d](https://github.com/fliks-app/fliks/commit/6c3f37da48423986d4595c4e804eb08d0da6ffdc))
* **setup:** use localhost:4848 as the example server address ([#2459](https://github.com/fliks-app/fliks/issues/2459)) ([04ad84f](https://github.com/fliks-app/fliks/commit/04ad84f86abec22cc16ae4db6dfb18383cb7d136))

## [6.0.1](https://github.com/fliks-app/fliks/compare/v6.0.0...v6.0.1) (2026-11-07)


### Bug Fixes

* **plugins:** bundle the thexem scene numbering provider ([#2453](https://github.com/fliks-app/fliks/issues/2453)) ([50fbb6a](https://github.com/fliks-app/fliks/commit/50fbb6a96fdfd9dc3e8aa6d82bf302988af6e1be))

## [6.0.0](https://github.com/fliks-app/fliks/compare/v5.2.1...v6.0.0) (2026-11-07)


### Upgrading from 5.x

* Read "Upgrading to 6.0.0" on the Updating page of the docs first. The server backs up the database before migrating (it needs free disk; `FLIKS_SKIP_PRE_MIGRATION_BACKUP` skips it) and refuses to start on library data it cannot migrate, with the SQL to fix it. A refusal leaves the database on 5.x.
* Ran the `:main` image between 1 and 4 November 2026? Migration 1789000000050 changed after it was published: the upgrade guide gives the checksum fix.

### ⚠ BREAKING CHANGES

* **auth:** Quick Connect asks for the code shown on the device. Update the TV (Tizen, webOS, Apple TV, Android TV) and mobile apps to use it; a sideloaded Tizen app needs a manual reinstall. `POST /api/auth/pairing/{id}/approve` is removed; password login is unaffected.
* **plugins:** fetch-children of fliks:plugin@3.0.0 takes a season argument; provider plugins built before it no longer link. The bundled providers move to 0.3.0.
* **server:** `TMDB_API_KEY` and `TVDB_API_KEY` are imported once into the provider plugin settings, then ignored. `FLIKS_TMDB_API_URL`, `FLIKS_TVDB_API_URL` and `FLIKS_TMDB_IMAGE_URL` are removed: a mirror or proxy set through them is no longer used.
* **plugins:** plugin webhooks and events `media.imported`, `media.removed`, `request.created` and `request.approved` carry `externalIds` `[{provider, value}]` instead of `tmdbId`, and `media.files.imported` and `acquisition.grabbed` carry a `family`: update automations fed by a plugin. The built-in webhooks of Settings > Notifications are unchanged.
* **plugins:** the core accepts pluginApi 3 only. A pluginApi 2 plugin is marked failed until a pluginApi 3 build is installed; official plugins update themselves at boot unless plugin auto-update is off. The download plugin needs 2.4.0 or later.

### Features

* **account:** pick the formats of an e-mail device and edit it ([#2333](https://github.com/fliks-app/fliks/issues/2333)) ([16ee43a](https://github.com/fliks-app/fliks/commit/16ee43a4d0810b2283247830537248f06d4cecc1)), closes [#2304](https://github.com/fliks-app/fliks/issues/2304)
* **acquisition:** one download menu and release picker for every kind ([#2416](https://github.com/fliks-app/fliks/issues/2416)) ([95276d3](https://github.com/fliks-app/fliks/commit/95276d383c7001bc79c8f44410bce8f04022b6be))
* **activity:** group a media analysis under one parent row with file quality ([#2419](https://github.com/fliks-app/fliks/issues/2419)) ([c0f9d90](https://github.com/fliks-app/fliks/commit/c0f9d901017400f733057ea4fe07efd39f67dc99))
* **android:** sign in with SSO through an Auth Tab ([#2434](https://github.com/fliks-app/fliks/issues/2434)) ([eaa37b7](https://github.com/fliks-app/fliks/commit/eaa37b70a13027b37ceffa8a9a32729e425c42ef))
* **auth:** approve quick connect with the code shown on the device ([#2424](https://github.com/fliks-app/fliks/issues/2424)) ([36cbe77](https://github.com/fliks-app/fliks/commit/36cbe77646d8960e963bc49735acf01869acabc9))
* **auth:** quick connect without picking a user ([#2426](https://github.com/fliks-app/fliks/issues/2426)) ([176c1a9](https://github.com/fliks-app/fliks/commit/176c1a97e8728b213665689b558d494950217aac))
* **auth:** sessions as rows with immediate revocation ([#2425](https://github.com/fliks-app/fliks/issues/2425)) ([d6b145e](https://github.com/fliks-app/fliks/commit/d6b145e57a89f8049846a1d643342c4fcc49ee87))
* **auth:** sign in with OpenID Connect providers ([#2427](https://github.com/fliks-app/fliks/issues/2427)) ([74b75fc](https://github.com/fliks-app/fliks/commit/74b75fc363af415e55dc6cb02f93ef3475d5cdf2))
* **books:** add the book metadata provider parsers ([#2216](https://github.com/fliks-app/fliks/issues/2216)) ([5fbd916](https://github.com/fliks-app/fliks/commit/5fbd916c2cbb90ba1b13ef1de68c3fd2ccf57b95))
* **books:** add the ISBN, OPF, file name and KOReader hash parsers ([#2214](https://github.com/fliks-app/fliks/issues/2214)) ([c2a0c43](https://github.com/fliks-app/fliks/commit/c2a0c43a023f4fe63351fe595377f65c6061ac74))
* **books:** download an edition directly or share it from the work page ([#2319](https://github.com/fliks-app/fliks/issues/2319)) ([af605f1](https://github.com/fliks-app/fliks/commit/af605f1ec02e71b8f8bc271c18a933c7eb421566))
* **books:** keep books and audiobooks offline ([#2321](https://github.com/fliks-app/fliks/issues/2321)) ([2fa5fef](https://github.com/fliks-app/fliks/commit/2fa5fefd616fe0f336ad33484f3b85245c5bca01)), closes [#2323](https://github.com/fliks-app/fliks/issues/2323)
* **books:** merge multi-file audiobooks into one m4b per library option ([#2297](https://github.com/fliks-app/fliks/issues/2297)) ([1cadf79](https://github.com/fliks-app/fliks/commit/1cadf79af9ce07cbeb2ae28875802b49c363c8d1))
* **books:** replace the parts of a merged audiobook with its m4b ([#2315](https://github.com/fliks-app/fliks/issues/2315)) ([260e82a](https://github.com/fliks-app/fliks/commit/260e82affef6a3a2d927af6c02425f5002323218))
* **books:** rework the disk import, book identity and orphan cleanup ([#2417](https://github.com/fliks-app/fliks/issues/2417)) ([e4b089c](https://github.com/fliks-app/fliks/commit/e4b089c8bb7c8ee114aac100076f8f88d5d7afce))
* **books:** serve a person's book bibliography on its own route ([#2403](https://github.com/fliks-app/fliks/issues/2403)) ([5f86d42](https://github.com/fliks-app/fliks/commit/5f86d424a735c88470d731de7fb926cb3e753f33))
* **books:** show publisher and page count on book search hits ([#2405](https://github.com/fliks-app/fliks/issues/2405)) ([4663a43](https://github.com/fliks-app/fliks/commit/4663a43e4bb07e0508a369e8bfbf19b1bb959e14))
* **client:** add book search and the add preview ([#2258](https://github.com/fliks-app/fliks/issues/2258)) ([055310c](https://github.com/fliks-app/fliks/commit/055310c2bdf6cb409dfd40fb211692c14c80dd05))
* **client:** add the author, narrator and series pages ([#2259](https://github.com/fliks-app/fliks/issues/2259)) ([181b8d0](https://github.com/fliks-app/fliks/commit/181b8d043c756a2d4d22a909466544072d2465c3))
* **client:** add the book kind and its client contract ([#2251](https://github.com/fliks-app/fliks/issues/2251)) ([a1e3fb9](https://github.com/fliks-app/fliks/commit/a1e3fb9bf9670012db569454ccf7bf1a2570a13f))
* **client:** add the book work page ([#2262](https://github.com/fliks-app/fliks/issues/2262)) ([a92c2ed](https://github.com/fliks-app/fliks/commit/a92c2ed3aea5adce0f9c542bb9d400ff565cc825))
* **client:** add the books library page and book cards ([#2261](https://github.com/fliks-app/fliks/issues/2261)) ([d887273](https://github.com/fliks-app/fliks/commit/d887273a8aa2c3b8f4edf04989e7d9eb61ab910c))
* **client:** follow authors and series, choose wants, wanted list ([#2294](https://github.com/fliks-app/fliks/issues/2294)) ([37712c9](https://github.com/fliks-app/fliks/commit/37712c930cb293ecfe9046d5479d930237ada58b))
* **client:** manage library folders ([#2234](https://github.com/fliks-app/fliks/issues/2234)) ([e294e88](https://github.com/fliks-app/fliks/commit/e294e889634f19d8b023c100a11d9114a5aa2aaf))
* **client:** one hero and one section block for every detail and add page ([#2418](https://github.com/fliks-app/fliks/issues/2418)) ([50a5931](https://github.com/fliks-app/fliks/commit/50a5931dbc6a62a63aefb678e59bd7063c132770))
* **client:** root audio player with mini-player and full-screen view ([#2289](https://github.com/fliks-app/fliks/issues/2289)) ([e2e4a62](https://github.com/fliks-app/fliks/commit/e2e4a6272d64d81284f756f618b6fad7a6f865e5))
* **comics:** acquire the missing issues of a volume ([#2377](https://github.com/fliks-app/fliks/issues/2377)) ([91b28bc](https://github.com/fliks-app/fliks/commit/91b28bc2300974aabda0ae3cb204ac9b077f1192))
* **comics:** add the comic kind, volume details and issue numbering ([#2357](https://github.com/fliks-app/fliks/issues/2357)) ([734676e](https://github.com/fliks-app/fliks/commit/734676ec9165002fbedb900078957b00a4c01f99)), closes [#2356](https://github.com/fliks-app/fliks/issues/2356)
* **comics:** add the comic kind, volume page and image reader ([#2356](https://github.com/fliks-app/fliks/issues/2356)) ([53030d1](https://github.com/fliks-app/fliks/commit/53030d18dd1d3475949db2bd2d5bed2ee4bc4ed3))
* **comics:** ingest comic archives and serve their pages ([#2366](https://github.com/fliks-app/fliks/issues/2366)) ([ebf8037](https://github.com/fliks-app/fliks/commit/ebf8037f0f975b83c7c166b7d383ef2c4c87114e))
* **comics:** metadata providers for comic volumes (host side) ([#2376](https://github.com/fliks-app/fliks/issues/2376)) ([a2c1c33](https://github.com/fliks-app/fliks/commit/a2c1c338a8dbbb9ec7acab5536d01424fd25eb23))
* **comics:** read ComicInfo.xml and edit volumes and issues ([#2374](https://github.com/fliks-app/fliks/issues/2374)) ([8824269](https://github.com/fliks-app/fliks/commit/88242691354585583953389c115ad217971315ef)), closes [#2366](https://github.com/fliks-app/fliks/issues/2366)
* **data-table:** peers column, submenu and release picker row actions ([#2420](https://github.com/fliks-app/fliks/issues/2420)) ([8741f67](https://github.com/fliks-app/fliks/commit/8741f675a8350b7fa6739f4f1c58a5cb193850dc))
* **desktop:** sign in with SSO through a loopback redirect ([#2432](https://github.com/fliks-app/fliks/issues/2432)) ([75d3d9c](https://github.com/fliks-app/fliks/commit/75d3d9c74ac6e090cef8cefb580d4578f159e7ba))
* **kobo:** convert EPUB to KEPUB in Rust for Kobo downloads ([#2350](https://github.com/fliks-app/fliks/issues/2350)) ([9d11d5a](https://github.com/fliks-app/fliks/commit/9d11d5a8d67b29e82477df9e0a0cd83ba4e605d5))
* **kobo:** experimental Kobo sync on device tokens ([#2352](https://github.com/fliks-app/fliks/issues/2352)) ([789b257](https://github.com/fliks-app/fliks/commit/789b257a46e4a198cd0db6edd5fa73b5c810262d))
* **metadata:** plugin namespaces in relink, identify and media detail ([#2370](https://github.com/fliks-app/fliks/issues/2370)) ([7f3b0eb](https://github.com/fliks-app/fliks/commit/7f3b0eb3d3af1cc833ab6d5174041b2b181bb5a4))
* **mobile:** sign in with SSO on iOS and Android ([#2431](https://github.com/fliks-app/fliks/issues/2431)) ([269572c](https://github.com/fliks-app/fliks/commit/269572cd5f9fad2e0159317c8a88caa3e1561f1c))
* one scan, search and import workflow for every media kind ([#2393](https://github.com/fliks-app/fliks/issues/2393)) ([98e7fb3](https://github.com/fliks-app/fliks/commit/98e7fb32c762e1c4a67472cfb144fa80e0a145ff))
* **opds:** stream comic pages through OPDS-PSE ([#2373](https://github.com/fliks-app/fliks/issues/2373)) ([53c21a1](https://github.com/fliks-app/fliks/commit/53c21a199f4695178cbe935a62f8bd3564ca7fbe))
* **plugins:** acquire and lay out books per language ([#2314](https://github.com/fliks-app/fliks/issues/2314)) ([d1aa3a6](https://github.com/fliks-app/fliks/commit/d1aa3a6af179b2e8973ec20d7e1cc6433e40f321))
* **plugins:** add the metadata provider plugin contract ([#2256](https://github.com/fliks-app/fliks/issues/2256)) ([2a82c83](https://github.com/fliks-app/fliks/commit/2a82c83328e85e5d4c40f7f9f75b258538ae96fe))
* **plugins:** bundle the official providers in the server binary ([#2338](https://github.com/fliks-app/fliks/issues/2338)) ([a9c7ba7](https://github.com/fliks-app/fliks/commit/a9c7ba7d1495b652e51face5cbc5b6a40f572b88))
* **plugins:** filter fetch-children by season ([#2375](https://github.com/fliks-app/fliks/issues/2375)) ([2d40b06](https://github.com/fliks-app/fliks/commit/2d40b06b4f7a2e67a91c3a1eabcc4484d0853d79))
* **plugins:** give provider plugins Fliks default keys with a reset ([#2267](https://github.com/fliks-app/fliks/issues/2267)) ([d9a22d4](https://github.com/fliks-app/fliks/commit/d9a22d49c8a754fd735109e252205187b5b8a070))
* **plugins:** let direct-source plugins create books and ingest from their data dir ([#2320](https://github.com/fliks-app/fliks/issues/2320)) ([bacb8de](https://github.com/fliks-app/fliks/commit/bacb8de40d7cf3c3f6637cd0f0e2c37ce44068de)), closes [#2322](https://github.com/fliks-app/fliks/issues/2322)
* **plugins:** pluginApi 3 with kinds, families and units ([#2243](https://github.com/fliks-app/fliks/issues/2243)) ([8ca5e96](https://github.com/fliks-app/fliks/commit/8ca5e9624fb53865d014d0fe7e1278c444d95f45))
* **plugins:** rate-limit provider plugins outbound calls ([#2266](https://github.com/fliks-app/fliks/issues/2266)) ([f1dcce3](https://github.com/fliks-app/fliks/commit/f1dcce3510a09376bab5e016a7dc8d6b866e5069))
* **plugins:** resolve or create a work by external ids ([#2250](https://github.com/fliks-app/fliks/issues/2250)) ([1701619](https://github.com/fliks-app/fliks/commit/17016199c8e312d1c25fb8f4cc5975a47d188e9e))
* **plugins:** serve metadata from provider plugins ([#2268](https://github.com/fliks-app/fliks/issues/2268)) ([506d300](https://github.com/fliks-app/fliks/commit/506d300edfabf10e0604e49fd30517d7cd08a27a))
* **plugins:** serve the audio and text families for book acquisition ([#2300](https://github.com/fliks-app/fliks/issues/2300)) ([31d8a0c](https://github.com/fliks-app/fliks/commit/31d8a0ce75e26c2a2b9ebf449d545e25f3cc3762))
* **profiles:** create audio and text quality profiles and size tables ([#2334](https://github.com/fliks-app/fliks/issues/2334)) ([8e6b3e2](https://github.com/fliks-app/fliks/commit/8e6b3e263f71a92eba094fecb51d8ef3b9cca710)), closes [#2303](https://github.com/fliks-app/fliks/issues/2303)
* **qoe:** name and link the media and episode of each playback ([#2422](https://github.com/fliks-app/fliks/issues/2422)) ([dbb069e](https://github.com/fliks-app/fliks/commit/dbb069e47b0aa2848cbeffc537d8e2faf1b4b67b))
* **reader:** EPUB and PDF reader on the playback state ([#2291](https://github.com/fliks-app/fliks/issues/2291)) ([87abf1d](https://github.com/fliks-app/fliks/commit/87abf1d897e13568b821712984f1220a7aae5730))
* **reader:** immersive epub reader with themes, notes and search ([#2394](https://github.com/fliks-app/fliks/issues/2394)) ([c88d1a6](https://github.com/fliks-app/fliks/commit/c88d1a6fb001853c5b0d74c260a0ddb669c26757))
* **reader:** one reader for every book format, cbz books included ([#2421](https://github.com/fliks-app/fliks/issues/2421)) ([031a890](https://github.com/fliks-app/fliks/commit/031a8901b25b3fa54e075263e6e7354850b099c0))
* **reader:** open fixed-layout EPUBs ([#2436](https://github.com/fliks-app/fliks/issues/2436)) ([cbd7898](https://github.com/fliks-app/fliks/commit/cbd78984ff621cbb80f56277241bd0cb680bf58a))
* **reader:** screen pages, shared controls and sheets, notes in book order ([#2412](https://github.com/fliks-app/fliks/issues/2412)) ([6a7ee82](https://github.com/fliks-app/fliks/commit/6a7ee82c28ef74fb7d042ab86168e0b649773a83))
* **release:** map scene numbering to aired numbering ([#2379](https://github.com/fliks-app/fliks/issues/2379)) ([40830be](https://github.com/fliks-app/fliks/commit/40830bea21446d1b3cf6a38fa2c982812a7cbdf2))
* **requests:** book requests per edition with per-kind quotas ([#2298](https://github.com/fliks-app/fliks/issues/2298)) ([36db18a](https://github.com/fliks-app/fliks/commit/36db18a78f401f8fec93659ca730eb99033f09fb))
* **requests:** edit pending book wants, family/language rules, refuse satisfied books ([#2329](https://github.com/fliks-app/fliks/issues/2329)) ([8fdebc9](https://github.com/fliks-app/fliks/commit/8fdebc9536e40e15911fb851497e341705d7a866)), closes [#2307](https://github.com/fliks-app/fliks/issues/2307)
* **requests:** open the media from anywhere on a request row ([#2440](https://github.com/fliks-app/fliks/issues/2440)) ([e64b5bb](https://github.com/fliks-app/fliks/commit/e64b5bb10230eb409777cdf89bc42158d809c229))
* **server:** add an opds 1.2 catalogue on device tokens ([#2292](https://github.com/fliks-app/fliks/issues/2292)) ([d508de1](https://github.com/fliks-app/fliks/commit/d508de12a6585bb55778e922e683b251b8bc2fb3))
* **server:** add book naming formats ([#2260](https://github.com/fliks-app/fliks/issues/2260)) ([265b70f](https://github.com/fliks-app/fliks/commit/265b70f51d5536e6e3dae984f443eaabf195c06e))
* **server:** add the book kind and its contract ([#2254](https://github.com/fliks-app/fliks/issues/2254)) ([1815d36](https://github.com/fliks-app/fliks/commit/1815d36defdc702ec6e6e0e8bcaa90d8a52c80ac))
* **server:** add the book metadata routes ([#2270](https://github.com/fliks-app/fliks/issues/2270)) ([7673779](https://github.com/fliks-app/fliks/commit/76737799f4edafc4568bc22b890c28360eea2d28))
* **server:** add the book read routes ([#2265](https://github.com/fliks-app/fliks/issues/2265)) ([a6cd549](https://github.com/fliks-app/fliks/commit/a6cd5499e901f1a7cdf23064ccfacd2161db12ad))
* **server:** back up the database before pending migrations ([#2245](https://github.com/fliks-app/fliks/issues/2245)) ([99c4522](https://github.com/fliks-app/fliks/commit/99c45220e7d020e9b55ec674698a39605f2e3036))
* **server:** book wants, author follows, wanted list and follow refresh ([#2293](https://github.com/fliks-app/fliks/issues/2293)) ([a336a30](https://github.com/fliks-app/fliks/commit/a336a3063d4f8bffaabeb6f668c34e0e21ab5da3))
* **server:** bulk import of an existing book library ([#2276](https://github.com/fliks-app/fliks/issues/2276)) ([6f50753](https://github.com/fliks-app/fliks/commit/6f507533285444c4b19ebd2ab1161796269026d1))
* **server:** cut over to provider plugins for metadata ([#2341](https://github.com/fliks-app/fliks/issues/2341)) ([ba64d8f](https://github.com/fliks-app/fliks/commit/ba64d8fa0c7fe4dd603b09dbde4fae3b209fe0f1))
* **server:** deliver audio and text items, finished rules by family ([#2281](https://github.com/fliks-app/fliks/issues/2281)) ([52066ca](https://github.com/fliks-app/fliks/commit/52066ca6d31fb9666f15778a9410ea0f7353806a))
* **server:** device tokens and engine resolve by device token ([#2280](https://github.com/fliks-app/fliks/issues/2280)) ([978fe0f](https://github.com/fliks-app/fliks/commit/978fe0f97de42af8b3738d60df98ed0f8c3f2c4d))
* **server:** identify and link books to provider records ([#2264](https://github.com/fliks-app/fliks/issues/2264)) ([bab6e71](https://github.com/fliks-app/fliks/commit/bab6e7127063799297d4ec687aea773a0903918f))
* **server:** ingest book files into editions, items and parts ([#2272](https://github.com/fliks-app/fliks/issues/2272)) ([1da17f9](https://github.com/fliks-app/fliks/commit/1da17f9ca3f06e6d5efbf725db41fce1d258d4bf))
* **server:** install and request without a TMDB provider ([#2364](https://github.com/fliks-app/fliks/issues/2364)) ([0e9b0a3](https://github.com/fliks-app/fliks/commit/0e9b0a31d9f4a800ff655e9883ff55ed581c1bbf))
* **server:** kosync server for KOReader progress sync ([#2288](https://github.com/fliks-app/fliks/issues/2288)) ([83c936f](https://github.com/fliks-app/fliks/commit/83c936f5181ba1e07c7bae9318bc7f1cd6479f06))
* **server:** manage several folders per library ([#2257](https://github.com/fliks-app/fliks/issues/2257)) ([6d4ac0c](https://github.com/fliks-app/fliks/commit/6d4ac0c42c58856ae426addf1ca1973d7df2e1f6))
* **server:** merge provider records per field and track their sources ([#2230](https://github.com/fliks-app/fliks/issues/2230)) ([4d0a2d1](https://github.com/fliks-app/fliks/commit/4d0a2d1e7dff4e0664f274d23942c5ce3b0d3029))
* **server:** move media between folders ([#2274](https://github.com/fliks-app/fliks/issues/2274)) ([145b855](https://github.com/fliks-app/fliks/commit/145b855f06b0d65dfad90e2fb03bdde2d3ae67ad))
* **server:** open provider namespaces to plugins ([#2295](https://github.com/fliks-app/fliks/issues/2295)) ([2c4b7e2](https://github.com/fliks-app/fliks/commit/2c4b7e2c1c078ab11a60acdc3eedc71197a6ef44))
* **server:** parse and score audio and text releases ([#2277](https://github.com/fliks-app/fliks/issues/2277)) ([5104d00](https://github.com/fliks-app/fliks/commit/5104d005bfa32dc4b41aa06711408d8e2c02c86e))
* **server:** rate limit metadata providers behind one trait ([#2228](https://github.com/fliks-app/fliks/issues/2228)) ([9d94f9a](https://github.com/fliks-app/fliks/commit/9d94f9a3f4b873f5655aa7c21574ea9a170a01b5))
* **server:** Readium manifest and sanitised EPUB resources ([#2282](https://github.com/fliks-app/fliks/issues/2282)) ([269a217](https://github.com/fliks-app/fliks/commit/269a21736abefd62a6889033b4e303994e292de9))
* **server:** send books to e-reader devices over smtp ([#2296](https://github.com/fliks-app/fliks/issues/2296)) ([14954b0](https://github.com/fliks-app/fliks/commit/14954b003d87b02106fcd4fe0142d44ffea3c97f))
* **server:** serve metadata lists from provider plugins ([#2278](https://github.com/fliks-app/fliks/issues/2278)) ([205b889](https://github.com/fliks-app/fliks/commit/205b889e6e05ffa3f4946c7784ed7c4c39d706ca))
* **wants:** pick a quality profile per want in the wants editor ([#2337](https://github.com/fliks-app/fliks/issues/2337)) ([5bdb938](https://github.com/fliks-app/fliks/commit/5bdb938f47cfde75ede40d733712a2d06da4e1d5))


### Bug Fixes

* **appletv:** hide books and comics the app cannot play ([#2441](https://github.com/fliks-app/fliks/issues/2441)) ([2f7985e](https://github.com/fliks-app/fliks/commit/2f7985eae57ed08e5812425689e22bf7f62e0337))
* **audio-player:** keep the seek bar on the picked value while dragging ([#2423](https://github.com/fliks-app/fliks/issues/2423)) ([30ad4b1](https://github.com/fliks-app/fliks/commit/30ad4b1b84cca0f0c3becde34badc47160553a0f))
* **books:** finish comics at their last page, keep audiobooks out of Continue Watching, serve DRM-protected EPUBs as files ([#2400](https://github.com/fliks-app/fliks/issues/2400)) ([55978ec](https://github.com/fliks-app/fliks/commit/55978ec83c221507d29dee6953d7890d73f862f1))
* **auth:** end a revoked session's live events, ask for the password or a fresh sign-in before linking an SSO account, tell old apps to update for Quick Connect ([#2448](https://github.com/fliks-app/fliks/issues/2448)) ([06db190](https://github.com/fliks-app/fliks/commit/06db19014adbee532d0c99f2c0179cd99c8785dd))
* **books:** keep a merged book's cover and clean up after the merge, show an author's page when OpenLibrary is down ([#2445](https://github.com/fliks-app/fliks/issues/2445)) ([260a475](https://github.com/fliks-app/fliks/commit/260a475aca1bb02779a83cfc2bb9f08b56c70672))
* **books:** keep libraries apart when merging duplicate books, stop duplicate comic issues on refresh, check library access in kosync and send-to-device, strip HTML from book synopses ([#2399](https://github.com/fliks-app/fliks/issues/2399)) ([dfa36f8](https://github.com/fliks-app/fliks/commit/dfa36f8de7cef7250dcdb8f2aca160f769674789))
* **books:** drop release formats the book ingest refuses ([#2325](https://github.com/fliks-app/fliks/issues/2325)) ([3515054](https://github.com/fliks-app/fliks/commit/351505491d15e8bbb6f0d4cfa2fd2198e8f5a93c)), closes [#2302](https://github.com/fliks-app/fliks/issues/2302)
* **books:** fold an ingested book into the work that already holds its id ([#2335](https://github.com/fliks-app/fliks/issues/2335)) ([451ba4f](https://github.com/fliks-app/fliks/commit/451ba4ff6997d64df8fb6c6c5e57a670d34889c9)), closes [#2322](https://github.com/fliks-app/fliks/issues/2322)
* **books:** sync a book with an EPUB and a PDF to Kobo, list every format in OPDS, never merge two books into one m4b, keep book authors apart from film people of the same name ([#2447](https://github.com/fliks-app/fliks/issues/2447)) ([ede4431](https://github.com/fliks-app/fliks/commit/ede443186f3a6545a99f4a2481c2d7eaa818b691))
* **books:** settle m4b merges after a quiet period, remember deletions, resume backfills ([#2330](https://github.com/fliks-app/fliks/issues/2330)) ([4581fa0](https://github.com/fliks-app/fliks/commit/4581fa0efaefe5b29785d3616d97f56d0aeb9a8c)), closes [#2308](https://github.com/fliks-app/fliks/issues/2308) [#2309](https://github.com/fliks-app/fliks/issues/2309) [#2310](https://github.com/fliks-app/fliks/issues/2310)
* **books:** split audio folders that hold several books into works ([#2452](https://github.com/fliks-app/fliks/issues/2452)) ([74d104b](https://github.com/fliks-app/fliks/commit/74d104bec2c966a6b29474d343a1f0aa45b95359))
* **books:** wish a book found on disk only in its files' families ([#2415](https://github.com/fliks-app/fliks/issues/2415)) ([b84059a](https://github.com/fliks-app/fliks/commit/b84059ac9c146efef7d457520154029f6ada9bef))
* **client:** read downloaded PDFs offline, keep an EPUB another download still uses, resume an audiobook from Listen, reset library tabs when switching libraries ([#2395](https://github.com/fliks-app/fliks/issues/2395)) ([83abcc7](https://github.com/fliks-app/fliks/commit/83abcc712647d0ffe8ced63b2aab10859746ff0b))
* **client:** close the request cache connection when another page wipes it ([#2429](https://github.com/fliks-app/fliks/issues/2429)) ([6d34dac](https://github.com/fliks-app/fliks/commit/6d34dac0c30fa747510cb557cc17f66fe867a889))
* **client:** grab the release you picked after switching searches, stay on the account picker after leaving password login, keep scroll positions and detail pages in sync, copy device tokens only where the browser allows it ([#2444](https://github.com/fliks-app/fliks/issues/2444)) ([5f70596](https://github.com/fliks-app/fliks/commit/5f70596fdc2e7f8ebbf2c9fc98f0a3d693a0debb))
* **client:** start a book or comic from its card in the reader or audio player ([#2408](https://github.com/fliks-app/fliks/issues/2408)) ([eb639d4](https://github.com/fliks-app/fliks/commit/eb639d46ccd2864fe3ffb1ca67d811320f579c15))
* **client:** translate missing strings and fix plurals, show loading placeholders on TV, keep focus rings visible in the comic reader and on spoiler posters, raise the smallest text ([#2443](https://github.com/fliks-app/fliks/issues/2443)) ([de8c5c1](https://github.com/fliks-app/fliks/commit/de8c5c172d00f5b9d877f08264d6d35b0c362b4e))
* **comics:** carry the issue file's stream token on native page urls ([#2371](https://github.com/fliks-app/fliks/issues/2371)) ([993f927](https://github.com/fliks-app/fliks/commit/993f9279f9868da42fde8b56af38763102b8c846))
* **comics:** pass the season argument to the children fetch ([#2383](https://github.com/fliks-app/fliks/issues/2383)) ([fcefb6d](https://github.com/fliks-app/fliks/commit/fcefb6db378dd127f1c81f72f5438e79febaa2f1))
* **desktop:** open https through FFmpeg with a read timeout ([#2358](https://github.com/fliks-app/fliks/issues/2358)) ([c50b616](https://github.com/fliks-app/fliks/commit/c50b616d3060a57141c06488c6cc8cf677741cba)), closes [#2252](https://github.com/fliks-app/fliks/issues/2252)
* **detail-hero:** fade the blurred backdrop and seat the cover in the hero ([#2406](https://github.com/fliks-app/fliks/issues/2406)) ([99cda3d](https://github.com/fliks-app/fliks/commit/99cda3da0db26541afa3c3fa177d0b1dc2237042))
* **downloads:** scope native sidecar files per server and user ([#2324](https://github.com/fliks-app/fliks/issues/2324)) ([db25ad7](https://github.com/fliks-app/fliks/commit/db25ad7a7f0042ec827563289cc0ac0fa9938dbd)), closes [#2323](https://github.com/fliks-app/fliks/issues/2323)
* **email:** prune book_sends rows older than 30 days ([#2328](https://github.com/fliks-app/fliks/issues/2328)) ([96d28ad](https://github.com/fliks-app/fliks/commit/96d28addeb9c354d04a65441ae07ab770e83a302)), closes [#2305](https://github.com/fliks-app/fliks/issues/2305)
* **email:** record a book send as sent once DATA is accepted ([#2327](https://github.com/fliks-app/fliks/issues/2327)) ([cf37f88](https://github.com/fliks-app/fliks/commit/cf37f88739e4d5095d257f00dd6743ccd5b088e1)), closes [#2306](https://github.com/fliks-app/fliks/issues/2306)
* **ingest:** refresh plugin-identified titles nightly, drop the old title's metadata on re-identify, keep root-level files when a share is offline, match non-Latin titles, keep movies stored under a folder named Special ([#2450](https://github.com/fliks-app/fliks/issues/2450)) ([8a0015d](https://github.com/fliks-app/fliks/commit/8a0015de62ea77f72c0a0259827e61d6bdc06998))
* **ingest:** keep movie folder names on relink and transfer, name imported comic folders with the book format ([#2398](https://github.com/fliks-app/fliks/issues/2398)) ([3d7913b](https://github.com/fliks-app/fliks/commit/3d7913b3c9a591b8815ac0398236438e6f4a2704))
* **ingest:** name an orphan series after its show, not its first episode ([#2351](https://github.com/fliks-app/fliks/issues/2351)) ([55c8220](https://github.com/fliks-app/fliks/commit/55c822010298177bff7fb46245ff15d293587592))
* **ingest:** show the media and episode on post-import activity rows ([#2353](https://github.com/fliks-app/fliks/issues/2353)) ([7e4f309](https://github.com/fliks-app/fliks/commit/7e4f30917612635eba7356aee21a8c9c57fce0aa))
* **media-detail:** offer the metadata refresh on unidentified titles ([#2404](https://github.com/fliks-app/fliks/issues/2404)) ([e29419e](https://github.com/fliks-app/fliks/commit/e29419ed06258be2bb99e692472adcfc4a0801f4))
* **player:** end a recovery that cannot play on the error card ([#2359](https://github.com/fliks-app/fliks/issues/2359)) ([44c93e5](https://github.com/fliks-app/fliks/commit/44c93e571593f664fbbaa0cb89a8224699fce9e9)), closes [#2252](https://github.com/fliks-app/fliks/issues/2252)
* **player:** recover from a silent network drop and end only on a final error card ([#2438](https://github.com/fliks-app/fliks/issues/2438)) ([adb2b9b](https://github.com/fliks-app/fliks/commit/adb2b9bbfe8bafe3631a58ca4347fd61d83f9149))
* **plugins:** match a release to the media whose kind fits it, stop reading short title words as release languages, report a plugin built for another core as incompatible ([#2396](https://github.com/fliks-app/fliks/issues/2396)) ([ab726e0](https://github.com/fliks-app/fliks/commit/ab726e0762e98e484ad94ee42158bfea8da93cf0))
* **plugins:** run plugin route outbound calls at interactive priority ([#2361](https://github.com/fliks-app/fliks/issues/2361)) ([b8b5134](https://github.com/fliks-app/fliks/commit/b8b5134752fdbec814c2dd23a79c74f64ae8d753)), closes [#2340](https://github.com/fliks-app/fliks/issues/2340)
* **plugins:** update a plugin that fails at boot right away ([#2231](https://github.com/fliks-app/fliks/issues/2231)) ([6ed4040](https://github.com/fliks-app/fliks/commit/6ed40401b79056972a596ae4aebb6c428f53fc0d))
* **reader:** epub resources and fonts in the apps, frame teardown on close ([#2397](https://github.com/fliks-app/fliks/issues/2397)) ([61aafe5](https://github.com/fliks-app/fliks/commit/61aafe58a5a3b89313484fcec8c964919e395b8a))
* **reader:** keep newer progress, save notes and positions on exit ([#2446](https://github.com/fliks-app/fliks/issues/2446)) ([b1bb8b8](https://github.com/fliks-app/fliks/commit/b1bb8b8f8cd2a7c8967bd91cf888ecf7e6d5290a))
* **reader:** update the Readium navigator to 2.15.0 ([#2435](https://github.com/fliks-app/fliks/issues/2435)) ([d9e6b29](https://github.com/fliks-app/fliks/commit/d9e6b29e0f24750401ca9d04352807a328e5778d)), closes [#2240](https://github.com/fliks-app/fliks/issues/2240)
* **release:** read every language a release title names ([#2369](https://github.com/fliks-app/fliks/issues/2369)) ([615c28a](https://github.com/fliks-app/fliks/commit/615c28a06d71ce93dd6bd5a635bb7b78c70a8680))
* **requests:** ignore the requests of an earlier claim of a provider namespace ([#2332](https://github.com/fliks-app/fliks/issues/2332)) ([2338a9e](https://github.com/fliks-app/fliks/commit/2338a9e6dfa9f34c84775a999ceb1de2d284497f)), closes [#2311](https://github.com/fliks-app/fliks/issues/2311)
* **requests:** keep the list and its scroll when coming back from a request ([#2439](https://github.com/fliks-app/fliks/issues/2439)) ([f472cf8](https://github.com/fliks-app/fliks/commit/f472cf83e67d974fa8f09e3be50d10b8621ccb0a))
* **requests:** release the title lock before the approval imports the title ([#2331](https://github.com/fliks-app/fliks/issues/2331)) ([5a02d44](https://github.com/fliks-app/fliks/commit/5a02d44092085373a8656b9573d72fdeeafabfea)), closes [#2301](https://github.com/fliks-app/fliks/issues/2301)
* **server:** accept credentialSource in the engine resolve body ([#2247](https://github.com/fliks-app/fliks/issues/2247)) ([57788c0](https://github.com/fliks-app/fliks/commit/57788c051799df55f47e6c98f48e321a621d974c))
* **server:** fetch svg logos from tmdb as their png rendition ([#2287](https://github.com/fliks-app/fliks/issues/2287)) ([8d2a94e](https://github.com/fliks-app/fliks/commit/8d2a94e79d9cc2ebfd47a1470e580146297dac4d))
* **server:** gate file-keyed stream routes on the edition library ([#2275](https://github.com/fliks-app/fliks/issues/2275)) ([89f1aec](https://github.com/fliks-app/fliks/commit/89f1aec68983a8f13cd4b90950b1593447eff481))
* **server:** give the engine probe a deadline longer than its tool runs ([#2283](https://github.com/fliks-app/fliks/issues/2283)) ([5f17071](https://github.com/fliks-app/fliks/commit/5f170714e784550db392ae37373958c0c428eb8e))
* **server:** guess an orphan's title from its folder when the file name has none ([#2284](https://github.com/fliks-app/fliks/issues/2284)) ([4c50478](https://github.com/fliks-app/fliks/commit/4c50478617d4a533b497647a48130f8504352878))
* **server:** keep the oldest pre-migration dump of the pending chain ([#2255](https://github.com/fliks-app/fliks/issues/2255)) ([5c1a402](https://github.com/fliks-app/fliks/commit/5c1a402e3af99e8bb1343e9fc381b69b4495a651))
* **server:** log why an orphan relink failed ([#2286](https://github.com/fliks-app/fliks/issues/2286)) ([a0e45d4](https://github.com/fliks-app/fliks/commit/a0e45d485212e6332e23c11854acf046b0238a85))
* **server:** pick a raster logo from tmdb ([#2285](https://github.com/fliks-app/fliks/issues/2285)) ([658c1b4](https://github.com/fliks-app/fliks/commit/658c1b41a5696563469ea50277bb2f3550b7de5c))
* **server:** route image downloads through the outbound guard ([#2273](https://github.com/fliks-app/fliks/issues/2273)) ([a4b4cfc](https://github.com/fliks-app/fliks/commit/a4b4cfc916edfeb92ef9479df00ff490f008b9c9))
* **server:** no longer block downloads of a series without scene mapping, bundle tvdb and openlibrary 0.3.1, log corrupt profiles and wants ([#2451](https://github.com/fliks-app/fliks/issues/2451)) ([0804e75](https://github.com/fliks-app/fliks/commit/0804e752c37037dd001d9ff5bc0e5938a5fd2aa6))
* **server:** skip the fliks range check for bundled provider plugins ([#2367](https://github.com/fliks-app/fliks/issues/2367)) ([f1af40c](https://github.com/fliks-app/fliks/commit/f1af40ca06575261e5d088427de9d61dc5598462))
* surface the cause of a failed plugin release search ([#2354](https://github.com/fliks-app/fliks/issues/2354)) ([ba0655c](https://github.com/fliks-app/fliks/commit/ba0655c1ef8d5e33827d797746e2c8bd91089c0b))
* **tv:** match the Tizen and webOS device profiles to their decoders ([#2232](https://github.com/fliks-app/fliks/issues/2232)) ([2b9410a](https://github.com/fliks-app/fliks/commit/2b9410ad3a791656acc6283d468ab647219f664d)), closes [#2205](https://github.com/fliks-app/fliks/issues/2205)


### Performance Improvements

* **release:** compile custom formats once per scoring call ([#2365](https://github.com/fliks-app/fliks/issues/2365)) ([6d5b942](https://github.com/fliks-app/fliks/commit/6d5b94220904fde41fc7aa5b51895e874df772b7))
* **server:** faster Kobo sync and book lookups on large libraries, compressed pre-migration dump ([#2449](https://github.com/fliks-app/fliks/issues/2449)) ([bbedfd7](https://github.com/fliks-app/fliks/commit/bbedfd766de4a31799ef4472296d8c07d6348a3f))

## [5.2.1](https://github.com/fliks-app/fliks/compare/v5.2.0...v5.2.1) (2026-10-30)


### Bug Fixes

* **android:** keep the current frame visible while a reload loads ([#2201](https://github.com/fliks-app/fliks/issues/2201)) ([6d94374](https://github.com/fliks-app/fliks/commit/6d943748df9f63c2b5b56bcd5eafd1f6d319e8ef))
* **desktop:** activate buttons with the enter key on linux ([#2197](https://github.com/fliks-app/fliks/issues/2197)) ([e572363](https://github.com/fliks-app/fliks/commit/e57236396bd18e6d777e3e7de68e6612f41eb17e))
* **desktop:** redraw the paused video frame after a resize on linux ([#2196](https://github.com/fliks-app/fliks/issues/2196)) ([aec91ea](https://github.com/fliks-app/fliks/commit/aec91ea8a3b174e99f4f7bbd628161bf88dd32c3))
* **player:** pause the old stream while a reload renegotiates ([#2199](https://github.com/fliks-app/fliks/issues/2199)) ([b2e1f1d](https://github.com/fliks-app/fliks/commit/b2e1f1d0691eae4894a7809d770477a444e655ab))
* **player:** take the top rung from the backend order, not the height ([#2198](https://github.com/fliks-app/fliks/issues/2198)) ([6859017](https://github.com/fliks-app/fliks/commit/68590172a0b060e2aeb9a0e80f9713f18a25c984))
* **tizen:** resolve none components before downlevelling oklch colours ([#2192](https://github.com/fliks-app/fliks/issues/2192)) ([88ff687](https://github.com/fliks-app/fliks/commit/88ff687fe6a9272cf79ec014ce458a7e61c22f10))

## [5.2.0](https://github.com/fliks-app/fliks/compare/v5.1.1...v5.2.0) (2026-10-30)


### Features

* **android:** pass AC3, E-AC3, DTS and TrueHD through to the AV receiver on TV ([#2028](https://github.com/fliks-app/fliks/issues/2028)) ([96b5a4d](https://github.com/fliks-app/fliks/commit/96b5a4d9a5ee39c48a9bf22b4cb508dc9a8ef6fb))
* **appletv:** add watch parties to the tvOS app ([#2050](https://github.com/fliks-app/fliks/issues/2050)) ([b3e4e0e](https://github.com/fliks-app/fliks/commit/b3e4e0ee377027780a00fe53879529cd24436cf6))
* **appletv:** show the party programme and proposals in the lobby ([#2110](https://github.com/fliks-app/fliks/issues/2110)) ([6f96074](https://github.com/fliks-app/fliks/commit/6f96074d7b6b125b2be128437ddeab26011f7460))
* **auth:** bind stream tokens to one media file and shorten them to 6 h ([#2024](https://github.com/fliks-app/fliks/issues/2024)) ([03da8a9](https://github.com/fliks-app/fliks/commit/03da8a92012b621f34a37c7ec0a26f312def4d43))
* **auth:** create the first admin from a setup page instead of a default password ([#2011](https://github.com/fliks-app/fliks/issues/2011)) ([1a6ae59](https://github.com/fliks-app/fliks/commit/1a6ae594e625069fe363acbb7075706c782dd4a2))
* **auth:** let admins choose who sees the login user list ([#2020](https://github.com/fliks-app/fliks/issues/2020)) ([d31cfe6](https://github.com/fliks-app/fliks/commit/d31cfe65857b2f39bb64ecc648b200cc33e4f4b5))
* **auth:** prompt quick-connect requests in a toast, cancel on leave ([#2119](https://github.com/fliks-app/fliks/issues/2119)) ([21dd35a](https://github.com/fliks-app/fliks/commit/21dd35a102bf3c12d9dea906f93e7b480caeccdf))
* **cast:** build the cast profile from the codecs the receiver reports ([#2019](https://github.com/fliks-app/fliks/issues/2019)) ([6ffba67](https://github.com/fliks-app/fliks/commit/6ffba679218b3e4c04875f150b76e946778e6ced))
* **cast:** draw the receiver progress bar with intro and credits bands ([#2176](https://github.com/fliks-app/fliks/issues/2176)) ([37ad087](https://github.com/fliks-app/fliks/commit/37ad08706377c09b614cb4592f81c30a6ba3615e))
* **cast:** edit the cast subtitle style live from the player panel ([#2172](https://github.com/fliks-app/fliks/issues/2172)) ([6b60f83](https://github.com/fliks-app/fliks/commit/6b60f83e0ef6c7757f9ca1df2db3c9474563e58d))
* **cast:** override the cast receiver app id from .env.local in dev builds ([#2168](https://github.com/fliks-app/fliks/issues/2168)) ([5df34cf](https://github.com/fliks-app/fliks/commit/5df34cf0430b9094e33cd7e831b1b773ccb44acb))
* **cast:** set the cast subtitle bottom margin from the player panel ([#2181](https://github.com/fliks-app/fliks/issues/2181)) ([6b70708](https://github.com/fliks-app/fliks/commit/6b70708414958c00c7b255bb1fc32bbf4b7f0837))
* **cast:** show a play/pause icon in the middle of the receiver ([#2183](https://github.com/fliks-app/fliks/issues/2183)) ([be86fd0](https://github.com/fliks-app/fliks/commit/be86fd00922eaae5f0823898e6809dad2337ee72))
* **cast:** show the episode label, markers and skip cues on cast ([#2166](https://github.com/fliks-app/fliks/issues/2166)) ([6b6e302](https://github.com/fliks-app/fliks/commit/6b6e302d8ad158665b7846c7b30af98d668dd23d))
* **client:** add a library media picker ([#2076](https://github.com/fliks-app/fliks/issues/2076)) ([a882f1d](https://github.com/fliks-app/fliks/commit/a882f1d953983fc8ba16bc69e7f02e192ff62c98))
* **desktop:** expose the playback to the Linux media session over MPRIS ([#2031](https://github.com/fliks-app/fliks/issues/2031)) ([20ff2d6](https://github.com/fliks-app/fliks/commit/20ff2d673360da1fada327632283b39b0056352a))
* **desktop:** publish the linux client to an apt repository ([#2180](https://github.com/fliks-app/fliks/issues/2180)) ([2233388](https://github.com/fliks-app/fliks/commit/2233388ea1abff4a96cf62c3677503052b75ccfd))
* **desktop:** publish the linux client to the snap store ([#2188](https://github.com/fliks-app/fliks/issues/2188)) ([defac82](https://github.com/fliks-app/fliks/commit/defac8207334adc3267f4a080c55b8016ca0d6df))
* **desktop:** publish the playback rate and take scrubbing from the OS media controls ([#2067](https://github.com/fliks-app/fliks/issues/2067)) ([47e6b2f](https://github.com/fliks-app/fliks/commit/47e6b2fe2c93b1e7b01c06f150a711bcac049338))
* **desktop:** resume the cast session after an app restart ([#2171](https://github.com/fliks-app/fliks/issues/2171)) ([9940f72](https://github.com/fliks-app/fliks/commit/9940f72e046b1e539f7ae3db096f1af8dc8b6bbe))
* **desktop:** run natively on Wayland with a self-drawn title bar ([#2177](https://github.com/fliks-app/fliks/issues/2177)) ([fe40300](https://github.com/fliks-app/fliks/commit/fe40300de31ba4cc6858f6a0bfd6f049d8d93251)), closes [#1942](https://github.com/fliks-app/fliks/issues/1942)
* **desktop:** show the playback in macOS Now Playing and take its remote commands ([#2044](https://github.com/fliks-app/fliks/issues/2044)) ([ec406b5](https://github.com/fliks-app/fliks/commit/ec406b5aacc964fe39b606fa90158e0073d4bfae))
* **desktop:** show the playback in Windows media controls ([#2057](https://github.com/fliks-app/fliks/issues/2057)) ([138f5f4](https://github.com/fliks-app/fliks/commit/138f5f4bf7662aae43ec691e0c557c5d47de3dc6))
* **engine:** generate the engine token at first start ([#2012](https://github.com/fliks-app/fliks/issues/2012)) ([689ad83](https://github.com/fliks-app/fliks/commit/689ad83d0bdb6dcd809da5c464a5a6ae20850f8d))
* **events:** open the SSE stream with a one-time ticket instead of the access token ([#2026](https://github.com/fliks-app/fliks/issues/2026)) ([1613b11](https://github.com/fliks-app/fliks/commit/1613b11ee1bc8e53436ea9c24efe8f9c9ac45bc9))
* **ingest:** accept webm, m4v, mpg, mpeg, ogm and mts video files ([#1966](https://github.com/fliks-app/fliks/issues/1966)) ([aab6abf](https://github.com/fliks-app/fliks/commit/aab6abfb01d6c390ec979c37634e9960e0212327))
* **party:** add voice chat, cast members, share and calendar ([#1961](https://github.com/fliks-app/fliks/issues/1961)) ([970c080](https://github.com/fliks-app/fliks/commit/970c080bcd52bf0807411621df48d13df9034daa))
* **party:** add watch parties with synced playback and chat ([#1958](https://github.com/fliks-app/fliks/issues/1958)) ([deaf540](https://github.com/fliks-app/fliks/commit/deaf540d939cc94c4c396c8ba7ec1911c0596338))
* **party:** bring the lobby chat and voice back to the party page ([#2095](https://github.com/fliks-app/fliks/issues/2095)) ([366b935](https://github.com/fliks-app/fliks/commit/366b935c71f17c709db3c4ff2b433423d67d888f))
* **party:** create a party without a film and let the host pick it on the page ([#2099](https://github.com/fliks-app/fliks/issues/2099)) ([c7c6a85](https://github.com/fliks-app/fliks/commit/c7c6a85b8a3c49d63cf30fa806a00577866fed3e))
* **party:** edit the party programme on its page ([#2106](https://github.com/fliks-app/fliks/issues/2106)) ([3cc0f4a](https://github.com/fliks-app/fliks/commit/3cc0f4a619205a6c7ea33607457b927565ced649))
* **party:** film proposals and votes while the party is scheduled ([#2100](https://github.com/fliks-app/fliks/issues/2100)) ([1853e4e](https://github.com/fliks-app/fliks/commit/1853e4ed0d4d154f76bad8e5df449027106b228d))
* **party:** give each party one programme that replaces the derived queue ([#2102](https://github.com/fliks-app/fliks/issues/2102)) ([d444d35](https://github.com/fliks-app/fliks/commit/d444d35f211a60b56ca1eba1cf3d54a007c6611c))
* **party:** let an invitee decline a watch party ([#2064](https://github.com/fliks-app/fliks/issues/2064)) ([f3bd4bf](https://github.com/fliks-app/fliks/commit/f3bd4bf10ac553ced72bb2e3d4091e48e51c4eca))
* **party:** let anyone leave a party and have the host's leave end it ([#2049](https://github.com/fliks-app/fliks/issues/2049)) ([a229af8](https://github.com/fliks-app/fliks/commit/a229af8d8b3073fe03717796900565a640ad89ab))
* **party:** let the host end a live party for everyone ([#2048](https://github.com/fliks-app/fliks/issues/2048)) ([59769aa](https://github.com/fliks-app/fliks/commit/59769aa6dbff33da370279384660de037f6dabb5))
* **party:** open the room from creation and keep the chat in the database ([#2098](https://github.com/fliks-app/fliks/issues/2098)) ([1e8fccd](https://github.com/fliks-app/fliks/commit/1e8fccd24e8e56eb04a1ef20bd4c638e74eb08a6))
* **party:** play the film as soon as everyone has loaded when the host starts ([#2075](https://github.com/fliks-app/fliks/issues/2075)) ([3baa372](https://github.com/fliks-app/fliks/commit/3baa372492e9080810f311a4857d47b8ad755610))
* **party:** player panel rework, server-driven queue and review fixes ([#1974](https://github.com/fliks-app/fliks/issues/1974)) ([6e25e0a](https://github.com/fliks-app/fliks/commit/6e25e0a6d843f20b4ce32c8fca74aa794789c084))
* **party:** press-to-talk mic, kept focus and party page fixes ([#2074](https://github.com/fliks-app/fliks/issues/2074)) ([86f9b99](https://github.com/fliks-app/fliks/commit/86f9b99b06d760128175db56953f084ec0765c67))
* **party:** proposals and votes on the party page ([#2101](https://github.com/fliks-app/fliks/issues/2101)) ([c8d3d76](https://github.com/fliks-app/fliks/commit/c8d3d769e5318a0750a229212b788a8d08c61d79))
* **party:** rework the picker, roles, public parties and covers ([#2125](https://github.com/fliks-app/fliks/issues/2125)) ([f5af8ca](https://github.com/fliks-app/fliks/commit/f5af8ca2202a11d993e6ad5caf4899e07b052355))
* **party:** ship the watch party device-test fixes ([#2120](https://github.com/fliks-app/fliks/issues/2120)) ([34a3542](https://github.com/fliks-app/fliks/commit/34a35420a503421dafcca6d6f2506e3b71e9300b))
* **party:** split the room from the playback and allow a party without a film ([#2097](https://github.com/fliks-app/fliks/issues/2097)) ([fb5e19d](https://github.com/fliks-app/fliks/commit/fb5e19d3d2b6eecf47dff0bca5041ba002331cae))
* **server:** bind the image's server to loopback ([#2022](https://github.com/fliks-app/fliks/issues/2022)) ([b5c20eb](https://github.com/fliks-app/fliks/commit/b5c20ebd7068db861123554c952aa0a22a5fd9a8))
* **server:** serve the SPA with a report-only content security policy ([#2023](https://github.com/fliks-app/fliks/issues/2023)) ([8fb9d2d](https://github.com/fliks-app/fliks/commit/8fb9d2d46dbef73abbaa1a5c4d7f0bea41a4ca33))
* **streaming:** burn in external image subtitles ([#2038](https://github.com/fliks-app/fliks/issues/2038)) ([97d26ca](https://github.com/fliks-app/fliks/commit/97d26ca0a08ce70b8eb0d94b327b867d0f02129b))
* **streaming:** retire the old session inside playback-info on a switch ([#2032](https://github.com/fliks-app/fliks/issues/2032)) ([28b2450](https://github.com/fliks-app/fliks/commit/28b2450d5a1bf169fafd2c0002e111dd2fa6a0d7))
* **streaming:** transcode interlaced sources ([#2104](https://github.com/fliks-app/fliks/issues/2104)) ([9de00ea](https://github.com/fliks-app/fliks/commit/9de00eac472a1f4d4ec580301af7f1f4067bf43e))
* **streams:** list download sessions in their own section ([#1963](https://github.com/fliks-app/fliks/issues/1963)) ([b8e82a4](https://github.com/fliks-app/fliks/commit/b8e82a457f581facba7524cc11acae110babe635))
* **subtitles:** burn in styled ASS/SSA on clients that cannot render it ([#2041](https://github.com/fliks-app/fliks/issues/2041)) ([1974201](https://github.com/fliks-app/fliks/commit/1974201a51e574d38c531de3edeafd54df0a52bc))


### Bug Fixes

* **android:** honor the preferred audio language and ABR start bandwidth ([#2015](https://github.com/fliks-app/fliks/issues/2015)) ([0e332cc](https://github.com/fliks-app/fliks/commit/0e332cc1aecc6a7293e72157ae22b301bd849287)), closes [#323](https://github.com/fliks-app/fliks/issues/323)
* **android:** release the native player when the activity is destroyed ([#2014](https://github.com/fliks-app/fliks/issues/2014)) ([fd2fff2](https://github.com/fliks-app/fliks/commit/fd2fff2bcab1cab8acb81c599e6eec6ba32faf01))
* **appletv:** address the watch party review findings ([#2144](https://github.com/fliks-app/fliks/issues/2144)) ([4dedbaf](https://github.com/fliks-app/fliks/commit/4dedbaf37642fc4d7a75d0a410d92fb5daeb8cea))
* **appletv:** hold a playback audio session while a video plays ([#2060](https://github.com/fliks-app/fliks/issues/2060)) ([3cb3a98](https://github.com/fliks-app/fliks/commit/3cb3a9897b80b4955925205272ff98d60278551e))
* **appletv:** inherit the shell environment in the party pages ([#2054](https://github.com/fliks-app/fliks/issues/2054)) ([10220f7](https://github.com/fliks-app/fliks/commit/10220f7972c2f3c4028d46381ed3b8d834df3966))
* **appletv:** keep the Home parties rail and use menus in the schedule picker ([#2156](https://github.com/fliks-app/fliks/issues/2156)) ([fc89545](https://github.com/fliks-app/fliks/commit/fc89545828024a622b0233b817d9a50a4341b6b0))
* **appletv:** sign out at once and revoke the session in the background ([#2151](https://github.com/fliks-app/fliks/issues/2151)) ([cf367be](https://github.com/fliks-app/fliks/commit/cf367beaf39c3eceef35695fdf84ae80147c86fa))
* **auth:** close the 5.2 review findings on login, client address and tokens ([#2157](https://github.com/fliks-app/fliks/issues/2157)) ([7c07d30](https://github.com/fliks-app/fliks/commit/7c07d307b4b5cdd57c7b234c52fe518458f7b46c))
* **auth:** limit failed logins per address and username ([#1992](https://github.com/fliks-app/fliks/issues/1992)) ([8b71dbd](https://github.com/fliks-app/fliks/commit/8b71dbd4747fce2cee85cca022cbbbac5ad7d7d4))
* **auth:** mint an unbound stream token for an empty body with a JSON type ([#2047](https://github.com/fliks-app/fliks/issues/2047)) ([e254252](https://github.com/fliks-app/fliks/commit/e254252b1bb6d672900eae9057ce9f8028a21b26))
* **cast:** adopt the receiver session a reloaded web tab auto-joins ([#2000](https://github.com/fliks-app/fliks/issues/2000)) ([5491e1a](https://github.com/fliks-app/fliks/commit/5491e1a2d53ce954f371639a88b7778e83b0af2f))
* **cast:** draw the receiver's subtitles in its own layer ([#2190](https://github.com/fliks-app/fliks/issues/2190)) ([9b51874](https://github.com/fliks-app/fliks/commit/9b51874d3e8acbfb7e789d79739c98e98056ed98))
* **cast:** follow the adopted item in the url and re-adopt the desktop session ([#2160](https://github.com/fliks-app/fliks/issues/2160)) ([4a4d1aa](https://github.com/fliks-app/fliks/commit/4a4d1aa7d3400ddd4a5fd08d1e59cd487a879c32))
* **cast:** lift the receiver captions just above the bar text ([#2191](https://github.com/fliks-app/fliks/issues/2191)) ([c898ad3](https://github.com/fliks-app/fliks/commit/c898ad377f12a25591fa249ffb578b017b08203f))
* **cast:** serialize receiver reloads and stop the old session after the LOAD ([#1999](https://github.com/fliks-app/fliks/issues/1999)) ([58a9ffe](https://github.com/fliks-app/fliks/commit/58a9ffea819bef9255efdde886a7a747c42d8f97))
* **cast:** show the queue while casting and follow the receiver's media ([#2175](https://github.com/fliks-app/fliks/issues/2175)) ([c95e56e](https://github.com/fliks-app/fliks/commit/c95e56e78d3f8ed10104811f6a3c9d832b747cb5))
* **cast:** signal the end of the media and let the idle timeout close the receiver ([#2001](https://github.com/fliks-app/fliks/issues/2001)) ([1e0483c](https://github.com/fliks-app/fliks/commit/1e0483cb692a71cb8e937ae209d80eefd8d2d537))
* **cleanup:** hide dates of candidates under a disabled rule ([#1962](https://github.com/fliks-app/fliks/issues/1962)) ([4234997](https://github.com/fliks-app/fliks/commit/4234997b8a7be0dd3a7f56bfc78822d13e996fda))
* **client:** give the flush modal header the standard top padding ([#2122](https://github.com/fliks-app/fliks/issues/2122)) ([57de0da](https://github.com/fliks-app/fliks/commit/57de0da204a7d45937995869b03950a6562c0447))
* **client:** keep modals clear of the Android status and gesture bars ([#2103](https://github.com/fliks-app/fliks/issues/2103)) ([02ed0ef](https://github.com/fliks-app/fliks/commit/02ed0efee4af2d57c3fa3093bdf3084b981d853a))
* **client:** keyboard, focus and party fixes for the player and spatial nav ([#2132](https://github.com/fliks-app/fliks/issues/2132)) ([f96f9e0](https://github.com/fliks-app/fliks/commit/f96f9e09504e5f15a093e31ed8c181bd6ac4abab))
* **client:** leave an unreachable server to the chip, not to toasts ([#2153](https://github.com/fliks-app/fliks/issues/2153)) ([cb8ecb5](https://github.com/fliks-app/fliks/commit/cb8ecb586cac12a80ed394446fc3d56e92038174))
* **client:** load the randomUUID polyfill from main.ts ([f634351](https://github.com/fliks-app/fliks/commit/f634351adbc3bbb8b50a864c6f9a0af84a6e17f5))
* **client:** polyfill crypto.randomUUID on plain http and toast uncaught errors ([#2112](https://github.com/fliks-app/fliks/issues/2112)) ([06a2006](https://github.com/fliks-app/fliks/commit/06a2006a976805eee2f2a7aa4a09d3cb59ea3da2))
* **client:** register the Immersive plugin once and use shaka preferredAudio ([#2123](https://github.com/fliks-app/fliks/issues/2123)) ([c0ccd03](https://github.com/fliks-app/fliks/commit/c0ccd03e6de1713ee2620f89238d7bae2197aeef))
* **client:** validate the first admin's password, quiet the setup probe, small fixes ([#2152](https://github.com/fliks-app/fliks/issues/2152)) ([02b8bf0](https://github.com/fliks-app/fliks/commit/02b8bf079e30f00ea0c8885ec8704951ebdb5125))
* **csp:** enforce the policy on the SPA and stop the build inlining a script ([#2068](https://github.com/fliks-app/fliks/issues/2068)) ([25f69c8](https://github.com/fliks-app/fliks/commit/25f69c829714a48da300c2d2aa5042276460176f))
* **deps:** bump brace-expansion and proxy-addr past their advisories ([#2072](https://github.com/fliks-app/fliks/issues/2072)) ([7e9de85](https://github.com/fliks-app/fliks/commit/7e9de85237879bec2cd2f9cc18f531a827478f37))
* **desktop:** bind the bundled server to loopback ([#2025](https://github.com/fliks-app/fliks/issues/2025)) ([da9981c](https://github.com/fliks-app/fliks/commit/da9981c706a3b45a3cd51ce73b3b8c96c0878b97))
* **desktop:** forward every Linux key with its modifiers to the UI ([#2006](https://github.com/fliks-app/fliks/issues/2006)) ([3e30ad6](https://github.com/fliks-app/fliks/commit/3e30ad60e52af7e79f3b8444613a501638446603))
* **desktop:** harden the calendar handoff and withdraw the OS media session ([#2147](https://github.com/fliks-app/fliks/issues/2147)) ([feb24ed](https://github.com/fliks-app/fliks/commit/feb24edde952d064b4809f988df2d60530866a01))
* **desktop:** keep the cast volume slider on the device volume ([#2165](https://github.com/fliks-app/fliks/issues/2165)) ([8359a1f](https://github.com/fliks-app/fliks/commit/8359a1f801e7f8138932f4640ca7d47588ad6667))
* **desktop:** release the wake lock, reset speed, keep partial downloads ([#1981](https://github.com/fliks-app/fliks/issues/1981)) ([7eb8daa](https://github.com/fliks-app/fliks/commit/7eb8daac6a930bee8566864671fa9baa29df7ca1))
* **desktop:** reopen a load whose connection drops before the first frame ([#2105](https://github.com/fliks-app/fliks/issues/2105)) ([643d656](https://github.com/fliks-app/fliks/commit/643d6564d2ad7df85ed7c1aaeb18877947e63e34))
* **desktop:** replace the abandoned dbus-next with dbus-native ([#2073](https://github.com/fliks-app/fliks/issues/2073)) ([61a9326](https://github.com/fliks-app/fliks/commit/61a93261748698798b05a7329c691260188ba77f))
* **desktop:** restore the standard macOS application menu ([#2055](https://github.com/fliks-app/fliks/issues/2055)) ([9fc5d69](https://github.com/fliks-app/fliks/commit/9fc5d69112dc09bf1218905d55b35fa87ee08f3c))
* **desktop:** save the position and stop the session when the window closes ([#2007](https://github.com/fliks-app/fliks/issues/2007)) ([ac4e15c](https://github.com/fliks-app/fliks/commit/ac4e15c941af9a717551741b2e64f0ad35d38182))
* **desktop:** send MPRIS actions as Electron media key codes ([#2045](https://github.com/fliks-app/fliks/issues/2045)) ([352cab3](https://github.com/fliks-app/fliks/commit/352cab3a84378879f26c4a761a52988fb67fbd5c))
* **desktop:** stop playback and reload the UI when the renderer crashes ([#2056](https://github.com/fliks-app/fliks/issues/2056)) ([5907b19](https://github.com/fliks-app/fliks/commit/5907b191d875d0d4316f87cd9ef2110d2c24ffc5))
* **desktop:** turn off mpv's own media controls on Windows ([#2071](https://github.com/fliks-app/fliks/issues/2071)) ([7c7c36f](https://github.com/fliks-app/fliks/commit/7c7c36f4940e876e01b245baf46007e8d6f6aa1d))
* **device-profile:** declare the codecs and containers mpv decodes on desktop ([#1967](https://github.com/fliks-app/fliks/issues/1967)) ([2ee909d](https://github.com/fliks-app/fliks/commit/2ee909d10cf9d16b1f9ef5e0ca345778f92f4efc))
* **device-profile:** probe H.264 level 4.2 with its full avc1 codec string ([#1965](https://github.com/fliks-app/fliks/issues/1965)) ([a005480](https://github.com/fliks-app/fliks/commit/a0054804e297c62d9224d52576cdb62830d31729))
* **dev:** make the client's .angular tmpfs writable by the container user ([#2179](https://github.com/fliks-app/fliks/issues/2179)) ([c14813a](https://github.com/fliks-app/fliks/commit/c14813a991e5744897d3050ee62d17e267d690a8))
* **engine:** close a session whose open answer cannot be read, skip bad SSE frames ([#1973](https://github.com/fliks-app/fliks/issues/1973)) ([c393015](https://github.com/fliks-app/fliks/commit/c393015c2cf566b9a652655483207be384f0fdc3))
* **ingest:** close the 5.2 review findings on rescan and playback-info ([#2159](https://github.com/fliks-app/fliks/issues/2159)) ([83236e4](https://github.com/fliks-app/fliks/commit/83236e4e978c3382e87cdd3593f30b535f828240))
* **ingest:** refuse to import a file whose data ends before its duration ([#2162](https://github.com/fliks-app/fliks/issues/2162)) ([bcde350](https://github.com/fliks-app/fliks/commit/bcde350566e2173957a6813cedc35115f299ab8e))
* **ingest:** settle imported media one at a time ([#2003](https://github.com/fliks-app/fliks/issues/2003)) ([613aeea](https://github.com/fliks-app/fliks/commit/613aeeabd313f9b748646f584d9e2ef1664a8813))
* **ingest:** store the carried-over scan before the import returns ([#2174](https://github.com/fliks-app/fliks/issues/2174)) ([d4557d0](https://github.com/fliks-app/fliks/commit/d4557d0ef5a1a71aa5d180d106931f288ce5bbb4))
* **ios:** drop the swipe-back overlay as soon as the page is ready ([#2143](https://github.com/fliks-app/fliks/issues/2143)) ([aa8d1c3](https://github.com/fliks-app/fliks/commit/aa8d1c3ccabd6d288c244ef44c4d8733d346c699))
* **ios:** release the audio session, keep the heartbeat alive, honour voice and language ([#2069](https://github.com/fliks-app/fliks/issues/2069)) ([f58550d](https://github.com/fliks-app/fliks/commit/f58550d924166af9a66e46b772fa9210f8db52d9))
* **layout:** drop the phone dock in landscape for the topbar menu ([#2115](https://github.com/fliks-app/fliks/issues/2115)) ([9c87002](https://github.com/fliks-app/fliks/commit/9c870025be43f782ee0dba0b9b992a8165570a7b))
* **library:** drop the grid view param on servers older than 5.2 ([#2052](https://github.com/fliks-app/fliks/issues/2052)) ([6589147](https://github.com/fliks-app/fliks/commit/658914780bd184610d967f8893cc9093403fb93d))
* **live-tv:** re-tune the channel when the engine session is reaped ([#1968](https://github.com/fliks-app/fliks/issues/1968)) ([80a4cc9](https://github.com/fliks-app/fliks/commit/80a4cc9633980b6a8f20d64cb92586d73f5966d0))
* **livetv:** stop vetting admin-configured sources and relay catalogue logos ([#2155](https://github.com/fliks-app/fliks/issues/2155)) ([0c6992f](https://github.com/fliks-app/fliks/commit/0c6992ff28238fbbe3db7232a6b33dfb44d1f179))
* **livetv:** vet guide urls the playlist provider chose ([#1985](https://github.com/fliks-app/fliks/issues/1985)) ([730ce94](https://github.com/fliks-app/fliks/commit/730ce94a546e814a82cf11a984eaea6cc86dac6d))
* **livetv:** vet the stream urls the playlist provider chose ([#1996](https://github.com/fliks-app/fliks/issues/1996)) ([fb5103f](https://github.com/fliks-app/fliks/commit/fb5103fca50227c63ea9e536991c2cdbf188b6a7))
* **navigation:** arm the page slide on click, not pointerup ([#2140](https://github.com/fliks-app/fliks/issues/2140)) ([14a2de4](https://github.com/fliks-app/fliks/commit/14a2de4ad1d3076a8e8970e49cfeb905adae9121))
* **parity:** migrate the scenario template after loading base.sql ([#1990](https://github.com/fliks-app/fliks/issues/1990)) ([d9a9284](https://github.com/fliks-app/fliks/commit/d9a9284744035f0e0899a81f2a4f9f05fcc1766c))
* **party:** close the 5.2 review findings on the server ([#2145](https://github.com/fliks-app/fliks/issues/2145)) ([162138e](https://github.com/fliks-app/fliks/commit/162138e6992b60a4e43300da8403843d9ca4979c))
* **party:** close the 5.2 review findings on the web client ([#2146](https://github.com/fliks-app/fliks/issues/2146)) ([4e37c66](https://github.com/fliks-app/fliks/commit/4e37c66ec8331d838f2383dd4fb6c2f97db689d9))
* **party:** close the review findings on the programme, the start and the lobby host ([#2107](https://github.com/fliks-app/fliks/issues/2107)) ([7cf96b0](https://github.com/fliks-app/fliks/commit/7cf96b0eafecdf2786b02a9f84239a69691de6a2))
* **party:** close the web client review findings on the lobby, programme and home ([#2108](https://github.com/fliks-app/fliks/issues/2108)) ([9829d24](https://github.com/fliks-app/fliks/commit/9829d246266b4aadca6cb9b41dccf16e2118b93a))
* **party:** drag the programme off TV only, arrows on TV only ([#2124](https://github.com/fliks-app/fliks/issues/2124)) ([f1e3f73](https://github.com/fliks-app/fliks/commit/f1e3f7333679b1eeff3f75b2bb48bca4a0f57b1c))
* **party:** hide watch parties on servers older than 5.2 ([#2051](https://github.com/fliks-app/fliks/issues/2051)) ([831bad6](https://github.com/fliks-app/fliks/commit/831bad63cf48f223ebbefdbc64ba4ef0e973f4f9))
* **party:** keep the reaction row open by default and stop double taps opening the controls ([#2066](https://github.com/fliks-app/fliks/issues/2066)) ([037dea5](https://github.com/fliks-app/fliks/commit/037dea52cf6809640838ee04b35901c481103abe))
* **party:** return the host's open party instead of creating a duplicate ([#2053](https://github.com/fliks-app/fliks/issues/2053)) ([d7f1b79](https://github.com/fliks-app/fliks/commit/d7f1b79b51b554d991fb1f39e2be32ad6d49f5d3))
* **party:** revoke guests on token regeneration and kick, stop naming hidden items ([#1989](https://github.com/fliks-app/fliks/issues/1989)) ([7aa5e6c](https://github.com/fliks-app/fliks/commit/7aa5e6c6a25a7fe56e572100272315af1d27f328))
* **party:** size the drift tolerance to the engine's position precision ([#1980](https://github.com/fliks-app/fliks/issues/1980)) ([c284273](https://github.com/fliks-app/fliks/commit/c2842736fd07a71f9011ff71cdca3ed17994a431))
* **party:** take a create's clock after the dedupe lock ([#2109](https://github.com/fliks-app/fliks/issues/2109)) ([8a42acd](https://github.com/fliks-app/fliks/commit/8a42acd7ef8b5146fc385a08b29016a88e8cf9a4))
* **party:** tidy the lobby voice and chat, and size the bottom reserve to the real dock ([#2121](https://github.com/fliks-app/fliks/issues/2121)) ([f489fa6](https://github.com/fliks-app/fliks/commit/f489fa6c89803b76daea673d2d432604340cd904))
* **playback:** accept a file-bound stream token on the heartbeat route ([#2070](https://github.com/fliks-app/fliks/issues/2070)) ([f3d9ce2](https://github.com/fliks-app/fliks/commit/f3d9ce223333b99767290396b2f6b951ee393d46))
* **playback:** claim extra sample entries from each platform's answer ([#2137](https://github.com/fliks-app/fliks/issues/2137)) ([98736fc](https://github.com/fliks-app/fliks/commit/98736fcfe569c214a60b46c0e146139dc78fe87b))
* **playback:** handoff follow-ups for remote devices and tvOS ([#2189](https://github.com/fliks-app/fliks/issues/2189)) ([8dd9dd4](https://github.com/fliks-app/fliks/commit/8dd9dd4be18e9554502c122231b2961ca7add5cb))
* **playback:** keep the playback state across every output handoff ([#2185](https://github.com/fliks-app/fliks/issues/2185)) ([48d6c8a](https://github.com/fliks-app/fliks/commit/48d6c8ab7e90de40dd75afb2a955d4e6c461b081))
* **playback:** link the history row to the file a session opens ([#2118](https://github.com/fliks-app/fliks/issues/2118)) ([1f15aec](https://github.com/fliks-app/fliks/commit/1f15aec144a5aec6675882121ef6ce2100ca711e))
* **player:** build the series queue when the player opens on a cast output ([#2182](https://github.com/fliks-app/fliks/issues/2182)) ([0020b81](https://github.com/fliks-app/fliks/commit/0020b81cd20cfab33430efb0dbe22a713b86711b))
* **player:** carry startAt in every reload and track its load window ([#2040](https://github.com/fliks-app/fliks/issues/2040)) ([fb3f8d0](https://github.com/fliks-app/fliks/commit/fb3f8d06d3206ee19a5c9a658fb0ea83997b4e50))
* **player:** follow the output's item and keep local launches single ([#2149](https://github.com/fliks-app/fliks/issues/2149)) ([7e21647](https://github.com/fliks-app/fliks/commit/7e2164722fe4a6150e4e40d3df98d7b0a83d3c7e))
* **player:** handle remote media keys on tv ([#1979](https://github.com/fliks-app/fliks/issues/1979)) ([c4662aa](https://github.com/fliks-app/fliks/commit/c4662aaea5c50fbfa5c7644bd29db766813a28e5))
* **player:** keep the position heartbeat alive in the background ([#2016](https://github.com/fliks-app/fliks/issues/2016)) ([1511c8f](https://github.com/fliks-app/fliks/commit/1511c8ff259782a2d8fb5ef8043831a0c4b74c22))
* **player:** native pause, rate and resume fixes on Android, iOS, tvOS ([#1983](https://github.com/fliks-app/fliks/issues/1983)) ([acf37f2](https://github.com/fliks-app/fliks/commit/acf37f25ac2d553c8d51e8865220fa8583261a34))
* **player:** remember the top quality pick as best, not as a literal rung ([#2042](https://github.com/fliks-app/fliks/issues/2042)) ([6d921bd](https://github.com/fliks-app/fliks/commit/6d921bdfef141e71667746c62cb6a26ea5c2220f))
* **player:** render subtitle cues as DOM nodes, never as parsed html ([#1982](https://github.com/fliks-app/fliks/issues/1982)) ([2d24d43](https://github.com/fliks-app/fliks/commit/2d24d43f9b1320d2e4556edcf4706fc0fd7b224b))
* **player:** replay a quality or audio pick made during a running reload ([#1975](https://github.com/fliks-app/fliks/issues/1975)) ([8ba0328](https://github.com/fliks-app/fliks/commit/8ba03289d65d7626ab9ef8f62e60bd67960b1de1))
* **player:** resume after a network drop instead of keeping a phantom pause ([#2009](https://github.com/fliks-app/fliks/issues/2009)) ([cbe1384](https://github.com/fliks-app/fliks/commit/cbe13848a3a7a79e46308cb474de34bf9fa71a8b))
* **player:** retry the stream-token mint and fail the load when it still fails ([#1977](https://github.com/fliks-app/fliks/issues/1977)) ([b9d2c62](https://github.com/fliks-app/fliks/commit/b9d2c626ab886afec7133aabeefac2d9d8eb137e))
* **player:** transcode audio the device fails to decode, report it in qoe ([#2116](https://github.com/fliks-app/fliks/issues/2116)) ([afa2982](https://github.com/fliks-app/fliks/commit/afa2982101da22fda6364855b3c69c317a45f851))
* **player:** wait for connectivity before spending recovery attempts ([#1969](https://github.com/fliks-app/fliks/issues/1969)) ([6c29191](https://github.com/fliks-app/fliks/commit/6c291912240067be310aa07211e06a56030a2f2a))
* **plugins:** bound an archive download by idle time, not 30 s in all ([#2002](https://github.com/fliks-app/fliks/issues/2002)) ([379cd79](https://github.com/fliks-app/fliks/commit/379cd792ad5204c6d150aeab977b4be39254f0f3))
* **plugins:** close the 5.2 review findings ([#2150](https://github.com/fliks-app/fliks/issues/2150)) ([1604720](https://github.com/fliks-app/fliks/commit/16047200cd3d6aae3498687e960aea08092ba577))
* **plugins:** drop a plugin db connection once its query was cancelled ([#2061](https://github.com/fliks-app/fliks/issues/2061)) ([b8fa8ff](https://github.com/fliks-app/fliks/commit/b8fa8ffbb5034b0cee4cfaf77f9f8dbfdb71900c))
* **plugins:** keep the schema and data on uninstall unless asked ([#2010](https://github.com/fliks-app/fliks/issues/2010)) ([516eeb8](https://github.com/fliks-app/fliks/commit/516eeb885fc3463d95b7f1d63b9f0b4ca640330f))
* **plugins:** mask secret settings in the plugin export ([#2018](https://github.com/fliks-app/fliks/issues/2018)) ([80885d3](https://github.com/fliks-app/fliks/commit/80885d3b18ac47456d570cdfa15163e8327e67c7))
* **plugins:** persist plugin data and calm health, claimer and memory limits ([#1997](https://github.com/fliks-app/fliks/issues/1997)) ([ac392b0](https://github.com/fliks-app/fliks/commit/ac392b079a5197bc8cb1ce3b93c7b6ef2d99208a))
* **plugins:** require a trusted signature, keep the signer on upgrade, cap sql results ([#1988](https://github.com/fliks-app/fliks/issues/1988)) ([85fb633](https://github.com/fliks-app/fliks/commit/85fb6332fae5c962f0c30e83ff3f3087a00fc716))
* **plugins:** roll back a failed auto-update and hold new scopes for an admin ([#1998](https://github.com/fliks-app/fliks/issues/1998)) ([d455abe](https://github.com/fliks-app/fliks/commit/d455abe87a6916b7021dc6d72990c96c824edd95))
* **stream:** scan sources at import and keep the engine's open-time scan ([#2134](https://github.com/fliks-app/fliks/issues/2134)) ([17694d6](https://github.com/fliks-app/fliks/commit/17694d672a1cfef36b1f591795ffd61206e57396))
* **tv:** unlock the seekbar on a rejected seek and park playback when the app hides ([#2004](https://github.com/fliks-app/fliks/issues/2004)) ([8ed9d33](https://github.com/fliks-app/fliks/commit/8ed9d33c2c52008350fcd71797fd2e08c1cf69ed))


### Performance Improvements

* **desktop:** drive libmpv asynchronously on Linux ([#2030](https://github.com/fliks-app/fliks/issues/2030)) ([fb616fe](https://github.com/fliks-app/fliks/commit/fb616fef2800d6cb195ac73b0c3f9a62100c9fb3))
* **ingest:** skip unchanged files on rescan and unblock async workers ([#1995](https://github.com/fliks-app/fliks/issues/1995)) ([5313d78](https://github.com/fliks-app/fliks/commit/5313d7881cff74562e08566b64e21bba78fd6033))
* **library:** slim grid projection and lazy person details ([#1994](https://github.com/fliks-app/fliks/issues/1994)) ([d4a2303](https://github.com/fliks-app/fliks/commit/d4a2303d3b65361f5e9e5e69bf6ba1d9a48ee321))
* **playback-info:** overlap the open with the reads and return the start ([#1972](https://github.com/fliks-app/fliks/issues/1972)) ([fa87878](https://github.com/fliks-app/fliks/commit/fa8787845aa2b197ccb98472628b1036c12c0586))
* **rescan:** resolve episodes in memory and batch the writes ([#2008](https://github.com/fliks-app/fliks/issues/2008)) ([30aaf52](https://github.com/fliks-app/fliks/commit/30aaf529605c46784e6e1355666aa0792b5a1572))
* **stream:** open the film's session only after the pre-roll when a plugin supplies one ([#2065](https://github.com/fliks-app/fliks/issues/2065)) ([ba1fde1](https://github.com/fliks-app/fliks/commit/ba1fde11441438eda5e11f2cb0eef97e71daf6fc))


### Reverts

* "ci: add an always-running gate job for required checks ([#2077](https://github.com/fliks-app/fliks/issues/2077))" ([#2093](https://github.com/fliks-app/fliks/issues/2093)) ([ca04dcc](https://github.com/fliks-app/fliks/commit/ca04dcc8ae0dc36653302960931f672a08582d3c))

## [5.1.1](https://github.com/fliks-app/fliks/compare/v5.1.0...v5.1.1) (2026-10-23)


### Performance Improvements

* **client:** stop duplicate API reads on cached-page returns ([#1954](https://github.com/fliks-app/fliks/issues/1954)) ([6a58d79](https://github.com/fliks-app/fliks/commit/6a58d79e9508a7630a22f725b427e5b7704d9fcb))
* **images:** store a 500px medium avatar for persons ([#1956](https://github.com/fliks-app/fliks/issues/1956)) ([ecb3ac9](https://github.com/fliks-app/fliks/commit/ecb3ac9a90d306b5e88ff0fef3c7ab2fe9eee0d3))
* **server:** compress API and static responses ([#1955](https://github.com/fliks-app/fliks/issues/1955)) ([7ff3c04](https://github.com/fliks-app/fliks/commit/7ff3c04568aa65f2b16692d971d017a7b86244ac))

## [5.1.0](https://github.com/fliks-app/fliks/compare/v5.0.0...v5.1.0) (2026-10-22)


### Features

* **android:** richer download notification with titles, time left and actions ([#1928](https://github.com/fliks-app/fliks/issues/1928)) ([64bf283](https://github.com/fliks-app/fliks/commit/64bf2830fa3c8887bde4a6743f9536843e9cfa08))
* **cleanup:** add library cleanup rules with a leaving-soon list ([#1863](https://github.com/fliks-app/fliks/issues/1863)) ([f084fce](https://github.com/fliks-app/fliks/commit/f084fcedade9455f9dea15dd4b1cbd237f6fac9f))
* **cleanup:** add play history and play-count criteria ([#1870](https://github.com/fliks-app/fliks/issues/1870)) ([a01c472](https://github.com/fliks-app/fliks/commit/a01c472129b6bec41ca1518bbe2b3f7108a056c4))
* **cleanup:** add season and episode level rules ([#1868](https://github.com/fliks-app/fliks/issues/1868)) ([3b08b72](https://github.com/fliks-app/fliks/commit/3b08b72c394e3cbeecfae1230cc4dbc011ada169))
* **cleanup:** import and export rules, bulk candidate actions ([#1871](https://github.com/fliks-app/fliks/issues/1871)) ([aa83db1](https://github.com/fliks-app/fliks/commit/aa83db17c252dcadddf75ea5916cabc5bf0c6401))
* **cleanup:** paginate and filter the recommendations ([#1877](https://github.com/fliks-app/fliks/issues/1877)) ([72bf7ed](https://github.com/fliks-app/fliks/commit/72bf7edb1a588f0626b72db9cec6bc03b6c2cc76))
* **cleanup:** recommend titles to remove ([#1876](https://github.com/fliks-app/fliks/issues/1876)) ([0cf0673](https://github.com/fliks-app/fliks/commit/0cf0673783261339fb417cff83bc8eae3fb86066))
* **cleanup:** send several reminders before removal ([#1869](https://github.com/fliks-app/fliks/issues/1869)) ([f75ab82](https://github.com/fliks-app/fliks/commit/f75ab826f69b3c630d0698b345e13c772ef0478c))
* **client:** skip calls a server older than the app cannot answer ([#1913](https://github.com/fliks-app/fliks/issues/1913)) ([25942a4](https://github.com/fliks-app/fliks/commit/25942a4416fbf9b0800c2b5f03125946e56b4f3f))
* **downloads:** animate show and season groups, return to downloads from offline playback ([#1929](https://github.com/fliks-app/fliks/issues/1929)) ([34fd9da](https://github.com/fliks-app/fliks/commit/34fd9da55542e13d35d3f68a7f57f26e5e741464))
* **downloads:** default quality, wifi-only, auto cap and pause-all ([#1919](https://github.com/fliks-app/fliks/issues/1919)) ([7b103cf](https://github.com/fliks-app/fliks/commit/7b103cffdb6f3be7ddee4bed58def2f4f8d0c844))
* **downloads:** download a whole season or show in one action ([#1916](https://github.com/fliks-app/fliks/issues/1916)) ([03a96e2](https://github.com/fliks-app/fliks/commit/03a96e2f55388475074e5b864e437ef9c0a66107))
* **downloads:** in-progress section, wifi wait state and free space ([#1935](https://github.com/fliks-app/fliks/issues/1935)) ([fdb7505](https://github.com/fliks-app/fliks/commit/fdb7505180a950f4044208c89d898afb77891bef))
* **downloads:** keep the next episodes of a series on the device ([#1921](https://github.com/fliks-app/fliks/issues/1921)) ([276068d](https://github.com/fliks-app/fliks/commit/276068d2465b3136737f663f01b1cd18585b7055))
* **downloads:** move auto-download and episode download into menus ([#1922](https://github.com/fliks-app/fliks/issues/1922)) ([3fdf3f1](https://github.com/fliks-app/fliks/commit/3fdf3f1fb6e93358b42ffcf5a268138cd96a0072))
* **downloads:** pause and resume each download on every platform ([#1924](https://github.com/fliks-app/fliks/issues/1924)) ([1adc893](https://github.com/fliks-app/fliks/commit/1adc893a5af18d6d3338dc9009ba314f8f6811d7))
* **downloads:** select in bulk and group the downloads page by show ([#1920](https://github.com/fliks-app/fliks/issues/1920)) ([5d1b648](https://github.com/fliks-app/fliks/commit/5d1b648a87e52c580789b14796d78e9852d283b4))
* **downloads:** waiting-for-wifi state, notification deep link, cancel action, free space ([#1932](https://github.com/fliks-app/fliks/issues/1932)) ([d0466eb](https://github.com/fliks-app/fliks/commit/d0466eba7278e78c4ca8efe8b9b9c92622e5ed24))
* **macos:** update the server app in place with Sparkle ([#1899](https://github.com/fliks-app/fliks/issues/1899)) ([3b7aad6](https://github.com/fliks-app/fliks/commit/3b7aad688167369d3eaa5e70f98bf5cb989cad11))
* **media-detail:** announce how many episodes a download will fetch ([#1946](https://github.com/fliks-app/fliks/issues/1946)) ([5f1b497](https://github.com/fliks-app/fliks/commit/5f1b497962d2371cf40a682ce3020c09e62a4120))
* **media-detail:** show a downloaded media and let it change quality ([#1951](https://github.com/fliks-app/fliks/issues/1951)) ([1add891](https://github.com/fliks-app/fliks/commit/1add8913739c05ce4a4dcba5daabd2597c625467))
* **media-detail:** show which episodes are on the device ([#1934](https://github.com/fliks-app/fliks/issues/1934)) ([c7c9870](https://github.com/fliks-app/fliks/commit/c7c987098baac352a259608355b3a8406c318094))
* **player:** play the downloaded copy when there is one ([#1950](https://github.com/fliks-app/fliks/issues/1950)) ([87dec0d](https://github.com/fliks-app/fliks/commit/87dec0d7ddb50b9efc4daba96a3044ac192c0476))
* support pre-release versions such as 5.1.0-beta.1 ([#1914](https://github.com/fliks-app/fliks/issues/1914)) ([3ee9d1a](https://github.com/fliks-app/fliks/commit/3ee9d1a9b607171b74ae9302a0f6a188067d1544))


### Bug Fixes

* **android:** keep one download notification when the queue pauses ([#1937](https://github.com/fliks-app/fliks/issues/1937)) ([76cb29e](https://github.com/fliks-app/fliks/commit/76cb29eec1c4635eef3a831831974573d2532ad4))
* **android:** put the download title before its percentage in the notification ([#1936](https://github.com/fliks-app/fliks/issues/1936)) ([1b9fca0](https://github.com/fliks-app/fliks/commit/1b9fca0c40342cee866940eb6cfef768636a9239))
* apply non-major npm audit fixes ([#1906](https://github.com/fliks-app/fliks/issues/1906)) ([a852757](https://github.com/fliks-app/fliks/commit/a852757d8e27c1a8f10774e22606008457d74b56))
* **auth:** keep the session on a transient refresh failure ([#1947](https://github.com/fliks-app/fliks/issues/1947)) ([4e0b1d6](https://github.com/fliks-app/fliks/commit/4e0b1d61194d3f84865e39a96a685abaeead2dc1))
* **auth:** revoke only the replaying device and only on a fork ([#1948](https://github.com/fliks-app/fliks/issues/1948)) ([2de89fa](https://github.com/fliks-app/fliks/commit/2de89fa1df30f67150f7cb3bbeb1cb1e5bc1b2c7))
* **auth:** serialise session-store writes and never adopt an older token ([#1952](https://github.com/fliks-app/fliks/issues/1952)) ([1b976c4](https://github.com/fliks-app/fliks/commit/1b976c46e93709a81c7c3ef5265135ab23ac580b))
* **cache:** keep the last known body of every cached read ([661da09](https://github.com/fliks-app/fliks/commit/661da096d7eb7cfff74165d00367cb63f9c5f6a3))
* **cleanup:** close job races and scope lists to accessible libraries ([#1879](https://github.com/fliks-app/fliks/issues/1879)) ([625b71c](https://github.com/fliks-app/fliks/commit/625b71cb662d7578972022c9938890eda19902bf))
* **client:** keep a gap above and below every modal ([#1873](https://github.com/fliks-app/fliks/issues/1873)) ([99f22f7](https://github.com/fliks-app/fliks/commit/99f22f7ee32f6aad717c74d717ba700ae7a1df02))
* **client:** narrow the modal gap to 1rem on each side ([#1874](https://github.com/fliks-app/fliks/issues/1874)) ([bc7e96c](https://github.com/fliks-app/fliks/commit/bc7e96cb54a7112f20028e2ac1695c0e2fadad08))
* **companion-import:** keep the chosen subtitle language when a file is picked ([#1867](https://github.com/fliks-app/fliks/issues/1867)) ([d805285](https://github.com/fliks-app/fliks/commit/d8052858c2b9f4a9d57035679c9b86b2b1d3ae4a))
* **deps:** bump capacitor core, android and ios to 8.5.3 ([#1905](https://github.com/fliks-app/fliks/issues/1905)) ([b9862f6](https://github.com/fliks-app/fliks/commit/b9862f6af23e111701f2afa28a59e812ac047ab0))
* **deps:** patch rustsec advisories in the server and plugin sdk ([#1909](https://github.com/fliks-app/fliks/issues/1909)) ([48e2db2](https://github.com/fliks-app/fliks/commit/48e2db21e5046043639aa1df9d69bc132dab355b))
* **desktop:** keep the Linux window on X11 so it gets a frame ([#1941](https://github.com/fliks-app/fliks/issues/1941)) ([d3ee8cb](https://github.com/fliks-app/fliks/commit/d3ee8cbf25ffb0ba7fb2e074f54d4bb6026f00d9))
* **downloads:** keep episode select mode open after a download ([#1923](https://github.com/fliks-app/fliks/issues/1923)) ([8fcfd2f](https://github.com/fliks-app/fliks/commit/8fcfd2fe34021a16bd4def72a1e8073ad6b4ef1e))
* **downloads:** keep show and season groups open across navigation ([#1930](https://github.com/fliks-app/fliks/issues/1930)) ([96ecbb5](https://github.com/fliks-app/fliks/commit/96ecbb59c13a5b037a5f0e67d577a48cec7708a7))
* **downloads:** list in-progress downloads once, keep paused ones in the notification ([#1938](https://github.com/fliks-app/fliks/issues/1938)) ([b22fc99](https://github.com/fliks-app/fliks/commit/b22fc99db9fd77c4b4df99c3b1e20483598b5934))
* **downloads:** newest download last, no in-progress summary on shows ([#1939](https://github.com/fliks-app/fliks/issues/1939)) ([2e89037](https://github.com/fliks-app/fliks/commit/2e89037ce7d9a53ddca4dc17502dbe5ecf9f22c8))
* **downloads:** record the last native event and stop filtering picked episodes ([#1925](https://github.com/fliks-app/fliks/issues/1925)) ([9be47bc](https://github.com/fliks-app/fliks/commit/9be47bc40d26bf2742645abda6b30ab89e34a94e))
* **i18n:** agree the selected count with its number ([#1931](https://github.com/fliks-app/fliks/issues/1931)) ([71bf373](https://github.com/fliks-app/fliks/commit/71bf3731d66586f6f36293fad6c563959869cef6))
* **library-media:** refresh the media list after a folder scan links files ([#1908](https://github.com/fliks-app/fliks/issues/1908)) ([5fe0db1](https://github.com/fliks-app/fliks/commit/5fe0db143b7a5423bf435d81702425ce4b95bc6e))
* **livetv:** skip scheduled live TV jobs when nothing is configured ([#1902](https://github.com/fliks-app/fliks/issues/1902)) ([2b191f6](https://github.com/fliks-app/fliks/commit/2b191f6a88c1453096aed6cd151c2173f2106935))
* **media-card:** pull the title closer to its poster on mobile ([#1912](https://github.com/fliks-app/fliks/issues/1912)) ([bc876c9](https://github.com/fliks-app/fliks/commit/bc876c9325e261e5a5065f41c10857d3156247fb))
* **network:** count a connectivity doubt only when the status changes ([dcac506](https://github.com/fliks-app/fliks/commit/dcac506807f4449154c3ff174c451a41961cd251))
* **playback:** ignore stale offline progress replays ([#1917](https://github.com/fliks-app/fliks/issues/1917)) ([f3520e1](https://github.com/fliks-app/fliks/commit/f3520e1634f9e3138ba706a0b28f44060e371cb0))
* **player:** skip the pre-load quality pin on the desktop engine ([#1881](https://github.com/fliks-app/fliks/issues/1881)) ([91eb38b](https://github.com/fliks-app/fliks/commit/91eb38badad02021ac88c84864b4bd602071953f))
* **requests:** let a removed title be requested again ([#1878](https://github.com/fliks-app/fliks/issues/1878)) ([7d08abc](https://github.com/fliks-app/fliks/commit/7d08abce81b30d631129a25976b2c02c1d55549b))


### Reverts

* keep the Linux window on X11 so it gets a frame ([#1944](https://github.com/fliks-app/fliks/issues/1944)) ([60c00bc](https://github.com/fliks-app/fliks/commit/60c00bca8f607b9c7c3bdb8c5f740e272abefa2f))

## [5.0.0](https://github.com/fliks-app/fliks/compare/v4.5.0...v5.0.0) (2026-10-20)


### ⚠ BREAKING CHANGES

* **server:** the Node runtime and the NestJS backend are gone. FLIKS_NEST_URL, FLIKS_NEST_CMD, FLIKS_NEST_PORT, FLIKS_NODE_BIN, FLIKS_NEST_ENTRY and FLIKS_BRIDGE_TOKEN are no longer read; pluginApi 1 plugins no longer load; GET /api/system/logs returns the fliks-server log only; the macOS and Windows bundles keep fliks-engine and fliks-server in bin/ and log to server-<date>.log.
* playback answers 503 and imports fail without a reachable engine; the image and the desktop launchers always start the engine in front of Node.

### Features

* **client:** remember a confirm dialog's toggle choice ([#1789](https://github.com/fliks-app/fliks/issues/1789)) ([9041784](https://github.com/fliks-app/fliks/commit/9041784311b1449181c8c4c35d65aa64956ddd8f))
* **livetv:** cap live viewers per user and bind the live token to its session ([#1785](https://github.com/fliks-app/fliks/issues/1785)) ([dccf09d](https://github.com/fliks-app/fliks/commit/dccf09ddb7432f34fd6b322f4b3e7bc8b88fead2))
* **livetv:** run source and guide syncs in the background on request ([#1781](https://github.com/fliks-app/fliks/issues/1781)) ([458e586](https://github.com/fliks-app/fliks/commit/458e58660e068f11c9680ba715ae6e00451e18ef))
* **livetv:** validate the url and parent source of a guide source on save ([#1783](https://github.com/fliks-app/fliks/issues/1783)) ([8dfffdc](https://github.com/fliks-app/fliks/commit/8dfffdc701e7f6b221249dfa46d7279edccd88d2))
* **player:** add a subtitle resync panel ([#1792](https://github.com/fliks-app/fliks/issues/1792)) ([f9bc574](https://github.com/fliks-app/fliks/commit/f9bc574e9ed8e8d890f692824ffa1383ff4d34fc))
* **player:** show track markers in the audio and subtitle menus ([#1768](https://github.com/fliks-app/fliks/issues/1768)) ([bdd983f](https://github.com/fliks-app/fliks/commit/bdd983f5a9654ba042e7d431c230c5f3cf86de46)), closes [#1763](https://github.com/fliks-app/fliks/issues/1763)
* **plugin-sdk:** async runtime, budgets and scrubbed logging ([#1758](https://github.com/fliks-app/fliks/issues/1758)) ([ef3190d](https://github.com/fliks-app/fliks/commit/ef3190df1dce252a88eda554fbfcb9f4e1ab5b81))
* **plugins:** add a route to discard a staged upload ([#1784](https://github.com/fliks-app/fliks/issues/1784)) ([4567652](https://github.com/fliks-app/fliks/commit/4567652071e9fcad9df2145e85fcf07e0cbcb044))
* **requests:** reconcile requests whose import event was lost ([#1780](https://github.com/fliks-app/fliks/issues/1780)) ([ce8d41f](https://github.com/fliks-app/fliks/commit/ce8d41f5eac96cf5da9cd0f5b1845e3e99a59b6e)), closes [#1746](https://github.com/fliks-app/fliks/issues/1746)
* run streaming, media jobs and live tv through fliks-engine ([509d5bf](https://github.com/fliks-app/fliks/commit/509d5bf12091fb71e603d5d4fa39939c4d42a0cf))
* run the backend under fliks-engine supervise ([#1662](https://github.com/fliks-app/fliks/issues/1662)) ([15332f0](https://github.com/fliks-app/fliks/commit/15332f01f45ebcbf12094e21c2977e782954bc9f))
* **server-db:** convert typeorm migrations and adopt the ledger ([#1678](https://github.com/fliks-app/fliks/issues/1678)) ([9371069](https://github.com/fliks-app/fliks/commit/9371069b259ddc865eac5cdcbb5fd3df8d32e430))
* **server:** add the fliks-server workspace skeleton ([3e6d432](https://github.com/fliks-app/fliks/commit/3e6d432356d55f6e947f281760b46ae33722a21c))
* **server:** add the nest route manifest ([#1675](https://github.com/fliks-app/fliks/issues/1675)) ([85da4dc](https://github.com/fliks-app/fliks/commit/85da4dc697056706f95519d50e033be60dbcc92a))
* **server:** adopt engine 0.4.1 live capacity veto, owner denial ([#1756](https://github.com/fliks-app/fliks/issues/1756)) ([8ae8eec](https://github.com/fliks-app/fliks/commit/8ae8eec68902640e202e9a9f7cb7b2499ddd2993))
* **server:** cap in-flight outbound requests per plugin ([#1760](https://github.com/fliks-app/fliks/issues/1760)) ([8d1e840](https://github.com/fliks-app/fliks/commit/8d1e840cf63877c109ad68194f5c53097139ca35))
* **server:** remove the nest backend, fliks-server serves everything ([#1761](https://github.com/fliks-app/fliks/issues/1761)) ([f0998e7](https://github.com/fliks-app/fliks/commit/f0998e79792a16bda7d8edd15e35b733f0f1ea32))
* **server:** s0 foundation, fliks-server in front of nest ([#1694](https://github.com/fliks-app/fliks/issues/1694)) ([39d011b](https://github.com/fliks-app/fliks/commit/39d011b79c8df675174fe72be48924abb179c1d5))
* **server:** s1 identity and settings in rust ([#1710](https://github.com/fliks-app/fliks/issues/1710)) ([cf358f5](https://github.com/fliks-app/fliks/commit/cf358f55e0d7e00dec570e3d86356c838c0e1dc2))
* **server:** s2 realtime and playback in rust ([#1720](https://github.com/fliks-app/fliks/issues/1720)) ([1b3651e](https://github.com/fliks-app/fliks/commit/1b3651edceb9c099e0b3e0055c4c990bc16570df))
* **server:** s3 catalog read side in rust ([#1726](https://github.com/fliks-app/fliks/issues/1726)) ([bc5665d](https://github.com/fliks-app/fliks/commit/bc5665d4b068b54546bcab32e9fba2663fc9bb14))
* **server:** s4 notifications, social, likes and playlists in rust ([#1734](https://github.com/fliks-app/fliks/issues/1734)) ([ed47b97](https://github.com/fliks-app/fliks/commit/ed47b977c8cc7afb15861443656deb997f66e9a7))
* **server:** s5 library, ingest, importers, metadata, requests and system in rust ([#1749](https://github.com/fliks-app/fliks/issues/1749)) ([a037f93](https://github.com/fliks-app/fliks/commit/a037f93985e584695b02ae2f7d7a0df71aee01ce))
* **server:** s6 subtitles in rust ([#1751](https://github.com/fliks-app/fliks/issues/1751)) ([8b6483c](https://github.com/fliks-app/fliks/commit/8b6483c3a627a1a22a4c567bf375918514e45f1d))
* **server:** s7 live tv in rust ([#1752](https://github.com/fliks-app/fliks/issues/1752)) ([6d41c5e](https://github.com/fliks-app/fliks/commit/6d41c5ed984ec2221fbe69b405852e9273bbb530))
* **server:** s8 wasm plugin host in rust ([#1753](https://github.com/fliks-app/fliks/issues/1753)) ([8cb55fe](https://github.com/fliks-app/fliks/commit/8cb55fee135d7842d816f33625919cd3fb33c58f))
* **setup:** edit a known server and cancel a test on url change ([#1794](https://github.com/fliks-app/fliks/issues/1794)) ([2518152](https://github.com/fliks-app/fliks/commit/25181529136093b8f51610213bacef8fe0b3145b))
* **subtitles:** strip hearing-impaired annotations when translating ([#1859](https://github.com/fliks-app/fliks/issues/1859)) ([913bc68](https://github.com/fliks-app/fliks/commit/913bc683f9c6173d97e7f1c324d38102ae696f5d))


### Bug Fixes

* **backend:** read class-level policies and drop the db in dump-routes ([#1679](https://github.com/fliks-app/fliks/issues/1679)) ([4611676](https://github.com/fliks-app/fliks/commit/46116766f50a329de927f7b48c92e419e1878afd))
* **client:** keep fewer cached pages on tv and stop a parked home refetching ([#1817](https://github.com/fliks-app/fliks/issues/1817)) ([10d970c](https://github.com/fliks-app/fliks/commit/10d970c39e4999a2d54bb7c2b9021a5aed58d2f1))
* **client:** track dropdowns above the sidebar, markers without titles ([#1772](https://github.com/fliks-app/fliks/issues/1772)) ([5655a4d](https://github.com/fliks-app/fliks/commit/5655a4da12cd66b83baf7ef938a651cf47b9445d))
* **client:** translate leftover strings, drop dead code and debug logs ([#1809](https://github.com/fliks-app/fliks/issues/1809)) ([47ccc6c](https://github.com/fliks-app/fliks/commit/47ccc6c198ce0b7c54489dcfea209a737e36708f))
* **deps:** bump shaka-player to 5.3.1 ([#1791](https://github.com/fliks-app/fliks/issues/1791)) ([94b7c4d](https://github.com/fliks-app/fliks/commit/94b7c4d1a5a258bfa3f17bb4a8e9bcfd9cbade3e))
* **deps:** pin shaka-player to 5.1 so relative stream urls keep their host ([#1800](https://github.com/fliks-app/fliks/issues/1800)) ([269c169](https://github.com/fliks-app/fliks/commit/269c169a89c9ecfa13992ea1a1077e400eafa439))
* **desktop:** redact stream tokens from logs and sandbox the renderers ([#1808](https://github.com/fliks-app/fliks/issues/1808)) ([949e73b](https://github.com/fliks-app/fliks/commit/949e73ba05cb20f03f29548d612c9ea110916034))
* **docker:** listen on PORT again ([#1793](https://github.com/fliks-app/fliks/issues/1793)) ([82046a2](https://github.com/fliks-app/fliks/commit/82046a2984486c367266e7a34f26c01a68892cf8))
* **docker:** point the dev engine at the server's resolver ([#1773](https://github.com/fliks-app/fliks/issues/1773)) ([c45b78b](https://github.com/fliks-app/fliks/commit/c45b78b031983a9fa19e1143cccd32967d486a65))
* **media-servers:** redact the stored api key in responses ([#1786](https://github.com/fliks-app/fliks/issues/1786)) ([ed0297e](https://github.com/fliks-app/fliks/commit/ed0297e44b97fe96516d8d34a7b0553bf056275c))
* **media-servers:** validate url and events on write ([#1787](https://github.com/fliks-app/fliks/issues/1787)) ([c0830f4](https://github.com/fliks-app/fliks/commit/c0830f454ffe8c06ad9d86f62cd0222016a53922))
* **media:** answer 409 when moving a media with files to another library ([#1788](https://github.com/fliks-app/fliks/issues/1788)) ([10994a8](https://github.com/fliks-app/fliks/commit/10994a8fef19998da49d5df9d25b0b41db01f465))
* **pip:** size subtitles to the PiP window on iOS and Android ([#1856](https://github.com/fliks-app/fliks/issues/1856)) ([bcc2ce0](https://github.com/fliks-app/fliks/commit/bcc2ce02825ec9f1c5181753d9c07d3543bd9cb2))
* **player:** hide mobile play/pause under the spinner and drop it on resume ([#1795](https://github.com/fliks-app/fliks/issues/1795)) ([f1d4863](https://github.com/fliks-app/fliks/commit/f1d4863b28797b72dc2f94a4c07658e32e3f42eb))
* **player:** hold the spinner through a quality switch instead of showing play ([#1853](https://github.com/fliks-app/fliks/issues/1853)) ([ed0800e](https://github.com/fliks-app/fliks/commit/ed0800e65c520cae09687b23463f90a8c66152e1))
* **player:** keep the spinner when a reloaded stream lands on its start ([#1855](https://github.com/fliks-app/fliks/issues/1855)) ([eeabb35](https://github.com/fliks-app/fliks/commit/eeabb351c3ac993617e721ca25ca3711db08bb38))
* **player:** show one toast with the server's reason when playback fails to start ([#1798](https://github.com/fliks-app/fliks/issues/1798)) ([2fbed56](https://github.com/fliks-app/fliks/commit/2fbed56e2da99b3246d109a9bcd8feedad7c5522))
* **player:** start on the audio rendition the server marks default ([#1765](https://github.com/fliks-app/fliks/issues/1765)) ([46ff798](https://github.com/fliks-app/fliks/commit/46ff798e5a1e260ab19c5f11c0034b37ff4d7a49))
* **plugin-sdk:** return the response when the upload stream fails late ([#1762](https://github.com/fliks-app/fliks/issues/1762)) ([0a125c8](https://github.com/fliks-app/fliks/commit/0a125c8813e2e360e8ceeb881d71f9d931aa97bb))
* **plugins:** create the migration ledger only when missing ([#1857](https://github.com/fliks-app/fliks/issues/1857)) ([2e096ed](https://github.com/fliks-app/fliks/commit/2e096eda00425c1ef7bb0ffd1d97973a8930f53b))
* **requests:** count the quota window in UTC days ([#1782](https://github.com/fliks-app/fliks/issues/1782)) ([e1fec6c](https://github.com/fliks-app/fliks/commit/e1fec6c71e17c15bceac06a221754ff58b5e941e)), closes [#1747](https://github.com/fliks-app/fliks/issues/1747)
* **requests:** serialize the duplicate check and the insert per title ([#1779](https://github.com/fliks-app/fliks/issues/1779)) ([3696dc2](https://github.com/fliks-app/fliks/commit/3696dc20488fba7ddaa51e1f80ac78f33804e7f5)), closes [#1745](https://github.com/fliks-app/fliks/issues/1745)
* **server:** bound the sse queue of each connection ([#1833](https://github.com/fliks-app/fliks/issues/1833)) ([a744c38](https://github.com/fliks-app/fliks/commit/a744c38db0ef14af7d8c17c81c9ed15ce216d05d))
* **server:** cap the blank person search at 1000 rows ([#1826](https://github.com/fliks-app/fliks/issues/1826)) ([bf16272](https://github.com/fliks-app/fliks/commit/bf1627239e730062460fac496159724d477c92d8))
* **server:** compare canonical paths without the windows verbatim prefix ([#1797](https://github.com/fliks-app/fliks/issues/1797)) ([1c837d3](https://github.com/fliks-app/fliks/commit/1c837d35f02653ff1c8d25561a6d8bc2929e0700))
* **server:** release a marker detection before ending its command ([#1769](https://github.com/fliks-app/fliks/issues/1769)) ([e17f5ad](https://github.com/fliks-app/fliks/commit/e17f5ad657c6494a8cbe4b5ba9b2c77e298d6659))
* **server:** skip catalog refresh while plugins are disabled ([#1759](https://github.com/fliks-app/fliks/issues/1759)) ([897cbe7](https://github.com/fliks-app/fliks/commit/897cbe70205ec97d99aed924958c0bdce7ce1b0d))
* **spatial-nav:** focus preview actions and restore search focus on back ([#1854](https://github.com/fliks-app/fliks/issues/1854)) ([d964454](https://github.com/fliks-app/fliks/commit/d9644548e420f5f7fa9b5870f3559cc8230b74df))
* **subtitles:** remove the encode-as-UTF-8 toggle from the settings page ([#1778](https://github.com/fliks-app/fliks/issues/1778)) ([3ca12a3](https://github.com/fliks-app/fliks/commit/3ca12a3d71e71a814380ff145f054ebba55fa9fd))
* **system:** size the logs table to the remaining viewport height ([#1858](https://github.com/fliks-app/fliks/issues/1858)) ([63b02b5](https://github.com/fliks-app/fliks/commit/63b02b5fa60a3d92d16d6998e4fa22a09c313cc9))
* **windows:** survive postgres crash recovery and report a failed start in the installer ([#1796](https://github.com/fliks-app/fliks/issues/1796)) ([ec5af68](https://github.com/fliks-app/fliks/commit/ec5af686467343edf827ce74059d331e1e237644))


### Performance Improvements

* **appletv:** downsample images and cost the cache by decoded size ([#1813](https://github.com/fliks-app/fliks/issues/1813)) ([88f3b05](https://github.com/fliks-app/fliks/commit/88f3b05f048d2dfe0b044b9a4f831254fd083ad8))
* **client:** load engines on demand, stop prefetching lazy chunks, add budgets ([#1825](https://github.com/fliks-app/fliks/issues/1825)) ([2569908](https://github.com/fliks-app/fliks/commit/2569908d41151ae54f38ea93cdad159747440b1c))
* **server:** apply the provider seasons in one transaction before any download ([#1830](https://github.com/fliks-app/fliks/issues/1830)) ([6942c58](https://github.com/fliks-app/fliks/commit/6942c588db36969899282f8be6010ba3b2db4fb7))
* **server:** assign the matched guide channels in one statement ([#1832](https://github.com/fliks-app/fliks/issues/1832)) ([825d0a7](https://github.com/fliks-app/fliks/commit/825d0a7077566c4253b61f70b5a09b29a5f37797))
* **server:** decode each image source once and cap it at 40 megapixels ([#1841](https://github.com/fliks-app/fliks/issues/1841)) ([fcf03b4](https://github.com/fliks-app/fliks/commit/fcf03b493cf0dbd57981441e41dbbf05fa4fe4dd))
* **server:** index the foreign keys behind the hot lookups ([#1822](https://github.com/fliks-app/fliks/issues/1822)) ([c1cd5a4](https://github.com/fliks-app/fliks/commit/c1cd5a4ee69dc10a66d987db0820457b3eec8d38))
* **server:** move the blocking filesystem calls out of async code ([#1834](https://github.com/fliks-app/fliks/issues/1834)) ([7b6946b](https://github.com/fliks-app/fliks/commit/7b6946be234c62f13088c198c56cacbb18d926e2))
* **server:** page acquisition candidates by keyset instead of a cached full list ([#1845](https://github.com/fliks-app/fliks/issues/1845)) ([c1cdde7](https://github.com/fliks-app/fliks/commit/c1cdde73bb636dabe470962dd138e974ab74ee0b))
* **server:** stream the plugin export instead of building it in memory ([#1843](https://github.com/fliks-app/fliks/issues/1843)) ([c3b6840](https://github.com/fliks-app/fliks/commit/c3b6840c771dde73151a0e03db6f24cf763a1413))
* **server:** use mimalloc on linux ([#1851](https://github.com/fliks-app/fliks/issues/1851)) ([c7a27fa](https://github.com/fliks-app/fliks/commit/c7a27faaa84e2b1b10f7b7a50b19b28f7e16cd6a))

## [4.5.0](https://github.com/fliks-app/fliks/compare/v4.4.0...v4.5.0) (2026-10-13)


### Features

* **display:** add setting for where the movie/series badge shows ([#1591](https://github.com/fliks-app/fliks/issues/1591)) ([5462a59](https://github.com/fliks-app/fliks/commit/5462a59111fd01567d7f247b7e38fb9e0a6eac48))
* **layout:** float the server-unreachable notice as a compact pill ([#1638](https://github.com/fliks-app/fliks/issues/1638)) ([c97a32b](https://github.com/fliks-app/fliks/commit/c97a32b2a769ecfd56d2628da1de5c227b6b31e6))
* **media-card:** morph an episode card into the series page from its title ([#1643](https://github.com/fliks-app/fliks/issues/1643)) ([817d769](https://github.com/fliks-app/fliks/commit/817d7699f0e7de366e75721cee583994e8bb75b1))
* **menus:** open pickers scrolled to the selected item ([#1624](https://github.com/fliks-app/fliks/issues/1624)) ([79e0543](https://github.com/fliks-app/fliks/commit/79e054318fbfefcbc9f990be83b59e9df73d94b3))
* **player:** remember the language variant of a picked track ([#1630](https://github.com/fliks-app/fliks/issues/1630)) ([d37320f](https://github.com/fliks-app/fliks/commit/d37320fd32bbf9f7be1c2af0fc8c71e3f013abbd))
* **player:** show the track region or script in language labels ([#1619](https://github.com/fliks-app/fliks/issues/1619)) ([fd241e7](https://github.com/fliks-app/fliks/commit/fd241e7e54eeb05abc01fa5e331dd1e4799c33d3))
* **probe:** expose bcp-47 language tags for matroska tracks ([#1618](https://github.com/fliks-app/fliks/issues/1618)) ([5f1451e](https://github.com/fliks-app/fliks/commit/5f1451ee5d9d18f0f9bb2e71f721125704beb368))
* **qoe:** report playback quality from every client and diagnose it ([#1651](https://github.com/fliks-app/fliks/issues/1651)) ([aaf5c94](https://github.com/fliks-app/fliks/commit/aaf5c9421502712a4096cbc760c9b06fc52740d3))
* **streaming:** tag HLS renditions with their BCP-47 language ([#1622](https://github.com/fliks-app/fliks/issues/1622)) ([20c2f50](https://github.com/fliks-app/fliks/commit/20c2f50f98df88468ca4a9f3d64d5ea7fc146209))
* **tvos:** add a quality menu to the player ([#1628](https://github.com/fliks-app/fliks/issues/1628)) ([982b708](https://github.com/fliks-app/fliks/commit/982b708334058e52b0df1de427b4cfe2026b3133))
* **tvos:** open continue-watching episodes on their resume page ([#1634](https://github.com/fliks-app/fliks/issues/1634)) ([3959719](https://github.com/fliks-app/fliks/commit/3959719278ac860ab72248feb877db2a6f5af72d))
* **tvos:** remember audio and subtitle picks per media ([#1632](https://github.com/fliks-app/fliks/issues/1632)) ([aa846f3](https://github.com/fliks-app/fliks/commit/aa846f3e8482f6bcf54a78c9f179177c71764e6a))
* **tvos:** show missing badge and episode number on cards ([#1626](https://github.com/fliks-app/fliks/issues/1626)) ([5550bee](https://github.com/fliks-app/fliks/commit/5550beed122804ff1111c8ae2d57f1f670b880d7))
* **tvos:** show title and episode in the player transport bar ([#1629](https://github.com/fliks-app/fliks/issues/1629)) ([63ca300](https://github.com/fliks-app/fliks/commit/63ca300c380fda22f5ae20c6ea8744fd9a118717))
* **tvos:** tint the ambient backdrop with the fliks primary ([#1633](https://github.com/fliks-app/fliks/issues/1633)) ([6961d66](https://github.com/fliks-app/fliks/commit/6961d6647e667749be13f3cbe6dd825467c3c4ed))


### Bug Fixes

* **android:** give sidecar subtitles identity and one text-N scheme ([b6503e9](https://github.com/fliks-app/fliks/commit/b6503e936aeed62df0736154d99dcf7852d8b341))
* **android:** offer only decodable audio tracks and report track changes ([#1605](https://github.com/fliks-app/fliks/issues/1605)) ([8a6bc3a](https://github.com/fliks-app/fliks/commit/8a6bc3a15739f96e9dad0234c3f69c16cb0e9729))
* **appletv:** count waiting as playing and stop recovering after a failed start ([#1658](https://github.com/fliks-app/fliks/issues/1658)) ([8fd95bd](https://github.com/fliks-app/fliks/commit/8fd95bd4685fc040387206881352fc7c6b728fed))
* **bottom-sheet:** dismiss on a drag from the handle when scrolled ([#1642](https://github.com/fliks-app/fliks/issues/1642)) ([97cf4f0](https://github.com/fliks-app/fliks/commit/97cf4f0322c16ad6d18d3cda24e3c55307810eca))
* **bottom-sheet:** don't dismiss while an inner list is scrolled ([#1604](https://github.com/fliks-app/fliks/issues/1604)) ([d096977](https://github.com/fliks-app/fliks/commit/d0969772e039923f6afe24a092d626e695f7011c))
* **cache:** invalidate only after the server accepts a mutation ([#1640](https://github.com/fliks-app/fliks/issues/1640)) ([f646bdc](https://github.com/fliks-app/fliks/commit/f646bdcbc188c86009645cfadabfce40f4ebfac8))
* **cast:** build the quality ladder from the single cast playback-info ([#1654](https://github.com/fliks-app/fliks/issues/1654)) ([8842f1f](https://github.com/fliks-app/fliks/commit/8842f1f84f5e4ef50223d1de7c1fa67ca89aa2c2)), closes [#1649](https://github.com/fliks-app/fliks/issues/1649)
* **cast:** carry audio and subtitle choices across cast sessions ([5fe807b](https://github.com/fliks-app/fliks/commit/5fe807bb152ee0ada2e7ac632722f1946ffff246))
* **cast:** carry audio and subtitle choices across cast sessions ([#1602](https://github.com/fliks-app/fliks/issues/1602)) ([5fe807b](https://github.com/fliks-app/fliks/commit/5fe807bb152ee0ada2e7ac632722f1946ffff246))
* **cast:** label quick-start subtitles on two lines ([7662df5](https://github.com/fliks-app/fliks/commit/7662df529ea35c5d4b23bd916b553bc8379e4050))
* **cast:** let the latest track pick win over an in-flight load ([5fe807b](https://github.com/fliks-app/fliks/commit/5fe807bb152ee0ada2e7ac632722f1946ffff246))
* **cast:** stop the sessions left behind by a cast handoff ([#1648](https://github.com/fliks-app/fliks/issues/1648)) ([27afd51](https://github.com/fliks-app/fliks/commit/27afd51ba4c9be8992f9aa2c004c1c3632d1d068))
* **cast:** surface a rejected load instead of spinning forever ([#1614](https://github.com/fliks-app/fliks/issues/1614)) ([a959888](https://github.com/fliks-app/fliks/commit/a959888f80818f24bc263b8e31e46872718aafeb))
* **cast:** take a cast back after the app process restarts ([#1655](https://github.com/fliks-app/fliks/issues/1655)) ([81ffeb3](https://github.com/fliks-app/fliks/commit/81ffeb3b50a2b01f4575d45ecec44bfb38e4c2d3)), closes [#1650](https://github.com/fliks-app/fliks/issues/1650)
* **client:** separate episode code and title with a hyphen ([2889fcb](https://github.com/fliks-app/fliks/commit/2889fcb4d5334feb237777299d72f25c6ef024e8))
* **desktop:** load files with their subtitle intent on every backend ([#1607](https://github.com/fliks-app/fliks/issues/1607)) ([b13b9c0](https://github.com/fliks-app/fliks/commit/b13b9c079e962fa0fb465f1f373971227dea5240))
* **desktop:** select mpv subtitle tracks by identity, not by language ([#1598](https://github.com/fliks-app/fliks/issues/1598)) ([e3b3b66](https://github.com/fliks-app/fliks/commit/e3b3b6693b307e9c6b1e38ddca3726f1a20ff687))
* **downloads:** label offline subtitles on two lines like online ([82cc42f](https://github.com/fliks-app/fliks/commit/82cc42f9925536f59c6b5ebf5bf9bd95cfe9bfe7))
* **focus:** give TV menu rows one complete focus ring ([#1615](https://github.com/fliks-app/fliks/issues/1615)) ([5086a3d](https://github.com/fliks-app/fliks/commit/5086a3d6b198cc46603dbc16a430f889b013f085))
* **ios-player:** keep captions rendering across items in PiP ([#1593](https://github.com/fliks-app/fliks/issues/1593)) ([4297b35](https://github.com/fliks-app/fliks/commit/4297b35b82446352ae944f26fc853b145da81aae))
* **languages:** canonicalize language codes like the players do ([#1596](https://github.com/fliks-app/fliks/issues/1596)) ([a6c4402](https://github.com/fliks-app/fliks/commit/a6c44025534437346153ad4e77a7c9362f706e10))
* **native:** restart the app from the root after a server switch ([#1641](https://github.com/fliks-app/fliks/issues/1641)) ([48618bb](https://github.com/fliks-app/fliks/commit/48618bb7cf88419b6d4afd3cf7134114c6f4858e))
* **player:** apply subtitles the same way on every load path ([b6503e9](https://github.com/fliks-app/fliks/commit/b6503e936aeed62df0736154d99dcf7852d8b341))
* **player:** decide automatic subtitles from the audio that will play ([b6503e9](https://github.com/fliks-app/fliks/commit/b6503e936aeed62df0736154d99dcf7852d8b341))
* **player:** honour detail picks on cast start and remote send ([#1612](https://github.com/fliks-app/fliks/issues/1612)) ([7662df5](https://github.com/fliks-app/fliks/commit/7662df529ea35c5d4b23bd916b553bc8379e4050))
* **player:** honour every track pick entry point ([#1608](https://github.com/fliks-app/fliks/issues/1608)) ([82cc42f](https://github.com/fliks-app/fliks/commit/82cc42f9925536f59c6b5ebf5bf9bd95cfe9bfe7))
* **player:** keep audio and subtitle choices consistent across loads ([#1599](https://github.com/fliks-app/fliks/issues/1599)) ([b6503e9](https://github.com/fliks-app/fliks/commit/b6503e936aeed62df0736154d99dcf7852d8b341))
* **player:** keep one authoritative audio target across loads ([b6503e9](https://github.com/fliks-app/fliks/commit/b6503e936aeed62df0736154d99dcf7852d8b341))
* **player:** name track variants in their dialect form ([#1620](https://github.com/fliks-app/fliks/issues/1620)) ([96e66ff](https://github.com/fliks-app/fliks/commit/96e66ff5f7033f7946d2052d4e62c89705d38dd5))
* **player:** report the buffer a native stall starts on ([#1657](https://github.com/fliks-app/fliks/issues/1657)) ([acab046](https://github.com/fliks-app/fliks/commit/acab04643e5ed518e8eb3c747eb6d208e469c7d9))
* **player:** show the home variant of a language unqualified ([96e66ff](https://github.com/fliks-app/fliks/commit/96e66ff5f7033f7946d2052d4e62c89705d38dd5))
* **player:** show the stream title in subtitle labels ([#1617](https://github.com/fliks-app/fliks/issues/1617)) ([5accda1](https://github.com/fliks-app/fliks/commit/5accda127c0b1cfeae5b7ad4a1b369ec471f72d6))
* **player:** start each item from a clean track state ([b6503e9](https://github.com/fliks-app/fliks/commit/b6503e936aeed62df0736154d99dcf7852d8b341))
* **player:** unload the engine when stall recovery gives up ([#1656](https://github.com/fliks-app/fliks/issues/1656)) ([c012980](https://github.com/fliks-app/fliks/commit/c0129808c47d73d02f6402f1b8087e32c12bbfc1))
* separate episode code and title with a hyphen ([#1635](https://github.com/fliks-app/fliks/issues/1635)) ([2889fcb](https://github.com/fliks-app/fliks/commit/2889fcb4d5334feb237777299d72f25c6ef024e8))
* **setup:** probe a known server before switching to it ([#1639](https://github.com/fliks-app/fliks/issues/1639)) ([09488fc](https://github.com/fliks-app/fliks/commit/09488fc3f2c1d5bd768c59b8cab9a6741a4e1327))
* **setup:** rename servers in an app modal and clear the status bar ([#1645](https://github.com/fliks-app/fliks/issues/1645)) ([913cd99](https://github.com/fliks-app/fliks/commit/913cd99a7f5d8747f05b0dff145bbc5bcb4952db))
* **sse:** re-dial the stream after a user switch ([#1644](https://github.com/fliks-app/fliks/issues/1644)) ([47c5d76](https://github.com/fliks-app/fliks/commit/47c5d76d226fc69c0ab69e3a0cf3ba412f6700ae))
* **streaming:** name the muxed audio track for AVKit ([#1627](https://github.com/fliks-app/fliks/issues/1627)) ([5b1dfb2](https://github.com/fliks-app/fliks/commit/5b1dfb2fc7bb43b797aad246dbc9e3a2b30509e5))
* **streaming:** price download size estimates with real audio bitrates ([#1611](https://github.com/fliks-app/fliks/issues/1611)) ([44d0ec1](https://github.com/fliks-app/fliks/commit/44d0ec11cda60e5cd430c259b85c8ad22f2bc785))
* **streaming:** stop restarting ffmpeg on every abr rung switch ([#1653](https://github.com/fliks-app/fliks/issues/1653)) ([859db99](https://github.com/fliks-app/fliks/commit/859db99ebb87aee8fef6a4dda542a5442c7f5c97)), closes [#1647](https://github.com/fliks-app/fliks/issues/1647)
* **subtitles:** drop existing unrenderable sidecar rows ([cd373d5](https://github.com/fliks-app/fliks/commit/cd373d57bbfe67d3e972adf47a2c6b2b05ef05ea))
* **subtitles:** keep the sidecar cleanup migration loadable ([cd373d5](https://github.com/fliks-app/fliks/commit/cd373d57bbfe67d3e972adf47a2c6b2b05ef05ea))
* **subtitles:** match subtitle delivery to what each engine can render ([#1603](https://github.com/fliks-app/fliks/issues/1603)) ([7d247fc](https://github.com/fliks-app/fliks/commit/7d247fc5dcf2b80836247973f34cb124df291856))
* **subtitles:** serve only renderable subtitle renditions ([#1595](https://github.com/fliks-app/fliks/issues/1595)) ([cd373d5](https://github.com/fliks-app/fliks/commit/cd373d57bbfe67d3e972adf47a2c6b2b05ef05ea))
* **subtitles:** split overlapping overlay cues and label cast subtitles ([#1610](https://github.com/fliks-app/fliks/issues/1610)) ([e22718d](https://github.com/fliks-app/fliks/commit/e22718d2426645c61b37d908ef6d95b7ac1b97ae))
* **subtitles:** target the filePath column in the sidecar cleanup ([cd373d5](https://github.com/fliks-app/fliks/commit/cd373d57bbfe67d3e972adf47a2c6b2b05ef05ea))
* **tv-player:** load overlay subtitles in order and show every active cue ([#1594](https://github.com/fliks-app/fliks/issues/1594)) ([b2e93ac](https://github.com/fliks-app/fliks/commit/b2e93acfb70259755a4d49bba7cf0bb67d1c9aba))
* **tv-player:** trust the requested audio index after a tizen switch ([b2e93ac](https://github.com/fliks-app/fliks/commit/b2e93acfb70259755a4d49bba7cf0bb67d1c9aba))
* **tvos:** decode libraries without the dropped default flags ([#1621](https://github.com/fliks-app/fliks/issues/1621)) ([daa80ee](https://github.com/fliks-app/fliks/commit/daa80ee1d01498d118c8e4a3a11ba6678ed51eab))
* **tvos:** give pushed pages the shell backdrop ([6961d66](https://github.com/fliks-app/fliks/commit/6961d6647e667749be13f3cbe6dd825467c3c4ed))
* **tvos:** give settings sub-pages the shell backdrop ([#1637](https://github.com/fliks-app/fliks/issues/1637)) ([6cc8258](https://github.com/fliks-app/fliks/commit/6cc8258a5e61e437650940847c2249fd00373a40))
* **tvos:** keep poster card titles aligned on focus ([5550bee](https://github.com/fliks-app/fliks/commit/5550beed122804ff1111c8ae2d57f1f670b880d7))
* **tvos:** map only renderable text sidecars to the subs group ([792aa9f](https://github.com/fliks-app/fliks/commit/792aa9ff16066f7e37eb72a27db22ae51aee4604))
* **tvos:** pick audio and subtitles with the web client's rules ([#1597](https://github.com/fliks-app/fliks/issues/1597)) ([792aa9f](https://github.com/fliks-app/fliks/commit/792aa9ff16066f7e37eb72a27db22ae51aee4604))
* **tvos:** show direct-play and bitmap subtitles, never another language ([#1606](https://github.com/fliks-app/fliks/issues/1606)) ([e85f2d1](https://github.com/fliks-app/fliks/commit/e85f2d1c93fc6a6d2b087c4c724d2f852ef79334))
* **tvos:** sit card titles under the artwork, lower them on focus ([#1631](https://github.com/fliks-app/fliks/issues/1631)) ([13b17e2](https://github.com/fliks-app/fliks/commit/13b17e25e834b832ef48e0d403a6315e42fab7ba))
* **tvos:** top-align cards in rails and grids ([#1625](https://github.com/fliks-app/fliks/issues/1625)) ([4f3e7e3](https://github.com/fliks-app/fliks/commit/4f3e7e359a3fb16ea67ea45e18e33f821d1e79c5))
* **tvos:** use the web client's backdrop veil ([6961d66](https://github.com/fliks-app/fliks/commit/6961d6647e667749be13f3cbe6dd825467c3c4ed))
* **ui:** replace em dashes in user-facing text ([#1636](https://github.com/fliks-app/fliks/issues/1636)) ([25e8b01](https://github.com/fliks-app/fliks/commit/25e8b01344f7bfc2c5620eb26e62c94e9760c989))


### Reverts

* **player:** name track variants as language (region) again ([#1623](https://github.com/fliks-app/fliks/issues/1623)) ([f06aaa0](https://github.com/fliks-app/fliks/commit/f06aaa0b32eb06b9101a33a1febd69f01ceae11c))


### Miscellaneous Chores

* release 4.5.0 ([#1646](https://github.com/fliks-app/fliks/issues/1646)) ([5c68d2e](https://github.com/fliks-app/fliks/commit/5c68d2ead8a81ee619b9bfdafe1bfad039bb6f90))

## [4.4.0](https://github.com/fliks-app/fliks/compare/v4.3.1...v4.4.0) (2026-10-11)


### Features

* **media-card:** show the movie/series badge on mixed rows only ([#1588](https://github.com/fliks-app/fliks/issues/1588)) ([f42809c](https://github.com/fliks-app/fliks/commit/f42809c056b0d270af777b617edfa8d929336d2d))
* **media-detail:** list, import, download and delete companion files ([#1584](https://github.com/fliks-app/fliks/issues/1584)) ([89855db](https://github.com/fliks-app/fliks/commit/89855db9d3b6a572c6a49f54f1ed48c85be3830c))
* **media:** schedule the source scans on a manual rescan ([#1578](https://github.com/fliks-app/fliks/issues/1578)) ([b8597c6](https://github.com/fliks-app/fliks/commit/b8597c6689d7e601d1670a3dce9d0ecedaaac93f))
* **playback:** apply .edl sidecars to skip and mute during playback ([#1583](https://github.com/fliks-app/fliks/issues/1583)) ([0c53e03](https://github.com/fliks-app/fliks/commit/0c53e0306799ac06124fbc49908516863fa3bb1a)), closes [#1575](https://github.com/fliks-app/fliks/issues/1575)
* **player:** open the player in landscape on phones ([#1586](https://github.com/fliks-app/fliks/issues/1586)) ([cce704c](https://github.com/fliks-app/fliks/commit/cce704c6b21f3dcd2009278b7e0ed38dcb850462))
* **windows:** ship the server and the desktop client through Velopack ([#1570](https://github.com/fliks-app/fliks/issues/1570)) ([b748d5b](https://github.com/fliks-app/fliks/commit/b748d5b922ab0ea5e131128120a31b762b0e596a))


### Bug Fixes

* **home:** space the loading skeleton from the customize card ([#1589](https://github.com/fliks-app/fliks/issues/1589)) ([233ea13](https://github.com/fliks-app/fliks/commit/233ea1387cb7fa03d4192423708675c54c9bf18d))
* **ios-player:** enter picture-in-picture when the app is backgrounded ([#1585](https://github.com/fliks-app/fliks/issues/1585)) ([8e6d829](https://github.com/fliks-app/fliks/commit/8e6d829d799778ffc35bd70c92c503a3ac638a40))
* **ios:** declare the camera usage description ([#1587](https://github.com/fliks-app/fliks/issues/1587)) ([702ba26](https://github.com/fliks-app/fliks/commit/702ba26ff1e4602321112a52f172070a6fe92235))
* **library-ingest:** replace the superseded file on a download upgrade ([#1581](https://github.com/fliks-app/fliks/issues/1581)) ([a23ab48](https://github.com/fliks-app/fliks/commit/a23ab48a1aa85b62fbfc2385d6324d65b6e97400))
* **release-parsing:** read season, episode and series ranges in release titles ([#1582](https://github.com/fliks-app/fliks/issues/1582)) ([a0d0e0d](https://github.com/fliks-app/fliks/commit/a0d0e0d3242ff93416a480212b4362d8d5fd5ce7))
* **release-scoring:** search a readable title and reject unreadable mismatches ([#1580](https://github.com/fliks-app/fliks/issues/1580)) ([af8c339](https://github.com/fliks-app/fliks/commit/af8c3397564a80c067c041bcf539cb693f6d0fa9))
* **streaming:** keep the multi-audio hls_time under one encoder GOP ([#1576](https://github.com/fliks-app/fliks/issues/1576)) ([b269687](https://github.com/fliks-app/fliks/commit/b269687711572cb8f8fcd81dc9998cabe6c21631))

## [4.3.1](https://github.com/fliks-app/fliks/compare/v4.3.0...v4.3.1) (2026-10-02)


### Bug Fixes

* **server:** report the real version outside the docker image ([#1567](https://github.com/fliks-app/fliks/issues/1567)) ([cc26cf4](https://github.com/fliks-app/fliks/commit/cc26cf4b5687ab16d7ef2b2bc5713b4c6918f0ca))
* **sse:** stop the unreachable banner on resume after a long background ([#1571](https://github.com/fliks-app/fliks/issues/1571)) ([43f111b](https://github.com/fliks-app/fliks/commit/43f111b0e9838714a268f12db532e1dfb0e0a314))
* **streaming:** resolve a master pin above the source to the nearest rung ([#1572](https://github.com/fliks-app/fliks/issues/1572)) ([8dc78ab](https://github.com/fliks-app/fliks/commit/8dc78ab6a3cbe928e34ba85efed080eee945ccc1))

## [4.3.0](https://github.com/fliks-app/fliks/compare/v4.2.1...v4.3.0) (2026-09-30)


### Features

* **android:** background playback and media notifications ([#1535](https://github.com/fliks-app/fliks/issues/1535)) ([8213193](https://github.com/fliks-app/fliks/commit/82131939b24e2d20bbc4c48f4b222013e928d8b6))
* **android:** crop black bars in the native player ([#1530](https://github.com/fliks-app/fliks/issues/1530)) ([26faecb](https://github.com/fliks-app/fliks/commit/26faecbe0e9173d8d9877691f2bf4b6c485f2111))
* **connectivity:** show a server-unreachable pill after resume ([#1548](https://github.com/fliks-app/fliks/issues/1548)) ([adc6069](https://github.com/fliks-app/fliks/commit/adc606916215e776f3eb10a5d530277d2eb24b7d))
* **desktop-update:** warn when the client update is newer than the server ([#1549](https://github.com/fliks-app/fliks/issues/1549)) ([f8c050e](https://github.com/fliks-app/fliks/commit/f8c050e29f4fe3d36c4b2a9d226df75a0b6934f4))
* **desktop:** present Dolby Vision on Windows through gpu-next ([#1497](https://github.com/fliks-app/fliks/issues/1497)) ([a45a80f](https://github.com/fliks-app/fliks/commit/a45a80fe9ee92e4384aa4654f326fb05dd6209a8))
* **import-disk:** import unknown titles through the library scan panel ([#1501](https://github.com/fliks-app/fliks/issues/1501)) ([6996b44](https://github.com/fliks-app/fliks/commit/6996b4493a76c71c754ebd27059d3e3153337919))
* **ios:** crop black bars in the native player ([#1528](https://github.com/fliks-app/fliks/issues/1528)) ([6c1cf26](https://github.com/fliks-app/fliks/commit/6c1cf26a551a19d5c4a4b02152ba64404ca24dd5))
* **ios:** lock-screen playback controls for local playback ([#1541](https://github.com/fliks-app/fliks/issues/1541)) ([8eae9c9](https://github.com/fliks-app/fliks/commit/8eae9c933da7d9367d388aa8dc00cf879da90d8b))
* **ios:** play on AirPlay from the device picker ([#1555](https://github.com/fliks-app/fliks/issues/1555)) ([bc95f8f](https://github.com/fliks-app/fliks/commit/bc95f8fdfc380c082a584829df1264c4c86cda52))
* **notifications:** stop and like buttons, fanart for remote targets ([#1537](https://github.com/fliks-app/fliks/issues/1537)) ([4b7b87c](https://github.com/fliks-app/fliks/commit/4b7b87c705cd882fb316714cc805cbaca158745e))
* **plugin-ui:** run a provider action after save and toast its result ([#1504](https://github.com/fliks-app/fliks/issues/1504)) ([bacb3b2](https://github.com/fliks-app/fliks/commit/bacb3b297d159155a52392db50a5ed097e0be6d4))
* **streaming:** backfill keyframe scans for files imported before 4.3 ([#1522](https://github.com/fliks-app/fliks/issues/1522)) ([2a49b27](https://github.com/fliks-app/fliks/commit/2a49b2742113206996d1375081dd5b399bd67e39))
* **streaming:** declare Dolby Vision support per profile ([#1483](https://github.com/fliks-app/fliks/issues/1483)) ([7444311](https://github.com/fliks-app/fliks/commit/74443113d750eebeada9e388ead498946dfb3770)), closes [#1479](https://github.com/fliks-app/fliks/issues/1479) [#1481](https://github.com/fliks-app/fliks/issues/1481)
* **streaming:** default the HDR tone-map curve to mobius ([#1506](https://github.com/fliks-app/fliks/issues/1506)) ([526b750](https://github.com/fliks-app/fliks/commit/526b7502b0786f861693f842b0db8a4e673868cc))
* **streaming:** keep NVENC and AMF HDR tonemapping on the GPU ([#1491](https://github.com/fliks-app/fliks/issues/1491)) ([9a9b4a0](https://github.com/fliks-app/fliks/commit/9a9b4a029a961b649832858b38bffa1147b39e4c))
* **streaming:** remux Dolby Vision profile 5 and signal profile 10 ([#1478](https://github.com/fliks-app/fliks/issues/1478)) ([4188f27](https://github.com/fliks-app/fliks/commit/4188f276cb836d92f9756cd120a038a4f9f6fc63))
* **streaming:** send no-base Dolby Vision as HDR10 to HDR clients ([#1498](https://github.com/fliks-app/fliks/issues/1498)) ([5537e82](https://github.com/fliks-app/fliks/commit/5537e8249f82be39cfbcec59212fb1adb6077466))
* **streaming:** serve the remux to every client and keep the stats truthful ([#1469](https://github.com/fliks-app/fliks/issues/1469)) ([9437b56](https://github.com/fliks-app/fliks/commit/9437b5661cd29233f58f8f864f06f29bf5a0e2b5))
* **streaming:** signal Dolby Vision profile 8 on the remux ([#1477](https://github.com/fliks-app/fliks/issues/1477)) ([904220e](https://github.com/fliks-app/fliks/commit/904220ecca9a084505c8c67ec38ed905f9d33579))
* **streaming:** throttle ffmpeg runs against the viewer's playhead ([#1475](https://github.com/fliks-app/fliks/issues/1475)) ([4776894](https://github.com/fliks-app/fliks/commit/477689489197e7b9a3932726ea58c13eacfb1ff0)), closes [#1471](https://github.com/fliks-app/fliks/issues/1471)
* **streaming:** tonemap Dolby Vision profile 5 in Metal on VideoToolbox ([#1487](https://github.com/fliks-app/fliks/issues/1487)) ([6a59290](https://github.com/fliks-app/fliks/commit/6a59290624cd4374d827e02799a74e6b4dd09ea6))
* **streaming:** tonemap no-base Dolby Vision in Vulkan on VAAPI hosts ([#1489](https://github.com/fliks-app/fliks/issues/1489)) ([dbd1879](https://github.com/fliks-app/fliks/commit/dbd18790c7b4b9638791981cff334b8f9be8d222))
* **subtitles:** confirm corrections and blacklist with an explanation ([#1532](https://github.com/fliks-app/fliks/issues/1532)) ([f1c58d6](https://github.com/fliks-app/fliks/commit/f1c58d63c8ea38a8eff84112b435b4d6c54f66d3))
* **tizen:** crop black bars on the AVPlay video plane ([#1531](https://github.com/fliks-app/fliks/issues/1531)) ([9253d77](https://github.com/fliks-app/fliks/commit/9253d77d27de7ec46ebf00e84868b6b6286d7b7f))
* **tmdb-preview:** open instantly from a card with the poster morph ([#1533](https://github.com/fliks-app/fliks/issues/1533)) ([e9eb327](https://github.com/fliks-app/fliks/commit/e9eb3270275d1324ccbf7acd33e5706a59112ef3))
* **windows:** open the browser on every manual launch of the server ([#1562](https://github.com/fliks-app/fliks/issues/1562)) ([827e2d5](https://github.com/fliks-app/fliks/commit/827e2d5c01dacfd883bb72a3b7c89f78223a2d14))
* **windows:** restyle the first-launch window and close it once ready ([#1559](https://github.com/fliks-app/fliks/issues/1559)) ([0c6ad93](https://github.com/fliks-app/fliks/commit/0c6ad932d45b3b0aab20c47c4de99fcf24815649))
* **windows:** show a setup window on the server's first launch ([#1558](https://github.com/fliks-app/fliks/issues/1558)) ([12380b0](https://github.com/fliks-app/fliks/commit/12380b06f2e23e9f334c96b331e0a74b4f37b0f2))
* **windows:** show the setup window after an update too ([#1564](https://github.com/fliks-app/fliks/issues/1564)) ([f8d7628](https://github.com/fliks-app/fliks/commit/f8d7628287e03b2d8fc9d978bd5f1e74067ad953))


### Bug Fixes

* **android:** address Play Console edge-to-edge and deprecation warnings ([#1539](https://github.com/fliks-app/fliks/issues/1539)) ([9d1f316](https://github.com/fliks-app/fliks/commit/9d1f316a04c27c5141894917a43e4a672822f5d5))
* **android:** stop the splash exit from flashing the bare app on OxygenOS ([#1552](https://github.com/fliks-app/fliks/issues/1552)) ([8c8afdb](https://github.com/fliks-app/fliks/commit/8c8afdbde6d5a20715e1bcd59b19b496c42646b8))
* **cast:** take over a cast session that outlived the webview ([#1536](https://github.com/fliks-app/fliks/issues/1536)) ([2009c66](https://github.com/fliks-app/fliks/commit/2009c66f834d5f19e0806ffa3fa4e2b134ddbec4))
* **connectivity:** retry the server in place instead of reloading the app ([#1553](https://github.com/fliks-app/fliks/issues/1553)) ([72aee42](https://github.com/fliks-app/fliks/commit/72aee42fe7f8f0789000e3317490087ea25295b5))
* **connectivity:** surface a dead link in seconds and render home from cache ([#1551](https://github.com/fliks-app/fliks/issues/1551)) ([a5f2a15](https://github.com/fliks-app/fliks/commit/a5f2a15fb7efe5251c375ee41fbc119bc15ad190))
* **desktop:** fall back from gpu-next and pin the Windows mpv build ([#1502](https://github.com/fliks-app/fliks/issues/1502)) ([78d24d2](https://github.com/fliks-app/fliks/commit/78d24d28367920a5f6f7945db938f5b5504dec10))
* **desktop:** harden the gpu-next probe, Amazon publish and macOS signing ([#1511](https://github.com/fliks-app/fliks/issues/1511)) ([b28fcc1](https://github.com/fliks-app/fliks/commit/b28fcc158a38dd101a973577bbf8eb32a947c287))
* **desktop:** untrack the self-referencing node_modules symlink ([#1547](https://github.com/fliks-app/fliks/issues/1547)) ([dc728e1](https://github.com/fliks-app/fliks/commit/dc728e12ac56d4bf066cfb7e398530b6de5f4ce9))
* **import-disk:** make orphan imports race-safe and surface skipped files ([#1514](https://github.com/fliks-app/fliks/issues/1514)) ([281ff9e](https://github.com/fliks-app/fliks/commit/281ff9eca7e575cec03b4ee144ee534a82bfc486))
* **library-ingest:** ignore a caller episode from another media ([30d5905](https://github.com/fliks-app/fliks/commit/30d590521f626f71e3e9f379d2984c62eb970454))
* **library:** count series with a missing monitored episode as missing ([#1500](https://github.com/fliks-app/fliks/issues/1500)) ([a9ed8ef](https://github.com/fliks-app/fliks/commit/a9ed8efa2791752ff66361aa0011a63e444788e1))
* **macos:** mirror the Homebrew keg layout for bundled postgres ([#1488](https://github.com/fliks-app/fliks/issues/1488)) ([2e64403](https://github.com/fliks-app/fliks/commit/2e64403be2a2bdd4928dd6dac6738366a24dbb12))
* **macos:** wait for node and postgres to stop before the app exits ([#1544](https://github.com/fliks-app/fliks/issues/1544)) ([f4d9852](https://github.com/fliks-app/fliks/commit/f4d985286946420936d7de8ab4ec7cc4472e5ae0))
* **media:** skip bonus files on rescan and harden concurrent relinks ([#1523](https://github.com/fliks-app/fliks/issues/1523)) ([ef83adc](https://github.com/fliks-app/fliks/commit/ef83adcd0d594b0512452b0e3e99897f1edece3b))
* **navigation:** never record a player URL as a back target ([#1545](https://github.com/fliks-app/fliks/issues/1545)) ([4e29206](https://github.com/fliks-app/fliks/commit/4e292066adde9d8a1b768bb6088116658bfd7768))
* **notifications:** seek buttons for films, stop that sticks ([#1538](https://github.com/fliks-app/fliks/issues/1538)) ([5170c51](https://github.com/fliks-app/fliks/commit/5170c518f5833540fb62ce13fc1a4d402ab47560))
* **orphan-scan:** drop the file extension from the guessed title ([#1507](https://github.com/fliks-app/fliks/issues/1507)) ([da33f7a](https://github.com/fliks-app/fliks/commit/da33f7ab418c5c063af6ed16e198123b1e8cc983))
* **orphan-scan:** search again after a group is renamed ([b4e12fe](https://github.com/fliks-app/fliks/commit/b4e12fef2f56e4c34b536a49921feb509cccf197))
* **player:** finish setup after a copy fallback and map audio by language ([#1515](https://github.com/fliks-app/fliks/issues/1515)) ([47ae9c2](https://github.com/fliks-app/fliks/commit/47ae9c2c09a6f75b68ee1e22c5c197430db347f7))
* **player:** make the copy fallback wait for the first load ([#1524](https://github.com/fliks-app/fliks/issues/1524)) ([de168a7](https://github.com/fliks-app/fliks/commit/de168a7d0978b52f3e4f5fe201da356b520c73b3))
* **player:** no paused flash or second spinner when playback starts ([#1529](https://github.com/fliks-app/fliks/issues/1529)) ([7906dc2](https://github.com/fliks-app/fliks/commit/7906dc21d945e52193479c4bec478da38bdd9853))
* **plugins:** survive a database restore into a fresh install ([#1503](https://github.com/fliks-app/fliks/issues/1503)) ([72fa075](https://github.com/fliks-app/fliks/commit/72fa075b89b6e4d9a631feedc7dabdcd47c29f59))
* **server:** always keep server data in the Fliks Server folder ([#1560](https://github.com/fliks-app/fliks/issues/1560)) ([7df531a](https://github.com/fliks-app/fliks/commit/7df531a85c12feea68164de1d0fe353ca2d4cffb))
* **settings:** label mobius as the default tone-map curve ([#1510](https://github.com/fliks-app/fliks/issues/1510)) ([ced355e](https://github.com/fliks-app/fliks/commit/ced355e6dc5c85267a39344a34ed4ccd66bcd7db))
* **spatial-nav:** pace only held keys and stop row-end jumps ([#1534](https://github.com/fliks-app/fliks/issues/1534)) ([06ea1ce](https://github.com/fliks-app/fliks/commit/06ea1ce2db1370b5b1f60829c496913660159b86))
* **streaming:** align encoder args with the bundled ffmpeg ([#1494](https://github.com/fliks-app/fliks/issues/1494)) ([fd2cd6a](https://github.com/fliks-app/fliks/commit/fd2cd6ab727a674e7a08b81dd2b5c4a90a13ca65))
* **streaming:** apply the DV RPU for HLG-base tone-maps ([#1526](https://github.com/fliks-app/fliks/issues/1526)) ([efd180b](https://github.com/fliks-app/fliks/commit/efd180b2f9a56f9e1c394465f9cad534589c5522))
* **streaming:** enable AMF HDR rungs and keep AMF burn-in on the GPU ([#1496](https://github.com/fliks-app/fliks/issues/1496)) ([49dd2c1](https://github.com/fliks-app/fliks/commit/49dd2c190b4ff737f2b8e911452fef1d1ab850f6))
* **streaming:** encode HDR rungs on VideoToolbox HEVC Main10 ([#1493](https://github.com/fliks-app/fliks/issues/1493)) ([e7d5e52](https://github.com/fliks-app/fliks/commit/e7d5e520e2e9d760f4d15bf4713a08151bb2a21e))
* **streaming:** fix dv/hdr playback decisions and freeze session inputs ([#1516](https://github.com/fliks-app/fliks/issues/1516)) ([3daa47c](https://github.com/fliks-app/fliks/commit/3daa47cba5ce00dca43ecd47031a3bfcda7ad1b5))
* **streaming:** hash a tonemapped DV session the same at playback-info ([#1485](https://github.com/fliks-app/fliks/issues/1485)) ([b3cf277](https://github.com/fliks-app/fliks/commit/b3cf2777ad3af580ead46197d25edc781ce7fe3d))
* **streaming:** keep raw profile 7 off clients that cannot decode it ([#1486](https://github.com/fliks-app/fliks/issues/1486)) ([255653b](https://github.com/fliks-app/fliks/commit/255653b4e195094d563de418603bfea6ecbe20f3))
* **streaming:** keep the mpeg-ts clock break and harden scan/remux ([#1512](https://github.com/fliks-app/fliks/issues/1512)) ([e972880](https://github.com/fliks-app/fliks/commit/e972880342943cc0bb44683c14e2a1720373d7f0))
* **streaming:** let audio-less files DirectPlay and drop their phantom AAC ([#1499](https://github.com/fliks-app/fliks/issues/1499)) ([49864f0](https://github.com/fliks-app/fliks/commit/49864f00bb6ef967c0cd0dbab0ac044ea4718abc))
* **streaming:** measure the throttle frontier on the run's own output ([#1543](https://github.com/fliks-app/fliks/issues/1543)) ([b8d6f72](https://github.com/fliks-app/fliks/commit/b8d6f7266429e8ca6d2e3f42aacadd18fc97d014)), closes [#1542](https://github.com/fliks-app/fliks/issues/1542)
* **streaming:** persist the keyframe scan and tighten audio decisions ([#1467](https://github.com/fliks-app/fliks/issues/1467)) ([17ce807](https://github.com/fliks-app/fliks/commit/17ce807dc529168ccb6f5e6759a5a9ebb9c72052))
* **streaming:** prove remux GOP completeness in decode time ([#1476](https://github.com/fliks-app/fliks/issues/1476)) ([1651dc7](https://github.com/fliks-app/fliks/commit/1651dc7b0e9b56436a506c4d2407646389eb5770))
* **streaming:** prove the hdr10 reshape chain at boot and serialise probes ([#1525](https://github.com/fliks-app/fliks/issues/1525)) ([0cf9847](https://github.com/fliks-app/fliks/commit/0cf9847a68d985de1c3eacb6e90098f79dcbe134))
* **streaming:** re-probe stale rows in the background and settle test debt ([#1474](https://github.com/fliks-app/fliks/issues/1474)) ([30e68d4](https://github.com/fliks-app/fliks/commit/30e68d43a8dfa9b6775e88874cc00863c7e42c48))
* **streaming:** speak SVT-AV1 4 rate control and HDR metadata ([#1492](https://github.com/fliks-app/fliks/issues/1492)) ([ec8a135](https://github.com/fliks-app/fliks/commit/ec8a13588caa992b62925ff8f862157c9e2542be))
* **streaming:** stop tonemap fallbacks from silently degrading ([#1513](https://github.com/fliks-app/fliks/issues/1513)) ([baafd74](https://github.com/fliks-app/fliks/commit/baafd7459e002b379bc72a8a1c0c0fd2faa35e96))
* **streaming:** tag SDR output, strip HDR metadata and keep text burn-in on the GPU ([#1495](https://github.com/fliks-app/fliks/issues/1495)) ([0afb983](https://github.com/fliks-app/fliks/commit/0afb9831186a35eda4505542a94dc7b8e32251e0))
* **streaming:** tonemap Dolby Vision on the GPU with its RPU applied ([#1484](https://github.com/fliks-app/fliks/issues/1484)) ([c3ae7ba](https://github.com/fliks-app/fliks/commit/c3ae7ba06051711d89b094c854fa92c70b1c3216)), closes [#1482](https://github.com/fliks-app/fliks/issues/1482)
* **subtitles:** make the android bottom margin measure from the edge ([#1540](https://github.com/fliks-app/fliks/issues/1540)) ([d2af2af](https://github.com/fliks-app/fliks/commit/d2af2af89d14fd30755c166d478affd508cf855d))
* **subtitles:** stop the subtitles modal refetching its list forever ([#1470](https://github.com/fliks-app/fliks/issues/1470)) ([536709c](https://github.com/fliks-app/fliks/commit/536709cdbfaccf44425d0d3bcead0d861e365b5c))
* **transcode-cache:** let gc see per-rendition segment dirs ([#1509](https://github.com/fliks-app/fliks/issues/1509)) ([f2eac82](https://github.com/fliks-app/fliks/commit/f2eac828000bfc16b00339cb00f818407a034812))
* **windows:** kill node, postgres and ffmpeg with the tray ([#1556](https://github.com/fliks-app/fliks/issues/1556)) ([1b70b38](https://github.com/fliks-app/fliks/commit/1b70b38b21de4fd5855f10800e5b1af90160356e)), closes [#1542](https://github.com/fliks-app/fliks/issues/1542)
* **windows:** name the server app Fliks Server like macOS ([#1557](https://github.com/fliks-app/fliks/issues/1557)) ([b0c0168](https://github.com/fliks-app/fliks/commit/b0c016854c8d728ede0bc618cd0ed3b2fc3dddfc))
* **windows:** size the first-launch window to its content ([#1561](https://github.com/fliks-app/fliks/issues/1561)) ([106d285](https://github.com/fliks-app/fliks/commit/106d2859e7fec7d603663854ae24f355cc237ce2))
* **windows:** stop postgres without spawning pg_ctl on logoff ([#1563](https://github.com/fliks-app/fliks/issues/1563)) ([7302483](https://github.com/fliks-app/fliks/commit/73024837e1611a51452d47ebafd5aac0de684c7a))


### Performance Improvements

* **macos:** sign bundled binaries in parallel ([#1490](https://github.com/fliks-app/fliks/issues/1490)) ([8b73267](https://github.com/fliks-app/fliks/commit/8b732677ad7fa04cd07c9355d3ed01c60d214c3c))

## [4.2.1](https://github.com/fliks-app/fliks/compare/v4.2.0...v4.2.1) (2026-09-26)


### Features

* **subtitles:** list the translation engine's models instead of a fixed set ([#1463](https://github.com/fliks-app/fliks/issues/1463)) ([6fb6e38](https://github.com/fliks-app/fliks/commit/6fb6e3851e1b60f47deca3b54117167c25e45484))


### Bug Fixes

* **android:** repair the library slide, the dock and the keyboard state ([#1462](https://github.com/fliks-app/fliks/issues/1462)) ([1be6c23](https://github.com/fliks-app/fliks/commit/1be6c2302c7607367187f18fb795d180e54c84f0))
* **library:** dismiss the keyboard on enter in the search bar ([#1465](https://github.com/fliks-app/fliks/issues/1465)) ([9d50262](https://github.com/fliks-app/fliks/commit/9d502623c8a11f4d0e09e2cbcfb0fd6719f94ffc))
* **streaming:** keep audio and video on one source timeline ([#1464](https://github.com/fliks-app/fliks/issues/1464)) ([94a22e8](https://github.com/fliks-app/fliks/commit/94a22e8ee04b84afc7a975ed0ab8746d03862740))
* **subtitles:** scope the modal to the active file and clean up on delete ([#1460](https://github.com/fliks-app/fliks/issues/1460)) ([0607bc3](https://github.com/fliks-app/fliks/commit/0607bc33d285252b4d36971547d772ce84271111))


### Miscellaneous Chores

* release 4.2.1 ([#1466](https://github.com/fliks-app/fliks/issues/1466)) ([700f727](https://github.com/fliks-app/fliks/commit/700f7279b597ac92b99e05e3d37a112ce7aac167))

## [4.2.0](https://github.com/fliks-app/fliks/compare/v4.1.1...v4.2.0) (2026-09-25)


### Features

* **admin:** replace status badges with enabled switches in admin tables ([c7655a2](https://github.com/fliks-app/fliks/commit/c7655a240a5f32a4e89809df6b5a23bda0bf3086))
* **livetv:** add live TV with channels, programme guide and playback ([#1386](https://github.com/fliks-app/fliks/issues/1386)) ([985919e](https://github.com/fliks-app/fliks/commit/985919e20dc4d5da8659bddee5f09f09fd9a7ab9))
* **livetv:** expose the live TV settings in the admin ([0d0726d](https://github.com/fliks-app/fliks/commit/0d0726dd0e3eeae4d5d79786666df60f2b84bcd8))
* **livetv:** gate live TV behind its own permission ([4c1e7b5](https://github.com/fliks-app/fliks/commit/4c1e7b553e14d113c01acff2670c49621d1d0c4d))
* **livetv:** manage channel group access from the admin ([23db8c6](https://github.com/fliks-app/fliks/commit/23db8c6bca63b8ddbd46239e2f253dc42bc6465a))
* **livetv:** serve the access overview and make exemptions stick ([b7e63a2](https://github.com/fliks-app/fliks/commit/b7e63a2c29db715f5ff2556129ee04914a156421))
* **livetv:** show guide sources as an enabled switch ([4ebebeb](https://github.com/fliks-app/fliks/commit/4ebebeb814f744b0dcf7fbe7064ade878dcc2826))
* **livetv:** warn before a provider account expires ([498fbb6](https://github.com/fliks-app/fliks/commit/498fbb6a320db730553c2a43f514fe7191a9bee6))
* **plugins:** open the status detail from the badge ([10c139e](https://github.com/fliks-app/fliks/commit/10c139e95ec0aec69eece08e3e92f0cf5b9fe219))
* **subtitle-providers:** swap the translation status column for a switch ([f2ebcf2](https://github.com/fliks-app/fliks/commit/f2ebcf2f7ebc92b7adcf02e2ac160efdb805fb24))
* **subtitles:** resolve the second-person register once per translation ([#1437](https://github.com/fliks-app/fliks/issues/1437)) ([2701971](https://github.com/fliks-app/fliks/commit/2701971a52a24399aaacced9b6f9eba550574114))
* **tmdb-preview:** open the media after approving a request ([c93bed1](https://github.com/fliks-app/fliks/commit/c93bed10c2c4d2a956b1057abed9a6e4c5fbaf9b))


### Bug Fixes

* **android:** restore the checkout-relative capacitor module paths ([144e186](https://github.com/fliks-app/fliks/commit/144e186d2f4421083936f19dbb9128a597192782))
* close the gaps a review of the 4.2.0 release found ([#1454](https://github.com/fliks-app/fliks/issues/1454)) ([990a10d](https://github.com/fliks-app/fliks/commit/990a10dd3bd63e6c60e0de5731cf2f3560b29929))
* close the gaps found while writing the docs sites ([#1448](https://github.com/fliks-app/fliks/issues/1448)) ([19b3ef6](https://github.com/fliks-app/fliks/commit/19b3ef63ed9117872847bab6dd222f60174770a9))
* **live-tv:** close client-side gaps found in the release review ([#1455](https://github.com/fliks-app/fliks/issues/1455)) ([9762a2d](https://github.com/fliks-app/fliks/commit/9762a2d9b4225f2e16eaaebd256a44dad3030a85))
* **livetv:** close the backend gaps found in the 4.2.0 release review ([#1458](https://github.com/fliks-app/fliks/issues/1458)) ([8f31f81](https://github.com/fliks-app/fliks/commit/8f31f811b062194305b5fed9fd67ffb18c000416))
* **livetv:** close the guide authorization leaks ([173c08d](https://github.com/fliks-app/fliks/commit/173c08d7f869574abb618b3a7ba1cb0c86948903))
* **livetv:** coalesce concurrent opens of the same session ([3423477](https://github.com/fliks-app/fliks/commit/34234773459932adcaf7bbdf683ca0405c6b2f6a))
* **livetv:** drop group grants when a group stops being restricted ([6de6bbe](https://github.com/fliks-app/fliks/commit/6de6bbee2570255e27b917b42002782096e9111b))
* **livetv:** expire group grants once a group leaves the lineup ([b87fe97](https://github.com/fliks-app/fliks/commit/b87fe97f110007fb43c459c8273bf257cef1cc51))
* **livetv:** filter the channel list on the server ([1c0eee0](https://github.com/fliks-app/fliks/commit/1c0eee02f30f8053e97bc99082405ac4f7d1b0a7))
* **livetv:** fold group-name casing consistently across group access ([#1430](https://github.com/fliks-app/fliks/issues/1430)) ([83dbc04](https://github.com/fliks-app/fliks/commit/83dbc04e20ea64e514f2ee905206e9f9bf7afd01))
* **livetv:** harden the parsers, the provider secret and outbound fetches ([e71c935](https://github.com/fliks-app/fliks/commit/e71c9350743ce6218ef3f2bca35ab3b8b8891279))
* **livetv:** keep direct-play sessions alive past the viewer TTL ([ceba845](https://github.com/fliks-app/fliks/commit/ceba845f83dd959762a94f71ac29e515cb399dde))
* **livetv:** make the adult pattern and the access writes hold ([54d9a37](https://github.com/fliks-app/fliks/commit/54d9a37744b28f39f9b9dfd2dab4cebc94bee167))
* **livetv:** normalise channel group names before comparing them ([5eed9f2](https://github.com/fliks-app/fliks/commit/5eed9f2f2f0eb43b50fa1c171ac4db2a2ac449f1))
* **livetv:** recheck access while a stream is being served ([3dfd3ff](https://github.com/fliks-app/fliks/commit/3dfd3fff4ecc28471c496eb38849354a80f1d783))
* **livetv:** repair stored logo paths and keep the group index ([b7ad1a9](https://github.com/fliks-app/fliks/commit/b7ad1a948b36d7f72c4fdaa53e967d100ef53676))
* **livetv:** report full access, exemptions and gate channel logos ([cb7b7ab](https://github.com/fliks-app/fliks/commit/cb7b7ab2d7481d44548745b7823644ab85da0902))
* **livetv:** serialise channel switches and keep failures in the player ([59b93df](https://github.com/fliks-app/fliks/commit/59b93df026b2b413cd4103a42ee9dd94889306fd))
* **livetv:** surface a failed adult-group guard ([7e888c0](https://github.com/fliks-app/fliks/commit/7e888c0f36ddb94f453c9df07bd58f34bf59684c))
* **livetv:** translate the ungrouped placeholder and refresh access state ([136299d](https://github.com/fliks-app/fliks/commit/136299d3b2d1a04967184372b6b818235eaa1803))
* **livetv:** unfreeze the guide pagination and its now markers ([b16e823](https://github.com/fliks-app/fliks/commit/b16e8235bdf0dd52ae14a6d391e9cbf06f20c9f0))
* **page-slide:** consume the arming before every early return ([6ecf827](https://github.com/fliks-app/fliks/commit/6ecf827cb81527216ffc21607dee30c55317e0b6))
* **page-slide:** never push on the way back ([9b375f1](https://github.com/fliks-app/fliks/commit/9b375f1be29884e03b891a3594b69ea9c7c12d71))
* **page-slide:** stop the stack counter from drifting ([c0a1442](https://github.com/fliks-app/fliks/commit/c0a144258a0ffe4ce5b23125fdf3d4b9495642ae))
* **player:** give top-aligned subtitles their own margin on every player ([#1452](https://github.com/fliks-app/fliks/issues/1452)) ([a22f9d8](https://github.com/fliks-app/fliks/commit/a22f9d88002e151e1e1340dce44b2ba125115f0c))
* **player:** keep a double click from toggling play/pause ([#1451](https://github.com/fliks-app/fliks/issues/1451)) ([f97262f](https://github.com/fliks-app/fliks/commit/f97262fd41387df77468ebac307681c09e3a388b))
* **provider-list:** strip entity metadata from update payloads ([182f6ba](https://github.com/fliks-app/fliks/commit/182f6bafe6fd0cbebec6c3a995fe1c502196dd37))
* refuse work already in flight instead of running it twice ([#1433](https://github.com/fliks-app/fliks/issues/1433)) ([cb9d7ed](https://github.com/fliks-app/fliks/commit/cb9d7edd4b2020c4e9b67a765ac58fc862c4d5f5))
* **route-reuse:** close open dialogs before caching a detached route ([83bdd3e](https://github.com/fliks-app/fliks/commit/83bdd3e31963acc5c2ecdf4855ec45f11849da48))
* **settings:** resync enabled switches after a failed toggle ([942754c](https://github.com/fliks-app/fliks/commit/942754c82cf2e9c8355bfb8269c63b958a3e38a8))
* **sse:** reconnect a stream that went silent without erroring ([#1432](https://github.com/fliks-app/fliks/issues/1432)) ([b235767](https://github.com/fliks-app/fliks/commit/b235767c02a31c07a752860e2058ebb72984c45b))
* stop showing work that is dead, gone or unknown to this client ([#1431](https://github.com/fliks-app/fliks/issues/1431)) ([921b6ed](https://github.com/fliks-app/fliks/commit/921b6ed4a61d2985cfc58a7a4427fe81be94f336))
* **subtitles:** announce a finished translation as translated, not downloaded ([#1442](https://github.com/fliks-app/fliks/issues/1442)) ([46f747d](https://github.com/fliks-app/fliks/commit/46f747dfce40b8fa83ef6aa6986e8787bf55a8e6))
* **subtitles:** bind the media guard on the relation, not the RelationId ([#1420](https://github.com/fliks-app/fliks/issues/1420)) ([1b7d8f3](https://github.com/fliks-app/fliks/commit/1b7d8f35e077e340588f21c73d235f6e6d0cb934))
* **subtitles:** break a listing tie on id so rows stop moving ([#1441](https://github.com/fliks-app/fliks/issues/1441)) ([76f8a59](https://github.com/fliks-app/fliks/commit/76f8a5943b3c305b409a2d1714b9dac52e95f372))
* **subtitles:** close the gaps a review of the 4.2.0 translation work found ([#1447](https://github.com/fliks-app/fliks/issues/1447)) ([00ae8d2](https://github.com/fliks-app/fliks/commit/00ae8d22d9ae2af2003bd4a5fcc40c7e646d5849))
* **subtitles:** close the gaps found in the 4.2.0 release review ([#1456](https://github.com/fliks-app/fliks/issues/1456)) ([592892f](https://github.com/fliks-app/fliks/commit/592892f23e7e14f8fb60e2b90db1f92f712d61ab))
* **subtitles:** fit translation requests to the provider token budget ([#1426](https://github.com/fliks-app/fliks/issues/1426)) ([1319bc0](https://github.com/fliks-app/fliks/commit/1319bc0b1d5ed79801e4001f6f1def93fc8552b9))
* **subtitles:** honour top placement tags on every player ([#1450](https://github.com/fliks-app/fliks/issues/1450)) ([c7f42a5](https://github.com/fliks-app/fliks/commit/c7f42a51de2bd190eae3460a0c0403635af48b47))
* **subtitles:** keep cue separators in the common-fixes action ([#1449](https://github.com/fliks-app/fliks/issues/1449)) ([b16f1e1](https://github.com/fliks-app/fliks/commit/b16f1e102ba9f99f04e9a9fdee6711e769032946))
* **subtitles:** make the Supersubtitles movie search return its results ([#1446](https://github.com/fliks-app/fliks/issues/1446)) ([92fb904](https://github.com/fliks-app/fliks/commit/92fb9044a1bad98c4182aa7312a254229352f16e))
* **subtitles:** recognise a truncated batch and stop rediscovering the limit ([#1436](https://github.com/fliks-app/fliks/issues/1436)) ([8dcd055](https://github.com/fliks-app/fliks/commit/8dcd055960e688b461af2d1cb07777834ee29115))
* **subtitles:** refuse a duplicate translation and stop pinning Gemini models ([#1434](https://github.com/fliks-app/fliks/issues/1434)) ([51bc212](https://github.com/fliks-app/fliks/commit/51bc2125f954ef46e648e1e99b17bfe707f4ca3e))
* **subtitles:** resolve a stored credential when testing a saved download provider ([#1444](https://github.com/fliks-app/fliks/issues/1444)) ([bb5b474](https://github.com/fliks-app/fliks/commit/bb5b474e0af4858851965a96e428023046994421))
* **subtitles:** spend the Gemini free tier on cues instead of on overhead ([#1435](https://github.com/fliks-app/fliks/issues/1435)) ([958893d](https://github.com/fliks-app/fliks/commit/958893d6d625ea0bf2ba0f884299b72b4f04d3f4))
* **subtitles:** stop returning the translation provider key to the client ([#1443](https://github.com/fliks-app/fliks/issues/1443)) ([c5091f1](https://github.com/fliks-app/fliks/commit/c5091f1266eb8e956699c8bc215dda64d50e7d81))
* **subtitles:** stop splitting a translation batch on a spent token quota ([#1427](https://github.com/fliks-app/fliks/issues/1427)) ([3e3f9f7](https://github.com/fliks-app/fliks/commit/3e3f9f7afe7167ca10b119138b7c1a9078755d66))
* **subtitles:** stop Supersubtitles crashing on every miss ([#1445](https://github.com/fliks-app/fliks/issues/1445)) ([5a5e954](https://github.com/fliks-app/fliks/commit/5a5e95412fb761e41c92ab75d6e3e7b83245f9cd))
* **subtitles:** treat the detected register as a default, not an override ([#1438](https://github.com/fliks-app/fliks/issues/1438)) ([b3f14b5](https://github.com/fliks-app/fliks/commit/b3f14b564025d771ae5fa00ca296d6e7f2d62996))
* **subtitles:** turn thinking down on Gemma 4 as well as Gemini 3 ([#1440](https://github.com/fliks-app/fliks/issues/1440)) ([80d01c6](https://github.com/fliks-app/fliks/commit/80d01c68b3a19ac774e06179c153e95c614b1513))
* **tmdb-preview:** drop late writes from a destroyed preview ([3550f54](https://github.com/fliks-app/fliks/commit/3550f54ffae5633367ed47623b06ea840e247708))
* **tmdb-preview:** replace the preview in history after approving a request ([#1453](https://github.com/fliks-app/fliks/issues/1453)) ([8084ce9](https://github.com/fliks-app/fliks/commit/8084ce9517a0088da5603afd7031ad733a92b921))

## [4.1.1](https://github.com/fliks-app/fliks/compare/v4.1.0...v4.1.1) (2026-09-14)


### Bug Fixes

* **desktop:** open trailers outside the shell instead of a dead embed ([fb3674d](https://github.com/fliks-app/fliks/commit/fb3674dec9c490e1030c9559d1ac33ebf7dda9f3))
* **desktop:** quit on the Linux compositor window close ([3774566](https://github.com/fliks-app/fliks/commit/3774566ae5fe6f5669c70bfe7c0b69e7cebd587b))

## [4.1.0](https://github.com/fliks-app/fliks/compare/v4.0.0...v4.1.0) (2026-09-13)


### ⚠ BREAKING CHANGES

* **permissions:** a plugin page is served only to users whose permissions satisfy the policy its route declares. Non-admins lose those entries until an admin grants the matching permission under Settings, Roles.

### Features

* **app-settings:** persist settings on change and confirm the destructive clears ([#1313](https://github.com/fliks-app/fliks/issues/1313)) ([c4ea473](https://github.com/fliks-app/fliks/commit/c4ea4731cbb3c5b059c72e4e0f496e023aadc46c))
* **backup:** take a daily backup and let one be deleted ([#1302](https://github.com/fliks-app/fliks/issues/1302)) ([425e376](https://github.com/fliks-app/fliks/commit/425e3766189c1506834ff87ee9dc10dd53f033ad))
* **bottom-sheet:** title every option sheet and picker ([#1372](https://github.com/fliks-app/fliks/issues/1372)) ([c9baa7e](https://github.com/fliks-app/fliks/commit/c9baa7e70a063e823f033762ebfbb73396c6d5f8))
* **client:** hold one ambient backdrop across the normal pages ([#1347](https://github.com/fliks-app/fliks/issues/1347)) ([a031b85](https://github.com/fliks-app/fliks/commit/a031b85260eea4aecbd063394e5ffddcb749e6fb))
* **desktop:** crop black bars locally on the linux client too ([#1337](https://github.com/fliks-app/fliks/issues/1337)) ([eb0dd3b](https://github.com/fliks-app/fliks/commit/eb0dd3b255700bedf31e11b23717a302281fc148))
* **desktop:** let the .deb install its own updates ([#1335](https://github.com/fliks-app/fliks/issues/1335)) ([819d09f](https://github.com/fliks-app/fliks/commit/819d09f93bdde062be9d468dfeb7c4509e659a18))
* **desktop:** navigate with the mouse thumb buttons on linux ([#1341](https://github.com/fliks-app/fliks/issues/1341)) ([45206dc](https://github.com/fliks-app/fliks/commit/45206dc3065a40608dddb22c0a829fdae8b6d1af))
* **desktop:** play the player-close transition, and keep the backdrop off the video ([#1346](https://github.com/fliks-app/fliks/issues/1346)) ([88ae230](https://github.com/fliks-app/fliks/commit/88ae2301ae30b68a9b7c0d4a18935343aafca22d))
* **desktop:** tone-map HDR locally on linux, on a desktop GL compositor ([#1338](https://github.com/fliks-app/fliks/issues/1338)) ([995ef3c](https://github.com/fliks-app/fliks/commit/995ef3c9a47b9e27dd2c0a0efbc9feb5c98c2079))
* **ios:** add a native left-edge back swipe ([#1354](https://github.com/fliks-app/fliks/issues/1354)) ([2a96e99](https://github.com/fliks-app/fliks/commit/2a96e998641c513f2b8bf11e649ab8629ab40701))
* **layout:** animate the dock's more menu and outline both bars ([#1303](https://github.com/fliks-app/fliks/issues/1303)) ([6d045cc](https://github.com/fliks-app/fliks/commit/6d045cc33075f897724f59c9f7c99957e675e944))
* **layout:** blur the mobile topbar and dock on every page ([#1299](https://github.com/fliks-app/fliks/issues/1299)) ([3200694](https://github.com/fliks-app/fliks/commit/3200694c0678dff3f495f084cc4b814272c14f95))
* **libraries:** resolve the destination instead of flagging a default ([#1362](https://github.com/fliks-app/fliks/issues/1362)) ([d41fa98](https://github.com/fliks-app/fliks/commit/d41fa98defa81ca4f30bad2403a14983bda337c9))
* **media-detail:** offer the episode list view on TV too ([#1328](https://github.com/fliks-app/fliks/issues/1328)) ([a648cf4](https://github.com/fliks-app/fliks/commit/a648cf4dd6d4352942e71a896a069941038a9056))
* **media-import:** pick the monitored seasons, and stop serialising season reads ([#1330](https://github.com/fliks-app/fliks/issues/1330)) ([f073cbb](https://github.com/fliks-app/fliks/commit/f073cbb833028104d589ee4af208bde653979b01))
* **navigation:** slide between home and a library on the native shells ([#1369](https://github.com/fliks-app/fliks/issues/1369)) ([cf9edd8](https://github.com/fliks-app/fliks/commit/cf9edd8dc39576b2b201dacd358af8261e0b97d4))
* **navigation:** stack every page a card opens, with the slide or the morph ([#1370](https://github.com/fliks-app/fliks/issues/1370)) ([286eb9c](https://github.com/fliks-app/fliks/commit/286eb9c4fc1393321b4f90a9db1da16e7ca23275))
* **permissions:** gate every menu entry on the policy behind it ([#1360](https://github.com/fliks-app/fliks/issues/1360)) ([b1ca2e7](https://github.com/fliks-app/fliks/commit/b1ca2e70dc01e2151eba957d4fe29e7ef16423ac))
* **playback-settings:** add a forced-only subtitle mode and an SDH preference ([#1318](https://github.com/fliks-app/fliks/issues/1318)) ([ba9c81a](https://github.com/fliks-app/fliks/commit/ba9c81ab60dffbef2d7fb35f352712283d55f5f5))
* **player:** add audio selection modes and frame-by-frame stepping ([#1310](https://github.com/fliks-app/fliks/issues/1310)) ([aa697af](https://github.com/fliks-app/fliks/commit/aa697af623c4c4f3d92fac8fa5efc7fcef1dc390))
* **player:** offer the full device picker from the player ([7cd6258](https://github.com/fliks-app/fliks/commit/7cd6258c6d5a89882fce7924c66342621dc392e1))
* **scroll:** let a route own its scrolling, chosen per platform ([#1326](https://github.com/fliks-app/fliks/issues/1326)) ([3fce013](https://github.com/fliks-app/fliks/commit/3fce013cdf9c7ec0ab4462dcbb7c77e10893fc2e)), closes [#1325](https://github.com/fliks-app/fliks/issues/1325)
* **search:** badge the provider cards as a movie or a series ([#1332](https://github.com/fliks-app/fliks/issues/1332)) ([3d6e803](https://github.com/fliks-app/fliks/commit/3d6e803839cd7718fc08108faaebe5940756c61e))
* **setup:** show the logo and a per-server switch spinner ([#1305](https://github.com/fliks-app/fliks/issues/1305)) ([80e520b](https://github.com/fliks-app/fliks/commit/80e520bc8750a869f2677e97adb033ae5b07ff50))
* **streaming:** move the transcode tuning knobs into the admin UI ([#1364](https://github.com/fliks-app/fliks/issues/1364)) ([f1437c7](https://github.com/fliks-app/fliks/commit/f1437c77eb0a00adb2965073e383a7e9d2542ba5))
* **streaming:** retire the env overrides for the tuning settings ([#1365](https://github.com/fliks-app/fliks/issues/1365)) ([825e9ad](https://github.com/fliks-app/fliks/commit/825e9ade051902620767e1e87143e40d0c72147a))
* **subtitles:** keep a failed sync on the row as its own flag ([#1296](https://github.com/fliks-app/fliks/issues/1296)) ([1f2195c](https://github.com/fliks-app/fliks/commit/1f2195ced1c29b6260868f35e28e8d4dc3925fcb))
* **subtitles:** open the failure cause from the activity badge ([#1294](https://github.com/fliks-app/fliks/issues/1294)) ([90dada4](https://github.com/fliks-app/fliks/commit/90dada4e65cc00f8c904e89b023546fe878a52b7))


### Bug Fixes

* **acquisition:** floor release sizes so extras stop passing as the feature ([#1357](https://github.com/fliks-app/fliks/issues/1357)) ([ae63546](https://github.com/fliks-app/fliks/commit/ae635466621dfdfd0bf110949f1417c0e02f50b1))
* **backup:** read the database settings the rest of the app uses ([#1301](https://github.com/fliks-app/fliks/issues/1301)) ([027dc93](https://github.com/fliks-app/fliks/commit/027dc93fe087837c860806f0d0e56051878fa32c))
* **card-actions:** keep the long-press menu open on iOS and drop its touch focus ([#1321](https://github.com/fliks-app/fliks/issues/1321)) ([667ab89](https://github.com/fliks-app/fliks/commit/667ab891703c391c771108c599bc86771296351f))
* **card-actions:** request the thumb variant for the panel preview ([#1306](https://github.com/fliks-app/fliks/issues/1306)) ([8c22efb](https://github.com/fliks-app/fliks/commit/8c22efbb22d461179864209aa0a4ffcd4cfb1be9))
* **client:** crossfade the backdrop image to image, and never through a stale layer ([#1348](https://github.com/fliks-app/fliks/issues/1348)) ([c1f518a](https://github.com/fliks-app/fliks/commit/c1f518ad15fd1deedffdf9ba2e9658bb3d62a459))
* **client:** keep the background crossfade from collapsing into a cut ([#1340](https://github.com/fliks-app/fliks/issues/1340)) ([4c098ce](https://github.com/fliks-app/fliks/commit/4c098cedeb0a64a5b26c7922a17b6e18092d0ea0))
* **client:** keep the poster morph alive across a player visit ([#1343](https://github.com/fliks-app/fliks/issues/1343)) ([3a58d95](https://github.com/fliks-app/fliks/commit/3a58d95bd9b022cc32381e63f4cdbb2d97e166f7))
* **client:** repair the library's return from a media page on iOS ([#1351](https://github.com/fliks-app/fliks/issues/1351)) ([a2acb51](https://github.com/fliks-app/fliks/commit/a2acb51769dcb60af1f4c92c0c0c5496dc452899))
* **client:** resolve the backdrop from what pages declare, not from writes ([#1345](https://github.com/fliks-app/fliks/issues/1345)) ([3551e46](https://github.com/fliks-app/fliks/commit/3551e46040f2c79e8ff186314ffdacc88d964e2d))
* **client:** stop the outgoing page jumping into a view transition ([#1355](https://github.com/fliks-app/fliks/issues/1355)) ([d7d9cb9](https://github.com/fliks-app/fliks/commit/d7d9cb95d638f3483284a27aa6dfcd82938dc012))
* **confirmation-modal:** keep the dialog content during the closing animation ([#1319](https://github.com/fliks-app/fliks/issues/1319)) ([0bae1b3](https://github.com/fliks-app/fliks/commit/0bae1b36fb3287ec55751b4c9760b6a7011f4b18))
* **desktop:** make the linux .deb launch and show its icon ([#1334](https://github.com/fliks-app/fliks/issues/1334)) ([7a63504](https://github.com/fliks-app/fliks/commit/7a63504757ea39f761f1d57cc0779ab07aa4a7a5))
* **desktop:** repair caret, cursor and clicks on the linux shell ([#1339](https://github.com/fliks-app/fliks/issues/1339)) ([0cb2132](https://github.com/fliks-app/fliks/commit/0cb2132be31ebb4b36afef698462e430cfc34246))
* **focus:** stop overlays painting a focus ring after a mouse click ([#1311](https://github.com/fliks-app/fliks/issues/1311)) ([b9a8e00](https://github.com/fliks-app/fliks/commit/b9a8e008a28d8ee08bef5bcf058751aaa2380ea5))
* **home:** revalidate the social cards when the cached page returns ([#1298](https://github.com/fliks-app/fliks/issues/1298)) ([142ccd7](https://github.com/fliks-app/fliks/commit/142ccd7161d493ffb63e4b01f83412a5d5992066))
* **i18n:** use vu for the French watched label in media info ([#1329](https://github.com/fliks-app/fliks/issues/1329)) ([93de832](https://github.com/fliks-app/fliks/commit/93de8323ebb9f9761ea1efe8a5deffb87237724b))
* **layout:** stop the topbar edge flashing white through the blur fade ([#1307](https://github.com/fliks-app/fliks/issues/1307)) ([76bb52d](https://github.com/fliks-app/fliks/commit/76bb52dceb726894c6fa52f954efd902004a8d2a))
* **library:** halve the alphabet-column clearance on TV ([#1320](https://github.com/fliks-app/fliks/issues/1320)) ([6e20eed](https://github.com/fliks-app/fliks/commit/6e20eed13602ca00d7abe0035e23d7dab177cec7))
* **library:** land the back morph on the restored row ([#1356](https://github.com/fliks-app/fliks/issues/1356)) ([bfe6da4](https://github.com/fliks-app/fliks/commit/bfe6da460cb67b3fd83972077eba8cb06b22cd8b))
* **library:** line the toolbar and the grid up on the same right gutter ([#1304](https://github.com/fliks-app/fliks/issues/1304)) ([9f87202](https://github.com/fliks-app/fliks/commit/9f872029e3ef55ffdba0de6ebc352d6fb5c6d586))
* **media-detail:** cross-fade the mobile hero when the picture changes ([#1316](https://github.com/fliks-app/fliks/issues/1316)) ([8c7207e](https://github.com/fliks-app/fliks/commit/8c7207e0fa7d3fc1f43a12e07c620a04098c8cbc))
* **media-detail:** fade the outgoing hero picture instead of the incoming one ([#1317](https://github.com/fliks-app/fliks/issues/1317)) ([db312b2](https://github.com/fliks-app/fliks/commit/db312b2f3525af326733e108027665f67454ff48))
* **media-detail:** land on home after deleting a title, and say so ([#1331](https://github.com/fliks-app/fliks/issues/1331)) ([6425ddc](https://github.com/fliks-app/fliks/commit/6425ddcc9dcd33ee6eeaecb54d604cc6d30866ea))
* **media-detail:** morph between sibling pages, and keep the film in its collection ([#1374](https://github.com/fliks-app/fliks/issues/1374)) ([df677cf](https://github.com/fliks-app/fliks/commit/df677cfd814f8d7c9b7f587dcd3f880bc211d1d0))
* **media-detail:** rail memory across sibling episodes, and slide on the plain links ([#1373](https://github.com/fliks-app/fliks/issues/1373)) ([480e4c7](https://github.com/fliks-app/fliks/commit/480e4c72c7d73925052f92f7d8a021f228fcc971))
* **media:** reset the page and purge caches when a file is deleted ([#1358](https://github.com/fliks-app/fliks/issues/1358)) ([eb28d4f](https://github.com/fliks-app/fliks/commit/eb28d4ff1e90b6fd45b547348c03789ae63d271e))
* **persons:** ask the provider that issued a person id for their credits ([#1359](https://github.com/fliks-app/fliks/issues/1359)) ([23e3cad](https://github.com/fliks-app/fliks/commit/23e3cad121ab573f2c8f07a5f279014e68985d69))
* **player:** read a pause intent instead of the initial paused flag ([#1293](https://github.com/fliks-app/fliks/issues/1293)) ([09a7fcd](https://github.com/fliks-app/fliks/commit/09a7fcd9e034c2a294eb264295c72d2451dc751a))
* **remote:** drop the route mirror while a load is still landing ([fb989db](https://github.com/fliks-app/fliks/commit/fb989db4b2123f132717c58901fa8af0c9d1327c))
* **remote:** open the player directly on a remote load ([#1290](https://github.com/fliks-app/fliks/issues/1290)) ([6477b4f](https://github.com/fliks-app/fliks/commit/6477b4fa535fa57e4c2e6a9b0fdf2cdf293ba750))
* **remote:** release a target that goes offline and keep its exit reachable ([#1289](https://github.com/fliks-app/fliks/issues/1289)) ([76e88c3](https://github.com/fliks-app/fliks/commit/76e88c3b8f23b4fecd667a0fdf7933ae76d47336))
* **requests:** block the form when no reachable library accepts the type ([#1363](https://github.com/fliks-app/fliks/issues/1363)) ([e29c8f7](https://github.com/fliks-app/fliks/commit/e29c8f7fc89cd74aa46d1c7f50674f7cd77e4ec2))
* **select-user:** keep D-pad focus alive on the account picker ([#1308](https://github.com/fliks-app/fliks/issues/1308)) ([f71056a](https://github.com/fliks-app/fliks/commit/f71056abd4645c928ad811deeecc107b8510e3be))
* **streaming:** reach same-language audio renditions on webOS ([#1350](https://github.com/fliks-app/fliks/issues/1350)) ([7e26d5a](https://github.com/fliks-app/fliks/commit/7e26d5a74fe635a596ac1db0f7ba85d51fdf794f))
* **styles:** restore the TV focus ring on the active sidebar entry ([#1309](https://github.com/fliks-app/fliks/issues/1309)) ([a3bfac0](https://github.com/fliks-app/fliks/commit/a3bfac03512e9cc64b05276e43c6ba8a3cf90399))
* **subtitles:** scope the sync reference list to the current episode ([#1352](https://github.com/fliks-app/fliks/issues/1352)) ([ba8981c](https://github.com/fliks-app/fliks/commit/ba8981c27d45ef0129e0afe4519dadb9462fdae6))
* **subtitles:** size android cues off the surface short side ([#1292](https://github.com/fliks-app/fliks/issues/1292)) ([b9182a2](https://github.com/fliks-app/fliks/commit/b9182a280afae111144835f2f9b7b72f0645ff29))
* **subtitles:** translate the subtitle status labels ([#1297](https://github.com/fliks-app/fliks/issues/1297)) ([bfcf52d](https://github.com/fliks-app/fliks/commit/bfcf52d22f52b9ef179441638009ba10de670f0e))
* **trailer:** open youtube trailers outside the iOS webview ([#1368](https://github.com/fliks-app/fliks/issues/1368)) ([893285d](https://github.com/fliks-app/fliks/commit/893285d52fa42fe58f5e53da546f15a4fb0573ba))
* **tv:** give the card rails real room after the last card ([#1300](https://github.com/fliks-app/fliks/issues/1300)) ([576eca4](https://github.com/fliks-app/fliks/commit/576eca4593b141e8e57513f704360e19fea5f2c3))
* **tv:** repair subtitles, hover, logo, device label and relaunch on webOS ([#1327](https://github.com/fliks-app/fliks/issues/1327)) ([b563f04](https://github.com/fliks-app/fliks/commit/b563f04ad2c0810f9c0151288d93dfe93c71ad49))
* **tv:** restore the Tizen app and fix dialog focus on a D-pad ([#1287](https://github.com/fliks-app/fliks/issues/1287)) ([10f4923](https://github.com/fliks-app/fliks/commit/10f4923e971c9f63f02ec6caeaf23e90d74195c5))
* **view-transitions:** repair the chrome and the poster morph on android ([#1291](https://github.com/fliks-app/fliks/issues/1291)) ([9579a2d](https://github.com/fliks-app/fliks/commit/9579a2db357d417fd14478bc36e1ab71721fd808))


### Miscellaneous Chores

* release the permission gating as 4.1.0 ([#1361](https://github.com/fliks-app/fliks/issues/1361)) ([0173fdc](https://github.com/fliks-app/fliks/commit/0173fdc4f8444de800deb74f935d64743b29fb52))

## [4.0.0](https://github.com/fliks-app/fliks/compare/v3.7.0...v4.0.0) (2026-09-06)


### ⚠ BREAKING CHANGES

* **media:** Fliks no longer deletes the `.cache/` directories left in your library folders. Versions before this one cached extracted embedded subtitles in `<media folder>/.cache/subs/`; that cache now lives in the managed images volume, and nothing reads or writes the copies inside your library any more. They are inert and safe to keep, but no rescan will ever remove them: to reclaim the space, delete them yourself, e.g. `find /path/to/library -type d -name .cache -prune -exec rm -rf {} +`.
* **readme:** the volume holding artwork, sprites, extracted subtitles and uploaded avatars is now `/app/data` (`fliks_data`) instead of `/app/images`. Existing installs need no change: `FLIKS_IMAGES_DIR` still works and a volume mounted at `/app/images` is detected and kept, logged once at boot. New installs and the example Compose use the new path. To move onto it, copy the volume before removing the old one — the uploaded avatars cannot be re-fetched. Recipe in README > Hosting notes > "The data volume was renamed".
* **custom-formats:** plugins declaring `pluginApi: 0` are no longer loaded. The acquisition contract's `want` no longer carries `minRankExclusive` / `maxRankInclusive`; core reports the window as RANK_NOT_AN_UPGRADE / RANK_ABOVE_CUTOFF instead. Republish at `pluginApi: 1`.

### Features

* **a11y:** focus the active option when an overlay opens ([166acca](https://github.com/fliks-app/fliks/commit/166acca1475caa951c2655c043a614897046cbc2))
* **cast-overlay:** offer the next episode on the cast and remote controls ([#1214](https://github.com/fliks-app/fliks/issues/1214)) ([efda5b5](https://github.com/fliks-app/fliks/commit/efda5b5474cfa6ae0bf8fa1df310c6f7156a76eb))
* **cast:** leave a Chromecast from the picker, and only one destination at a time ([#1217](https://github.com/fliks-app/fliks/issues/1217)) ([e1bb570](https://github.com/fliks-app/fliks/commit/e1bb570926e69aabc4c61a6365156bfb1b6f3aac))
* **data-table:** add row selection with batch proxy actions ([#1192](https://github.com/fliks-app/fliks/issues/1192)) ([51f3e51](https://github.com/fliks-app/fliks/commit/51f3e51c43b47b2241d09010274c8e9e3750a1fb))
* **data-table:** let a table page report on its whole list ([#1193](https://github.com/fliks-app/fliks/issues/1193)) ([3fda3c1](https://github.com/fliks-app/fliks/commit/3fda3c10128baa35044f632ca166254e2a654f86))
* **data-table:** move the acting row actions into a per-row menu ([#1186](https://github.com/fliks-app/fliks/issues/1186)) ([ca2596d](https://github.com/fliks-app/fliks/commit/ca2596d50e136db9ab471158a9498b9df831eaf6))
* **desktop:** render the mac player through a CAMetalLayer ([#1248](https://github.com/fliks-app/fliks/issues/1248)) ([83ec100](https://github.com/fliks-app/fliks/commit/83ec10013123bb790c84eb798dd4179ffe6e7cef)), closes [#605](https://github.com/fliks-app/fliks/issues/605)
* **home:** show a cached-layout skeleton while the sections load ([9f30abe](https://github.com/fliks-app/fliks/commit/9f30abe7abf948041e491a9de46f9ba5968eefbd))
* **horizontal-scroller:** hold the rail offset across a return ([#1202](https://github.com/fliks-app/fliks/issues/1202)) ([e2ae16e](https://github.com/fliks-app/fliks/commit/e2ae16ea31a6fdac737caebd88893fcdae221d27))
* **hw-decode:** cover nvidia, windows and macos for cropdetect and thumbnails ([#1229](https://github.com/fliks-app/fliks/issues/1229)) ([4c736e9](https://github.com/fliks-app/fliks/commit/4c736e9036d12d5f58fbfc7cee40cdd28c98cb9e)), closes [#1127](https://github.com/fliks-app/fliks/issues/1127) [#1128](https://github.com/fliks-app/fliks/issues/1128) [#1129](https://github.com/fliks-app/fliks/issues/1129)
* **imports:** read nfo fields and sibling artwork for unidentified titles ([#1265](https://github.com/fliks-app/fliks/issues/1265)) ([e8581c0](https://github.com/fliks-app/fliks/commit/e8581c0bfb9d117f31aff3d821c48671a593004d))
* **imports:** surface the orphan batch in the activity table ([#1231](https://github.com/fliks-app/fliks/issues/1231)) ([aa1576d](https://github.com/fliks-app/fliks/commit/aa1576de041afbc7536a967335510dc065e3bb1d)), closes [#1131](https://github.com/fliks-app/fliks/issues/1131)
* **libraries:** add unidentified titles from the orphan scan instead of skipping them ([#1264](https://github.com/fliks-app/fliks/issues/1264)) ([f669a23](https://github.com/fliks-app/fliks/commit/f669a2330392f68ae031133bb2cdfe269a71e974))
* **libraries:** link movie files that sit directly under the library root ([#1269](https://github.com/fliks-app/fliks/issues/1269)) ([1394316](https://github.com/fliks-app/fliks/commit/1394316a34002a3565a815e6ff5c1329fe337161))
* **media-card:** add a like heart beside the actions button ([#1271](https://github.com/fliks-app/fliks/issues/1271)) ([6d4d757](https://github.com/fliks-app/fliks/commit/6d4d7578d8ad8a06f6e37cf49cda01d4ffc34d98))
* **media-card:** expose like / unlike in the card context menu ([#1272](https://github.com/fliks-app/fliks/issues/1272)) ([c536552](https://github.com/fliks-app/fliks/commit/c53655296b2904b0f23079739fec7fdcc0a97230))
* **media-card:** move the actions trigger to the bottom-right corner ([#1235](https://github.com/fliks-app/fliks/issues/1235)) ([fda3128](https://github.com/fliks-app/fliks/commit/fda3128c9d0cc1f6707ffb246cb4f92c822d603e))
* **media-detail:** surface unidentified titles and let admins filter them ([#1267](https://github.com/fliks-app/fliks/issues/1267)) ([790237f](https://github.com/fliks-app/fliks/commit/790237f862890cf8031967d66a366a3c1a99b992))
* **navigation:** cache the detail page and revalidate cached pages in one hook ([#1181](https://github.com/fliks-app/fliks/issues/1181)) ([7228902](https://github.com/fliks-app/fliks/commit/72289026aa17f04fa7f78b0beaf31eb38bdb06bf))
* **player:** add a display option to sort track pickers by language ([#1204](https://github.com/fliks-app/fliks/issues/1204)) ([a9e9f69](https://github.com/fliks-app/fliks/commit/a9e9f69517005727d1d85b21e95bbec0562ef56f))
* **player:** animate the close on the platforms without view transitions ([#1182](https://github.com/fliks-app/fliks/issues/1182)) ([38067a5](https://github.com/fliks-app/fliks/commit/38067a5e5598cd03f8de5086ab8c3054e54266df))
* **player:** animate the player opening and closing ([#1173](https://github.com/fliks-app/fliks/issues/1173)) ([11d9610](https://github.com/fliks-app/fliks/commit/11d9610fa5119748ea30152aa4294e18302edde0))
* **player:** drop the eco-by-default setting and clarify the quality menu ([#1177](https://github.com/fliks-app/fliks/issues/1177)) ([214b2f3](https://github.com/fliks-app/fliks/commit/214b2f3f88c6c5e537988c52d6234e08f540d949))
* **player:** make the seek OSD chapter-aware and let a scrub accumulate ([83688c3](https://github.com/fliks-app/fliks/commit/83688c31178a03d9c508c3424489868217a7acd1))
* **player:** raise a seek-only OSD on an arrow-key scrub ([3d73a86](https://github.com/fliks-app/fliks/commit/3d73a866a1be8e1c44ea529c0f47c48ae2ed82da))
* **player:** step Back through menu panels and lift cues with the bar ([3b10b39](https://github.com/fliks-app/fliks/commit/3b10b39d80eb7979078e3814705911f70819caba))
* **plugins:** gate unsigned installs on a setting, not an env var ([#1183](https://github.com/fliks-app/fliks/issues/1183)) ([0baecb2](https://github.com/fliks-app/fliks/commit/0baecb28652f894a26c82a8804dc8777f9c90294))
* **post-import:** build sprites and markers when new files land ([#1219](https://github.com/fliks-app/fliks/issues/1219)) ([8b46207](https://github.com/fliks-app/fliks/commit/8b462079d75b6eb4113ca88140db58999c954de8))
* **provider-list:** one toolbar the bulk actions take over ([#1189](https://github.com/fliks-app/fliks/issues/1189)) ([00036d4](https://github.com/fliks-app/fliks/commit/00036d4d6678694ddd3b3ee94e51a00c36d443c0))
* **provider-list:** select rows and act on them together ([#1187](https://github.com/fliks-app/fliks/issues/1187)) ([0939a35](https://github.com/fliks-app/fliks/commit/0939a3577fd00f49d78fe8414b74e52fe8d5b1b2))
* **remote:** mirror an opened detail page to the controlled device ([#1273](https://github.com/fliks-app/fliks/issues/1273)) ([21eed32](https://github.com/fliks-app/fliks/commit/21eed3231e86c5d61ee68b6e03ac6b07c4d3c756))
* **remote:** play on and control another device ([#1161](https://github.com/fliks-app/fliks/issues/1161)) ([efd9efe](https://github.com/fliks-app/fliks/commit/efd9efe0d842acbc8fe12c2113927a0de9b84a5e))
* **schema-form:** a multiselect field type, and the polish it needed ([#1191](https://github.com/fliks-app/fliks/issues/1191)) ([978a9bc](https://github.com/fliks-app/fliks/commit/978a9bcdd8f9579c975f2a7fc6b6f0d59eb959fc))
* **streaming:** direct play HDR on desktop clients that tonemap locally ([#1251](https://github.com/fliks-app/fliks/issues/1251)) ([67ddd8a](https://github.com/fliks-app/fliks/commit/67ddd8afea74f02d3b99cb560f920ada3e9f13af))
* **streaming:** keep HDR through a forced transcode for clients that tonemap locally ([#1253](https://github.com/fliks-app/fliks/issues/1253)) ([da1565b](https://github.com/fliks-app/fliks/commit/da1565b64f03156a3183c8dbd7a77910d80f5b78))
* **streaming:** let clients that crop at their own output keep the copy path ([#1256](https://github.com/fliks-app/fliks/issues/1256)) ([6ca9e7b](https://github.com/fliks-app/fliks/commit/6ca9e7b94f15ce61eb3102d28c481fba00d5bab2)), closes [#1255](https://github.com/fliks-app/fliks/issues/1255)
* **streaming:** serve an i-frame rendition for tizen trick play ([#1167](https://github.com/fliks-app/fliks/issues/1167)) ([e3d0c65](https://github.com/fliks-app/fliks/commit/e3d0c6515f59089796ca8050e88ffdfd77159d44))
* **streaming:** surface client-side HDR tone-mapping in the stats and admin views ([#1252](https://github.com/fliks-app/fliks/issues/1252)) ([27ce3f0](https://github.com/fliks-app/fliks/commit/27ce3f0b0b52bbf0ccfb089d88533ee09a6f4956))
* **tizen:** direct play MKV and read codec support from the TV ([#1174](https://github.com/fliks-app/fliks/issues/1174)) ([df9260c](https://github.com/fliks-app/fliks/commit/df9260c8c971fc3525876b7ad933f031a43e19ae))
* **tv:** defer the on-screen keyboard until the input is activated ([4ae2af1](https://github.com/fliks-app/fliks/commit/4ae2af189f2897a17107aaa70671668da6ee3580))
* **tv:** follow D-pad focus in horizontal scrollers ([7889ad7](https://github.com/fliks-app/fliks/commit/7889ad73c41cccc620c46255109c58fff1fee59a))
* **tv:** pin the settings shells, style the dashboard selects, keep round things round ([#1164](https://github.com/fliks-app/fliks/issues/1164)) ([d701023](https://github.com/fliks-app/fliks/commit/d7010230efa2ca95cb9928627dca4b7a108cb09f))
* **tv:** scale the 10-foot UI and unify page padding ([0e30da6](https://github.com/fliks-app/fliks/commit/0e30da6c6aa79bdcbb6b7fef00bc5d4383de45fe))
* **tv:** slide the mosaic caption down on focus ([47d0a36](https://github.com/fliks-app/fliks/commit/47d0a363f947760ed210f206eb1c2b621f4d6c97))
* **view-transition:** morph the poster between a card and a media page ([#1207](https://github.com/fliks-app/fliks/issues/1207)) ([d4b76cd](https://github.com/fliks-app/fliks/commit/d4b76cd1a8aafa2c76756a37fdfd7e397e03c373))


### Bug Fixes

* **android:** report HDR unsupported on ColorOS devices so the server tonemaps ([#1247](https://github.com/fliks-app/fliks/issues/1247)) ([501daa6](https://github.com/fliks-app/fliks/commit/501daa62199619dc2b2af7729f42ccc9d70df007)), closes [#393](https://github.com/fliks-app/fliks/issues/393)
* **cast:** clear the connect spinner when a selection changes nothing ([#1216](https://github.com/fliks-app/fliks/issues/1216)) ([a8a6a41](https://github.com/fliks-app/fliks/commit/a8a6a41dbd4d0fe43507600837e88d10473c6549))
* **cast:** discover Chromecast devices on Android ([#1215](https://github.com/fliks-app/fliks/issues/1215)) ([b2a8bce](https://github.com/fliks-app/fliks/commit/b2a8bceeaed409bfe5c7b2ecf09bae8ba4b63ebe))
* **cast:** hide the cast entry points when no receiver is reachable ([#1236](https://github.com/fliks-app/fliks/issues/1236)) ([a01621b](https://github.com/fliks-app/fliks/commit/a01621bd8f0b2a146c2efcc2eabee357762f7f41))
* **ci:** import the mac signing cert into our own keychain for the desktop build ([853dfe1](https://github.com/fliks-app/fliks/commit/853dfe174ef91762342c824ed7932d5b7da656e8))
* **client:** keep card badges and page chrome correct across navigations ([#1206](https://github.com/fliks-app/fliks/issues/1206)) ([55a9772](https://github.com/fliks-app/fliks/commit/55a9772ded434a86bcae12ad222dc41bc1be4a80))
* **client:** render nothing for unknown years and untitled episodes ([#1266](https://github.com/fliks-app/fliks/issues/1266)) ([a01da48](https://github.com/fliks-app/fliks/commit/a01da48a7e4a86d5f42402e3498e10672c917097))
* **custom-formats:** repair the editor and match parsed attributes ([#1166](https://github.com/fliks-app/fliks/issues/1166)) ([7897541](https://github.com/fliks-app/fliks/commit/789754114d781c12cdbd8a86c09257f3febd10d0))
* **desktop:** apply the reconnect policy to direct play, not just hls ([#1228](https://github.com/fliks-app/fliks/issues/1228)) ([9d1aca4](https://github.com/fliks-app/fliks/commit/9d1aca41cac93c49c200101e3e32f05e88475aa5)), closes [#1125](https://github.com/fliks-app/fliks/issues/1125)
* **desktop:** flag a libmpv bump that renames the mac color enums ([#1245](https://github.com/fliks-app/fliks/issues/1245)) ([6012498](https://github.com/fliks-app/fliks/commit/60124985e5632a23516d8523722479e874fcc150)), closes [#605](https://github.com/fliks-app/fliks/issues/605)
* **desktop:** leave fullscreen whenever the player is torn down ([4741da3](https://github.com/fliks-app/fliks/commit/4741da310e64100251e92aee9f8b4e6fe6202f2e))
* **home:** stop replaying the section fade-in on every return ([c98e5fd](https://github.com/fliks-app/fliks/commit/c98e5fdd44841f8c67d05713ed637a611a1d177a))
* **import-progress:** show the orphan batch counter instead of the enrich tail ([#1227](https://github.com/fliks-app/fliks/issues/1227)) ([0b3dd47](https://github.com/fliks-app/fliks/commit/0b3dd47e6b7a4a67869137d052e6726083711611)), closes [#1131](https://github.com/fliks-app/fliks/issues/1131)
* **libraries:** redirect right after creation and refresh the media tab as the import lands ([9cdcb27](https://github.com/fliks-app/fliks/commit/9cdcb2736c6f16debf3c95e5ab5154d61ff47c5d))
* **library:** stop the suggestions tab blanking itself on every return ([#1170](https://github.com/fliks-app/fliks/issues/1170)) ([4abbe76](https://github.com/fliks-app/fliks/commit/4abbe766cc2c0c7fcb119cd226b847c3875bb018))
* **media-actions:** hide download when no file is on disk ([#1165](https://github.com/fliks-app/fliks/issues/1165)) ([e97c197](https://github.com/fliks-app/fliks/commit/e97c197ac68a25f7e69fc834e0b5571f83760b9f))
* **media-card:** don't replay the artwork reveal on a back navigation ([#1201](https://github.com/fliks-app/fliks/issues/1201)) ([bb06003](https://github.com/fliks-app/fliks/commit/bb060035da845d19db36c2b5119490767b7eddf9))
* **media-card:** keep the resting artwork radius for the poster morph ([#1203](https://github.com/fliks-app/fliks/issues/1203)) ([23676d8](https://github.com/fliks-app/fliks/commit/23676d8321e9afa317b9df01cfecd77b561ea58b))
* **media-card:** lighten the hover background on the card buttons ([#1171](https://github.com/fliks-app/fliks/issues/1171)) ([85aa886](https://github.com/fliks-app/fliks/commit/85aa8867c667b036e2e01231702993b549e81b67))
* **media-card:** replay the artwork reveal on a route restored from cache ([#1196](https://github.com/fliks-app/fliks/issues/1196)) ([ff52dc5](https://github.com/fliks-app/fliks/commit/ff52dc5ec866ee85da98efd05402bd497c0de5eb))
* **media-card:** show the badges and progress a stale TV guard hid ([#1221](https://github.com/fliks-app/fliks/issues/1221)) ([c57456b](https://github.com/fliks-app/fliks/commit/c57456bfb4f9ab4c2c170b16c02275985fc16567))
* **media-card:** size the artwork radius for a highlighted border ([#1200](https://github.com/fliks-app/fliks/issues/1200)) ([88d6104](https://github.com/fliks-app/fliks/commit/88d6104fc9b62a3f48064826ff55327cf01ddeec))
* **media-card:** stop the artwork reveal replaying on the next navigation ([#1212](https://github.com/fliks-app/fliks/issues/1212)) ([48560a4](https://github.com/fliks-app/fliks/commit/48560a47d31dfd541f03d85858c492abac1e6359))
* **media-detail:** keep the page instance when switching episode ([#1199](https://github.com/fliks-app/fliks/issues/1199)) ([188618c](https://github.com/fliks-app/fliks/commit/188618c8a7465d008325a42925743e639aa3b6b7))
* **media-detail:** open the episode page from a card and morph its poster ([#1169](https://github.com/fliks-app/fliks/issues/1169)) ([ab57f00](https://github.com/fliks-app/fliks/commit/ab57f000c3e1cc4b15d141c31c5a8a879d24cb12))
* **media-detail:** re-read the resume position when the cached page returns ([#1209](https://github.com/fliks-app/fliks/issues/1209)) ([282fe62](https://github.com/fliks-app/fliks/commit/282fe625bd055ecba82528efc8e688d22fb592cb))
* **media-detail:** release the hero chrome when the cached page detaches ([#1185](https://github.com/fliks-app/fliks/issues/1185)) ([597716b](https://github.com/fliks-app/fliks/commit/597716b16a97a6fd0b5b28cbd56844b173bcf00d))
* **media-detail:** repaint the page when an import lands ([#1220](https://github.com/fliks-app/fliks/issues/1220)) ([354c4ff](https://github.com/fliks-app/fliks/commit/354c4ff8a4ab7f9c6dcd749ad99e55fa707895da))
* **media-detail:** resume the episode rail from where the viewer left it ([#1275](https://github.com/fliks-app/fliks/issues/1275)) ([6dca3f8](https://github.com/fliks-app/fliks/commit/6dca3f8237a5b68ed93cc32743556d4cded47d57))
* **media-info-header:** reserve the height of the stream info row ([#1198](https://github.com/fliks-app/fliks/issues/1198)) ([73de399](https://github.com/fliks-app/fliks/commit/73de399bc0a9ae2ea35e53a5593ce44cb4b8de62))
* **metadata:** guard subtitle search, refresh jobs and request gates for titles with no provider id ([#1263](https://github.com/fliks-app/fliks/issues/1263)) ([0e58399](https://github.com/fliks-app/fliks/commit/0e58399178a7e8def579c8ddad9655171d747769))
* **nav:** highlight the active route in the left sidebars ([#1168](https://github.com/fliks-app/fliks/issues/1168)) ([c3fb098](https://github.com/fliks-app/fliks/commit/c3fb098f091bcdf2d3484499afeedc23903971cd))
* **navigation:** re-enable view transitions on capacitor ([#1197](https://github.com/fliks-app/fliks/issues/1197)) ([1f8c5a9](https://github.com/fliks-app/fliks/commit/1f8c5a9297807ede0e0fbda50aa3fac9e1dd17fb))
* **player,subtitles:** four Android playback and navigation regressions ([#1210](https://github.com/fliks-app/fliks/issues/1210)) ([c601519](https://github.com/fliks-app/fliks/commit/c6015192e03ca63915f9d13deb1bc9594c71d419))
* **player:** drop the loading spinner when the browser refuses autoplay ([#1179](https://github.com/fliks-app/fliks/issues/1179)) ([3f7ddfe](https://github.com/fliks-app/fliks/commit/3f7ddfeb0de02f70b9fe53d15d56c54ad0cb4395))
* **player:** floor the subtitle size, key it to the surface short side ([#1286](https://github.com/fliks-app/fliks/issues/1286)) ([55d9937](https://github.com/fliks-app/fliks/commit/55d9937c0a630e2e9773bd562c1930d71ea3caa4))
* **player:** keep a multi-panel dropdown on the dismiss stack ([#1262](https://github.com/fliks-app/fliks/issues/1262)) ([fba9efa](https://github.com/fliks-app/fliks/commit/fba9efa742b42fc1775cfcc58e38006e17edadca))
* **player:** keep audio selection and speed working on AVPlay ([a8cc483](https://github.com/fliks-app/fliks/commit/a8cc483143236bcda4ab06c2b4210e9389d659c8))
* **player:** negotiate the quality rung once instead of guessing it twice ([#1254](https://github.com/fliks-app/fliks/issues/1254)) ([9f553b6](https://github.com/fliks-app/fliks/commit/9f553b62e63506c9495aaf0d0e9f33a8caf714ba))
* **player:** open on the fanart, not the poster ([#1222](https://github.com/fliks-app/fliks/issues/1222)) ([bc3171a](https://github.com/fliks-app/fliks/commit/bc3171a4d94f2e40e9731aaf8135674652085b9e))
* **player:** prefer the remembered hearing-impaired flag when restoring subtitles ([#1274](https://github.com/fliks-app/fliks/issues/1274)) ([6f667bd](https://github.com/fliks-app/fliks/commit/6f667bd55f57c5c3ba8ef0574f52b84a27e98edf))
* **player:** release the screen wake lock while playback is paused ([#1213](https://github.com/fliks-app/fliks/issues/1213)) ([e777d7e](https://github.com/fliks-app/fliks/commit/e777d7e242867efb445b16231eb0fe560e432756))
* **player:** start playback on desktop instead of via stall recovery ([#1257](https://github.com/fliks-app/fliks/issues/1257)) ([cc6b4f8](https://github.com/fliks-app/fliks/commit/cc6b4f85ad1fb4e9c668cf1b9c165ff2f5197c0e))
* **popover-menu:** follow the anchor by frame instead of by event ([#1190](https://github.com/fliks-app/fliks/issues/1190)) ([e162664](https://github.com/fliks-app/fliks/commit/e16266470872e3b43ab12fad33eee87a27c5e166))
* **provider-list:** keep url and credentials out of the bulk editor ([#1188](https://github.com/fliks-app/fliks/issues/1188)) ([0f92eb6](https://github.com/fliks-app/fliks/commit/0f92eb65c50dbbe5957d484f4974ceb322d3d0a8))
* **remote-picker:** accent the cast row only while casting, and pin it on top ([#1218](https://github.com/fliks-app/fliks/issues/1218)) ([12df9d5](https://github.com/fliks-app/fliks/commit/12df9d5d1f808df473754facc180bcdf1d45d9e9))
* **remote:** confirm a restored target is online before routing playback ([#1172](https://github.com/fliks-app/fliks/issues/1172)) ([d5c0f4b](https://github.com/fliks-app/fliks/commit/d5c0f4bca28ed18548f5a78afb32220c0fe6efc5))
* **remote:** name the grant indexes as typeorm generates them ([#1162](https://github.com/fliks-app/fliks/issues/1162)) ([7146564](https://github.com/fliks-app/fliks/commit/714656451c5ed808c80c11176f5e3d84b9db7de1))
* **streaming:** anchor a resumed MPEG-TS run on the playlist grid ([#1223](https://github.com/fliks-app/fliks/issues/1223)) ([b5bd3e8](https://github.com/fliks-app/fliks/commit/b5bd3e8c5dd3dd29db0a349aa7eef8018e0491cf))
* **streaming:** serve the copied stream instead of re-encoding a remux ([#1175](https://github.com/fliks-app/fliks/issues/1175)) ([2803274](https://github.com/fliks-app/fliks/commit/280327493759cd406975aab42e324b4880bdf82b))
* **streaming:** stop the remux dragging a subtitle rendition, copy HDR too ([#1176](https://github.com/fliks-app/fliks/issues/1176)) ([776dae1](https://github.com/fliks-app/fliks/commit/776dae1b357896790b6ff21f062f963751f38822))
* **streaming:** tone-map HDR sources when extracting sprite tiles ([#1260](https://github.com/fliks-app/fliks/issues/1260)) ([7602cf2](https://github.com/fliks-app/fliks/commit/7602cf23d781dd0d35768c7991fd6e66bc7dbdc6))
* **subtitles:** cache extracted vtt in the images volume, not the library ([#1230](https://github.com/fliks-app/fliks/issues/1230)) ([f8c96ad](https://github.com/fliks-app/fliks/commit/f8c96adcec4d8db432f5edce36e3967032ccd7f5)), closes [#1132](https://github.com/fliks-app/fliks/issues/1132)
* **subtitles:** close path traversal, SSRF and IDOR on the subtitle endpoints ([#1239](https://github.com/fliks-app/fliks/issues/1239)) ([d0158e0](https://github.com/fliks-app/fliks/commit/d0158e08abb233e7664877149f5afd851a52365c))
* **subtitles:** declare the subtitle_files media indexes on the entity ([dafd139](https://github.com/fliks-app/fliks/commit/dafd139604d221d58d7f87d1aa508bd3f03441e2))
* **subtitles:** match forced/HI flags across the whole acquisition chain ([#1238](https://github.com/fliks-app/fliks/issues/1238)) ([4b74752](https://github.com/fliks-app/fliks/commit/4b7475270ed370e7d7b40e4410fc164dcde7860d))
* **subtitles:** scale cue text with the surface instead of a fixed sp size ([#1205](https://github.com/fliks-app/fliks/issues/1205)) ([449c61b](https://github.com/fliks-app/fliks/commit/449c61b7915bdbc8ddcf32a82e8ce847eafa6252))
* **tizen:** declare the containers Samsung publishes, not what the WebView says ([#1178](https://github.com/fliks-app/fliks/issues/1178)) ([f86ed41](https://github.com/fliks-app/fliks/commit/f86ed41a940bfcca1afd08231c502dcf7bd646df))
* **tv:** Android TV layout, player close, and episode page navigation ([#1195](https://github.com/fliks-app/fliks/issues/1195)) ([b900f46](https://github.com/fliks-app/fliks/commit/b900f460ead86d416b65b6f565c01512433fd0d2))
* **tv:** cue layer under the seek preview, and up/down opens the controls ([#1163](https://github.com/fliks-app/fliks/issues/1163)) ([42be032](https://github.com/fliks-app/fliks/commit/42be0327355878bf2144f2b90e2824a44a9866ea))
* **tv:** keep the setup checklist off the 10-foot UI ([594bf4b](https://github.com/fliks-app/fliks/commit/594bf4b35019d402542107be7c7198bffbd66f51))
* **tv:** repair the Samsung rendering the Chromium 85 gaps broke ([cfe74c4](https://github.com/fliks-app/fliks/commit/cfe74c46bf50c2151e85e41fab9316d91843555b))
* **tv:** resolve the theme so alpha variants keep their alpha ([28fb8a1](https://github.com/fliks-app/fliks/commit/28fb8a15a49fb88b70de4119f192e4c89ce0c2d4))
* **tv:** stop a focus move ghosting the neighbouring control ([2f6b11b](https://github.com/fliks-app/fliks/commit/2f6b11b45378f50e1bf6ed1bfdc96241800c8d3b))
* **view-transition:** keep the poster morph out of the app chrome ([#1211](https://github.com/fliks-app/fliks/issues/1211)) ([f6b3112](https://github.com/fliks-app/fliks/commit/f6b3112077d612e78a16898614ba93014db6cbf7))


### Performance Improvements

* **imports:** make library import and scanning survivable on a weak CPU ([#1225](https://github.com/fliks-app/fliks/issues/1225)) ([1bba51e](https://github.com/fliks-app/fliks/commit/1bba51e49fe68b10d915b75d45736d7985f05bc5)), closes [#1131](https://github.com/fliks-app/fliks/issues/1131)
* **library:** move the grid to cdk-virtual-scroll-viewport ([250cad8](https://github.com/fliks-app/fliks/commit/250cad8f8b96d282c86fd096273800bfb9fb0daf))
* **subtitles:** bound the provider and sync I/O, index the hot lookups ([#1240](https://github.com/fliks-app/fliks/issues/1240)) ([faf0027](https://github.com/fliks-app/fliks/commit/faf0027c4549b616b449235a95d3db986f84cdda))


### Reverts

* drop the table page notice band ([#1194](https://github.com/fliks-app/fliks/issues/1194)) ([0a5312d](https://github.com/fliks-app/fliks/commit/0a5312ddf27f98bab62de701d3c8c8c39e78d23c))


### Documentation

* **readme:** document the data volume rename and how to move onto it ([#1234](https://github.com/fliks-app/fliks/issues/1234)) ([e57998e](https://github.com/fliks-app/fliks/commit/e57998e0b1f81df99a33d91a73c1be32bd4233ea)), closes [#1132](https://github.com/fliks-app/fliks/issues/1132)


### Code Refactoring

* **media:** stop deleting the per-media .cache directory ([#1276](https://github.com/fliks-app/fliks/issues/1276)) ([ff00180](https://github.com/fliks-app/fliks/commit/ff00180b43944b59a2b4f080927a31b70ee4508d)), closes [#1230](https://github.com/fliks-app/fliks/issues/1230)

## [3.7.0](https://github.com/fliks-app/fliks/compare/v3.6.0...v3.7.0) (2026-08-30)


### Features

* **downloads:** spin the badge while a release is being searched for ([#1151](https://github.com/fliks-app/fliks/issues/1151)) ([c9ff716](https://github.com/fliks-app/fliks/commit/c9ff716118c51d6ca9b88b7ea5207314eaee673b))
* **plugins:** give a confirmation toggle a hint line ([#1148](https://github.com/fliks-app/fliks/issues/1148)) ([a41a014](https://github.com/fliks-app/fliks/commit/a41a014511ba8b7758993fa25cac1e233b0959c0))
* **plugins:** let a table row action address its own row ([#1136](https://github.com/fliks-app/fliks/issues/1136)) ([47a31e6](https://github.com/fliks-app/fliks/commit/47a31e6593ce883f878fbab62dd92ff4a8fb65a2))
* **plugins:** let a table row open its media and explain itself ([#1142](https://github.com/fliks-app/fliks/issues/1142)) ([b0f49ed](https://github.com/fliks-app/fliks/commit/b0f49ed568e1a74f031be4a380a870366e4e3c07))
* **releases:** link a release title to the tracker's own page ([#1149](https://github.com/fliks-app/fliks/issues/1149)) ([c1e0700](https://github.com/fliks-app/fliks/commit/c1e0700bb10e8fad16e61320c2469331dfef3a0b))
* **releases:** list only the qualities the profile allows ([#1139](https://github.com/fliks-app/fliks/issues/1139)) ([8f3a02f](https://github.com/fliks-app/fliks/commit/8f3a02f5c7ee3fddea08ae3fd67b544656c04912))
* **releases:** stop offering releases better than the profile allows ([#1134](https://github.com/fliks-app/fliks/issues/1134)) ([d46968e](https://github.com/fliks-app/fliks/commit/d46968efd3e9a2da316703c23f3d36849b7d58b1))


### Bug Fixes

* **media-detail:** stop dimming every episode of an unmonitored series ([#1141](https://github.com/fliks-app/fliks/issues/1141)) ([835dd74](https://github.com/fliks-app/fliks/commit/835dd74815deadfb68db935d15261285dcf8c8f7))
* **plugins:** translate a plugin message that names one of its own keys ([#1143](https://github.com/fliks-app/fliks/issues/1143)) ([4d02394](https://github.com/fliks-app/fliks/commit/4d023949743ea075e06fd4ed8cded81b150a029d))
* **quality-profiles:** make the profile editor readable ([#1140](https://github.com/fliks-app/fliks/issues/1140)) ([af4bc85](https://github.com/fliks-app/fliks/commit/af4bc85296ea530354d7b187a6a29982df5724dc))
* **releases:** keep the tracker page through a manual grab ([#1144](https://github.com/fliks-app/fliks/issues/1144)) ([2075878](https://github.com/fliks-app/fliks/commit/207587847a846c4ac1f7a9c5205c0e2b47c9d32e))
* **sse:** an event with no downloads is not an event saying there are none ([#1147](https://github.com/fliks-app/fliks/issues/1147)) ([288313c](https://github.com/fliks-app/fliks/commit/288313cc0f459c6eea82522f2c28b8f75ac2daad))
* **streaming:** stop the subtitle-guard spec from typing its subject as never ([#1137](https://github.com/fliks-app/fliks/issues/1137)) ([0f11d27](https://github.com/fliks-app/fliks/commit/0f11d27a79fc4723c290c1cd07f9245eacae9ed9))

## [3.6.0](https://github.com/fliks-app/fliks/compare/v3.5.0...v3.6.0) (2026-08-29)


### Features

* **media-detail:** show every grab phase in the header download badge ([#1121](https://github.com/fliks-app/fliks/issues/1121)) ([940eb9a](https://github.com/fliks-app/fliks/commit/940eb9ad0909295a781fae8875597962892829fd))


### Bug Fixes

* **desktop:** make a playback glitch diagnosable, and leave the buffering state ([#1124](https://github.com/fliks-app/fliks/issues/1124)) ([0b16a9f](https://github.com/fliks-app/fliks/commit/0b16a9fff73da6b8d7378d401634579efcd8c3ea))
* make library scans survivable on a low-power CPU ([#1126](https://github.com/fliks-app/fliks/issues/1126)) ([611af9f](https://github.com/fliks-app/fliks/commit/611af9f0414a5f58d4655bc6339beb25ad0c0de3))
* **streaming:** measure the real frame rate, and anchor every run onto the source start_time ([#1123](https://github.com/fliks-app/fliks/issues/1123)) ([e37897a](https://github.com/fliks-app/fliks/commit/e37897a15497dbeeeef7b952e9a3b8455ae8bad5))

## [3.5.0](https://github.com/fliks-app/fliks/compare/v3.4.1...v3.5.0) (2026-08-28)


### Features

* **account:** add spoiler protection for unwatched episodes ([#1108](https://github.com/fliks-app/fliks/issues/1108)) ([e22a4eb](https://github.com/fliks-app/fliks/commit/e22a4eb23171bb8c4e66632a55da7de65a6e3ac2))
* **acquisition:** hand the episode title down with the target ([#1103](https://github.com/fliks-app/fliks/issues/1103)) ([6f6bb78](https://github.com/fliks-app/fliks/commit/6f6bb787ca8ed4c846ab5eb7f2bf4b8364a902bd))
* **media-detail:** polish the season episode row ([#1107](https://github.com/fliks-app/fliks/issues/1107)) ([ff1b444](https://github.com/fliks-app/fliks/commit/ff1b444358fcb5488d344786dbd08aac7ceab798))
* **plugins:** let an admin waive the compatibility check and pick a version ([#1104](https://github.com/fliks-app/fliks/issues/1104)) ([b38f48a](https://github.com/fliks-app/fliks/commit/b38f48aab28d57f3943bcdb75f66f38a5d4d4456))
* **series:** keep the specials season instead of dropping it ([#1100](https://github.com/fliks-app/fliks/issues/1100)) ([4aded79](https://github.com/fliks-app/fliks/commit/4aded791e6fcfe78217c2f5e2b33a4b3970b09d0))
* **specials:** place a special file in season 0 instead of on a real episode ([#1102](https://github.com/fliks-app/fliks/issues/1102)) ([a9b0aa4](https://github.com/fliks-app/fliks/commit/a9b0aa4a26ddf7d7539828f9f9ca8c4231b8546b))
* **subtitles:** bleed the table to the modal edges on a phone ([#1118](https://github.com/fliks-app/fliks/issues/1118)) ([45ebadf](https://github.com/fliks-app/fliks/commit/45ebadfba2b74557a440e96ffccc4efd091ea6c2))


### Bug Fixes

* **auto-approval:** type the rule criteria and rebuild the editor ([#1092](https://github.com/fliks-app/fliks/issues/1092)) ([5c8a747](https://github.com/fliks-app/fliks/commit/5c8a747b71b2c645ff49d071c57d8381af8abc40))
* **bottom-sheet:** keep the host out of an enclosing modal's grid ([#1117](https://github.com/fliks-app/fliks/issues/1117)) ([5ff45ae](https://github.com/fliks-app/fliks/commit/5ff45ae3f865c47bf5b296cd1cc94e66268f4a09))
* **card-actions:** pad and bold the actions panel header ([#1116](https://github.com/fliks-app/fliks/issues/1116)) ([bc81dff](https://github.com/fliks-app/fliks/commit/bc81dffaad33575f14635d6ce6f5eed1f8664203))
* **downloads:** show download progress to everyone who can see the media ([#1112](https://github.com/fliks-app/fliks/issues/1112)) ([4bcf7e3](https://github.com/fliks-app/fliks/commit/4bcf7e32065fb8400cb3517f56073c6a2e9d13df))
* **home:** don't morph an unrelated poster when opening a recent request ([#1114](https://github.com/fliks-app/fliks/issues/1114)) ([b41e024](https://github.com/fliks-app/fliks/commit/b41e024d9149b81a60eb423ee97d879c86bbeff2))
* **import:** read a new title through the provider its library prefers ([#1101](https://github.com/fliks-app/fliks/issues/1101)) ([f5d7964](https://github.com/fliks-app/fliks/commit/f5d7964d37517ec0d00f56526c6995809edff106))
* **media-card:** hide the metadata actions on a card with no library row ([#1094](https://github.com/fliks-app/fliks/issues/1094)) ([8460f65](https://github.com/fliks-app/fliks/commit/8460f65ecd484447fad19f1b43b5a02333f4706e))
* **media-card:** place artwork behind a placeholder and drop the cold-start bridge wait ([#1120](https://github.com/fliks-app/fliks/issues/1120)) ([83b601c](https://github.com/fliks-app/fliks/commit/83b601c456ff3c38bbab1e7dc2cc7318311f0b25))
* **media-detail:** close the highlighted card border and keep the current season in the row ([#1119](https://github.com/fliks-app/fliks/issues/1119)) ([133d305](https://github.com/fliks-app/fliks/commit/133d305a31b91a5951a63a48f16f55e6f7da330a))
* **media-detail:** stop the resume bar flashing on a series page ([#1113](https://github.com/fliks-app/fliks/issues/1113)) ([56dc906](https://github.com/fliks-app/fliks/commit/56dc906ecc2b4de805706b58a94614fa94533e2e))
* **media-info:** always show the subtitle picker without the origin hint ([#1106](https://github.com/fliks-app/fliks/issues/1106)) ([a466d07](https://github.com/fliks-app/fliks/commit/a466d07abfa5e1bbe36be3a04cff0690851976cd))
* **metadata-search:** report why a provider search failed instead of a bare 500 ([#1098](https://github.com/fliks-app/fliks/issues/1098)) ([f0e83b1](https://github.com/fliks-app/fliks/commit/f0e83b1a08c06ec9f6273ee61cdbb2d2952d70ee))
* **migrations:** drop the criteria column default that fails the drift check ([#1095](https://github.com/fliks-app/fliks/issues/1095)) ([6379940](https://github.com/fliks-app/fliks/commit/6379940a813c7f2f32cac84a664c5ce353e5f1c8))
* **release-scoring:** refuse a sequel, another year, or a multi-film pack ([#1105](https://github.com/fliks-app/fliks/issues/1105)) ([7c6e764](https://github.com/fliks-app/fliks/commit/7c6e764bc016d07c8b79b56034ef81998d627c5c))
* **release-search:** stop an indexer tab spinning after the search answered ([#1097](https://github.com/fliks-app/fliks/issues/1097)) ([ad0232a](https://github.com/fliks-app/fliks/commit/ad0232ae66721367e931ae89c97bc99e4f9a6d1b))
* **release-sort:** rank a season pack above loose episodes at equal resolution ([#1096](https://github.com/fliks-app/fliks/issues/1096)) ([8c443ac](https://github.com/fliks-app/fliks/commit/8c443ac3267d0293544a16e677e88ac6664c1085))
* **series-refresh:** converge a season on one provider instead of mixing two ([#1099](https://github.com/fliks-app/fliks/issues/1099)) ([a29fac3](https://github.com/fliks-app/fliks/commit/a29fac39945469d212d1cac6014e6ab884408c2c))
* **spoilers:** mask the season synopsis too ([#1109](https://github.com/fliks-app/fliks/issues/1109)) ([64a05df](https://github.com/fliks-app/fliks/commit/64a05df51d221ad4b2d2a788feb28400d8e8f7c7))
* **spoilers:** mask the synopsis of an unwatched movie ([#1110](https://github.com/fliks-app/fliks/issues/1110)) ([d587035](https://github.com/fliks-app/fliks/commit/d587035105cefa368547533c5d4b074bb13f0a91))
* **subtitles:** scroll the modal action row instead of wrapping it ([#1115](https://github.com/fliks-app/fliks/issues/1115)) ([46378b1](https://github.com/fliks-app/fliks/commit/46378b1ac55a9c2cf3d44bb15ad4f0eb544dde4e))

## [3.4.1](https://github.com/fliks-app/fliks/compare/v3.4.0...v3.4.1) (2026-08-27)


### Bug Fixes

* **card-actions:** swap submenus in place on the sheet instead of stacking ([#1086](https://github.com/fliks-app/fliks/issues/1086)) ([370cad8](https://github.com/fliks-app/fliks/commit/370cad84afbe5076172eafc7283c721f99b8b6f0))
* **ci:** fall back to the newest mpv winbuild when the pin is gone ([#1080](https://github.com/fliks-app/fliks/issues/1080)) ([770b9bc](https://github.com/fliks-app/fliks/commit/770b9bc706754d11ee3c2eef31f69cb5568646ff))
* **identify:** finish the job — relink the files, refresh off the request, bust the image cache ([#1085](https://github.com/fliks-app/fliks/issues/1085)) ([83e81f0](https://github.com/fliks-app/fliks/commit/83e81f050ea2644f284abab8febe0a7d14b28228))
* **identify:** make re-identification work on a TVDB library ([#1083](https://github.com/fliks-app/fliks/issues/1083)) ([50d7546](https://github.com/fliks-app/fliks/commit/50d7546e6924039cda62109490eb646b462e9714))
* **media-menu:** stop doubling Download and Edit subtitles on an episode ([#1082](https://github.com/fliks-app/fliks/issues/1082)) ([01ca716](https://github.com/fliks-app/fliks/commit/01ca716172641280cdff1568a8b4ac15b7fd460d))
* **releases:** let the table reach the modal edges on a narrow screen ([#1091](https://github.com/fliks-app/fliks/issues/1091)) ([258e5f0](https://github.com/fliks-app/fliks/commit/258e5f0db9ca55923564f0701895443dea28c4ba))
* **releases:** stop the mobile row overflowing sideways ([#1089](https://github.com/fliks-app/fliks/issues/1089)) ([60541d6](https://github.com/fliks-app/fliks/commit/60541d63fcc5d17069f2917ea0cdeec4faf42305))

## [3.4.0](https://github.com/fliks-app/fliks/compare/v3.3.0...v3.4.0) (2026-08-27)


### ⚠ BREAKING CHANGES

* **plugin-ui:** one list, one dispatcher, one resolver for media menus
* **profiles:** a fresh install starts with no quality profile, so auto-grab reports unprofiled until an admin creates one. Existing rows are left untouched - no migration deletes them.

### Features

* **media-detail:** identify a media from its actions menu ([dd35ae6](https://github.com/fliks-app/fliks/commit/dd35ae6ee9d7dab2e9467e6bf4188319f7208011))
* **media-menu:** group the actions into submenus, with Like and Download ([ad05331](https://github.com/fliks-app/fliks/commit/ad05331d8f979241c33707042639b600290a3811))
* **media-menu:** open the tracking and identify dialogs in place ([216d756](https://github.com/fliks-app/fliks/commit/216d756bc1fd409da15e392f2418537e081c1317))
* **media:** re-point a media at another work ([c9bf9d6](https://github.com/fliks-app/fliks/commit/c9bf9d654e436c757f3c276e96a3554449131fa8))
* **plugin-ui:** add a surface predicate to when ([ae60f51](https://github.com/fliks-app/fliks/commit/ae60f510eef3d2ab72cfc5192eb61418adc4b75c))
* **profiles:** stop seeding a default quality and language profile ([3115375](https://github.com/fliks-app/fliks/commit/31153759b3fded3d09f9563b06f80145e21ca9f2))
* **requests:** act on a pending request from the title preview ([8c9dc82](https://github.com/fliks-app/fliks/commit/8c9dc825066d4f7c1dacdd2524ab67cda15bf887))
* **subtitles:** report why a provider connection test failed ([5995e7e](https://github.com/fliks-app/fliks/commit/5995e7ec2e252eb2b2e8b343815b73cbfb91d9c7))


### Bug Fixes

* **auto-grab:** accept any language when no language profile is set ([f0ee821](https://github.com/fliks-app/fliks/commit/f0ee82169bc4a38c933212ec90822e3b75c6aae5))
* **db:** clear the entity drift and enforce the CI check ([#1070](https://github.com/fliks-app/fliks/issues/1070)) ([f034abe](https://github.com/fliks-app/fliks/commit/f034abe10aa70507204987ae32d4c9c5c191c2d2)), closes [#1057](https://github.com/fliks-app/fliks/issues/1057)
* **focus-ring:** keep the ring visible in three more scrollers ([41486f0](https://github.com/fliks-app/fliks/commit/41486f0b71164825c82a42810645baddd30f6081))
* **focus-ring:** keep the ring visible inside scroll containers ([bdd00a9](https://github.com/fliks-app/fliks/commit/bdd00a934df7a1868d347645bc0b072ef38643c0))
* **media-menu:** keep the page-owned dialogs off a card, refresh in place ([704edef](https://github.com/fliks-app/fliks/commit/704edef38dceffd302dd8bd5af2aeffadbd92be0))
* **media-menu:** side flyout, card routing and the two live toggles ([3eb4229](https://github.com/fliks-app/fliks/commit/3eb4229a5416c60e59f891003093a8f87fbbb298))
* **provider-list:** center the editor modal header ([ac6419c](https://github.com/fliks-app/fliks/commit/ac6419c9fe16f1ecf6b5417e552ee9e3c0d4e47d))
* **requests:** hide the import button while a request is pending, and unify the labels ([1ca873e](https://github.com/fliks-app/fliks/commit/1ca873e5cb18d2ff3ac0e97da8190994f50eb3c5))
* **scheduler:** walk the subtitle passes in batches instead of all at once ([236c84d](https://github.com/fliks-app/fliks/commit/236c84d83c39fc54ba0da690afd5682f59b9f9e2))
* **subtitles:** stop the missing-subtitles list from hanging the server ([f3c75f5](https://github.com/fliks-app/fliks/commit/f3c75f56ccc75ed563a25597922c759c247a7f50))


### Performance Improvements

* **notifications:** dispatch download.complete before the episode lookup ([#1071](https://github.com/fliks-app/fliks/issues/1071)) ([dffdc64](https://github.com/fliks-app/fliks/commit/dffdc6454d7ece740d2f7809977f32f3f7184cf5)), closes [#893](https://github.com/fliks-app/fliks/issues/893)


### Miscellaneous Chores

* cut the next release as 3.4.0 ([#1076](https://github.com/fliks-app/fliks/issues/1076)) ([a28928b](https://github.com/fliks-app/fliks/commit/a28928b73d191b231542f4916a2074c660fc6b3f))


### Code Refactoring

* **plugin-ui:** one list, one dispatcher, one resolver for media menus ([c0ea0e2](https://github.com/fliks-app/fliks/commit/c0ea0e229025b4627f57e424b373143d64cbaa7f))

## [3.3.0](https://github.com/fliks-app/fliks/compare/v3.2.1...v3.3.0) (2026-08-27)


### Features

* **offline:** rework downloads, artwork cache and playback sync ([#1060](https://github.com/fliks-app/fliks/issues/1060)) ([9a6ba72](https://github.com/fliks-app/fliks/commit/9a6ba721d033f5e490ed166c7d27a4c1f2f9a66a))


### Bug Fixes

* **release:** restore the iOS version markers and fail on unreadable commits ([#1061](https://github.com/fliks-app/fliks/issues/1061)) ([c8750b8](https://github.com/fliks-app/fliks/commit/c8750b830c878e3aab33511b00ae7d5bf05ad70c))
* **streaming:** resume a slept client on the sid it already holds ([#1058](https://github.com/fliks-app/fliks/issues/1058)) ([fab97f5](https://github.com/fliks-app/fliks/commit/fab97f551f1585d1a348591db04ab995e5d252b1))

## [3.2.1](https://github.com/fliks-app/fliks/compare/v3.2.0...v3.2.1) (2026-08-26)


### Bug Fixes

* **acquisition:** offer a packed season its episodes, and say why a row was skipped ([#1053](https://github.com/fliks-app/fliks/issues/1053)) ([cfe1c8c](https://github.com/fliks-app/fliks/commit/cfe1c8cb573cb9576aa5d78fc41c4eaed1dd88ed))
* **acquisition:** stop dropping every series candidate, and unbound the sweep's deadline ([#1055](https://github.com/fliks-app/fliks/issues/1055)) ([b6fe715](https://github.com/fliks-app/fliks/commit/b6fe71572debf0c6578465a789107527b0dc75ec))
* **release-scoring:** season packs, resolution upgrades, coverage, and remove delay profiles ([#1056](https://github.com/fliks-app/fliks/issues/1056)) ([1a3a5a2](https://github.com/fliks-app/fliks/commit/1a3a5a236105f6e6d9e760248f2a74ff0af78f93))

## [3.2.0](https://github.com/fliks-app/fliks/compare/v3.1.0...v3.2.0) (2026-08-26)


### Features

* **media-detail:** show the file import date in the file info panel ([#1039](https://github.com/fliks-app/fliks/issues/1039)) ([d111ab8](https://github.com/fliks-app/fliks/commit/d111ab8b5489039a18d92066fd7a1fa97f92c533))
* **plugin-catalogue:** state the version running instead of listing every version offered ([#1048](https://github.com/fliks-app/fliks/issues/1048)) ([fca84a7](https://github.com/fliks-app/fliks/commit/fca84a7ac624fea2ceae5da229a787739f4fb747))
* **provider-list:** show the cooldown a row is in, and thin the actions cell ([#1047](https://github.com/fliks-app/fliks/issues/1047)) ([c830dc6](https://github.com/fliks-app/fliks/commit/c830dc6e4dc64752d163591166106dcbe88d2843))
* **release-picker:** fill the modal as indexers answer, with a tab per indexer ([#1040](https://github.com/fliks-app/fliks/issues/1040)) ([c4b3fe8](https://github.com/fliks-app/fliks/commit/c4b3fe80026fedd8e86e2ebd4248f88e85f8c405))
* **secrets:** let a client erase a stored credential with an explicit null ([#1032](https://github.com/fliks-app/fliks/issues/1032)) ([e523ed0](https://github.com/fliks-app/fliks/commit/e523ed0105b742fd57d64ebd99b8e25e96ed3931))


### Bug Fixes

* **media-detail:** track grab-best per target so several can run at once ([#1036](https://github.com/fliks-app/fliks/issues/1036)) ([dc4902e](https://github.com/fliks-app/fliks/commit/dc4902ee68f6fcc7f9851f996108e7cdae588606))
* **notifications:** derive one event vocabulary instead of three that disagree ([#1034](https://github.com/fliks-app/fliks/issues/1034)) ([610365c](https://github.com/fliks-app/fliks/commit/610365c96dfb1636c6c885ee99301e773f8e7982))
* **plugin-ui:** re-merge plugin translations whenever the registry reloads ([#1037](https://github.com/fliks-app/fliks/issues/1037)) ([1b956c3](https://github.com/fliks-app/fliks/commit/1b956c33ec205cab9fbd024a266db5ec050eb389))
* **plugins:** only offer a catalog version core could verify ([#1050](https://github.com/fliks-app/fliks/issues/1050)) ([f23283b](https://github.com/fliks-app/fliks/commit/f23283b8a1a694262ac340354f945a8ae1887514))
* **plugins:** refresh stale catalog sources at boot, not only at 3am ([#1038](https://github.com/fliks-app/fliks/issues/1038)) ([7aa2dee](https://github.com/fliks-app/fliks/commit/7aa2dee2cb93f0a9008cf39e6a8ac13f56af49f3))
* **plugins:** stop showing an install error twice ([#1049](https://github.com/fliks-app/fliks/issues/1049)) ([f2d40af](https://github.com/fliks-app/fliks/commit/f2d40af4139d04bf9d2dbc1023a53aad04de9fef))
* **release-picker:** give an empty search its own centred state ([#1042](https://github.com/fliks-app/fliks/issues/1042)) ([46b1fad](https://github.com/fliks-app/fliks/commit/46b1fad175b95b742178620ffdc2810e719f5fbb))
* **release-picker:** keep each indexer tab on one line, and move progress into the strip ([#1041](https://github.com/fliks-app/fliks/issues/1041)) ([0a16b35](https://github.com/fliks-app/fliks/commit/0a16b3507642b5d2ae341b9b1d0a46890983db50))
* **release-picker:** stop the release table nesting a second vertical scrollbar ([#1046](https://github.com/fliks-app/fliks/issues/1046)) ([e3dc21b](https://github.com/fliks-app/fliks/commit/e3dc21be9bb938a090924a66129d3a11faf0e97f))
* **release-picker:** tell apart a tab still searching, one that failed, and one with no hits ([#1043](https://github.com/fliks-app/fliks/issues/1043)) ([1bb2f59](https://github.com/fliks-app/fliks/commit/1bb2f59ca21cecd33bb845dd493aebc4d26b327a))
* **release-scoring:** honour the requested episode and season scope ([#1035](https://github.com/fliks-app/fliks/issues/1035)) ([0909c07](https://github.com/fliks-app/fliks/commit/0909c07db353e6a6c1d9f95414767ee7aaebee47))

## [3.1.0](https://github.com/fliks-app/fliks/compare/v3.0.0...v3.1.0) (2026-08-21)


### Features

* **docker:** add a compose dev stack, and drop the Dockerfiles it replaces ([#1028](https://github.com/fliks-app/fliks/issues/1028)) ([421aec5](https://github.com/fliks-app/fliks/commit/421aec58c08528e9da631d612d21e62ce2262f69))
* **libraries:** replace the creation modal with a 3-step wizard page ([#1031](https://github.com/fliks-app/fliks/issues/1031)) ([f94b12d](https://github.com/fliks-app/fliks/commit/f94b12dabec0bb0c676649a1f8d160a410ce0436))


### Bug Fixes

* **docker:** publish the runtime stage, not whatever ends the Dockerfile ([#1030](https://github.com/fliks-app/fliks/issues/1030)) ([cf51c75](https://github.com/fliks-app/fliks/commit/cf51c75b70cb315fa02f01ae40da009c8ad7bf91))

## [3.0.0](https://github.com/fliks-app/fliks/compare/v2.0.1...v3.0.0) (2026-08-19)


### Features

* **client:** stop the client naming the acquisition plugin ([#945](https://github.com/fliks-app/fliks/issues/945)) ([4d73b08](https://github.com/fliks-app/fliks/commit/4d73b08e02e43b39ec2402ee37e7d406d7cf97f9))
* **download:** make the download bundle optional and prove the boundary ([#934](https://github.com/fliks-app/fliks/issues/934)) ([5c7b877](https://github.com/fliks-app/fliks/commit/5c7b877d3e7112a83065af4b33dc74730aaaba4b)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **events:** add a domain event bus alongside the SSE one ([#885](https://github.com/fliks-app/fliks/issues/885)) ([eb688d0](https://github.com/fliks-app/fliks/commit/eb688d0ed71d85f121e756841b158f3fec142523))
* **indexers:** let an admin actually add a plugin-declared tracker ([#912](https://github.com/fliks-app/fliks/issues/912)) ([36fcd90](https://github.com/fliks-app/fliks/commit/36fcd906a3c26e8c6184df66dfac5b786d18ea20))
* **media-detail:** bring back the release picker, opened by plugin contributions ([#954](https://github.com/fliks-app/fliks/issues/954)) ([9257068](https://github.com/fliks-app/fliks/commit/9257068661db385cc90e93e7b9549ec35dfce965))
* **notifications:** authenticate ntfy pushes and expose webhook tokens ([#1002](https://github.com/fliks-app/fliks/issues/1002)) ([d0994a8](https://github.com/fliks-app/fliks/commit/d0994a8051fe03118cb5882b97789093a97502fa))
* **player:** play the pre-roll items a plugin named before the main video ([#988](https://github.com/fliks-app/fliks/issues/988)) ([1adb6bc](https://github.com/fliks-app/fliks/commit/1adb6bcf67598587abbdad134f6cddc6d10e48e1))
* **plugin-ui:** a speed format, a clipped column, and a table that refreshes ([#1022](https://github.com/fliks-app/fliks/issues/1022)) ([d1aeea4](https://github.com/fliks-app/fliks/commit/d1aeea47bae4a614e38348ae441e05113a83e4c4))
* **plugin-ui:** add the providers and table view kinds ([#928](https://github.com/fliks-app/fliks/issues/928)) ([b5094ee](https://github.com/fliks-app/fliks/commit/b5094ee4902c28edb3fad68551fd443af7f87aab)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugin-ui:** let a plugin's pages express a real admin surface ([#948](https://github.com/fliks-app/fliks/issues/948)) ([ebb042e](https://github.com/fliks-app/fliks/commit/ebb042eaeed16e2e03475f2c198e155981999b26))
* **plugin-ui:** registry, when evaluator and i18n merge for plugin contributions ([#923](https://github.com/fliks-app/fliks/issues/923)) ([fbbc765](https://github.com/fliks-app/fliks/commit/fbbc765cccc62c1f4186516ddb29c7cabb41bda3)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugin-ui:** render a GET row action's answer as its declared table ([#953](https://github.com/fliks-app/fliks/issues/953)) ([640d9cd](https://github.com/fliks-app/fliks/commit/640d9cd47ccbc45a0615cfef247308a3b8b895af))
* **plugin-ui:** render media-card actions from the contribution registry ([#929](https://github.com/fliks-app/fliks/issues/929)) ([d3ca158](https://github.com/fliks-app/fliks/commit/d3ca158557d7ddae4ab09b9293584ccca1ee2249)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugin-ui:** render the admin settings sidebar from the registry ([#926](https://github.com/fliks-app/fliks/issues/926)) ([bf93823](https://github.com/fliks-app/fliks/commit/bf938236ae720ec8602b5b855e971a3666d2049f)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugin-ui:** render the main navigation from the contribution registry ([#925](https://github.com/fliks-app/fliks/issues/925)) ([af590c5](https://github.com/fliks-app/fliks/commit/af590c548c233a58b35d3f667195134068698550))
* **plugin-ui:** render the media-detail action menu from the registry ([#927](https://github.com/fliks-app/fliks/issues/927)) ([b189e66](https://github.com/fliks-app/fliks/commit/b189e667f180b7003963257533c09a2539988f89)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugin-view:** badges and nowrap on a declared table column ([#1008](https://github.com/fliks-app/fliks/issues/1008)) ([76e5485](https://github.com/fliks-app/fliks/commit/76e54852b06d4ba3d8dd51e4e25beb3e9f20491d))
* **plugin-view:** open a cell's detail in a dialog, and read tables at text-sm ([#1009](https://github.com/fliks-app/fliks/issues/1009)) ([7885e20](https://github.com/fliks-app/fliks/commit/7885e207ae6f78fb5b477300da52b67e735fb4c2))
* **plugins:** a settings dialog, and an opt-in daily plugin update ([#1013](https://github.com/fliks-app/fliks/issues/1013)) ([eccbb1f](https://github.com/fliks-app/fliks/commit/eccbb1fc9cc9e5f2dd8ff8821f3f494409b37955))
* **plugins:** add sources management and catalogue browsing ([#914](https://github.com/fliks-app/fliks/issues/914)) ([532f123](https://github.com/fliks-app/fliks/commit/532f123c6784dce1150d60cbe4da6534186420e2))
* **plugins:** add the plugin contract as types only ([#889](https://github.com/fliks-app/fliks/issues/889)) ([ebbc02d](https://github.com/fliks-app/fliks/commit/ebbc02dab5ba8b1be850008507d57bb50144c2b3))
* **plugins:** add the plugins admin page and its install consent sheet ([#906](https://github.com/fliks-app/fliks/issues/906)) ([a9831af](https://github.com/fliks-app/fliks/commit/a9831af42d8fb12c9973d26fd0ce1b0ea837abc7))
* **plugins:** add the three plugin tables and the data-tier validator ([#899](https://github.com/fliks-app/fliks/issues/899)) ([4e4425e](https://github.com/fliks-app/fliks/commit/4e4425e26a142129b27dc1b90e0d668295618b00))
* **plugins:** answer each plugin in its own contract revision ([#981](https://github.com/fliks-app/fliks/issues/981)) ([92a6cf0](https://github.com/fliks-app/fliks/commit/92a6cf04e6f830b71d18a5118dc525e2e01d930b))
* **plugins:** bind a host instance to the plugin that owns the call ([#946](https://github.com/fliks-app/fliks/issues/946)) ([614983a](https://github.com/fliks-app/fliks/commit/614983ad05201f8b30be24f115429cf5e4588b69))
* **plugins:** collapse stalled-download cleanup into four plugin settings ([#942](https://github.com/fliks-app/fliks/issues/942)) ([95ba9c2](https://github.com/fliks-app/fliks/commit/95ba9c263c3a77cee406c6d15ce50231a0056321))
* **plugins:** deliver domain events to plugin-declared webhooks ([#903](https://github.com/fliks-app/fliks/issues/903)) ([fe5dd94](https://github.com/fliks-app/fliks/commit/fe5dd942431a61209216db9feaa8781c98acc415))
* **plugins:** detach the bundle module and close the host contract gaps ([#937](https://github.com/fliks-app/fliks/issues/937)) ([5c29aff](https://github.com/fliks-app/fliks/commit/5c29aff57cf3ce787e91d5239cf3f6ce49e99a80))
* **plugins:** fence the plugin off from core and convert what is provably equivalent ([#936](https://github.com/fliks-app/fliks/issues/936)) ([8f6462b](https://github.com/fliks-app/fliks/commit/8f6462b5e616d944fff3dcbcd3ddf6be6bfd90bc)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugins:** fetch and cache signed plugin catalogs ([#904](https://github.com/fliks-app/fliks/issues/904)) ([1e64138](https://github.com/fliks-app/fliks/commit/1e64138f8cb10347dab324e093f39c8cd5aef696))
* **plugins:** freeze the contract items a major locks in ([#984](https://github.com/fliks-app/fliks/issues/984)) ([0fff3ff](https://github.com/fliks-app/fliks/commit/0fff3ffc22c047e7a165ae36f4608ac4b07df44c))
* **plugins:** give a form page captions, sections and a status line ([#989](https://github.com/fliks-app/fliks/issues/989)) ([9d041cc](https://github.com/fliks-app/fliks/commit/9d041ccbe324cc7624b92457b7445b2b18560a6c))
* **plugins:** give the plugin API a deprecation window, and let a prerelease rehearse it ([#978](https://github.com/fliks-app/fliks/issues/978)) ([ac48254](https://github.com/fliks-app/fliks/commit/ac48254a1c08c1ca29a44e7794a0c58646cf7017))
* **plugins:** implement core's side of the 17 plugin-facing methods ([#935](https://github.com/fliks-app/fliks/issues/935)) ([5590035](https://github.com/fliks-app/fliks/commit/559003557167981b46a8daec2b190a9ae6c922dc)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugins:** install, update and uninstall a data plugin ([#905](https://github.com/fliks-app/fliks/issues/905)) ([91bfae6](https://github.com/fliks-app/fliks/commit/91bfae63620bb85ac6f2e0ab9489c5b2601e8b3e))
* **plugins:** let a data plugin declare a Torznab tracker ([#901](https://github.com/fliks-app/fliks/issues/901)) ([4f7a63f](https://github.com/fliks-app/fliks/commit/4f7a63ff4576409d9ffc502bedc8f7c68233afee))
* **plugins:** let a data plugin's webhook point at the operator's own endpoint ([#966](https://github.com/fliks-app/fliks/issues/966)) ([bdcd69f](https://github.com/fliks-app/fliks/commit/bdcd69f0c436cab3e999fc450efdd08b0cb2ce6f))
* **plugins:** let a form page offer a test of the event delivery core performs for it ([#968](https://github.com/fliks-app/fliks/issues/968)) ([358c74c](https://github.com/fliks-app/fliks/commit/358c74c6ec26b42367ebffdc93408a4acd484bd2))
* **plugins:** let a plugin declare its own permissions and jobs ([#921](https://github.com/fliks-app/fliks/issues/921)) ([51d8c7a](https://github.com/fliks-app/fliks/commit/51d8c7aa79f07b2caa53df9ceb0fe8aa15ff1b2c)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugins:** let a plugin name what plays before the main video ([#987](https://github.com/fliks-app/fliks/issues/987)) ([f607d7d](https://github.com/fliks-app/fliks/commit/f607d7d55131163c472add24ff3e797fe4af97a6))
* **plugins:** let a spawned plugin's host calls reach core ([#949](https://github.com/fliks-app/fliks/issues/949)) ([5c9d75c](https://github.com/fliks-app/fliks/commit/5c9d75c1cb482c333bf62033ecfc08dba966749c))
* **plugins:** let a table view declare server-side filters ([#973](https://github.com/fliks-app/fliks/issues/973)) ([84439bf](https://github.com/fliks-app/fliks/commit/84439bff2e72e927e9be20e38ad98aaa2e5db996))
* **plugins:** let core boot with no acquisition code at all ([#944](https://github.com/fliks-app/fliks/issues/944)) ([9aeb287](https://github.com/fliks-app/fliks/commit/9aeb2879be776bac7ed9dafd73361d506112ede1))
* **plugins:** let the bundle own its counts, its job names and stall detection ([#941](https://github.com/fliks-app/fliks/issues/941)) ([9a55916](https://github.com/fliks-app/fliks/commit/9a5591617dd53e04154505b8809181735219a811))
* **plugins:** load installed plugins into a registry at boot ([#900](https://github.com/fliks-app/fliks/issues/900)) ([f75c1c4](https://github.com/fliks-app/fliks/commit/f75c1c46cc0227e9d924676321d4c874043349bc))
* **plugins:** make a plugin's runtime observable, and stop losing its state on every start ([#982](https://github.com/fliks-app/fliks/issues/982)) ([fb4fd54](https://github.com/fliks-app/fliks/commit/fb4fd542eebcf5fd45dbfe560a26274916700271))
* **plugins:** make acquisition plugin-only ([#947](https://github.com/fliks-app/fliks/issues/947)) ([2fbd7aa](https://github.com/fliks-app/fliks/commit/2fbd7aa0d71fbc0d97aa4915383bc21b680adf17))
* **plugins:** move the blocklist to the bundle that owns its domain ([#943](https://github.com/fliks-app/fliks/issues/943)) ([783fe6b](https://github.com/fliks-app/fliks/commit/783fe6b9922d2d3abc7b5e2a93adca37b1fed4a1))
* **plugins:** offer a newer version to a plugin that is already installed ([#971](https://github.com/fliks-app/fliks/issues/971)) ([bd1d0cc](https://github.com/fliks-app/fliks/commit/bd1d0ccaff9af48239f07d0ca721bfb26acd197e))
* **plugins:** provision a postgres role and schema per process plugin ([#918](https://github.com/fliks-app/fliks/issues/918)) ([e41c36e](https://github.com/fliks-app/fliks/commit/e41c36eb53413c7af18b9124190ef11128845783))
* **plugins:** proxy a process plugin's declared routes behind a policy guard ([#920](https://github.com/fliks-app/fliks/issues/920)) ([a461188](https://github.com/fliks-app/fliks/commit/a461188db852a8364f9903d99536da81b37384c5)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugins:** publish the contract instead of restating it ([#992](https://github.com/fliks-app/fliks/issues/992)) ([91d7a4e](https://github.com/fliks-app/fliks/commit/91d7a4e1b9145179cb267d6822206e533cb0525b)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugins:** publish the handshake, enforce the scopes, name the errors ([#976](https://github.com/fliks-app/fliks/issues/976)) ([a8c9fb5](https://github.com/fliks-app/fliks/commit/a8c9fb5e622a4216cc1423bee7fb75c6dc069cef))
* **plugins:** report what each process plugin costs the host ([#991](https://github.com/fliks-app/fliks/issues/991)) ([fdb4319](https://github.com/fliks-app/fliks/commit/fdb431915c648a95914b37e05d00e348712f5692)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugins:** revoke a published plugin, and carry its state across a reinstall ([#990](https://github.com/fliks-app/fliks/issues/990)) ([738934f](https://github.com/fliks-app/fliks/commit/738934fdf32838c05c75d0e7d6c688a794b98e67))
* **plugins:** run a process-tier plugin under the supervisor ([#919](https://github.com/fliks-app/fliks/issues/919)) ([54f6257](https://github.com/fliks-app/fliks/commit/54f625718b0cc8cf77a564732f78c7806e7ade46))
* **plugins:** run each plugin under its own uid ([#985](https://github.com/fliks-app/fliks/issues/985)) ([bf1c0c8](https://github.com/fliks-app/fliks/commit/bf1c0c81aa5a77f8f39ce9d8931778acf569c42b))
* **plugins:** ship a packaging tool, so an author does not hand-roll an archive ([#986](https://github.com/fliks-app/fliks/issues/986)) ([4ef2b88](https://github.com/fliks-app/fliks/commit/4ef2b883f3c958dfae9f120b5e8a5b401a4bd267))
* **plugins:** ship a scaffold that starts, and say what an archive can hold ([#993](https://github.com/fliks-app/fliks/issues/993)) ([5d79852](https://github.com/fliks-app/fliks/commit/5d798520a52c692437acdc6b66aa5a4f93a9975e)), closes [#894](https://github.com/fliks-app/fliks/issues/894)
* **plugins:** stop core from knowing what a download client is ([#938](https://github.com/fliks-app/fliks/issues/938)) ([078e2fb](https://github.com/fliks-app/fliks/commit/078e2fb29bb8cb4a810bd653bef578a759d62022))
* **plugins:** supervise a plugin process over a socket pair ([#917](https://github.com/fliks-app/fliks/issues/917)) ([0014476](https://github.com/fliks-app/fliks/commit/0014476c08310e0c72f523b31a4e674a9f164668))
* **plugins:** switch an installed plugin off without destroying it ([#962](https://github.com/fliks-app/fliks/issues/962)) ([9677ef4](https://github.com/fliks-app/fliks/commit/9677ef423af2b92e11a1ffed9f0a37328bc6bdeb))
* **plugins:** trust the official catalog signing key ([#909](https://github.com/fliks-app/fliks/issues/909)) ([362418d](https://github.com/fliks-app/fliks/commit/362418d087e944e3bef5768b7d2136be67e2c286))
* **plugins:** update plugins by default, and reuse the shared toggle ([#1014](https://github.com/fliks-app/fliks/issues/1014)) ([326d447](https://github.com/fliks-app/fliks/commit/326d44738b42850b8187f92d53917da8457682ac))
* **plugins:** validate plugin archives before anything touches disk ([#897](https://github.com/fliks-app/fliks/issues/897)) ([64a7026](https://github.com/fliks-app/fliks/commit/64a7026528e52240d3ec15839f6f8e3ce31b6ddc))
* **schedulers:** list the plugin-source refresh, and stop core naming plugin jobs ([#1012](https://github.com/fliks-app/fliks/issues/1012)) ([663e977](https://github.com/fliks-app/fliks/commit/663e9775111a5c8f0ea9f48f055c8a5dcf34b01c))
* **settings:** move subtitle activity into the admin settings sidebar ([#960](https://github.com/fliks-app/fliks/issues/960)) ([cdb59ea](https://github.com/fliks-app/fliks/commit/cdb59eaea50795f64f25a40624ee2810c449b42a))
* **settings:** schema-driven form and a shared secret-field contract ([#924](https://github.com/fliks-app/fliks/issues/924)) ([631bae1](https://github.com/fliks-app/fliks/commit/631bae1e48172eb8edb2ec8ba17bf7fefc89fe0e))
* **store:** add the App Store screenshot sets for iPhone, iPad and Apple TV ([#862](https://github.com/fliks-app/fliks/issues/862)) ([8a4e06d](https://github.com/fliks-app/fliks/commit/8a4e06dd1fc372adbfff398dce425694371b12e3))


### Bug Fixes

* **acquisition:** let a manual release search reach the indexers ([#974](https://github.com/fliks-app/fliks/issues/974)) ([543b468](https://github.com/fliks-app/fliks/commit/543b468b22540e7ae313c9d6bf41e4c0cc23b4ad))
* **auth:** deny handlers that declare no policy in PoliciesGuard ([#872](https://github.com/fliks-app/fliks/issues/872)) ([c907bdf](https://github.com/fliks-app/fliks/commit/c907bdfabc2aee1a8319cf4588bbe9ed3feb0d82))
* **auth:** let an authenticated user open the event stream again ([#956](https://github.com/fliks-app/fliks/issues/956)) ([e3fbe8a](https://github.com/fliks-app/fliks/commit/e3fbe8a49d2c9ef1e5ba03cf1b5358ea8668c9ba))
* **auth:** stop leaking settings and provider credentials to requesters ([#871](https://github.com/fliks-app/fliks/issues/871)) ([22918c9](https://github.com/fliks-app/fliks/commit/22918c9db77ea9a5458c9f94256e541e73199f35))
* **backend:** pin the build output layout so dist/main is where the image runs it ([#999](https://github.com/fliks-app/fliks/issues/999)) ([ec7de96](https://github.com/fliks-app/fliks/commit/ec7de96312246cd476e809793f4d3269633f2139))
* **blocklist:** enforce source-title uniqueness, drop raw SQL on requests ([#870](https://github.com/fliks-app/fliks/issues/870)) ([88173bd](https://github.com/fliks-app/fliks/commit/88173bd37a4303b6e31b4c660e84838f15a200f9))
* **boot:** survive an operator-imposed container uid ([#874](https://github.com/fliks-app/fliks/issues/874)) ([8e8dd74](https://github.com/fliks-app/fliks/commit/8e8dd748a2a761c61225d525ae8a6b104b7f8541))
* **client:** stop replaying a stale SSE event and coalesce redundant refetches ([#996](https://github.com/fliks-app/fliks/issues/996)) ([e68ddad](https://github.com/fliks-app/fliks/commit/e68ddadd23b8e9aff7e9b60b65047e2a7fc1bec5))
* **compose:** point the segment cache at the volume mounted for it ([#875](https://github.com/fliks-app/fliks/issues/875)) ([3fddb80](https://github.com/fliks-app/fliks/commit/3fddb8078ead460f252974406281a2e6a2c629cf))
* **db:** store every creation and update timestamp as timestamptz ([#910](https://github.com/fliks-app/fliks/issues/910)) ([bf37f99](https://github.com/fliks-app/fliks/commit/bf37f992c5cc75661c477a9efaf533f00fcb86ea))
* **docker:** swap pgsrip's opencv-python for the headless build ([#866](https://github.com/fliks-app/fliks/issues/866)) ([10f96a4](https://github.com/fliks-app/fliks/commit/10f96a4fdc5ddf9499963dd17fda167c32534f8c))
* **events:** catch rejected promises from domain event handlers ([#890](https://github.com/fliks-app/fliks/issues/890)) ([103d925](https://github.com/fliks-app/fliks/commit/103d92572c4d53d15549954997ed4edc92510743))
* **i18n:** describe plugins by what they do, not by today's features ([#911](https://github.com/fliks-app/fliks/issues/911)) ([13ac7b9](https://github.com/fliks-app/fliks/commit/13ac7b921c9f62b7e04d78a6c99e6c23cd1ef519))
* **i18n:** name the manual install action for what it does ([#915](https://github.com/fliks-app/fliks/issues/915)) ([eaab620](https://github.com/fliks-app/fliks/commit/eaab620e23dbadfa6e5ac9851e7826bed5ada807))
* **i18n:** say the uninstall prompt in the reader's terms ([#965](https://github.com/fliks-app/fliks/issues/965)) ([d7df715](https://github.com/fliks-app/fliks/commit/d7df715e9cdfd1854c2dbb3ea064a3b89ae57e0b))
* **library-ingest:** stop duplicating rows and mislabelling successful imports ([#881](https://github.com/fliks-app/fliks/issues/881)) ([9bd0a45](https://github.com/fliks-app/fliks/commit/9bd0a4509d5090e95f20b9beb230d445666c5c23))
* localize hardcoded French option labels, document the default login ([#1006](https://github.com/fliks-app/fliks/issues/1006)) ([6ee8abd](https://github.com/fliks-app/fliks/commit/6ee8abd65da7bbd757fd2bc25614098594baf104))
* **media-detail:** clear the resume state when the header switches episode ([#1017](https://github.com/fliks-app/fliks/issues/1017)) ([5ea8c8f](https://github.com/fliks-app/fliks/commit/5ea8c8fc9936975a0b50357acfb31bc5d36a0dd6))
* **media:** stop a failed probe from downgrading a file to 480p ([#880](https://github.com/fliks-app/fliks/issues/880)) ([d30064b](https://github.com/fliks-app/fliks/commit/d30064b083d58cb815c39fe4cb765b146f64fdfa))
* **navbar:** keep back arrow visible after a hard refresh ([#869](https://github.com/fliks-app/fliks/issues/869)) ([e6cef12](https://github.com/fliks-app/fliks/commit/e6cef121272ca6bfbc9d10054d19f1a04b231ced))
* **navigation:** disable view transitions on capacitor ([#1018](https://github.com/fliks-app/fliks/issues/1018)) ([f8aa358](https://github.com/fliks-app/fliks/commit/f8aa35859ae37981a070bde6698ac557de6fc863))
* **notifications:** send the endpoint under the key each sender reads ([#1001](https://github.com/fliks-app/fliks/issues/1001)) ([951ac46](https://github.com/fliks-app/fliks/commit/951ac46dec84639c0e866ff1faf47f373b17db95))
* **perf:** cache scans, leaked listeners and dead SSE streams ([#1019](https://github.com/fliks-app/fliks/issues/1019)) ([be18c4d](https://github.com/fliks-app/fliks/commit/be18c4d167a02a68ff6cc49e10803781707318ab))
* **playback:** persist a seek instead of debouncing it away ([#1016](https://github.com/fliks-app/fliks/issues/1016)) ([ea27caf](https://github.com/fliks-app/fliks/commit/ea27caf48836ff5906f658ff614fb699000d04d7))
* **plugin-ui:** align the refresh button right when the table has no title ([#1025](https://github.com/fliks-app/fliks/issues/1025)) ([a2bd0e4](https://github.com/fliks-app/fliks/commit/a2bd0e446fffdcdd071a5c6df4b73fdc43711131))
* **plugin-ui:** read a plugin setting as its declared type, not as text ([#961](https://github.com/fliks-app/fliks/issues/961)) ([76a6778](https://github.com/fliks-app/fliks/commit/76a677887be3a9a687c9856f45d2201fe5cec78c))
* **plugin-ui:** send a plugin page's requests to the plugin ([#950](https://github.com/fliks-app/fliks/issues/950)) ([5378227](https://github.com/fliks-app/fliks/commit/53782271ad7b0c4ad11d61c80d794b3c8b610868))
* **plugin-ui:** stop treating a row action as a connection test ([#951](https://github.com/fliks-app/fliks/issues/951)) ([7739224](https://github.com/fliks-app/fliks/commit/773922459056914c762dabddc4b064aec855ebf5))
* **plugins:** call the manual path importing a plugin, and fix the sources dialog layout ([#916](https://github.com/fliks-app/fliks/issues/916)) ([2e6c865](https://github.com/fliks-app/fliks/commit/2e6c865f1d4ff51f253e85e8e89a753bec0c6a6b))
* **plugins:** drop the version from the install button, and say what uninstalling costs ([#963](https://github.com/fliks-app/fliks/issues/963)) ([0bec068](https://github.com/fliks-app/fliks/commit/0bec068621cb60f88ecee64a95a8953a6759f84b))
* **plugins:** index the episode coverage lookup, and stop a plugin taking the server with it ([#975](https://github.com/fliks-app/fliks/issues/975)) ([4247a98](https://github.com/fliks-app/fliks/commit/4247a9891aa33f9678eefec7459a2008c5e01e70))
* **plugins:** isolate the plugin sockets, and report an unsafe core foreign key ([#979](https://github.com/fliks-app/fliks/issues/979)) ([6769e52](https://github.com/fliks-app/fliks/commit/6769e52c8d5ca2f142bd41f50118cc51ec2cabdb))
* **plugins:** re-read contributions after an install or an uninstall ([#967](https://github.com/fliks-app/fliks/issues/967)) ([a3121e5](https://github.com/fliks-app/fliks/commit/a3121e51efba50af1564cb62f7e3af1acf7bfa4f))
* **plugins:** refuse an oversize frame at the sender, and land an import atomically ([#980](https://github.com/fliks-app/fliks/issues/980)) ([b232656](https://github.com/fliks-app/fliks/commit/b232656f1db19ad508582cb3caad3180872da4c3))
* **plugins:** stop an ingest that is still copying from being called a failure ([#970](https://github.com/fliks-app/fliks/issues/970)) ([8eb5b4a](https://github.com/fliks-app/fliks/commit/8eb5b4ae96033596565fbc10863cee0ac58ee6a6))
* **plugins:** stop any layer from caching a plugin response ([#972](https://github.com/fliks-app/fliks/issues/972)) ([c5369f7](https://github.com/fliks-app/fliks/commit/c5369f7976572c59d1e26a8a86a2e380c12f60eb))
* **plugins:** stop cutting slow routes and leaking their RPC error ([#1007](https://github.com/fliks-app/fliks/issues/1007)) ([7573382](https://github.com/fliks-app/fliks/commit/7573382ea43e5c29cf2e834be8770e9916e664e4))
* **plugins:** stop reporting a healthy plugin's warnings as errors ([#952](https://github.com/fliks-app/fliks/issues/952)) ([628d849](https://github.com/fliks-app/fliks/commit/628d849b5f1edaa42e025fa0885356e5082d0d5c))
* **plugins:** stop the alias catch-all from swallowing core routes ([#955](https://github.com/fliks-app/fliks/issues/955)) ([7c336cd](https://github.com/fliks-app/fliks/commit/7c336cdeb1cd85e50c8c0e65e4e102fa242aa39a))
* **plugins:** survive a second plugin, and refuse a malformed manifest by name ([#977](https://github.com/fliks-app/fliks/issues/977)) ([6881acb](https://github.com/fliks-app/fliks/commit/6881acb714ba061c10f917f3fc22b7b80f5661bc))
* **requests:** announce an approved acquisition instead of deciding for its owner ([#1015](https://github.com/fliks-app/fliks/issues/1015)) ([3c9b344](https://github.com/fliks-app/fliks/commit/3c9b3446a75625e6a1d7ff7bbd0e23250c11e716))
* **scan:** keep serving requests while a scan walks the disk ([#1021](https://github.com/fliks-app/fliks/issues/1021)) ([b236283](https://github.com/fliks-app/fliks/commit/b236283170103044349f045cfd9c32cc12734967))
* **scheduler:** actually run the re-search after a block or stall cleanup ([#873](https://github.com/fliks-app/fliks/issues/873)) ([daa2202](https://github.com/fliks-app/fliks/commit/daa2202576574dfd36363f7a5b79dd867519e8ee))
* **setup:** probe https when the entered http base only redirects ([#1005](https://github.com/fliks-app/fliks/issues/1005)) ([487a3c3](https://github.com/fliks-app/fliks/commit/487a3c30a35ea6b34caef784a657de5a888b5963))
* **subtitles:** announce a list an import or an OCR run changed ([#1024](https://github.com/fliks-app/fliks/issues/1024)) ([6a01bf8](https://github.com/fliks-app/fliks/commit/6a01bf8ef56c5736c2555c5de04b3a7048df8f1a))
* **subtitles:** mute toasts for auto-triggered background events ([#864](https://github.com/fliks-app/fliks/issues/864)) ([c0498fa](https://github.com/fliks-app/fliks/commit/c0498fad3df3982afc1a180e52c96bfe723dca35))
* **subtitles:** prevent duplicate downloads and add episode context to logs ([#865](https://github.com/fliks-app/fliks/issues/865)) ([146f494](https://github.com/fliks-app/fliks/commit/146f494dadaf6ecfd7d37c1560712cc38412e581))
* **subtitles:** raise the OCR subprocess timeout to 30 minutes ([#867](https://github.com/fliks-app/fliks/issues/867)) ([b32f178](https://github.com/fliks-app/fliks/commit/b32f178bdee21d2c800d650fb9d0b90857514dd7))
* **subtitles:** retire the tracks a remux dropped, without trusting a failed probe ([#1026](https://github.com/fliks-app/fliks/issues/1026)) ([37dd890](https://github.com/fliks-app/fliks/commit/37dd8906977a0921bb22f6d9b1dc953fade88ebc))
* **subtitles:** surface OCR timeouts explicitly, fix stuck-processing crash ([#868](https://github.com/fliks-app/fliks/issues/868)) ([14fedcf](https://github.com/fliks-app/fliks/commit/14fedcfc682c20a7fead8dbd259f94eb15f0147b))
* **ui:** heading overflow, and a trending card that ignored the library ([#1020](https://github.com/fliks-app/fliks/issues/1020)) ([23c1ccc](https://github.com/fliks-app/fliks/commit/23c1ccc434b445e07d2815f59a9bc169d63bb34e))


### Performance Improvements

* **client,plugins:** destroy cached routes and stop re-joining the library per match ([#998](https://github.com/fliks-app/fliks/issues/998)) ([510b0fc](https://github.com/fliks-app/fliks/commit/510b0fc18f3c519a11bd61ce6c551f609e4fd6c0))
* **plugins:** tokenise the library once per release-match call, not once per pair ([#983](https://github.com/fliks-app/fliks/issues/983)) ([e4c674e](https://github.com/fliks-app/fliks/commit/e4c674e55530009816d39f7a2190a7faa09b5f0a))


### Miscellaneous Chores

* cut the next release as 3.0.0 ([#1027](https://github.com/fliks-app/fliks/issues/1027)) ([2f17707](https://github.com/fliks-app/fliks/commit/2f177073946c7fd80ceb49529401fdb07c28f5e7))

## [2.0.1](https://github.com/fliks-app/fliks/compare/v2.0.0...v2.0.1) (2026-08-04)


### Bug Fixes

* **appletv:** stop importing the development certificate in the tvOS workflow ([#848](https://github.com/fliks-app/fliks/issues/848)) ([d644612](https://github.com/fliks-app/fliks/commit/d644612abb2d8bea7c976bd931b7b98efba0c01b))
* **ci:** attach release assets without updating the release ([#850](https://github.com/fliks-app/fliks/issues/850)) ([5d52dd6](https://github.com/fliks-app/fliks/commit/5d52dd6e5bf83e401a4bd2a93502a37150ab551c))
* **tv:** exit on the first return-key press from the entry screen ([#859](https://github.com/fliks-app/fliks/issues/859)) ([d46970a](https://github.com/fliks-app/fliks/commit/d46970a52698e6a5bcccfc62856f72d6718c0cfd))

## [2.0.0](https://github.com/fliks-app/fliks/compare/v1.15.2...v2.0.0) (2026-08-02)


### Features

* **appletv:** multi-session sign-in, episode pages, watched state and home cache ([#840](https://github.com/fliks-app/fliks/issues/840)) ([0535f46](https://github.com/fliks-app/fliks/commit/0535f466885599a8bc6208822fe85e1246c83bde))
* **appletv:** native tvOS viewer app ([#799](https://github.com/fliks-app/fliks/issues/799)) ([df9abc6](https://github.com/fliks-app/fliks/commit/df9abc64b07f62194211eb18239a7602bf2a8313))
* **auth:** keep a session per account and per server on this device ([#814](https://github.com/fliks-app/fliks/issues/814)) ([73debbf](https://github.com/fliks-app/fliks/commit/73debbf45181811cdd0899ed5cfa3c0ac6fc228d))
* **dashboard:** link the media title in the recent-subtitles table ([#836](https://github.com/fliks-app/fliks/issues/836)) ([00f06a7](https://github.com/fliks-app/fliks/commit/00f06a73ee717e222234b01bafa6b8b1679d8a92))
* **desktop:** offline downloads played back via mpv ([#775](https://github.com/fliks-app/fliks/issues/775)) ([f4eb1b4](https://github.com/fliks-app/fliks/commit/f4eb1b4906d6c1738c773d34e99133d699d87ccd))
* **docker:** adopt jellyfin-ffmpeg on Linux with AV1 vaapi-decode fallback ([#739](https://github.com/fliks-app/fliks/issues/739)) ([af362d7](https://github.com/fliks-app/fliks/commit/af362d729f85a98163151797da1d1d74a985a439))
* **home:** add a customize-home shortcut card ([#670](https://github.com/fliks-app/fliks/issues/670)) ([3bb1094](https://github.com/fliks-app/fliks/commit/3bb1094e29fc6ab35c3e763c2c0a6702ed53dd13))
* **home:** add a recently-modified playlists zone ([#671](https://github.com/fliks-app/fliks/issues/671)) ([d849379](https://github.com/fliks-app/fliks/commit/d849379a548718655bb2ceab14b7fc05e8563ac5))
* **home:** format coming-soon dates in the active language ([#725](https://github.com/fliks-app/fliks/issues/725)) ([066efd4](https://github.com/fliks-app/fliks/commit/066efd4d543d3a624f612bc1ba2ce3af583e9ac2))
* **home:** reorderable member-recommendations zone with keyboard nav ([#721](https://github.com/fliks-app/fliks/issues/721)) ([5771953](https://github.com/fliks-app/fliks/commit/5771953e5de39bbac03c8667e532e9f0229c6cff))
* **i18n:** format all dates in the active language ([#726](https://github.com/fliks-app/fliks/issues/726)) ([d6f9902](https://github.com/fliks-app/fliks/commit/d6f990286246e7e7572f56303619d76ff28057f6))
* **i18n:** multilingual UI (en/fr/es/de/it/pt) with browser/OS detection ([#705](https://github.com/fliks-app/fliks/issues/705)) ([d319f36](https://github.com/fliks-app/fliks/commit/d319f368aec1031e062cd556660c08f798170410))
* **indexers:** log every torrent search, its indexers and its result count ([#822](https://github.com/fliks-app/fliks/issues/822)) ([8252a27](https://github.com/fliks-app/fliks/commit/8252a27d212baebafddf8934c4950ec3ebd9418e))
* **indexers:** surface indexer cooldowns and let admins lift them ([#823](https://github.com/fliks-app/fliks/issues/823)) ([47d1795](https://github.com/fliks-app/fliks/commit/47d179549f0b4895677f628428b14035fc41ff69))
* **layout:** add a My profile entry under Search in the sidebar ([16f3c94](https://github.com/fliks-app/fliks/commit/16f3c9474a58bf436a0f8387c4eea6d9c05254c6))
* **media-detail:** add an episode list view with synopsis and runtime ([#826](https://github.com/fliks-app/fliks/issues/826)) ([e31c306](https://github.com/fliks-app/fliks/commit/e31c30665a292328c61172042e767c8ce5b0691e))
* **media-detail:** add collection and similar-movies sections to the movie page ([#833](https://github.com/fliks-app/fliks/issues/833)) ([412c823](https://github.com/fliks-app/fliks/commit/412c82303638c2698725a8f33ad2fa17bc703d03))
* **media-detail:** group the season block and stop repeating the poster in the episode row ([#825](https://github.com/fliks-app/fliks/issues/825)) ([0785c62](https://github.com/fliks-app/fliks/commit/0785c62fa5f272008409604b9406a4f813b5e46c))
* **media-detail:** make the cast, file info and season sections collapsible ([#832](https://github.com/fliks-app/fliks/issues/832)) ([bee9962](https://github.com/fliks-app/fliks/commit/bee9962db86c13671accdcf39d56ec25b49603b9))
* **media-detail:** move the episode count under the season in its picker ([#810](https://github.com/fliks-app/fliks/issues/810)) ([85e474e](https://github.com/fliks-app/fliks/commit/85e474efc11b8081ae8f53bf9ecbbf9c00232d93))
* **media-detail:** punctuate the stream info labels ([#809](https://github.com/fliks-app/fliks/issues/809)) ([8fc8d1d](https://github.com/fliks-app/fliks/commit/8fc8d1dcabf770749f45aada8e05f47f1ba18d25))
* **media-detail:** rework the episode list and the header metadata ([#829](https://github.com/fliks-app/fliks/issues/829)) ([d1a9761](https://github.com/fliks-app/fliks/commit/d1a9761965d6b92f928ee12b0479fb9d8e6be0a6))
* **media-detail:** show season artwork in the picker and season info above the episodes ([#824](https://github.com/fliks-app/fliks/issues/824)) ([aa2e421](https://github.com/fliks-app/fliks/commit/aa2e421f2300fe2f4cd04c65b28129b95fa8c777))
* **media-detail:** surface series status and genres, fold the rest of the details ([#827](https://github.com/fliks-app/fliks/issues/827)) ([d56061a](https://github.com/fliks-app/fliks/commit/d56061a35001a0951b915a1d1428dbaaf49b7705))
* **metadata:** global + per-library metadata language & region for TMDB/TVDB ([#704](https://github.com/fliks-app/fliks/issues/704)) ([2e27f72](https://github.com/fliks-app/fliks/commit/2e27f72667c1f4b1de759625541da43a73b71b68))
* **metadata:** make the TMDB client resilient to upstream outages ([#716](https://github.com/fliks-app/fliks/issues/716)) ([741870b](https://github.com/fliks-app/fliks/commit/741870b682ff58c40308c9ced5f324df73c6143c))
* **player:** add in-app orientation lock button on iOS ([c3c4bca](https://github.com/fliks-app/fliks/commit/c3c4bcab77f87c471dbf448856f64082925e2e7e))
* **player:** auto-play the next episode and playlist queue ([#672](https://github.com/fliks-app/fliks/issues/672)) ([5582b7e](https://github.com/fliks-app/fliks/commit/5582b7ef0abb89d4e538a850ebb7ecf26641a582))
* **player:** enable Dolby Vision passthrough per platform ([#661](https://github.com/fliks-app/fliks/issues/661)) ([5f8a386](https://github.com/fliks-app/fliks/commit/5f8a386d0d58ae15cd5b795cc73b3c69e3bc0d3c)), closes [#368](https://github.com/fliks-app/fliks/issues/368)
* **player:** enrich the playback error dialog and fix desktop autoplay ([f55cd5d](https://github.com/fliks-app/fliks/commit/f55cd5d4e927888b8c605175bcab2c87720a4f02))
* **player:** rework volume control and add chromecast volume ([#788](https://github.com/fliks-app/fliks/issues/788)) ([95eecc1](https://github.com/fliks-app/fliks/commit/95eecc1689f6790d179a0fe8857c4c481fa45643))
* **player:** show the output codec and HDR format in transcode stats ([#667](https://github.com/fliks-app/fliks/issues/667)) ([b977a13](https://github.com/fliks-app/fliks/commit/b977a13e0f4077edd32e617ec2a91d1c286d6de5)), closes [#464](https://github.com/fliks-app/fliks/issues/464)
* **player:** tune subtitle appearance from the subtitle menu ([#816](https://github.com/fliks-app/fliks/issues/816)) ([d4dec2b](https://github.com/fliks-app/fliks/commit/d4dec2b9fa9c97dda742f8cf71251442a0f4f384))
* **player:** two-line subtitle and audio labels ([#782](https://github.com/fliks-app/fliks/issues/782)) ([7041fe9](https://github.com/fliks-app/fliks/commit/7041fe962dfd81f80d601b41a1dc16c2fe127e34))
* **playlists:** add backend playlists module (crud, items, roles) ([#615](https://github.com/fliks-app/fliks/issues/615)) ([2beb085](https://github.com/fliks-app/fliks/commit/2beb0858511264660695b6e42e9b13e2d92561cf))
* **playlists:** add playlists frontend (index, detail, add-to-playlist) ([#617](https://github.com/fliks-app/fliks/issues/617)) ([f35284f](https://github.com/fliks-app/fliks/commit/f35284f32b4c0ed5567710dbe0445aa8f8bc55d1))
* **playlists:** auto-download, auto-delete-after-watched, and grouped-view polish ([#621](https://github.com/fliks-app/fliks/issues/621)) ([c231f80](https://github.com/fliks-app/fliks/commit/c231f80d265f4e4e95a9b64dfa74866d1e26d24d))
* **playlists:** auto-remove watched items from auto-remove playlists ([#620](https://github.com/fliks-app/fliks/issues/620)) ([306dbed](https://github.com/fliks-app/fliks/commit/306dbed5bbc4cbbdae3dc8193162322d14fa912b))
* **playlists:** episode add buttons, grouped/flat list views, watched toggle ([#619](https://github.com/fliks-app/fliks/issues/619)) ([2d78a4a](https://github.com/fliks-app/fliks/commit/2d78a4ab3c3a1b60a11cd4b5aa5911f60285f37c))
* **playlists:** support movie + episode items with season/series bulk add ([#618](https://github.com/fliks-app/fliks/issues/618)) ([0f73fc8](https://github.com/fliks-app/fliks/commit/0f73fc8439dee8c55dd3a09ff00a5d774cdd7f51))
* **profile:** add an opt-in statistics tab ([aaa5533](https://github.com/fliks-app/fliks/commit/aaa553356c73be21be54e88126f7b04dffffb1bb))
* **profile:** route taste chips to search and polish the profile UI ([2c4c90e](https://github.com/fliks-app/fliks/commit/2c4c90e349a7b6bf6564d642c8ee7c85383bf0c2))
* **profile:** upload and crop a profile avatar ([efd1c1a](https://github.com/fliks-app/fliks/commit/efd1c1aa50cfa6e170b213e600e4de33b9d35e20))
* **recommendations:** group received recs by sender with quick actions ([#714](https://github.com/fliks-app/fliks/issues/714)) ([8d940b7](https://github.com/fliks-app/fliks/commit/8d940b7bed614080b327b2121deb737659c2838a))
* **requests:** media deletion requests ([#698](https://github.com/fliks-app/fliks/issues/698)) ([875269d](https://github.com/fliks-app/fliks/commit/875269d3769ed674e4d5d7cf6b0eab5c26a4db47))
* **search:** auto-apply filters, library browse without external search, consistent cards ([#703](https://github.com/fliks-app/fliks/issues/703)) ([d5bbed9](https://github.com/fliks-app/fliks/commit/d5bbed927c69cc59501d8b7086eb56d81bb8cff5))
* **search:** discovery page with TMDB browse, filters and richer add-previews ([58b013c](https://github.com/fliks-app/fliks/commit/58b013caab6dc68634ec3bf27d09e44b4561e7da))
* **search:** keep filters functional while typing a query ([#701](https://github.com/fliks-app/fliks/issues/701)) ([339f8f3](https://github.com/fliks-app/fliks/commit/339f8f352a41eb0e0a1b17bb72c35300ac73cd91))
* **settings:** split subtitle-providers into translation and download sections ([#781](https://github.com/fliks-app/fliks/issues/781)) ([34b5335](https://github.com/fliks-app/fliks/commit/34b533512d28e8db73649c0aae38a2dba10d1e9d))
* **social:** collaborative playlists via shared member roles ([#675](https://github.com/fliks-app/fliks/issues/675)) ([66c69fb](https://github.com/fliks-app/fliks/commit/66c69fbc0795df7558bdec33c6a5bc01c7d5a9b5))
* **social:** discoverable profiles, following and public playlists ([#673](https://github.com/fliks-app/fliks/issues/673)) ([ec4f847](https://github.com/fliks-app/fliks/commit/ec4f847754e39e069e5f99d184ee55c148f67bee))
* **social:** likes, recommend-to-member, and profile recommendations tab ([36dba26](https://github.com/fliks-app/fliks/commit/36dba26ee78af2f009abd9db04762994711eb7b0))
* **social:** opt-out of sharing functions + default member roster in search ([04a3991](https://github.com/fliks-app/fliks/commit/04a3991594602910c87a9f64734b525e8a0cd75b))
* **social:** profile connections pages and responsive header ([#674](https://github.com/fliks-app/fliks/issues/674)) ([570c432](https://github.com/fliks-app/fliks/commit/570c432730d57b009e740518e9ea5533d4a84643))
* **social:** profile recommendations tab + recommend from card menus ([8633036](https://github.com/fliks-app/fliks/commit/8633036c37bc3fc2bb2f0f760cddd6b186be215f))
* **social:** recommend media popular among people you follow ([#677](https://github.com/fliks-app/fliks/issues/677)) ([a499669](https://github.com/fliks-app/fliks/commit/a49966929e73027705e2ad1fd77cf6906475000b))
* **social:** save other members' public playlists ([#676](https://github.com/fliks-app/fliks/issues/676)) ([ac8a418](https://github.com/fliks-app/fliks/commit/ac8a4182d163d9f016befe6101818436375b01c2))
* **streaming:** admin GPU device selection for multi-GPU hosts ([#745](https://github.com/fliks-app/fliks/issues/745)) ([2c8236a](https://github.com/fliks-app/fliks/commit/2c8236aef52bedc8acca9abc56d877984bcee7fb))
* **streaming:** direct-play single-layer Dolby Vision untouched ([#660](https://github.com/fliks-app/fliks/issues/660)) ([2856745](https://github.com/fliks-app/fliks/commit/2856745433162e767f112832b05213a1adecda87)), closes [#368](https://github.com/fliks-app/fliks/issues/368)
* **streaming:** tone-map Dolby Vision P5 via tonemap_opencl apply_dovi ([#763](https://github.com/fliks-app/fliks/issues/763)) ([4849646](https://github.com/fliks-app/fliks/commit/48496469cbc88a9de76048c79f37a755b17d1f6e))
* **streaming:** tonemap Dolby Vision Profile 5 correctly ([#658](https://github.com/fliks-app/fliks/issues/658)) ([1433d65](https://github.com/fliks-app/fliks/commit/1433d65613a1d9919d3c445f982cab3cd236387c)), closes [#636](https://github.com/fliks-app/fliks/issues/636)
* **streaming:** windows server with QSV/AMF/NVENC hardware transcoding ([bc44534](https://github.com/fliks-app/fliks/commit/bc445341b7616a43e9d47529ff76747079781110)), closes [#720](https://github.com/fliks-app/fliks/issues/720)
* **streams:** show client build version for non-web devices ([#669](https://github.com/fliks-app/fliks/issues/669)) ([b77e270](https://github.com/fliks-app/fliks/commit/b77e2708d5f0bcb11451bfa218d8b34c2d0a7f60))
* **subtitles:** link the episode label to the episode page ([#807](https://github.com/fliks-app/fliks/issues/807)) ([7b83afd](https://github.com/fliks-app/fliks/commit/7b83afd262880125b340bea9adce50f8919572fd))
* **subtitles:** multi-engine subtitle translation (Gemini/OpenAI/LibreTranslate) ([866c307](https://github.com/fliks-app/fliks/commit/866c307517180251196f9514f8162c91f8a145e7))
* **subtitles:** multiple selectable translation providers ([#779](https://github.com/fliks-app/fliks/issues/779)) ([bfc5c9f](https://github.com/fliks-app/fliks/commit/bfc5c9ff12430fade37585e0a2ca87d7e7ca9a61))
* **subtitles:** put the file format in the pickers behind a preference ([#808](https://github.com/fliks-app/fliks/issues/808)) ([6fd67b9](https://github.com/fliks-app/fliks/commit/6fd67b9b590f55f1e33c850d66de896cb2bbcb48))
* **subtitles:** show the episode on the subtitle history rows ([#806](https://github.com/fliks-app/fliks/issues/806)) ([b4a8a34](https://github.com/fliks-app/fliks/commit/b4a8a34b0c535c2a228e7943bd65a1cc3ae60d80))
* **subtitles:** strip HI cues properly and drop the tag afterwards ([#819](https://github.com/fliks-app/fliks/issues/819)) ([05c118f](https://github.com/fliks-app/fliks/commit/05c118fe1eefb45f209c174079a0e233c311b245))
* **subtitles:** subtitle UX improvements — quick wins ([#780](https://github.com/fliks-app/fliks/issues/780)) ([bfbaee7](https://github.com/fliks-app/fliks/commit/bfbaee78f738d1a2baeec0a4772bb0602fc93f26))
* **subtitles:** upload a subtitle file from the device ([#821](https://github.com/fliks-app/fliks/issues/821)) ([91a2d6f](https://github.com/fliks-app/fliks/commit/91a2d6f687d80373cfcfd88b4fc514a815d04a17))
* **subtitles:** view and download a subtitle from its actions menu ([#812](https://github.com/fliks-app/fliks/issues/812)) ([9b485f5](https://github.com/fliks-app/fliks/commit/9b485f502eed1945436b2324438ee71ac0f44a52))
* **system:** add a restart button to the admin system page ([#813](https://github.com/fliks-app/fliks/issues/813)) ([37d3a55](https://github.com/fliks-app/fliks/commit/37d3a55728b6feac22b39d57c44e58b36e5c4fc7))
* **tmdb-preview:** add show-more toggle on the mobile synopsis ([#831](https://github.com/fliks-app/fliks/issues/831)) ([2f3fda0](https://github.com/fliks-app/fliks/commit/2f3fda0c6e70f7dcb74671a74e318784b676f038))
* **tmdb-preview:** show a type badge and a season browser for series ([#838](https://github.com/fliks-app/fliks/issues/838)) ([60bd0d8](https://github.com/fliks-app/fliks/commit/60bd0d8213564af472bf0b255d5784dd36a27453))
* **ui:** animate desktop dropdown and card-action menus on close ([956712b](https://github.com/fliks-app/fliks/commit/956712b0d04cd96f5ff3b5942797074d2843d7da))
* **user-menu:** show the user's avatar as the header menu trigger ([#708](https://github.com/fliks-app/fliks/issues/708)) ([208f39e](https://github.com/fliks-app/fliks/commit/208f39e1122518d318c70ffacb5b5febd5dbae35))
* **windows:** QSV HDR tonemap via OpenCL zero-copy (jellyfin-ffmpeg) ([8a1c007](https://github.com/fliks-app/fliks/commit/8a1c007e03ced9becb7d2d225b171312a293ae5a)), closes [#720](https://github.com/fliks-app/fliks/issues/720)


### Bug Fixes

* **appletv:** archive with the distribution identity to reach App Store Connect ([#844](https://github.com/fliks-app/fliks/issues/844)) ([2b0f253](https://github.com/fliks-app/fliks/commit/2b0f2534e5d3a564a197bd6b4cabc028eb1db68b))
* **appletv:** keep requests intact across an http to https redirect ([#843](https://github.com/fliks-app/fliks/issues/843)) ([5044b7b](https://github.com/fliks-app/fliks/commit/5044b7be6f2d27062cc68269b6938ba953f71e26))
* **cast:** coalesce rapid seek bursts into one settled dispatch ([#790](https://github.com/fliks-app/fliks/issues/790)) ([0fe18fb](https://github.com/fliks-app/fliks/commit/0fe18fbd5caaa167d4dbb7cbad9ee33ba9fae842)), closes [#789](https://github.com/fliks-app/fliks/issues/789)
* **cast:** coalesce rapid seeks to prevent A/V desync on chromecast ([ff57901](https://github.com/fliks-app/fliks/commit/ff57901535d077513d4e500befed6f1a399b19a4))
* **cast:** don't tear down a playing receiver on a transient sender drop ([#655](https://github.com/fliks-app/fliks/issues/655)) ([c60411c](https://github.com/fliks-app/fliks/commit/c60411c17f6995abc3af338eadb22ee02ada6064)), closes [#624](https://github.com/fliks-app/fliks/issues/624)
* **cast:** preserve pause state across an auto-recovery reload ([#652](https://github.com/fliks-app/fliks/issues/652)) ([8de571d](https://github.com/fliks-app/fliks/commit/8de571d9aeb86da7667d9587a0f52bc8caedaedd)), closes [#633](https://github.com/fliks-app/fliks/issues/633)
* **desktop:** distinguish mpv transport failures from decode failures ([2fc22ac](https://github.com/fliks-app/fliks/commit/2fc22ac34524d33dab60a4fdaef895134148ffa1))
* **desktop:** keep the forced HLS demuxer off sidecar subtitle loads ([#776](https://github.com/fliks-app/fliks/issues/776)) ([e964f90](https://github.com/fliks-app/fliks/commit/e964f90b141994ba970d658f31012d4e3fd1e25f))
* **desktop:** overhaul macOS player latency, seeking, and audio ([d8251f5](https://github.com/fliks-app/fliks/commit/d8251f59dfc0f3d5354ad5a9e596d5955488bfa1))
* **desktop:** player robustness (teardown, seek, buffering, IPC) ([#773](https://github.com/fliks-app/fliks/issues/773)) ([b97d0e1](https://github.com/fliks-app/fliks/commit/b97d0e18f6ee5188160147145dcaf093094369c6))
* **desktop:** resolve macOS player latency, seek UX and audio issues ([566fe83](https://github.com/fliks-app/fliks/commit/566fe83941dea00c931e68cfcd469dc0e1a0c6bd))
* **desktop:** round the player window bottom corners on macOS and windows ([34efc5d](https://github.com/fliks-app/fliks/commit/34efc5dde7b9cb71132c53a6f79011570cb9314b))
* **desktop:** stop auto-skip on playback error, rework the mpv backend ([11fbbe4](https://github.com/fliks-app/fliks/commit/11fbbe495f1bf25e294db4eed9d0f91245596224))
* **device-profile:** gate Android Direct Play by the decoder's max resolution ([#649](https://github.com/fliks-app/fliks/issues/649)) ([7a8e7fe](https://github.com/fliks-app/fliks/commit/7a8e7feca372dcac653394b91af71139a1248e69)), closes [#626](https://github.com/fliks-app/fliks/issues/626)
* **dropdown-menu:** cap desktop menu height and scroll overflow ([#796](https://github.com/fliks-app/fliks/issues/796)) ([c6f55be](https://github.com/fliks-app/fliks/commit/c6f55becf80a8c18b32260851a71b56f43ac48f4))
* **home:** expose recommend/add-to-playlist on the likes row cards ([ad15f32](https://github.com/fliks-app/fliks/commit/ad15f32da1764eb9bd4603f3c8211a9d8bae3fca))
* **home:** key continue-watching rows by media, not the null-join id ([#797](https://github.com/fliks-app/fliks/issues/797)) ([4134381](https://github.com/fliks-app/fliks/commit/4134381686811f45f06da82e88a3090f93a0041f))
* **i18n:** add missing media-status labels on the add page ([#700](https://github.com/fliks-app/fliks/issues/700)) ([5a51e40](https://github.com/fliks-app/fliks/commit/5a51e4031103c0f91fbea85fec99274d86e0e08f))
* **i18n:** rename the auto language option to System ([#706](https://github.com/fliks-app/fliks/issues/706)) ([489e075](https://github.com/fliks-app/fliks/commit/489e07520562df0d36ef5e17cf16ceff0b900419))
* **images:** generate every size locally for all providers ([#702](https://github.com/fliks-app/fliks/issues/702)) ([2101de8](https://github.com/fliks-app/fliks/commit/2101de8353458015eb1d311632f706980faf29ed))
* **indexers:** escalate the failure backoff once per elapsed window ([#802](https://github.com/fliks-app/fliks/issues/802)) ([7a6e628](https://github.com/fliks-app/fliks/commit/7a6e628d98804b0f64abc381920f020779679816))
* **layout:** stop the add-to-playlist/recommend modal reopening after the player ([176e870](https://github.com/fliks-app/fliks/commit/176e870aa1ac3d51be66f00515920f6b39ef65fd))
* **macos:** sign server node with JIT entitlements and rename bundle to Fliks Server ([1636219](https://github.com/fliks-app/fliks/commit/1636219653351fe16c196bbdf35f0dc023bdf7ce))
* **macos:** use vendored jellyfin-ffmpeg + HW tone-map for cropped HDR ([#768](https://github.com/fliks-app/fliks/issues/768)) ([aebd18a](https://github.com/fliks-app/fliks/commit/aebd18a1a6224ba65f65b8511f7d55f9867b994c))
* **media-card:** scope the actions dropdown to the spatial-nav modal layer ([#722](https://github.com/fliks-app/fliks/issues/722)) ([8ccfd33](https://github.com/fliks-app/fliks/commit/8ccfd33a5d7d4afb75d9a4b82128c955b0d90f34))
* **media-detail:** allow liking a series at the series level ([#718](https://github.com/fliks-app/fliks/issues/718)) ([fd95815](https://github.com/fliks-app/fliks/commit/fd958157459be335fde33a5c405bfac4f91c4023))
* **media-detail:** allow liking a title without a local file ([#717](https://github.com/fliks-app/fliks/issues/717)) ([af682bc](https://github.com/fliks-app/fliks/commit/af682bc95c3d00f774415f6daa5c6c370ce6bd53))
* **media-detail:** keep a card rail scrolling inside a collapsible section ([#839](https://github.com/fliks-app/fliks/issues/839)) ([b7a3b80](https://github.com/fliks-app/fliks/commit/b7a3b80bd86f0794f6a5aa8dee79dd98b3a53991))
* **media-detail:** localize season episode air dates ([#777](https://github.com/fliks-app/fliks/issues/777)) ([2b5acb5](https://github.com/fliks-app/fliks/commit/2b5acb59a3b1fc599c17e3be83969227db92b752))
* **media-detail:** restore the memorized scroll only on a back navigation ([#834](https://github.com/fliks-app/fliks/issues/834)) ([6606daf](https://github.com/fliks-app/fliks/commit/6606dafb635aeef87b4592f3ab8d3a46b1912e04))
* **modals:** fix clipped close ring and phantom keyboard focus stop ([#715](https://github.com/fliks-app/fliks/issues/715)) ([d69b43a](https://github.com/fliks-app/fliks/commit/d69b43afe517d5e24d9058c07293b1a595717a75))
* **nav:** back button after opening the keyboard from the search dock ([2dd2f45](https://github.com/fliks-app/fliks/commit/2dd2f456f3fd9c24082ef7789449b493cbaa193a))
* **nav:** stray popstate no longer kills the back button after keyboard close ([65b220a](https://github.com/fliks-app/fliks/commit/65b220afc39bf5f37b23a09eadfb3a758161e476))
* **player-stats:** render 0 dropped frames instead of NaN ([#770](https://github.com/fliks-app/fliks/issues/770)) ([37a6263](https://github.com/fliks-app/fliks/commit/37a6263ee3a04cee5114fd3c061bad74ffabf8ce))
* **player-stats:** show source resolution in the video header ([#769](https://github.com/fliks-app/fliks/issues/769)) ([22d49a7](https://github.com/fliks-app/fliks/commit/22d49a7e29bc36d797533bf9d7f78cdb10aa3c6e))
* **player:** apply fill screen on every native renderer ([#817](https://github.com/fliks-app/fliks/issues/817)) ([efda944](https://github.com/fliks-app/fliks/commit/efda944af0533855c39f3e21ed8134e238092ecb))
* **player:** back button needs two presses after the first play ([5796682](https://github.com/fliks-app/fliks/commit/5796682188cd9c81b7407eacbf863a4b4abe6ab3))
* **player:** cap Auto-ABR rungs to the player element size ([#657](https://github.com/fliks-app/fliks/issues/657)) ([bf22a02](https://github.com/fliks-app/fliks/commit/bf22a0208060de7e0fc734d6dcf74ed6fffc0f76)), closes [#635](https://github.com/fliks-app/fliks/issues/635)
* **player:** classify failed session requests instead of blaming the engine ([b707532](https://github.com/fliks-app/fliks/commit/b707532376fa31513dfab0bb44d2f0a1e23255e6))
* **player:** don't let lost-session recovery race a user reload ([#651](https://github.com/fliks-app/fliks/issues/651)) ([22c997e](https://github.com/fliks-app/fliks/commit/22c997e07e77ee73d88f57d9002be66c23ba0c35)), closes [#632](https://github.com/fliks-app/fliks/issues/632)
* **player:** don't let the stall watchdog kill a legit post-seek respawn ([#656](https://github.com/fliks-app/fliks/issues/656)) ([fa16b07](https://github.com/fliks-app/fliks/commit/fa16b0797ac63831716ac72b8fddf84020c78f9a)), closes [#634](https://github.com/fliks-app/fliks/issues/634)
* **player:** guard Tizen AVPlay teardown by singleton ownership ([#646](https://github.com/fliks-app/fliks/issues/646)) ([167673f](https://github.com/fliks-app/fliks/commit/167673f302d7f7412ffffc8020a89d78dd1becb6)), closes [#625](https://github.com/fliks-app/fliks/issues/625)
* **player:** hold the buffering spinner until playback resumes ([#778](https://github.com/fliks-app/fliks/issues/778)) ([8f4baeb](https://github.com/fliks-app/fliks/commit/8f4baeb376d423378a1a09e416be7001c8bca8f3))
* **player:** keep playback alive when a subtitle track fails ([#644](https://github.com/fliks-app/fliks/issues/644)) ([ced6b9d](https://github.com/fliks-app/fliks/commit/ced6b9d334f801e237f842024239c243184229a4)), closes [#628](https://github.com/fliks-app/fliks/issues/628)
* **player:** localise the forced and hearing-impaired subtitle tags ([#795](https://github.com/fliks-app/fliks/issues/795)) ([15ef6d2](https://github.com/fliks-app/fliks/commit/15ef6d20f087db13e86c6878f548f72841fd903b))
* **player:** make controls auto-hide reactive so a transient pin can't wedge them open ([#757](https://github.com/fliks-app/fliks/issues/757)) ([71a5f08](https://github.com/fliks-app/fliks/commit/71a5f085d8840a3f867a8e500dcdee5c9ee9b248))
* **player:** number the subtitle tracks a file left untagged ([#811](https://github.com/fliks-app/fliks/issues/811)) ([f820187](https://github.com/fliks-app/fliks/commit/f820187791eaf2efd0995588600febd2c2e77b88))
* **player:** pin the HLS rung for clients that cannot switch variants ([e12ad67](https://github.com/fliks-app/fliks/commit/e12ad674e5a4cea06034ebdeeb7816e9d316eee4))
* **player:** probe webOS Dolby Vision instead of assuming it from HDR ([#662](https://github.com/fliks-app/fliks/issues/662)) ([8b77565](https://github.com/fliks-app/fliks/commit/8b775654dda2d39b9e2a25bf9b5e142415db1a49)), closes [#368](https://github.com/fliks-app/fliks/issues/368)
* **player:** re-mint the stream token on recovery and quality-switch reload ([#645](https://github.com/fliks-app/fliks/issues/645)) ([dbcdbb1](https://github.com/fliks-app/fliks/commit/dbcdbb193c649deee90b596725ed64ac61bfba61)), closes [#629](https://github.com/fliks-app/fliks/issues/629)
* **player:** reload desktop far seeks at offset, not in-place seek ([#774](https://github.com/fliks-app/fliks/issues/774)) ([acd862b](https://github.com/fliks-app/fliks/commit/acd862b7deae2e0ef20d54806517a14d31ad0384))
* **player:** show an error card when a switch kills the mobile player ([#648](https://github.com/fliks-app/fliks/issues/648)) ([241e2c2](https://github.com/fliks-app/fliks/commit/241e2c29e560518566e68aaff38afa4f28bc58a7)), closes [#623](https://github.com/fliks-app/fliks/issues/623)
* **player:** skip reload when re-selecting the active quality rung ([#665](https://github.com/fliks-app/fliks/issues/665)) ([a976696](https://github.com/fliks-app/fliks/commit/a97669664d430eb791127f8c01636f76edd8172b)), closes [#641](https://github.com/fliks-app/fliks/issues/641)
* **profile:** keep back navigation from the recommendations tab ([#711](https://github.com/fliks-app/fliks/issues/711)) ([da2e8a2](https://github.com/fliks-app/fliks/commit/da2e8a2a421e9fba48c88cbd0b3a83a193c7a754))
* **profile:** set the browser tab title to the profile name ([#710](https://github.com/fliks-app/fliks/issues/710)) ([739383e](https://github.com/fliks-app/fliks/commit/739383e1a40b11fe4a3b687c680e6089f999ab09))
* **recommendations:** resolve card image URLs through the pipe ([#723](https://github.com/fliks-app/fliks/issues/723)) ([a66b557](https://github.com/fliks-app/fliks/commit/a66b5572f1c704f91395dc3eaae3b02e3ede46eb))
* **scheduler:** rank history rows per torrent and recover stranded imports ([#805](https://github.com/fliks-app/fliks/issues/805)) ([175a702](https://github.com/fliks-app/fliks/commit/175a702622803ead10af0c33b4aa05e90b1b9469))
* **scheduler:** resolve auto-match against the linked history row ([#804](https://github.com/fliks-app/fliks/issues/804)) ([245a106](https://github.com/fliks-app/fliks/commit/245a106207a92ca1c6ad9bd7467feae876165adb))
* **scheduler:** run the seeded-torrent cleanup on a cron ([#803](https://github.com/fliks-app/fliks/issues/803)) ([b9fb56b](https://github.com/fliks-app/fliks/commit/b9fb56b8f08af7a5c5072e53682912fcf807d52a))
* **search:** stop the genre hand-off from locking the discover panel ([8de2370](https://github.com/fliks-app/fliks/commit/8de237030150a93a2a396ffd5c6402ade022771e))
* **spatial-nav:** unify the focus rules and annotate the rows that skipped them ([#835](https://github.com/fliks-app/fliks/issues/835)) ([9ba91f4](https://github.com/fliks-app/fliks/commit/9ba91f45892b7f63ff2bb5064f17783327f8d472))
* **streaming:** anchor forced-IDR cadence in frames to fix seek freeze ([#771](https://github.com/fliks-app/fliks/issues/771)) ([bf907ea](https://github.com/fliks-app/fliks/commit/bf907eaf800daf509eb5bdd9cd568f030ab13317))
* **streaming:** anchor forced-IDR cadence run-relative to fix seeked-run desync ([#756](https://github.com/fliks-app/fliks/issues/756)) ([dc7ca92](https://github.com/fliks-app/fliks/commit/dc7ca9265765de72164f594e92af1af5cea634ff))
* **streaming:** cut audio renditions on the fps-aware segment grid ([#642](https://github.com/fliks-app/fliks/issues/642)) ([b2af0ea](https://github.com/fliks-app/fliks/commit/b2af0ea36d4e6215ff91730ff49e5d06b9f4ca2a)), closes [#631](https://github.com/fliks-app/fliks/issues/631)
* **streaming:** don't copy non-fMP4 audio codecs on the transcode path ([#650](https://github.com/fliks-app/fliks/issues/650)) ([0d45499](https://github.com/fliks-app/fliks/commit/0d45499cf5ca88452e39610a96e2082939569b5a)), closes [#640](https://github.com/fliks-app/fliks/issues/640)
* **streaming:** fall back to avg_frame_rate when r_frame_rate is unusable ([#760](https://github.com/fliks-app/fliks/issues/760)) ([e73a7f7](https://github.com/fliks-app/fliks/commit/e73a7f7b5cc82eb5d2953742dd46a3b672e19bb6))
* **streaming:** give concurrent playbacks of one file separate transcode jobs ([#654](https://github.com/fliks-app/fliks/issues/654)) ([a9a728e](https://github.com/fliks-app/fliks/commit/a9a728e9c6d6cc82ddced784befba666df747461)), closes [#638](https://github.com/fliks-app/fliks/issues/638)
* **streaming:** keep sprite extraction off the GPU during live transcodes ([#664](https://github.com/fliks-app/fliks/issues/664)) ([46f968b](https://github.com/fliks-app/fliks/commit/46f968b9d3afee22178b359a0fb005d4a45ea102)), closes [#639](https://github.com/fliks-app/fliks/issues/639)
* **streaming:** keep Windows QSV HDR tonemap on the vpp_qsv LUT ([#733](https://github.com/fliks-app/fliks/issues/733)) ([f0b622e](https://github.com/fliks-app/fliks/commit/f0b622e277703edf1b41e44f8fc908c3f00bc251))
* **streaming:** never remux Dolby Vision Profile 5 (drops DV signaling) ([#663](https://github.com/fliks-app/fliks/issues/663)) ([bda9dc5](https://github.com/fliks-app/fliks/commit/bda9dc570976ef96c54e06406a64755271ed4c39)), closes [#368](https://github.com/fliks-app/fliks/issues/368)
* **streaming:** pin forced IDR on av1_amf explicitly ([#818](https://github.com/fliks-app/fliks/issues/818)) ([c18b2d4](https://github.com/fliks-app/fliks/commit/c18b2d4f6ba44b27e1934d6f17ef20634f62bf69))
* **streaming:** pin libx264 GOP to the segment grid on seek-resume ([#741](https://github.com/fliks-app/fliks/issues/741)) ([0ff33c2](https://github.com/fliks-app/fliks/commit/0ff33c245aa38cffb8f3c397ca198fed74cca0d2))
* **streaming:** report macOS scale_vt tone-map as hardware, not CPU ([#766](https://github.com/fliks-app/fliks/issues/766)) ([8475123](https://github.com/fliks-app/fliks/commit/847512337c788812048b44d068f28d4bec1cb0b7))
* **streaming:** run the HW-crash CPU fallback for non-blocking spawns too ([#653](https://github.com/fliks-app/fliks/issues/653)) ([a06fbaf](https://github.com/fliks-app/fliks/commit/a06fbaf7db4f6e08637aa82574df34b047100f69)), closes [#637](https://github.com/fliks-app/fliks/issues/637)
* **streaming:** SDR color preservation + transcode-pipeline review fixes ([#746](https://github.com/fliks-app/fliks/issues/746)) ([07c88ba](https://github.com/fliks-app/fliks/commit/07c88ba814d8177fc61f946eb0b33dabe38b3e2b))
* **streaming:** size the encode to the crop, not the uncropped frame ([#647](https://github.com/fliks-app/fliks/issues/647)) ([d6609de](https://github.com/fliks-app/fliks/commit/d6609de6457b962ac499f4bc3ad8f44b023ee857)), closes [#630](https://github.com/fliks-app/fliks/issues/630)
* **streaming:** skip the tfdt anchor for remux on the cached fast path ([#742](https://github.com/fliks-app/fliks/issues/742)) ([8bb0d42](https://github.com/fliks-app/fliks/commit/8bb0d42f36d19379773e4db771d03830c29103be))
* **streaming:** snap segment length to the true GOP length ([#791](https://github.com/fliks-app/fliks/issues/791)) ([84e870e](https://github.com/fliks-app/fliks/commit/84e870e46d28b063c5442c43bca6330cfaf4bef8))
* **streaming:** survive a direct-play read error instead of crashing ([#643](https://github.com/fliks-app/fliks/issues/643)) ([8f22480](https://github.com/fliks-app/fliks/commit/8f22480c4fb235675a5ad40c4474cbcb606c8d44)), closes [#627](https://github.com/fliks-app/fliks/issues/627)
* **subtitles:** keep automatic subtitle work inside the language profile ([#800](https://github.com/fliks-app/fliks/issues/800)) ([0920c76](https://github.com/fliks-app/fliks/commit/0920c76bda421773d57f0ba581061b8460c10fae))
* **subtitles:** rename to .srt after converting an ASS sidecar ([#820](https://github.com/fliks-app/fliks/issues/820)) ([cc57d41](https://github.com/fliks-app/fliks/commit/cc57d4185a16f03e32622b4766066e57280fdbdc))
* **subtitles:** tag track format from extension, hide if unknown ([#785](https://github.com/fliks-app/fliks/issues/785)) ([01fbcc5](https://github.com/fliks-app/fliks/commit/01fbcc5a462323cfdf7e10b3cb0c9f2c0f0b5547))
* **tmdb-preview:** translate the original language and match the desktop date format ([#837](https://github.com/fliks-app/fliks/issues/837)) ([4b237c0](https://github.com/fliks-app/fliks/commit/4b237c018a8c59292efdc4a67181f2f9fc5ebe82))
* **tv-select:** add pointer/hover affordance and ignore right-click ([#772](https://github.com/fliks-app/fliks/issues/772)) ([e8eab34](https://github.com/fliks-app/fliks/commit/e8eab344dbfbddd490f7b041c901214d97358960))
* **windows:** add extra_hw_frames to the AMD full-GPU d3d11 decode ([#736](https://github.com/fliks-app/fliks/issues/736)) ([b605b58](https://github.com/fliks-app/fliks/commit/b605b5854a438abac61548ae521325e497a3b4c0)), closes [#720](https://github.com/fliks-app/fliks/issues/720)
* **windows:** bundle the VC++ runtime beside postgres and node ([9750b9c](https://github.com/fliks-app/fliks/commit/9750b9c75947df64ee70557d5a22da060802991d)), closes [#720](https://github.com/fliks-app/fliks/issues/720)
* **windows:** correct the QSV detection and encoder probes on D3D11 ([#732](https://github.com/fliks-app/fliks/issues/732)) ([f389a50](https://github.com/fliks-app/fliks/commit/f389a50ea0180b40780d989bec1c5793cde45bcf))
* **windows:** decode QSV sessions on D3D11VA and map into QSV ([#735](https://github.com/fliks-app/fliks/issues/735)) ([177c777](https://github.com/fliks-app/fliks/commit/177c77762ca6e0ac7d1e47078056b722f32aef9c)), closes [#720](https://github.com/fliks-app/fliks/issues/720)


### Performance Improvements

* **streaming:** hw-decode the OpenCL tone-map path ([#729](https://github.com/fliks-app/fliks/issues/729) proposal 1) ([d412ea0](https://github.com/fliks-app/fliks/commit/d412ea058e7e13ec3c490a3ec309448dc9eab88c))


### Miscellaneous Chores

* release 2.0.0 ([f2a4e77](https://github.com/fliks-app/fliks/commit/f2a4e77420e9f20bef06d0a422ce735902f198fc))

## [1.15.2](https://github.com/fliks-app/fliks/compare/v1.15.1...v1.15.2) (2026-07-08)


### Bug Fixes

* **media:** stop non-Latin alt titles from bypassing title match ([#614](https://github.com/fliks-app/fliks/issues/614)) ([a9d4b4f](https://github.com/fliks-app/fliks/commit/a9d4b4f9c4e80b192fb929a1e095c4343a2911a5))
* **subtitles:** make vobsub ocr work and hide in-progress extractions ([#612](https://github.com/fliks-app/fliks/issues/612)) ([a196afe](https://github.com/fliks-app/fliks/commit/a196afecd576f22db248d04ac6f53461a38ff7f0))

## [1.15.1](https://github.com/fliks-app/fliks/compare/v1.15.0...v1.15.1) (2026-07-08)


### Bug Fixes

* **scheduler:** skip cooldown indexers in auto-grab search fan-outs ([#609](https://github.com/fliks-app/fliks/issues/609)) ([48f988f](https://github.com/fliks-app/fliks/commit/48f988f07cd24a18ddf720eaab31a102ec06509d))
* **update:** add desktop-only update settings page and updater file log ([#611](https://github.com/fliks-app/fliks/issues/611)) ([434d709](https://github.com/fliks-app/fliks/commit/434d709480d967399423b86fc2349d53161e4c2b))

## [1.15.0](https://github.com/fliks-app/fliks/compare/v1.14.1...v1.15.0) (2026-07-07)


### Features

* **downloads:** implement ios offline downloads ([846855b](https://github.com/fliks-app/fliks/commit/846855bbc438c0df6a349d000a4b951f4dd313cc))
* **downloads:** implement ios offline downloads ([#607](https://github.com/fliks-app/fliks/issues/607)) ([846855b](https://github.com/fliks-app/fliks/commit/846855bbc438c0df6a349d000a4b951f4dd313cc))


### Bug Fixes

* **desktop:** content-adaptive macOS color pipeline ([#606](https://github.com/fliks-app/fliks/issues/606)) ([f833484](https://github.com/fliks-app/fliks/commit/f833484776cd462a3c149f7ac9aa586fe734acda))
* **player:** webOS subtitle margin and remote control wake ([#603](https://github.com/fliks-app/fliks/issues/603)) ([015f661](https://github.com/fliks-app/fliks/commit/015f661a5f1545b91b2a353b9899897b1ce1e6ea))
* **update:** hide topbar update check on native apps ([#608](https://github.com/fliks-app/fliks/issues/608)) ([e04e269](https://github.com/fliks-app/fliks/commit/e04e2692f2e2b6a0aeee2224adeeca5da0362ac7))

## [1.14.1](https://github.com/fliks-app/fliks/compare/v1.14.0...v1.14.1) (2026-07-07)


### Features

* **desktop:** keep the screen awake during playback ([#592](https://github.com/fliks-app/fliks/issues/592)) ([d0daeda](https://github.com/fliks-app/fliks/commit/d0daeda156a7c1d43f8a9139b84e1c525bd0807d))
* **file-info:** add video range, Dolby profile and color fields ([#596](https://github.com/fliks-app/fliks/issues/596)) ([100b746](https://github.com/fliks-app/fliks/commit/100b746498f281163a72e130f11f935c4981616c))
* **player:** error diagnostics card + fail-fast on undecodable streams ([#589](https://github.com/fliks-app/fliks/issues/589)) ([87cbed0](https://github.com/fliks-app/fliks/commit/87cbed02eef05795cd1a0a55d84ec35e14b4f58d))


### Bug Fixes

* **activity:** drop no-video downloads and fix queue labels and links ([#598](https://github.com/fliks-app/fliks/issues/598)) ([0fe9c1f](https://github.com/fliks-app/fliks/commit/0fe9c1fb367174e85a40d2d956883649028f03bd))
* **activity:** translate the blocked-from-queue status message ([#602](https://github.com/fliks-app/fliks/issues/602)) ([5e4d610](https://github.com/fliks-app/fliks/commit/5e4d610d8c5806591d8903cdd441fdaff2b6585a))
* **desktop:** restore caption buttons after exit-fullscreen on windows ([#601](https://github.com/fliks-app/fliks/issues/601)) ([87e57aa](https://github.com/fliks-app/fliks/commit/87e57aadce1015bffb309494cb9be41b49e4f498))
* **imports:** derive imported file quality from real resolution ([#597](https://github.com/fliks-app/fliks/issues/597)) ([c205be0](https://github.com/fliks-app/fliks/commit/c205be0a3af9df0e697d81e0331f7e6843f45753))
* **media:** exclude owned movies from coming-soon ([#594](https://github.com/fliks-app/fliks/issues/594)) ([649f4d3](https://github.com/fliks-app/fliks/commit/649f4d3d428d8778b10b16081e35751914d09cd8))
* **player:** keep subtitles off on desktop when disabled in controls ([#590](https://github.com/fliks-app/fliks/issues/590)) ([f50beb1](https://github.com/fliks-app/fliks/commit/f50beb167869714641f5d969c42c0c6ea7f9fb6d))
* **player:** translate reload/init error card, never show raw text ([#599](https://github.com/fliks-app/fliks/issues/599)) ([7169090](https://github.com/fliks-app/fliks/commit/71690907728b3cd08bfa74d7223f2741928cbc2f))
* **toast:** add top gap, show above modals, pin close button right ([#595](https://github.com/fliks-app/fliks/issues/595)) ([ef7613f](https://github.com/fliks-app/fliks/commit/ef7613f3188e0eb91f6838036b1d9e0d59365a8d))


### Miscellaneous Chores

* set next release version to 1.14.1 ([#593](https://github.com/fliks-app/fliks/issues/593)) ([015f0bf](https://github.com/fliks-app/fliks/commit/015f0bf36943ce87826be275ec79e4e45176a75e))

## [1.14.0](https://github.com/fliks-app/fliks/compare/v1.13.1...v1.14.0) (2026-06-26)


### Features

* **libraries:** folder auto-create, request access scoping, per-user order ([f0451a2](https://github.com/fliks-app/fliks/commit/f0451a2464e077f42e431409fbab4ccccb43ed74))
* **libraries:** move library editing to a dedicated tabbed page ([#566](https://github.com/fliks-app/fliks/issues/566)) ([8de08cf](https://github.com/fliks-app/fliks/commit/8de08cfdc587b98f2cba9e8dcced05f738aa8d7a))
* **libraries:** scan a library folder and re-link orphan files to TMDB/TVDB ([#567](https://github.com/fliks-app/fliks/issues/567)) ([bd9cb70](https://github.com/fliks-app/fliks/commit/bd9cb70405acd63a90655cbb62dc03ee78e9965f))
* **player:** keyboard/TV-friendly skip cue and default focus ([#586](https://github.com/fliks-app/fliks/issues/586)) ([0903f3d](https://github.com/fliks-app/fliks/commit/0903f3df5f21de44d64876b7765c830e89107f59))
* **player:** switch episodes in place instead of remounting ([#587](https://github.com/fliks-app/fliks/issues/587)) ([4cb7628](https://github.com/fliks-app/fliks/commit/4cb7628fdf61c0701480bcbacfd341067a428a5d))
* **subtitles:** image subtitle burn-in and native rendering by device ([#565](https://github.com/fliks-app/fliks/issues/565)) ([7692a17](https://github.com/fliks-app/fliks/commit/7692a17825ff3746a320ad6e4921a49966859d41))
* **subtitles:** prefer OCR for image tracks and hide them in players ([#559](https://github.com/fliks-app/fliks/issues/559)) ([475be2c](https://github.com/fliks-app/fliks/commit/475be2cc5dfa817dc22886d3e14eb6321ebfaf7a))
* **system:** group manual commands into per-domain dropdowns ([#561](https://github.com/fliks-app/fliks/issues/561)) ([722809a](https://github.com/fliks-app/fliks/commit/722809a75ec265cd5d09e9123ebc62fcc4fe91c1))
* **updates:** document the GitHub update check and add an opt-out flag ([#555](https://github.com/fliks-app/fliks/issues/555)) ([fe95de3](https://github.com/fliks-app/fliks/commit/fe95de371d1b659393ab30a534cdf6ace1ccad0c))


### Bug Fixes

* **auth:** derive cookie Secure flag from request protocol, not NODE_ENV ([#557](https://github.com/fliks-app/fliks/issues/557)) ([c387670](https://github.com/fliks-app/fliks/commit/c38767078eedf40d6235c72bd7ec874873dc3181))
* **auto-grab:** format release rejections in logs instead of [object Object] ([#560](https://github.com/fliks-app/fliks/issues/560)) ([c9ca790](https://github.com/fliks-app/fliks/commit/c9ca790871247044f785c02dfadc52e75e499c88))
* **cast:** show the eco indicator in the Chromecast quality dropdown ([#569](https://github.com/fliks-app/fliks/issues/569)) ([a07b681](https://github.com/fliks-app/fliks/commit/a07b6811c7a1e531c3131af341f14c65e7822656))
* **dropdown-menu:** close other open menus when opening one ([#562](https://github.com/fliks-app/fliks/issues/562)) ([229118b](https://github.com/fliks-app/fliks/commit/229118b3790e0674c2713b7a7c5723c48265ff03))
* **player:** gate sidecar sub preload on NativeEngine not isNative ([#581](https://github.com/fliks-app/fliks/issues/581)) ([c1e67fd](https://github.com/fliks-app/fliks/commit/c1e67fdc2ec5374d61206516524255456d1c89b8))
* **player:** keep the previous episode out of the back stack ([#588](https://github.com/fliks-app/fliks/issues/588)) ([4fb2ff1](https://github.com/fliks-app/fliks/commit/4fb2ff116b5ef280f64bc4750e5518860b5f36e7))
* **player:** native direct-play subtitle selection and image handling ([96f2614](https://github.com/fliks-app/fliks/commit/96f261443ea8aa4caf9cd77a31ed3177e2c4c37d))
* **releases:** match titles when groups drop the possessive apostrophe ([#584](https://github.com/fliks-app/fliks/issues/584)) ([36954d4](https://github.com/fliks-app/fliks/commit/36954d427ad41a7b90bce0964b306f1a68ce10cf))
* **requests:** monitor only the requested seasons on a scoped import ([#583](https://github.com/fliks-app/fliks/issues/583)) ([0fd2a68](https://github.com/fliks-app/fliks/commit/0fd2a68a90188582c3817c3825e45f65ac66234f))
* **scroller:** keep nav arrow above a card's hover play overlay ([#570](https://github.com/fliks-app/fliks/issues/570)) ([cade276](https://github.com/fliks-app/fliks/commit/cade276a665b4e53d0eb1749f1a1f47ca96f0508))
* **streaming:** A/V timing fixes — fps-aware seek/tfdt grid, tfdt overflow, sprite backfill ([d8a3dc7](https://github.com/fliks-app/fliks/commit/d8a3dc760a257daf15ffa1c9b0cbf81016e416d2))
* **streaming:** anchor remux segment grid at the source start PTS ([5373104](https://github.com/fliks-app/fliks/commit/537310478e9c8296faac1fa95fffffa563694041))
* **streaming:** declare real transcoded segment duration to stop A/V drift ([8ac8461](https://github.com/fliks-app/fliks/commit/8ac84613705ad875cd588e47dc15bd5ad2f3c114))
* **streaming:** drop the duplicate -ss in audio-only resume ([a3a93d5](https://github.com/fliks-app/fliks/commit/a3a93d505105d477bdac013196e7c15813f17426))
* **streaming:** gate eco quality rungs on source video bitrate ([#568](https://github.com/fliks-app/fliks/issues/568)) ([3ce2acd](https://github.com/fliks-app/fliks/commit/3ce2acd52d5b271aac231177769788c827a597dd))
* **streaming:** offset subtitle cues by the source start PTS on TS rips ([8c3cc4e](https://github.com/fliks-app/fliks/commit/8c3cc4e76e2aff4aa9d85faa502f4be36f185346))
* **streaming:** stop spurious mid-stream transcode respawns that desync A/V ([#582](https://github.com/fliks-app/fliks/issues/582)) ([a775063](https://github.com/fliks-app/fliks/commit/a775063e2c2aaf1489e2e8ebfc9c82cf54642e0a))
* **subtitles:** demote no-embedded-subtitles log to debug ([#563](https://github.com/fliks-app/fliks/issues/563)) ([80693d2](https://github.com/fliks-app/fliks/commit/80693d213b96be74ae35b432b89fb60b275cd0cc))
* **subtitles:** drop provider results outside the requested language ([#558](https://github.com/fliks-app/fliks/issues/558)) ([59b8b9e](https://github.com/fliks-app/fliks/commit/59b8b9ea1e2fe338d1699db7cf85517a10971eb0))

## [1.13.1](https://github.com/fliks-app/fliks/compare/v1.13.0...v1.13.1) (2026-06-21)


### Bug Fixes

* **desktop:** publish release assets onto the published GitHub release ([#550](https://github.com/fliks-app/fliks/issues/550)) ([0d5cd5a](https://github.com/fliks-app/fliks/commit/0d5cd5acd1867cf340d71cf5e614926ed8adc4dd))
* **docker:** publish port 4848 instead of host networking in example compose ([#554](https://github.com/fliks-app/fliks/issues/554)) ([29ae72e](https://github.com/fliks-app/fliks/commit/29ae72e47213ed74cca690a9670a9446f2b6d47c))

## [1.13.0](https://github.com/fliks-app/fliks/compare/v1.12.3...v1.13.0) (2026-06-21)


### Features

* **card-actions:** poster + title + subtitle header on the card menu ([#536](https://github.com/fliks-app/fliks/issues/536)) ([e98b837](https://github.com/fliks-app/fliks/commit/e98b837555d2ae9ab7976066cbbf07f08fac6c18))
* **home:** mark a recommendation watched from its card menu ([#537](https://github.com/fliks-app/fliks/issues/537)) ([34c7852](https://github.com/fliks-app/fliks/commit/34c7852bd422feb40822cffc50b632c9c0c98396))
* **ios:** advertise native codec support from the OS decode APIs ([#532](https://github.com/fliks-app/fliks/issues/532)) ([3a8562e](https://github.com/fliks-app/fliks/commit/3a8562efc04af88f98f94f00367ddea6b4a3bb4c))
* **media-detail:** mark a season watched from the other-seasons cards ([#535](https://github.com/fliks-app/fliks/issues/535)) ([14525ad](https://github.com/fliks-app/fliks/commit/14525adb158f1aad0b6140e18ecdd658ce003a00))
* **media-detail:** recompute intros/outros option in the analyze modal ([#538](https://github.com/fliks-app/fliks/issues/538)) ([4976419](https://github.com/fliks-app/fliks/commit/49764190b31d9ce914478ff6dc4cd8a8ad7bb32a))
* native macOS player and real device OS labels ([#542](https://github.com/fliks-app/fliks/issues/542)) ([772c7d8](https://github.com/fliks-app/fliks/commit/772c7d83e9ba5d9e6b1857c92bc89be119d4f765))
* **quick-connect:** use the real device name, not the UA model ([#547](https://github.com/fliks-app/fliks/issues/547)) ([d312213](https://github.com/fliks-app/fliks/commit/d3122135a6103de414e6f544ea2cd04980dde3f9))
* **streaming:** admin toggle to keep black bars instead of cropping ([#533](https://github.com/fliks-app/fliks/issues/533)) ([6e9c8c7](https://github.com/fliks-app/fliks/commit/6e9c8c7d9612e0d3b7d47cf5323e259943d714af))
* **updates:** in-app update awareness for desktop and web ([#549](https://github.com/fliks-app/fliks/issues/549)) ([78ad9be](https://github.com/fliks-app/fliks/commit/78ad9beda691db7fcb4bc8682fcd04c759a985a9))


### Bug Fixes

* **quick-connect:** restore device name and add an OS info line ([#546](https://github.com/fliks-app/fliks/issues/546)) ([30cf0a2](https://github.com/fliks-app/fliks/commit/30cf0a2312254e177249b1dc07c374630df1a24c))
* **search:** prefix-match local search, add watched + progress to cards ([#540](https://github.com/fliks-app/fliks/issues/540)) ([447b470](https://github.com/fliks-app/fliks/commit/447b4706e9dcf5d1eaf922432177086ba6a16fdd))
* **spatial-nav:** land on first item when changing rows ([#541](https://github.com/fliks-app/fliks/issues/541)) ([eff829f](https://github.com/fliks-app/fliks/commit/eff829f55cde5649e8cd9ff906db5803aa7e8431))
* **streaming:** keyframe-aligned segment durations for the remux HLS playlist ([#530](https://github.com/fliks-app/fliks/issues/530)) ([6c23e94](https://github.com/fliks-app/fliks/commit/6c23e941ddc251e63d49c9dee0962356af91e87f))

## [1.12.3](https://github.com/fliks-app/fliks/compare/v1.12.2...v1.12.3) (2026-06-17)


### Bug Fixes

* **setup:** store the post-redirect server URL so login POST isn't downgraded ([#528](https://github.com/fliks-app/fliks/issues/528)) ([e8d20b0](https://github.com/fliks-app/fliks/commit/e8d20b0795ead610fa493e72ca5598546f7adbdc))

## [1.12.2](https://github.com/fliks-app/fliks/compare/v1.12.1...v1.12.2) (2026-06-17)


### Bug Fixes

* **desktop:** force mpv unpause on load so reopened player autoplays ([#523](https://github.com/fliks-app/fliks/issues/523)) ([b6efe53](https://github.com/fliks-app/fliks/commit/b6efe53b9c711f9cddfd4d82039e56034ea36a04))
* **media-detail:** show the full media path in the file info panel ([#526](https://github.com/fliks-app/fliks/issues/526)) ([f658b0b](https://github.com/fliks-app/fliks/commit/f658b0b06f33b0dea7df73000a0e2df02d7ce5ed))
* **media:** delete on-disk files when removing media from the library ([#525](https://github.com/fliks-app/fliks/issues/525)) ([24967ce](https://github.com/fliks-app/fliks/commit/24967cededef2fcb5562904aa23a8e8f5a559138))
* **player:** set tab title from playing media without flicker ([#527](https://github.com/fliks-app/fliks/issues/527)) ([945568b](https://github.com/fliks-app/fliks/commit/945568b522aae9676d59c40e9787466ce5e61956))

## [1.12.1](https://github.com/fliks-app/fliks/compare/v1.12.0...v1.12.1) (2026-06-16)


### Bug Fixes

* **admin-streams:** label electron desktop clients as applications ([#516](https://github.com/fliks-app/fliks/issues/516)) ([5435925](https://github.com/fliks-app/fliks/commit/5435925df00b8075ab5636487a29f6ccca7a0af8))
* **admin-streams:** show direct-play label under container row ([#514](https://github.com/fliks-app/fliks/issues/514)) ([077fd18](https://github.com/fliks-app/fliks/commit/077fd18b01a55af68b1d0c78714f5120054befb9))
* **auto-grab:** match season packs and optional resolution upgrades ([#520](https://github.com/fliks-app/fliks/issues/520)) ([d05a0f6](https://github.com/fliks-app/fliks/commit/d05a0f62dab989f191fb60dd00d423c12e94a5ac))
* **auto-grab:** reject wrong-movie hits in search missing ([#521](https://github.com/fliks-app/fliks/issues/521)) ([7989973](https://github.com/fliks-app/fliks/commit/79899737dd889e33f9b064d87659fd6b1dd48d94))
* **scheduler:** skip at-cutoff media before indexer search ([#522](https://github.com/fliks-app/fliks/issues/522)) ([1417103](https://github.com/fliks-app/fliks/commit/141710336704d7c635ce30c97e381cc75adb7710))
* **scheduler:** use original title for auto series grabs ([#518](https://github.com/fliks-app/fliks/issues/518)) ([f3bd0ab](https://github.com/fliks-app/fliks/commit/f3bd0ab43dcf27ffac2a7fe4b9ad464f97975796))
* **streaming:** scope admin stop to one device session ([#517](https://github.com/fliks-app/fliks/issues/517)) ([1b639c1](https://github.com/fliks-app/fliks/commit/1b639c1ed8de84c9cb240b2ac7211549fd2a9e4e))

## [1.12.0](https://github.com/fliks-app/fliks/compare/v1.11.0...v1.12.0) (2026-06-15)


### Features

* **desktop:** native linux client with embedded mpv compositor ([ef3a30c](https://github.com/fliks-app/fliks/commit/ef3a30c4624208810bbc23d88b12b51a825884d4))
* **downloads:** faithful multi-source status on the download badges ([#450](https://github.com/fliks-app/fliks/issues/450)) ([cd78c4d](https://github.com/fliks-app/fliks/commit/cd78c4d897a369f988aad06eca0c69dfdf331d2e))
* **player:** add a direct-play arrow under the stats container line ([#476](https://github.com/fliks-app/fliks/issues/476)) ([ae80c9c](https://github.com/fliks-app/fliks/commit/ae80c9c084ec14752d457a5bc0a83800f0981545))
* **player:** leaf icon by the quality value when an eco rung is active ([#455](https://github.com/fliks-app/fliks/issues/455)) ([5deccfa](https://github.com/fliks-app/fliks/commit/5deccfa01f61a71cad07ed493570909438fa650c))
* **player:** show target channel layout on transcoded audio ([#469](https://github.com/fliks-app/fliks/issues/469)) ([943fe42](https://github.com/fliks-app/fliks/commit/943fe4278addede2eb3fac324255ecf63e09bd15))
* **streaming:** report mobile audio decode capability, not the output sink ([#468](https://github.com/fliks-app/fliks/issues/468)) ([0b33d3e](https://github.com/fliks-app/fliks/commit/0b33d3eb3f714fff5ba7687f5a34db942388554b))


### Bug Fixes

* **auth:** reset credentials on server switch so streaming re-mints ([#490](https://github.com/fliks-app/fliks/issues/490)) ([2c82b7c](https://github.com/fliks-app/fliks/commit/2c82b7c2a5671ae74053cb7dfa8b53e99c8fdbe4))
* **auth:** stop multi-tab refresh races from revoking every session ([#457](https://github.com/fliks-app/fliks/issues/457)) ([f8c1ec5](https://github.com/fliks-app/fliks/commit/f8c1ec5567e622cf91817500d2d28cfd05df253d))
* **client:** restore spec-build compile after the desktop client merge ([#496](https://github.com/fliks-app/fliks/issues/496)) ([841add6](https://github.com/fliks-app/fliks/commit/841add6bdf8c6ce2dfa811bc3678e90a86eaad9e))
* **desktop:** add homepage and author for the .deb package metadata ([#505](https://github.com/fliks-app/fliks/issues/505)) ([579d649](https://github.com/fliks-app/fliks/commit/579d649867e503bd3a155c3f92225fb07628b38e))
* **desktop:** generate the app icon from fliks-icon.svg ([#502](https://github.com/fliks-app/fliks/issues/502)) ([b13798b](https://github.com/fliks-app/fliks/commit/b13798b05100b0613a4b176f3904eb226c785641))
* **desktop:** move deb options to the config root for electron-builder ([#504](https://github.com/fliks-app/fliks/issues/504)) ([8d97209](https://github.com/fliks-app/fliks/commit/8d972091d6382b64c946a1b34e0e5d0f6e392bc5))
* **desktop:** poll mpv time-pos so playback progress advances ([#498](https://github.com/fliks-app/fliks/issues/498)) ([edf3cf2](https://github.com/fliks-app/fliks/commit/edf3cf2fee4d20eba3b43cc433112afbd2cc5c14))
* **desktop:** set the compositor window WM_CLASS and icon ([#500](https://github.com/fliks-app/fliks/issues/500)) ([16f9e53](https://github.com/fliks-app/fliks/commit/16f9e53974853be48ea8b1e72cf9517770df6500))
* **desktop:** show Fliks icon in window, dock and packaging ([#497](https://github.com/fliks-app/fliks/issues/497)) ([a451b6a](https://github.com/fliks-app/fliks/commit/a451b6aefa96e0bfd25342f5ef9c039f24dc7c42))
* **desktop:** use the transparent logo mark for the app icon ([#501](https://github.com/fliks-app/fliks/issues/501)) ([f6f4126](https://github.com/fliks-app/fliks/commit/f6f41263dedaf2d4b54514e6b5307aedf8787872))
* **device-profile:** probe MP3 inside MP4 for the browser profile ([#461](https://github.com/fliks-app/fliks/issues/461)) ([ea5f6b2](https://github.com/fliks-app/fliks/commit/ea5f6b242478df79cce62e3cf547d425346b7c56))
* **downloads:** show ∞ for a stalled torrent's ETA, colon in the i18n string ([#453](https://github.com/fliks-app/fliks/issues/453)) ([7334643](https://github.com/fliks-app/fliks/commit/7334643d6e1ba4430a0a2ab5af4a7ab8e164b51a))
* **player:** add a colon to the stats overlay Reasons label ([#471](https://github.com/fliks-app/fliks/issues/471)) ([531d8eb](https://github.com/fliks-app/fliks/commit/531d8ebf317ebe2466c65fd565872c6dc63bbfff))
* **player:** label untagged audio tracks by index instead of und ([#475](https://github.com/fliks-app/fliks/issues/475)) ([9005826](https://github.com/fliks-app/fliks/commit/9005826e32e2775764c79a84ad72d7aa36a8b9df))
* **player:** lower default subtitle bottom margin to 5% ([#492](https://github.com/fliks-app/fliks/issues/492)) ([f807287](https://github.com/fliks-app/fliks/commit/f807287ffb245b3612eb261569aa2e607c3df584))
* **player:** re-present iOS video layer on foreground and PiP exit ([#495](https://github.com/fliks-app/fliks/issues/495)) ([911851c](https://github.com/fliks-app/fliks/commit/911851c74d59e043c9c3a5d6a296727229e655e7))
* **player:** seek preview and controls fixes on Tizen and keyboard ([c2f124a](https://github.com/fliks-app/fliks/commit/c2f124a9fe162bcc4cbbfde609a7cec0aeade34b))
* **player:** send HLS subtitle renditions to Android TV ([#487](https://github.com/fliks-app/fliks/issues/487)) ([3aca66e](https://github.com/fliks-app/fliks/commit/3aca66ee0a09e81b919732e87d7f12207316907a))
* **player:** Shaka subtitle select/disable, desktop Escape, buffer flicker and subtitle polish ([#512](https://github.com/fliks-app/fliks/issues/512)) ([250a153](https://github.com/fliks-app/fliks/commit/250a15349053b5a2969882bae081d8f5b36afa22))
* **player:** stop sessions on close and cap the native reload loop ([#494](https://github.com/fliks-app/fliks/issues/494)) ([a9b5f4b](https://github.com/fliks-app/fliks/commit/a9b5f4b5d2c86bc491eacdd67d18d3d37d57f5a6))
* **player:** stop Tizen pause→resume from reloading the whole stream ([#458](https://github.com/fliks-app/fliks/issues/458)) ([00c8be8](https://github.com/fliks-app/fliks/commit/00c8be8fd4a5b429e96a6e53ae5a6ccced1bc84c))
* **seekbar:** keep position fill through seeks and show buffering sweep ([#460](https://github.com/fliks-app/fliks/issues/460)) ([89307fe](https://github.com/fliks-app/fliks/commit/89307fef01623559c06357580def17a87297ae2b))
* **settings:** tab title as "page | layout" on own-layout shells ([#456](https://github.com/fliks-app/fliks/issues/456)) ([c07c2a1](https://github.com/fliks-app/fliks/commit/c07c2a1d36a3b85408be17f8112ad7def69d4929))
* spatial-nav, library UX and direct-play binding ([#463](https://github.com/fliks-app/fliks/issues/463)) ([87cb39e](https://github.com/fliks-app/fliks/commit/87cb39e54408084e9b8f1e0192a8e88a06d4d126))
* **spatial-nav:** make home request cards a single focus leaf ([#452](https://github.com/fliks-app/fliks/issues/452)) ([aeaf420](https://github.com/fliks-app/fliks/commit/aeaf420cb0ea1dfe77753907232ef95b40af26d2))
* **streaming:** block the 0-byte audio rendition init to avoid a fatal 404 ([#507](https://github.com/fliks-app/fliks/issues/507)) ([73a014f](https://github.com/fliks-app/fliks/commit/73a014f8100316b2e4ac2d01dbe63e6fdc51ae55))
* **streaming:** cap transcode bitrate to source, fix reduction reason ([#477](https://github.com/fliks-app/fliks/issues/477)) ([fc7c1a4](https://github.com/fliks-app/fliks/commit/fc7c1a4d3655c6641b1b02dbb14e90f9a65bc0f2))
* **streaming:** decide audio copy/transcode per track, not just the default ([#466](https://github.com/fliks-app/fliks/issues/466)) ([9d41f3b](https://github.com/fliks-app/fliks/commit/9d41f3b06a750c7df705d831074247daaf13ce7c))
* **streaming:** direct-play a requested rung at the source resolution ([#510](https://github.com/fliks-app/fliks/issues/510)) ([810de58](https://github.com/fliks-app/fliks/commit/810de58afdd00cf263bd9e77b9f69c3506cab904))
* **streaming:** downmix every multi-audio rendition with -ac:a:i ([#473](https://github.com/fliks-app/fliks/issues/473)) ([8d6bfd2](https://github.com/fliks-app/fliks/commit/8d6bfd21d58a0b5253f76b2f8da07708cbb8929a))
* **streaming:** multi-audio keeps surround via a uniform group codec ([#467](https://github.com/fliks-app/fliks/issues/467)) ([a3830a3](https://github.com/fliks-app/fliks/commit/a3830a34b7d2e89d61497670b8dfbf1465e52d13))
* **streaming:** order low-consumption quality rungs after the normal one ([#454](https://github.com/fliks-app/fliks/issues/454)) ([6e2b083](https://github.com/fliks-app/fliks/commit/6e2b083624830f1d865a4dce06f0fed93e279da9))
* **streaming:** preserve HDR for non-HEVC sources, not just HEVC ([#465](https://github.com/fliks-app/fliks/issues/465)) ([3c8d24a](https://github.com/fliks-app/fliks/commit/3c8d24aaeac3388d737f5f6c56ac5b43e3675162))
* **streaming:** reap all stream variants on admin stop, trim the video-activity dashboard ([#509](https://github.com/fliks-app/fliks/issues/509)) ([9c2e5fd](https://github.com/fliks-app/fliks/commit/9c2e5fd2ff1c01bcf1845754ec96ac3d2aec96bf))
* **streaming:** reap stale sessions and cap per-user concurrency ([#493](https://github.com/fliks-app/fliks/issues/493)) ([b66eff0](https://github.com/fliks-app/fliks/commit/b66eff0541be7de513ddc26de592c1dd5538d6d9))
* **streaming:** respawn the early companion for audio renditions on resume ([0531565](https://github.com/fliks-app/fliks/commit/05315656f94c3810c4e84321daaaf0929c884026))
* **streaming:** surface both audio transcode reasons when both apply ([#470](https://github.com/fliks-app/fliks/issues/470)) ([21dd729](https://github.com/fliks-app/fliks/commit/21dd7293a26a25f61e7e358968ade0810103baad))


### Performance Improvements

* **library:** faster TV card grid scroll and card UI fixes ([c8b7b60](https://github.com/fliks-app/fliks/commit/c8b7b60d5a90887a7f08f55e2e69f54602066157))

## [1.11.0](https://github.com/fliks-app/fliks/compare/v1.10.1...v1.11.0) (2026-06-10)


### Features

* **media-detail:** clickable download status badge with detail modal ([#449](https://github.com/fliks-app/fliks/issues/449)) ([89b86a5](https://github.com/fliks-app/fliks/commit/89b86a500e80e74a0cd41251439d02343bce40d3))
* **requests:** dedupe requests globally and lock series profiles ([#447](https://github.com/fliks-app/fliks/issues/447)) ([042b5b8](https://github.com/fliks-app/fliks/commit/042b5b8e364b56ccfc287ab19e6081b6347e06a8))
* **requests:** live download progress on requests and media-detail ([#448](https://github.com/fliks-app/fliks/issues/448)) ([0319ba5](https://github.com/fliks-app/fliks/commit/0319ba5de95a93ff92ca4edc82e697de0a932fdf))
* **streaming:** expose full quality ladder, gate direct play on quality ([#441](https://github.com/fliks-app/fliks/issues/441)) ([f3bdec0](https://github.com/fliks-app/fliks/commit/f3bdec05d7ea211d294056d7da9a9d39f1dc9910))


### Bug Fixes

* **player:** name audio by source codec in stats overlay, not transcode output ([#444](https://github.com/fliks-app/fliks/issues/444)) ([636a1e0](https://github.com/fliks-app/fliks/commit/636a1e06c12349c6f40bfa5e63af7a184b3f28a4))
* **scheduler:** align availability gates across SearchMissing and RSS ([#445](https://github.com/fliks-app/fliks/issues/445)) ([31ccd47](https://github.com/fliks-app/fliks/commit/31ccd47a9d48509903ea2c815540431648c4bc14)), closes [#442](https://github.com/fliks-app/fliks/issues/442)


### Performance Improvements

* **requests:** return approval immediately and import media out of band ([#446](https://github.com/fliks-app/fliks/issues/446)) ([209e97b](https://github.com/fliks-app/fliks/commit/209e97ba20a4bb54f2f69c1e1eedf06af3e547d4))

## [1.10.1](https://github.com/fliks-app/fliks/compare/v1.10.0...v1.10.1) (2026-06-09)


### Bug Fixes

* **activity:** use shared pagination in the subtitles tab ([#440](https://github.com/fliks-app/fliks/issues/440)) ([fd9da33](https://github.com/fliks-app/fliks/commit/fd9da33cce31e5e95e80ab1b6bcb48db2bf215d1))
* **bottom-sheet:** animate slide-down close for every dismiss path ([#439](https://github.com/fliks-app/fliks/issues/439)) ([eb36b42](https://github.com/fliks-app/fliks/commit/eb36b42b8c22d4c665327c4e57d32fb7a816eb20))
* **subtitles:** canonical language codes and atomic upgrade replace ([#438](https://github.com/fliks-app/fliks/issues/438)) ([171f77a](https://github.com/fliks-app/fliks/commit/171f77a107bcae35ddad43fa1f95a4775acc3ecb))
* **webos:** use a solid-background store icon and add a splash ([#436](https://github.com/fliks-app/fliks/issues/436)) ([8bcfa4f](https://github.com/fliks-app/fliks/commit/8bcfa4ff15dd366edafe005d25ebfe3f6260268c))

## [1.10.0](https://github.com/fliks-app/fliks/compare/v1.9.0...v1.10.0) (2026-06-08)


### Features

* **downloads:** add original-file download to the quality modal ([#419](https://github.com/fliks-app/fliks/issues/419)) ([63612bf](https://github.com/fliks-app/fliks/commit/63612bfaac28ecde850c32f632e4e9ba6dbac13a))
* **indexers:** skip indexers in cooldown during release searches ([#422](https://github.com/fliks-app/fliks/issues/422)) ([42af83b](https://github.com/fliks-app/fliks/commit/42af83bf265397e7c7831ecc2e19b776a3817271))
* **native:** refresh data pages when the app resumes from background ([#435](https://github.com/fliks-app/fliks/issues/435)) ([2fb6de8](https://github.com/fliks-app/fliks/commit/2fb6de85377aee892fb2ba65f3be9c92592b2df5))
* **subtitles:** extract image subtitles to text via OCR ([0a71116](https://github.com/fliks-app/fliks/commit/0a71116559ac3a167f67886fa79bae23d7fb370c))
* **subtitles:** hide burn-required subtitles behind an app setting ([#427](https://github.com/fliks-app/fliks/issues/427)) ([7f7cbf0](https://github.com/fliks-app/fliks/commit/7f7cbf0311707fa9ef0ce5ccc1be9106cf784673))


### Bug Fixes

* **confirmation:** render in the top layer to stack above modals ([#425](https://github.com/fliks-app/fliks/issues/425)) ([c16d6c5](https://github.com/fliks-app/fliks/commit/c16d6c50061743c586ae505554879a621931efe2))
* **media:** hide the clearlogo img when its image fails to load ([#433](https://github.com/fliks-app/fliks/issues/433)) ([e7f9705](https://github.com/fliks-app/fliks/commit/e7f970509ef81d6e438634a693c1d1cc9c51f802))
* **player:** align top-bar edge spacing with the app navbar ([#430](https://github.com/fliks-app/fliks/issues/430)) ([99cf414](https://github.com/fliks-app/fliks/commit/99cf414e4e96cc72ce6091671643bd9bedde0e07))
* **popover-menu:** keep the anchored dropdown inside the viewport ([#426](https://github.com/fliks-app/fliks/issues/426)) ([664ebf9](https://github.com/fliks-app/fliks/commit/664ebf9f7165f9607a6332b442841a2721b70a2c))
* **subtitles:** clear the iOS overlay when subtitles are disabled ([#432](https://github.com/fliks-app/fliks/issues/432)) ([7c0170d](https://github.com/fliks-app/fliks/commit/7c0170de775bfe913da3b7888d18d084421a7e70))
* **subtitles:** gate management on subtitles.manage, not media.grab ([#429](https://github.com/fliks-app/fliks/issues/429)) ([009ac5a](https://github.com/fliks-app/fliks/commit/009ac5af608a3b6d0901d79a65d0379aff7d66ba))
* **subtitles:** normalize score so non-hash matches can clear min-score ([#423](https://github.com/fliks-app/fliks/issues/423)) ([89c58b4](https://github.com/fliks-app/fliks/commit/89c58b4a6f6dd962ab52129348a6e52bce482e17))
* **subtitles:** search every missing profile language from the modal ([#424](https://github.com/fliks-app/fliks/issues/424)) ([77ec797](https://github.com/fliks-app/fliks/commit/77ec7979f31f1c49a55da8ab79cdfd93f60ad79a))
* **tmdb-preview:** drop duplicate back arrow and show the clearlogo ([#431](https://github.com/fliks-app/fliks/issues/431)) ([f4bd902](https://github.com/fliks-app/fliks/commit/f4bd90283950ebf1ea22471c5ad0ab6685ae0ab4))

## [1.9.0](https://github.com/fliks-app/fliks/compare/v1.8.0...v1.9.0) (2026-06-06)


### Features

* **cast:** resilient mid-cast sessions, receiver recovery, and seekbar loading ([c6395dc](https://github.com/fliks-app/fliks/commit/c6395dc116badc4a23fe2cfa0a616376fcb3c992))
* **clearlogo:** show title clearlogos across the app ([2981a7e](https://github.com/fliks-app/fliks/commit/2981a7e8712d358404b3e8609bdd4e0ebe310b1e))
* **downloads:** rank releases by availability and prefer season packs ([#405](https://github.com/fliks-app/fliks/issues/405)) ([7664eb5](https://github.com/fliks-app/fliks/commit/7664eb5bb7d2f81ef01e1fcc6f0c4adca9f440e4))
* **media-detail:** hide the open episode and jump to the next ([cb8075d](https://github.com/fliks-app/fliks/commit/cb8075d031a3be44bac7a9a318bea07a9c0c9ced))
* **scroller:** reveal large edge arrows on cursor proximity ([#387](https://github.com/fliks-app/fliks/issues/387)) ([a253ecf](https://github.com/fliks-app/fliks/commit/a253ecfdd088da6571333d2a8051cfd767bbbffd))
* **streaming:** offer a low-consumption quality on desktop ([#389](https://github.com/fliks-app/fliks/issues/389)) ([a8da81f](https://github.com/fliks-app/fliks/commit/a8da81f73b8526b28d038524d507b977d1df2a34))
* **streaming:** show the low-consumption rung on forced transcode ([#390](https://github.com/fliks-app/fliks/issues/390)) ([d6bdbaf](https://github.com/fliks-app/fliks/commit/d6bdbaf481d5a5d0325b23849553e7145c40e1ab))
* **streaming:** unify ladders + eco quality controls ([#391](https://github.com/fliks-app/fliks/issues/391)) ([0d62da5](https://github.com/fliks-app/fliks/commit/0d62da51bc39a4bdcd415dac424b8f4ca7bbe88e))


### Bug Fixes

* **activity:** stack release name under the badges on phones ([#402](https://github.com/fliks-app/fliks/issues/402)) ([b4816b0](https://github.com/fliks-app/fliks/commit/b4816b0610f823431d3d8849617668d84117b589))
* **android:** draw under the landscape display cutout ([#394](https://github.com/fliks-app/fliks/issues/394)) ([5367e5f](https://github.com/fliks-app/fliks/commit/5367e5f697947f35a9b9c82d949b82d2db6c3b5e))
* **android:** keep the status bar edge-to-edge on cold start ([#392](https://github.com/fliks-app/fliks/issues/392)) ([076dc41](https://github.com/fliks-app/fliks/commit/076dc410b19689a7b31d0892865d25d42daab8a4))
* **downloads:** mint a live session so HLS segments resolve a variant ([#417](https://github.com/fliks-app/fliks/issues/417)) ([9c132d6](https://github.com/fliks-app/fliks/commit/9c132d6bb05357027c831b2ea6d10263dee1f4fe))
* **downloads:** reconcile the queue badge when torrents vanish ([75b077c](https://github.com/fliks-app/fliks/commit/75b077c2629f71957860945159ae802c7e55aa26))
* **downloads:** respect cutoff when grabbing season packs ([1dd4fbc](https://github.com/fliks-app/fliks/commit/1dd4fbc7370f63a6dfb46379773cdb782ef271dd))
* **downloads:** stop orphaning grabs when qBittorrent fetch fails ([#404](https://github.com/fliks-app/fliks/issues/404)) ([8aa16c0](https://github.com/fliks-app/fliks/commit/8aa16c0138ab84fda61afbfc5dd1d7bfd8fed81c))
* **downloads:** stuck-torrent cleanup reliability and activity queue UX ([#398](https://github.com/fliks-app/fliks/issues/398)) ([8ce6a19](https://github.com/fliks-app/fliks/commit/8ce6a19b8dd4da4b9e9e5385aff433b33c2e5ead))
* **layout:** align horizontal-scroller bleed with the main padding ([4abaff7](https://github.com/fliks-app/fliks/commit/4abaff7b46cdf3d29b51816ca2245b4dda23a02d))
* **playback:** only record watch history after 5s of playback ([daf1ed6](https://github.com/fliks-app/fliks/commit/daf1ed6575c21abfcf609f0d00cc72d0e801b274))
* **player:** faster native startup and play/pause A/V desync hardening ([#416](https://github.com/fliks-app/fliks/issues/416)) ([f029fb8](https://github.com/fliks-app/fliks/commit/f029fb874fbef105e9465b726b0958b2413499dc))
* **player:** reduce max height of the clearlogo overlay ([#415](https://github.com/fliks-app/fliks/issues/415)) ([9ba996f](https://github.com/fliks-app/fliks/commit/9ba996ff2bdd5d299c9578bdc25e383c96ab7262))
* **requests:** harden the home-load changes after adversarial review ([e60436d](https://github.com/fliks-app/fliks/commit/e60436db989d11eec38dba5417f88e54e9556230))
* **streaming:** 410 segment requests with no resolvable live session ([432eda4](https://github.com/fliks-app/fliks/commit/432eda4d6ae1bfe49fd1ed3aebc84e0d217a6ca7))
* **users:** stop leaking password hashes in api responses ([#399](https://github.com/fliks-app/fliks/issues/399)) ([df9352a](https://github.com/fliks-app/fliks/commit/df9352a976d8f558ba6dcf84ef61db0b73dce2ce))
* **watch-history:** show the episode still, not the series art ([#395](https://github.com/fliks-app/fliks/issues/395)) ([944fadd](https://github.com/fliks-app/fliks/commit/944fadd84ebcc8a612ae3e80297df644c7dcea1c))


### Performance Improvements

* **android:** widen native player buffer for degraded links ([#397](https://github.com/fliks-app/fliks/issues/397)) ([1316c0f](https://github.com/fliks-app/fliks/commit/1316c0f559ec13ff36249a00e63b28145e40dbe2))
* **layout:** replace home queue fetch with a counts endpoint ([#400](https://github.com/fliks-app/fliks/issues/400)) ([45c6a0f](https://github.com/fliks-app/fliks/commit/45c6a0fc8426407b2858d5a7971fe6f547f162b2))
* **player:** raise web buffering goal to 30s ([#396](https://github.com/fliks-app/fliks/issues/396)) ([c0a3b75](https://github.com/fliks-app/fliks/commit/c0a3b75ec2ca6c4fba2226378d78e313960e15b0))
* **requests:** serve request card art from the local image pipeline ([#401](https://github.com/fliks-app/fliks/issues/401)) ([b69ba5e](https://github.com/fliks-app/fliks/commit/b69ba5ea86ad97ed8f71b0be1f49decfb5a2e016))

## [1.8.0](https://github.com/fliks-app/fliks/compare/v1.7.1...v1.8.0) (2026-06-01)


### Features

* **activity:** add block-torrent action with rule-based re-grab ([#275](https://github.com/fliks-app/fliks/issues/275)) ([d31312c](https://github.com/fliks-app/fliks/commit/d31312cb52119ee1fc196969039569b750f86970))
* **activity:** add queue search and group downloads by add date ([#274](https://github.com/fliks-app/fliks/issues/274)) ([add54d6](https://github.com/fliks-app/fliks/commit/add54d620647efb8a9fc482b485e22f1d827b749))
* **activity:** filter the download queue by status with pagination ([#273](https://github.com/fliks-app/fliks/issues/273)) ([e162f43](https://github.com/fliks-app/fliks/commit/e162f43f2ed2ae19e7893d46bd071d13e4f39d67))
* **ci:** publish iOS to App Store Connect on every release tag ([#265](https://github.com/fliks-app/fliks/issues/265)) ([8d5bac2](https://github.com/fliks-app/fliks/commit/8d5bac2012bcd44a796aeb501c816e3d5974db2c))
* **home:** add "Demandes récentes" zone with request cards ([#311](https://github.com/fliks-app/fliks/issues/311)) ([b848046](https://github.com/fliks-app/fliks/commit/b848046eacf622875c8e84ad55e9814ed401701d)), closes [#291](https://github.com/fliks-app/fliks/issues/291)
* **home:** personalizable zones + per-library recently added ([#310](https://github.com/fliks-app/fliks/issues/310)) ([6de7f44](https://github.com/fliks-app/fliks/commit/6de7f44e5df6a950b1f07f32d087ab88e4968e3c)), closes [#291](https://github.com/fliks-app/fliks/issues/291)
* **media-detail:** add tracking-status modal per item ([#276](https://github.com/fliks-app/fliks/issues/276)) ([bc6d2ed](https://github.com/fliks-app/fliks/commit/bc6d2edaa14c147ca0e6d1112437173b4471672f))
* **media:** cascade monitored toggle to seasons and episodes ([#314](https://github.com/fliks-app/fliks/issues/314)) ([174cf50](https://github.com/fliks-app/fliks/commit/174cf50eb0bf7763be632b6d487ec9e090d9e676))
* **player:** native HLS subtitle renditions with client iOS rendering ([729c6cc](https://github.com/fliks-app/fliks/commit/729c6cc369ec79e02e8095f7f0a56fe8284697f0))
* **settings:** toggles for auto-grab on approval and marker auto-detect ([#342](https://github.com/fliks-app/fliks/issues/342)) ([996540d](https://github.com/fliks-app/fliks/commit/996540d4ebb09b6020362394a8c388415057868d)), closes [#212](https://github.com/fliks-app/fliks/issues/212)
* **sse:** scope events to recipients and add admin viewer messages ([#270](https://github.com/fliks-app/fliks/issues/270)) ([17015c9](https://github.com/fliks-app/fliks/commit/17015c9b53b3d515aaa7f443973792f0c16944ed))
* **streaming:** auto-recover player when backend loses the LiveSession ([#302](https://github.com/fliks-app/fliks/issues/302)) ([77478aa](https://github.com/fliks-app/fliks/commit/77478aa3cf028b2a46764006112775bb1d309b35)), closes [#291](https://github.com/fliks-app/fliks/issues/291)
* **streaming:** profile-keyed cache, heartbeat-driven lifecycle, multi-profile coexistence ([#290](https://github.com/fliks-app/fliks/issues/290)) ([a547fa4](https://github.com/fliks-app/fliks/commit/a547fa4ec9bc87e20d16829faef1a7e062d78704))
* **streaming:** transcode-cache size + purge in admin, deprecate bulk-stop ([#309](https://github.com/fliks-app/fliks/issues/309)) ([b77eed8](https://github.com/fliks-app/fliks/commit/b77eed834d94ce0fe3f2d9707513ac9ceeead09f)), closes [#291](https://github.com/fliks-app/fliks/issues/291)
* **streams:** show client device on the active-streams dashboard ([#271](https://github.com/fliks-app/fliks/issues/271)) ([0a6df8b](https://github.com/fliks-app/fliks/commit/0a6df8bf8b5c8a64d39afeb3bd13ef5b6f80d225))
* **system-streams:** translate device label from the User-Agent header ([#305](https://github.com/fliks-app/fliks/issues/305)) ([13519a7](https://github.com/fliks-app/fliks/commit/13519a7c8e20680556b16791772ad517c80583d7))
* **webos:** native LG TV player and platform fixes ([#280](https://github.com/fliks-app/fliks/issues/280)) ([3b4ac99](https://github.com/fliks-app/fliks/commit/3b4ac99c6e3225c55b22d3040fc48bcd24a029b6))


### Bug Fixes

* **auto-grab:** grab only the targeted episode and heal history links ([#272](https://github.com/fliks-app/fliks/issues/272)) ([3512cae](https://github.com/fliks-app/fliks/commit/3512caeb1df6366822bcdcb1d0bd66e32964681b))
* **cache:** revalidate browsing pages after the cache preload ([#284](https://github.com/fliks-app/fliks/issues/284)) ([a67255b](https://github.com/fliks-app/fliks/commit/a67255b68fd22b2fb1dc9cd02a5bd2713f56f670))
* **ci:** bump iOS publish workflow to Xcode 26 / iOS 26 SDK ([#268](https://github.com/fliks-app/fliks/issues/268)) ([3a3e523](https://github.com/fliks-app/fliks/commit/3a3e523f18103a9d8841a73fc0cfc79a5662cad3))
* **ci:** select Xcode via maxim-lobanov/setup-xcode action ([#269](https://github.com/fliks-app/fliks/issues/269)) ([4b35661](https://github.com/fliks-app/fliks/commit/4b3566176cfa59b54f420dcfab040558dff6415e))
* **episodes:** treat multi-episode files as on-disk via derived coverage ([#277](https://github.com/fliks-app/fliks/issues/277)) ([9b8300a](https://github.com/fliks-app/fliks/commit/9b8300abc38ed4b4cf78d23265ec7a5a7440721f))
* **ios-player:** re-emit tracks after media selection group populates ([#380](https://github.com/fliks-app/fliks/issues/380)) ([6901695](https://github.com/fliks-app/fliks/commit/690169533a7c762a3db12882ff348d90e9e35051)), closes [#378](https://github.com/fliks-app/fliks/issues/378)
* **layout:** tablet native top toolbar offset and dock nav swap ([#293](https://github.com/fliks-app/fliks/issues/293)) ([96d146d](https://github.com/fliks-app/fliks/commit/96d146dc63ef147fca1d2bbfc30dbd5ab3c107ec))
* **media-card:** right-size home cards across breakpoints ([#312](https://github.com/fliks-app/fliks/issues/312)) ([624554d](https://github.com/fliks-app/fliks/commit/624554d80127506c81d077015c8e4faf1f1e4547)), closes [#291](https://github.com/fliks-app/fliks/issues/291)
* **media-detail:** compact header on mobile landscape + clamp synopsis ([#313](https://github.com/fliks-app/fliks/issues/313)) ([7ebe7f2](https://github.com/fliks-app/fliks/commit/7ebe7f20a15ce05e919c1733b0a394d402c7d38b))
* **media-detail:** hide profiles + monitored badge below lg ([#375](https://github.com/fliks-app/fliks/issues/375)) ([a0f711c](https://github.com/fliks-app/fliks/commit/a0f711c892bea7323892bb8f685eaae997d070d2))
* **media:** forwardRef the SchedulerService dep on MediaMetadataService ([#283](https://github.com/fliks-app/fliks/issues/283)) ([efc9b3c](https://github.com/fliks-app/fliks/commit/efc9b3c807188f3971f63ea2b2503c32886fb582))
* **media:** make the cutoff-unmet series filter multi-episode aware ([#278](https://github.com/fliks-app/fliks/issues/278)) ([c6e2c8b](https://github.com/fliks-app/fliks/commit/c6e2c8b80a0a10c449ed3a640ddb19e0b2a9cb4f))
* **player:** audited quick wins — stuck spinner, leaks, startup latency, i18n, a11y ([#318](https://github.com/fliks-app/fliks/issues/318)) ([2c3e9f5](https://github.com/fliks-app/fliks/commit/2c3e9f58cf5ea43b37fca79bf529257d90e1326a))
* **player:** clean session-recovery reload (spinner, prewarmed resume) ([#316](https://github.com/fliks-app/fliks/issues/316)) ([dadaa7f](https://github.com/fliks-app/fliks/commit/dadaa7f4b155ac1e1c5a48c3c2d1eb2e7fac01a2))
* **player:** correct Tizen/webOS/Cast teardown and reload edge cases ([#333](https://github.com/fliks-app/fliks/issues/333)) ([3732d82](https://github.com/fliks-app/fliks/commit/3732d829cb96344f9c2570ed003a236ec2ebed97)), closes [#325](https://github.com/fliks-app/fliks/issues/325)
* **player:** cross-platform audio + seek correctness fixes ([#341](https://github.com/fliks-app/fliks/issues/341)) ([617237f](https://github.com/fliks-app/fliks/commit/617237f7efc8c25ebe109921ebb8d86674aac5ef)), closes [#325](https://github.com/fliks-app/fliks/issues/325)
* **player:** i18n Tizen/webOS engine errors, drop redundant auto-pick ([#338](https://github.com/fliks-app/fliks/issues/338)) ([dd691b1](https://github.com/fliks-app/fliks/commit/dd691b10f0c75bab3b8dceebdf4d58be565a9c55)), closes [#328](https://github.com/fliks-app/fliks/issues/328)
* **player:** iOS stall-recovery spinner via timeControlStatus ([#329](https://github.com/fliks-app/fliks/issues/329)) ([c8cc148](https://github.com/fliks-app/fliks/commit/c8cc148ebffb4e96c1a6e9d9c94c9b385a527d64))
* **player:** recover from stalled playback with capped backoff ([#340](https://github.com/fliks-app/fliks/issues/340)) ([9554995](https://github.com/fliks-app/fliks/commit/9554995f63d0b294a5e45b2c27e39e2496cc3757)), closes [#322](https://github.com/fliks-app/fliks/issues/322)
* **player:** refresh sid via playback-info on cast disconnect ([#295](https://github.com/fliks-app/fliks/issues/295)) ([10514ef](https://github.com/fliks-app/fliks/commit/10514ef75361236944987a53eb9401db81b52dcb)), closes [#291](https://github.com/fliks-app/fliks/issues/291)
* **player:** remove leaked DOM listeners, abort sprite fetch on teardown ([#332](https://github.com/fliks-app/fliks/issues/332)) ([da54545](https://github.com/fliks-app/fliks/commit/da545456058cc52a7d0a868a76ec60efae4d90d5)), closes [#326](https://github.com/fliks-app/fliks/issues/326)
* **player:** report the selected audio track on iOS ([#339](https://github.com/fliks-app/fliks/issues/339)) ([8415145](https://github.com/fliks-app/fliks/commit/841514517e7d463639b01af1977bb5aa58b8f803))
* **player:** stop background relaunch after closing the player ([#337](https://github.com/fliks-app/fliks/issues/337)) ([300cae7](https://github.com/fliks-app/fliks/commit/300cae7874b75c476a568164dafa10a311fcac6b))
* **player:** surface recovery failures and keep resume position ([#334](https://github.com/fliks-app/fliks/issues/334)) ([08b864b](https://github.com/fliks-app/fliks/commit/08b864b21819fd8a12a76a4942ee78f556aec4f2)), closes [#322](https://github.com/fliks-app/fliks/issues/322)
* **requests, media:** unify metadata workflow and kick auto-grab on every approval/refresh ([#281](https://github.com/fliks-app/fliks/issues/281)) ([ea2ed22](https://github.com/fliks-app/fliks/commit/ea2ed22eaabbb40757bbd38372e5f6a77abc5661))
* **streaming:** 410 gone for stale sids + cross-engine recovery ([#306](https://github.com/fliks-app/fliks/issues/306)) ([748db00](https://github.com/fliks-app/fliks/commit/748db00643de3ce504dd7015715d1086caaefb11))
* **streaming:** derive early-companion read window from segment duration ([#367](https://github.com/fliks-app/fliks/issues/367)) ([204ac29](https://github.com/fliks-app/fliks/commit/204ac298f2b700546b88232cc2e4caf4d06bbff1)), closes [#346](https://github.com/fliks-app/fliks/issues/346)
* **streaming:** don't grid-snap remux segment tfdt ([#370](https://github.com/fliks-app/fliks/issues/370)) ([b693386](https://github.com/fliks-app/fliks/commit/b69338655d55d77fbf4e136d6db72ccd2c3c30a3)), closes [#349](https://github.com/fliks-app/fliks/issues/349)
* **streaming:** drop -master_display/-max_cll from hevc_qsv (NVENC-only opt) ([#374](https://github.com/fliks-app/fliks/issues/374)) ([dab581b](https://github.com/fliks-app/fliks/commit/dab581bdeb810381a889d887f65f7e34c6f018f0))
* **streaming:** enforce library ACL on subtitle routes (IDOR) ([#358](https://github.com/fliks-app/fliks/issues/358)) ([f72ca96](https://github.com/fliks-app/fliks/commit/f72ca969a3784611383d076e44fd2e4a19efe28d)), closes [#345](https://github.com/fliks-app/fliks/issues/345)
* **streaming:** enforce library ACL on the segment-serve fast path ([#364](https://github.com/fliks-app/fliks/issues/364)) ([37a1f39](https://github.com/fliks-app/fliks/commit/37a1f39c0ecdea04776ab1a22fc520ff457321ce))
* **streaming:** keep transcode cache to one timeline across restarts and seeks ([#317](https://github.com/fliks-app/fliks/issues/317)) ([39dcd1b](https://github.com/fliks-app/fliks/commit/39dcd1b381558f44e5097e304491588022038e53))
* **streaming:** label copy-mode Opus/FLAC audio correctly in CODECS ([#361](https://github.com/fliks-app/fliks/issues/361)) ([555c6e0](https://github.com/fliks-app/fliks/commit/555c6e07576d0fbef195ff5aed9c476adb4980b0)), closes [#347](https://github.com/fliks-app/fliks/issues/347)
* **streaming:** make the TS (Tizen) path .m4s/.ts agnostic ([#362](https://github.com/fliks-app/fliks/issues/362)) ([a8546a1](https://github.com/fliks-app/fliks/commit/a8546a1e28086cff3566b1e66a8bf3a9443daa5b)), closes [#357](https://github.com/fliks-app/fliks/issues/357)
* **streaming:** pin HDR original/remux to a single master variant ([#377](https://github.com/fliks-app/fliks/issues/377)) ([5cdab40](https://github.com/fliks-app/fliks/commit/5cdab409d5326703868ba36a9ba32aa26ec89289))
* **streaming:** propagate source HDR10 static metadata to encoders ([#371](https://github.com/fliks-app/fliks/issues/371)) ([cdc5849](https://github.com/fliks-app/fliks/commit/cdc58494e67c54464ace99f3e496d96f9ea91edd))
* **streaming:** report real audio channel count in EXT-X-MEDIA CHANNELS ([#366](https://github.com/fliks-app/fliks/issues/366)) ([82514fa](https://github.com/fliks-app/fliks/commit/82514fa7e0e7bf294cc027fcd95b333c9a75d336)), closes [#348](https://github.com/fliks-app/fliks/issues/348)
* **streaming:** return a retryable 503 when a segment vanishes mid-serve ([#365](https://github.com/fliks-app/fliks/issues/365)) ([a984edd](https://github.com/fliks-app/fliks/commit/a984edd3886b251b088200f891a6c52a068ee846)), closes [#351](https://github.com/fliks-app/fliks/issues/351)
* **streaming:** scale to mod-2 so encode height matches the manifest ([#373](https://github.com/fliks-app/fliks/issues/373)) ([de08917](https://github.com/fliks-app/fliks/commit/de08917cd63cb4d63d5bfa61b677c37806b32331)), closes [#344](https://github.com/fliks-app/fliks/issues/344)
* **streaming:** skip the seg-0 early-start companion for native players ([#379](https://github.com/fliks-app/fliks/issues/379)) ([ddc34ca](https://github.com/fliks-app/fliks/commit/ddc34cae7d0dac81aa9298a9dd97349502cdb4c6))
* **streaming:** start native resumes at the resume segment, not 0 ([#381](https://github.com/fliks-app/fliks/issues/381)) ([8bd1e43](https://github.com/fliks-app/fliks/commit/8bd1e435b5dbe531a41a295d7f6460d9fbcb14b5))
* **streaming:** stop cache GC evicting live dirs; track post-boot growth ([#359](https://github.com/fliks-app/fliks/issues/359)) ([8137c01](https://github.com/fliks-app/fliks/commit/8137c01c4fb54292a38f9a860983f0f27eaf5876)), closes [#343](https://github.com/fliks-app/fliks/issues/343)
* **streaming:** unblock AV1 seeks and surface ffmpeg errors in logs ([#384](https://github.com/fliks-app/fliks/issues/384)) ([88f019f](https://github.com/fliks-app/fliks/commit/88f019fe747c9d27ba33a561fc46b216208e1717))
* **streaming:** validate direct-play Range header (RFC 7233) ([#360](https://github.com/fliks-app/fliks/issues/360)) ([5e4e2a3](https://github.com/fliks-app/fliks/commit/5e4e2a3ab0325c474ac6d1c874eb2b2a3fa8c129)), closes [#350](https://github.com/fliks-app/fliks/issues/350)
* **subtitles:** pick the right native subtitle track (language + forced) ([#336](https://github.com/fliks-app/fliks/issues/336)) ([1fbd93d](https://github.com/fliks-app/fliks/commit/1fbd93d8f0af1d2ba833a3ddd6e2141c0ef6e6ce))
* **system-streams:** target commands via LiveSession instead of transcode key ([#307](https://github.com/fliks-app/fliks/issues/307)) ([aa1d371](https://github.com/fliks-app/fliks/commit/aa1d371e1e4d51a94fe2ddb3a67562f5b9e0ea32))
* **webos-player:** emit sessionExpired on network errors for 410 recovery ([#308](https://github.com/fliks-app/fliks/issues/308)) ([6af6cb8](https://github.com/fliks-app/fliks/commit/6af6cb8ccebf09a357760ff116fb6bc992b823ea))


### Performance Improvements

* **player:** cache a cue cursor for the TV subtitle overlay ([#331](https://github.com/fliks-app/fliks/issues/331)) ([469afcd](https://github.com/fliks-app/fliks/commit/469afcd2b850c57c5c303a329283db16b6d7aa0e)), closes [#324](https://github.com/fliks-app/fliks/issues/324)


### Reverts

* **layout:** put requests back in the phone dock and history in the more menu ([#297](https://github.com/fliks-app/fliks/issues/297)) ([56506a8](https://github.com/fliks-app/fliks/commit/56506a898beb9c8d711bcc3ef55ebfec9eb14e22))


### Miscellaneous Chores

* prepare 1.7.2 release ([#267](https://github.com/fliks-app/fliks/issues/267)) ([198151d](https://github.com/fliks-app/fliks/commit/198151d5c65e44abfb9fe33920955e27c5f9dd68))
* set next release to 1.8.0 ([#376](https://github.com/fliks-app/fliks/issues/376)) ([8773f07](https://github.com/fliks-app/fliks/commit/8773f076f8362662adbec951a83fecedd415b7cb))

## [1.7.1](https://github.com/fliks-app/fliks/compare/v1.7.0...v1.7.1) (2026-05-26)


### Features

* **activities:** auto-match orphan torrents + episode/season FKs ([#241](https://github.com/fliks-app/fliks/issues/241)) ([0aead51](https://github.com/fliks-app/fliks/commit/0aead5110c93467565c52c65a2af1b0d34824c3b))
* **auth:** refresh-token rotation for persistent native sessions ([#248](https://github.com/fliks-app/fliks/issues/248)) ([be2a7b8](https://github.com/fliks-app/fliks/commit/be2a7b888b628ae5b52a9363b185d32a350e6a42))
* **completion:** run cropdetect and subtitle warmup after grab import ([#222](https://github.com/fliks-app/fliks/issues/222)) ([252d65b](https://github.com/fliks-app/fliks/commit/252d65b9ff4bb86efb3a4e9b99a0c1499a0ea346))
* **library:** add watched / unwatched filter ([#224](https://github.com/fliks-app/fliks/issues/224)) ([8e196c5](https://github.com/fliks-app/fliks/commit/8e196c5a013549a2a5a880f060b25fd10e8aa7e1))
* **media-detail:** replace rescan menu entry with an analyse modal ([#225](https://github.com/fliks-app/fliks/issues/225)) ([af9343e](https://github.com/fliks-app/fliks/commit/af9343e6b242a092b0e179de7e74981e525da71e))
* **media:** log library imports and targeted search-missing counts ([#230](https://github.com/fliks-app/fliks/issues/230)) ([b2f3e15](https://github.com/fliks-app/fliks/commit/b2f3e151be5b188507ebbb5d052090f5a15c8a42))
* **release-parsing:** extractMediaTitle for orphan-torrent recovery ([#240](https://github.com/fliks-app/fliks/issues/240)) ([ed636da](https://github.com/fliks-app/fliks/commit/ed636daf265d11841e6ea9882cf49e28dbd08c1e))
* **subtitles:** centralised video-aware scoring (Bazarr-style) ([#234](https://github.com/fliks-app/fliks/issues/234)) ([dd7fc49](https://github.com/fliks-app/fliks/commit/dd7fc49ade2374b8d3a0cfebec32a42398ae0cc4))
* **subtitles:** circuit breaker on top of provider rate-limiter ([#237](https://github.com/fliks-app/fliks/issues/237)) ([59220b6](https://github.com/fliks-app/fliks/commit/59220b6d4e09abca2a42e7b74cb13fce4e6faeca))
* **subtitles:** defer upgrades on files that still have missing langs ([#233](https://github.com/fliks-app/fliks/issues/233)) ([3ec3f60](https://github.com/fliks-app/fliks/commit/3ec3f60dc8958fbee199410657d930a4bc7dd041))
* **subtitles:** per-language hearing-impaired enforcement ([#236](https://github.com/fliks-app/fliks/issues/236)) ([6febd09](https://github.com/fliks-app/fliks/commit/6febd0989b3b57c66a77f05209a6bdabada0c03a))
* **subtitles:** persist OSDb hash on MediaFile + hash-match invariant ([#235](https://github.com/fliks-app/fliks/issues/235)) ([41b82fe](https://github.com/fliks-app/fliks/commit/41b82fe9e9c9dacae6e31bba1bc01bd1a5333fbf))
* **thumbnail:** use VAAPI/QSV to accelerate sprite extraction ([#252](https://github.com/fliks-app/fliks/issues/252)) ([c1bbf05](https://github.com/fliks-app/fliks/commit/c1bbf0585e678ce8acd37451acb5a3c80e6c5215))
* **transcoding:** prefer HW-encodable codecs over source-codec match ([#257](https://github.com/fliks-app/fliks/issues/257)) ([d0dbdec](https://github.com/fliks-app/fliks/commit/d0dbdec3de5b318c3cd9cd0a6eb0e47d4dcc4adc))


### Bug Fixes

* **activities:** never unlink a media from its download history ([#238](https://github.com/fliks-app/fliks/issues/238)) ([590f093](https://github.com/fliks-app/fliks/commit/590f093321ed3b796a4acc7179a7943b748eec0e))
* **auth:** use userRole relation when rotating refresh tokens ([#261](https://github.com/fliks-app/fliks/issues/261)) ([4d4ed31](https://github.com/fliks-app/fliks/commit/4d4ed319970fa7cd24fe467d59d8330c47eb5e29))
* **auto-grab:** hydrate series quality/language profiles in SearchMissing ([#227](https://github.com/fliks-app/fliks/issues/227)) ([e7aa1f3](https://github.com/fliks-app/fliks/commit/e7aa1f3762bcb26773a30db583a580b361fa1851))
* **auto-match:** run on empty grabbed + heal mediaId-NULL rows + match by originalTitle ([#242](https://github.com/fliks-app/fliks/issues/242)) ([1f6706f](https://github.com/fliks-app/fliks/commit/1f6706f51591cc215814bb463c346cff46cd69dd))
* **ffprobe:** infer stream language from tags.title when language is und ([#262](https://github.com/fliks-app/fliks/issues/262)) ([eac8c4b](https://github.com/fliks-app/fliks/commit/eac8c4b446b7c2732d4a683d04e9d3c47805632c))
* **ffprobe:** read stream language/title tags case-insensitively ([#264](https://github.com/fliks-app/fliks/issues/264)) ([2af8073](https://github.com/fliks-app/fliks/commit/2af807393b3c1a4a079ceaaa14d9aa165f3503c9))
* **grab:** persist indexer on download-history rows from manual grabs ([#228](https://github.com/fliks-app/fliks/issues/228)) ([df4d4a1](https://github.com/fliks-app/fliks/commit/df4d4a1b8cc66e6a4cda901bbe111c7c3d967b27))
* **hls:** give each audio rendition a unique NAME ([#263](https://github.com/fliks-app/fliks/issues/263)) ([db1650e](https://github.com/fliks-app/fliks/commit/db1650e5d232008e7e67f282e4f4a7e21d20949b))
* **media-detail:** gate delete buttons on media.delete permission ([#220](https://github.com/fliks-app/fliks/issues/220)) ([5081449](https://github.com/fliks-app/fliks/commit/5081449f4b52a20c8d6c1d585e3218e6316d28f4))
* **media-info-header:** label letterboxed 1080p sources correctly ([#251](https://github.com/fliks-app/fliks/issues/251)) ([dbaa296](https://github.com/fliks-app/fliks/commit/dbaa296a6d318c8dc3835e5ad08538afcf950834))
* **media:** surface 4K releases in manual search ([#250](https://github.com/fliks-app/fliks/issues/250)) ([b75fa30](https://github.com/fliks-app/fliks/commit/b75fa3028aa4ef1ff37f9c66376393a50478bbd7))
* **player:** keep mobile play button slot during loading ([#255](https://github.com/fliks-app/fliks/issues/255)) ([2b17506](https://github.com/fliks-app/fliks/commit/2b17506fe714d7085cd8bf2d3fd46ada4391907a))
* **popover-menu:** keep options above &lt;dialog open&gt; top-layer ([#231](https://github.com/fliks-app/fliks/issues/231)) ([a1ac599](https://github.com/fliks-app/fliks/commit/a1ac599bf53deb961095771907c43f9f0b084f32))
* **quality:** route remaining bucketing through the shared helper ([#260](https://github.com/fliks-app/fliks/issues/260)) ([de66ecb](https://github.com/fliks-app/fliks/commit/de66ecb502a391fd151d284428f2e5084c01f08d))
* **quality:** share resolution bucketing across backend and client ([#256](https://github.com/fliks-app/fliks/issues/256)) ([5965f64](https://github.com/fliks-app/fliks/commit/5965f6479bbc91348bfa2bdc1af07b2711da7cf5))
* **seekbar:** revert track height on touch release ([#249](https://github.com/fliks-app/fliks/issues/249)) ([75d53d2](https://github.com/fliks-app/fliks/commit/75d53d2903fe8ec2f16961609517fc5de9959abf))
* **seekbar:** shrink sprite preview on phones + crop letterbox from tiles ([#254](https://github.com/fliks-app/fliks/issues/254)) ([857b796](https://github.com/fliks-app/fliks/commit/857b796bb00e736f6148590245c49f3fd3ca5710))
* **streaming:** emit av01.* CODECS for AV1 HLS variants ([#253](https://github.com/fliks-app/fliks/issues/253)) ([46d98f2](https://github.com/fliks-app/fliks/commit/46d98f2d23bd0ea3e71dca7249b2fcc31edf59c8))


### Miscellaneous Chores

* release 1.7.1 ([#223](https://github.com/fliks-app/fliks/issues/223)) ([452a0b1](https://github.com/fliks-app/fliks/commit/452a0b1a1cb2a0e453e4eb70d256b4b47024e2fc))

## [1.7.0](https://github.com/fliks-app/fliks/compare/v1.6.1...v1.7.0) (2026-05-24)


### Features

* **admin:** setup checklist widget (home + general settings) ([#179](https://github.com/fliks-app/fliks/issues/179)) ([ef05655](https://github.com/fliks-app/fliks/commit/ef056559741ce4520ceca34f025e6319d5b358f3))
* **app-settings:** display page with home background toggle ([#181](https://github.com/fliks-app/fliks/issues/181)) ([5f34603](https://github.com/fliks-app/fliks/commit/5f34603794f836fbf040515798f3e584e263cecf))
* **home:** lift setup checklist out of the TV section wrapper ([#190](https://github.com/fliks-app/fliks/issues/190)) ([6f7ac92](https://github.com/fliks-app/fliks/commit/6f7ac920c8639caf36386961c12da02676b59d87))
* **home:** two-pass SWR refresh on app open ([#200](https://github.com/fliks-app/fliks/issues/200)) ([4922f56](https://github.com/fliks-app/fliks/commit/4922f56e1e38d20292a76c1d9eaaad323c222fe1))
* **imports:** disk import copies/moves into Fliks-managed libraries ([#184](https://github.com/fliks-app/fliks/issues/184)) ([cff3458](https://github.com/fliks-app/fliks/commit/cff34584c2c4408bb57326edaa6b6a5d5727d93b))
* **imports:** require an existing target library for Radarr/Sonarr ([#183](https://github.com/fliks-app/fliks/issues/183)) ([d2aa06e](https://github.com/fliks-app/fliks/commit/d2aa06e63f0e5764542352959800efd11e81b133))
* **media-detail:** global page background + condensed season actions ([#174](https://github.com/fliks-app/fliks/issues/174)) ([e541199](https://github.com/fliks-app/fliks/commit/e54119901a551c4dc2bdd83f7a0961b7de6f31c2))
* **media:** per-season posters + random fanart pool on detail/home ([#176](https://github.com/fliks-app/fliks/issues/176)) ([097b745](https://github.com/fliks-app/fliks/commit/097b745105eb23362b96543c76ab776d3ff18cf5))
* **nav:** keyboard nav polish — focus opt-out, input boundary escape, popover sizing ([#197](https://github.com/fliks-app/fliks/issues/197)) ([72f0cb3](https://github.com/fliks-app/fliks/commit/72f0cb3cdf641446938c699fe6b15d8cbbc62215))
* **nav:** keyboard spatial navigation on desktop / laptop too ([#196](https://github.com/fliks-app/fliks/issues/196)) ([020f191](https://github.com/fliks-app/fliks/commit/020f19105513d6050cae57261fcb2867a971db3b))
* **pagination, subtitles:** ellipsis pagination + treat disk subs as trusted ([#182](https://github.com/fliks-app/fliks/issues/182)) ([d14eb7b](https://github.com/fliks-app/fliks/commit/d14eb7b3390ad247dcf174fe556c796cf19867f6))
* **player:** episode still as backdrop + progressive load + CW thumbnails ([#195](https://github.com/fliks-app/fliks/issues/195)) ([73b5aff](https://github.com/fliks-app/fliks/commit/73b5affe48df9d68e7d47502e120b24e69f11ab1))
* **pwa:** auto-reload when the service worker has a new version ready ([#202](https://github.com/fliks-app/fliks/issues/202)) ([8cdde73](https://github.com/fliks-app/fliks/commit/8cdde7364b9201db0af00a4251af96258e2d3685))
* **requests:** lifecycle hooks + immediate auto-grab + post-import marker detection ([942cc1a](https://github.com/fliks-app/fliks/commit/942cc1ab2078a73d8a28a32886d9c54cded71c27))
* **requests:** unique-per-user, profile-aware auto-approval, lifecycle hooks ([15ad61c](https://github.com/fliks-app/fliks/commit/15ad61c979fd34e3f0088439a91e16685d92983b))
* **search:** refocus input + reopen keyboard on same-route nav click ([#177](https://github.com/fliks-app/fliks/issues/177)) ([ef10dac](https://github.com/fliks-app/fliks/commit/ef10daced7291ff7e2cfca70e3e692e24ec71a15))
* **tmdb-preview:** align ui with media-detail (back button, page-wide fanart, breakpoint) ([63c0c4e](https://github.com/fliks-app/fliks/commit/63c0c4e5b67c651be11d67eb761711cdc3b170f9))
* **ui:** TV polish — focus lock, transient admin drawer, denser cards ([#199](https://github.com/fliks-app/fliks/issues/199)) ([abe528d](https://github.com/fliks-app/fliks/commit/abe528d242940a23d31f67c893adca16bd02219e))


### Bug Fixes

* **activity, media-detail:** show indexer on queue rows + drop duplicate grab toast ([#189](https://github.com/fliks-app/fliks/issues/189)) ([970f900](https://github.com/fliks-app/fliks/commit/970f900cf076d365793d399d86f95f660b8d68db))
* **admin-streams:** pass episodeId when reading playback state ([#178](https://github.com/fliks-app/fliks/issues/178)) ([ab4e733](https://github.com/fliks-app/fliks/commit/ab4e73339085b686395b59d2ff41675f67326efa))
* **android:** enable edge-to-edge on Android ≤ 14 ([#192](https://github.com/fliks-app/fliks/issues/192)) ([c1b76be](https://github.com/fliks-app/fliks/commit/c1b76be6bb43b63895c768ec1317f8f301b1365e))
* **data-imports:** wizard option uses lib.id (typo from rename) ([#186](https://github.com/fliks-app/fliks/issues/186)) ([3eb2fab](https://github.com/fliks-app/fliks/commit/3eb2fab3229b61fbf9539be98bad3794a454edd0))
* **imports:** write addedBy via the relation instead of the @RelationId ([#201](https://github.com/fliks-app/fliks/issues/201)) ([abf62f7](https://github.com/fliks-app/fliks/commit/abf62f73e4beeb471ae4fd5c430455e580cb2fbe))
* **ios:** anchor subtitle to container bottom, not safe area ([#214](https://github.com/fliks-app/fliks/issues/214)) ([804ae89](https://github.com/fliks-app/fliks/commit/804ae89f7b53d3400b851680eea983eba0002e3b))
* **ios:** drop A/V desync race on resume + harden load() ([#210](https://github.com/fliks-app/fliks/issues/210)) ([ad0209a](https://github.com/fliks-app/fliks/commit/ad0209a70703c9fb175a8fac4c4b9e21832ab9a7))
* **ios:** suppress accidental focus / zoom / native-select pop-ups ([#216](https://github.com/fliks-app/fliks/issues/216)) ([fed5958](https://github.com/fliks-app/fliks/commit/fed5958b7f8d02205227b09415a22c716e9ea654))
* **ios:** wait for AVPlayer seek completion before resolving seek() ([#211](https://github.com/fliks-app/fliks/issues/211)) ([de25cef](https://github.com/fliks-app/fliks/commit/de25cef9c5c9df19e99b4a221c19028662e4362d))
* **macos-dmg:** patch info.plist with the release version before building ([f6fc4f6](https://github.com/fliks-app/fliks/commit/f6fc4f632c02ba1a3fbdc72b6f5a418bb419f143))
* **media-info-header:** round the title anchor's focus ring ([4d63083](https://github.com/fliks-app/fliks/commit/4d6308330a9e23a033a98f069a9c06e83e7f83c2))
* **navigation:** library tabs out of history, player back always exits ([#191](https://github.com/fliks-app/fliks/issues/191)) ([5ba2873](https://github.com/fliks-app/fliks/commit/5ba28738b150fcd4c8bb4fe9125b3eeb3f48cfa4))
* **player:** restore "back hides controls first" only on TV ([#194](https://github.com/fliks-app/fliks/issues/194)) ([d979212](https://github.com/fliks-app/fliks/commit/d9792124c2e5aaef34c33125830a0a2562b197c8))
* **player:** seekbar polish + suppress native long-press selection ([#213](https://github.com/fliks-app/fliks/issues/213)) ([fc3ce15](https://github.com/fliks-app/fliks/commit/fc3ce1515cebd58911e1b197f3da93f4757c88b9))
* **popover-menu:** clipping / top-layer / focus polish for in-modal usage ([7d720d5](https://github.com/fliks-app/fliks/commit/7d720d5bb0c6632d351d8a817452ebb8504d0cdc))
* **qbittorrent:** follow indexer redirects manually + handle magnet target ([#188](https://github.com/fliks-app/fliks/issues/188)) ([80bd14e](https://github.com/fliks-app/fliks/commit/80bd14e48c114a6abf81612c431819277ab7ed5d))
* **settings:** correct /medias/movies placeholder in library path input ([#187](https://github.com/fliks-app/fliks/issues/187)) ([cae41d1](https://github.com/fliks-app/fliks/commit/cae41d1c04e1bfd13307fb0e85416157c1fa6917))
* **streaming:** map audio by absolute stream index (PGS-heavy remux fix) ([#198](https://github.com/fliks-app/fliks/issues/198)) ([ba6c430](https://github.com/fliks-app/fliks/commit/ba6c4304577db2b0fb34dfe3d6162ea9e8ee4102))
* **tv:** fanart visible through veils on Chromium-85 builds ([#193](https://github.com/fliks-app/fliks/issues/193)) ([a90b1bd](https://github.com/fliks-app/fliks/commit/a90b1bd9796622a35b4e1afff6f4d28971844f59))
* **ui:** media-detail polish, spatial-nav rework, watched-toggle rollout ([e86da5c](https://github.com/fliks-app/fliks/commit/e86da5ce29e63959928dede2d403bd14f633d3a0))
* **ui:** recover the 15 commits that never reached pr [#203](https://github.com/fliks-app/fliks/issues/203) ([5688434](https://github.com/fliks-app/fliks/commit/56884346a8469168c06b9f94a6042817814dd8e2))

## [1.6.1](https://github.com/fliks-app/fliks/compare/v1.6.0...v1.6.1) (2026-05-21)


### Bug Fixes

* **streaming:** force-transcode MP3 audio when remuxing to fMP4 (v1.6.1) ([#171](https://github.com/fliks-app/fliks/issues/171)) ([2e4fb07](https://github.com/fliks-app/fliks/commit/2e4fb07a73054d32aeb5b8b0742c3ee88b87edb5))
* **streaming:** retryable transient errors for HLS live transcoding ([#173](https://github.com/fliks-app/fliks/issues/173)) ([ac41541](https://github.com/fliks-app/fliks/commit/ac41541cba5e5934dd4d0c91ac616321e5f37c03))

## [1.6.0](https://github.com/fliks-app/fliks/compare/v1.5.1...v1.6.0) (2026-05-20)


### Features

* **blocklist:** show note and indexer in blocklist view ([#116](https://github.com/fliks-app/fliks/issues/116)) ([d90cb62](https://github.com/fliks-app/fliks/commit/d90cb628012dc60eebae9c63870e5a251bbc5fc7))
* **cast:** forward receiver errors to the sender's toast layer ([#69](https://github.com/fliks-app/fliks/issues/69)) ([997db40](https://github.com/fliks-app/fliks/commit/997db40fe519f4ff79d0525be4d610c305636d5a))
* **cast:** probe receiver MSE caps; AC-3 5.1 surround path; HLS-TS for AAC stereo ([#94](https://github.com/fliks-app/fliks/issues/94)) ([c24ee3b](https://github.com/fliks-app/fliks/commit/c24ee3bf03c23316976ed29c3a2055c0ca05e86d))
* **collections:** TMDB collection grouping in library ([#118](https://github.com/fliks-app/fliks/issues/118)) ([a537320](https://github.com/fliks-app/fliks/commit/a5373209c8c975623fa0c9ef9f39de9670afea46))
* **docker:** build linux/arm64 image for Apple Silicon + ARM NAS ([#124](https://github.com/fliks-app/fliks/issues/124)) ([c3fc0df](https://github.com/fliks-app/fliks/commit/c3fc0df4966e5eab68c0f0c8b17c84a9b62d6f70))
* **home:** show missing-files cross on unavailable recommendations ([#152](https://github.com/fliks-app/fliks/issues/152)) ([b66c2e0](https://github.com/fliks-app/fliks/commit/b66c2e0104955950a4240f30795033e366dc84e0))
* **i18n:** localize audio/subtitle track labels everywhere ([#88](https://github.com/fliks-app/fliks/issues/88)) ([012310f](https://github.com/fliks-app/fliks/commit/012310f81e0cc109e918d9fb3b4d64fd4c9cecb3))
* **indexers:** per-indexer rate limit + 429/Retry-After + backoff ([#164](https://github.com/fliks-app/fliks/issues/164)) ([7f2549c](https://github.com/fliks-app/fliks/commit/7f2549cea2e3302c0e7e59405ed9cea89b941303))
* **library:** Genres tab, history-aware tab navigation, layout polish ([#104](https://github.com/fliks-app/fliks/issues/104)) ([e123894](https://github.com/fliks-app/fliks/commit/e12389493338119a1a876e55f6ae54eec6b0593b))
* **library:** redesign toolbar — view tabs, sort+order, filter dropdown ([#102](https://github.com/fliks-app/fliks/issues/102)) ([a6a460d](https://github.com/fliks-app/fliks/commit/a6a460d12e4a011f28640d3f69d8a7faa1d27b23))
* **library:** Suggestions tab — continue-watching + history-based recommendations ([#103](https://github.com/fliks-app/fliks/issues/103)) ([c9a6274](https://github.com/fliks-app/fliks/commit/c9a627413b162ac4fae00d1365eabc69f85a951b))
* **macos:** bake TMDB/TVDB API keys at build time ([#127](https://github.com/fliks-app/fliks/issues/127)) ([9933413](https://github.com/fliks-app/fliks/commit/9933413b19c8ed34f4be169823dd3676c1cfb493))
* **macos:** native app with VideoToolbox hwaccel + DMG build pipeline ([#125](https://github.com/fliks-app/fliks/issues/125)) ([41af462](https://github.com/fliks-app/fliks/commit/41af462e5cae4983592a99a516517d5ec2825e86))
* **media-detail:** make genres clickable, navigate to library with genre filter ([#114](https://github.com/fliks-app/fliks/issues/114)) ([c045a64](https://github.com/fliks-app/fliks/commit/c045a6435ea9d9313bf86e42a07f88abcc9853a8))
* **media-detail:** TMDB info panel + header refactor ([#101](https://github.com/fliks-app/fliks/issues/101)) ([cd908b4](https://github.com/fliks-app/fliks/commit/cd908b48ba56b4c4fb9059ba645f5cc5040d7a42))
* **media:** track adder on Media + surface missing files on cards ([#78](https://github.com/fliks-app/fliks/issues/78)) ([37c07e5](https://github.com/fliks-app/fliks/commit/37c07e53a611451bc540d9797af52a7319d79c5f))
* **releases:** indexer caps detection, mobile modal layout, cache fix ([#115](https://github.com/fliks-app/fliks/issues/115)) ([544ef26](https://github.com/fliks-app/fliks/commit/544ef26760e56fe98a926a9d7dc31455c4d79dbf))
* **releases:** polish search results + UI ([#166](https://github.com/fliks-app/fliks/issues/166)) ([ec7eb68](https://github.com/fliks-app/fliks/commit/ec7eb6821a4696eb169c84fb2351f8e1706ecaa9))
* **rss-sync:** handle series, prefer season packs over single episodes ([#99](https://github.com/fliks-app/fliks/issues/99)) ([2781c47](https://github.com/fliks-app/fliks/commit/2781c4758738766d95471c58bfc5f5602792e38a))
* **scheduler:** targeted SearchMissing restart on stalled torrent ([#117](https://github.com/fliks-app/fliks/issues/117)) ([014409d](https://github.com/fliks-app/fliks/commit/014409d2c868df77002ae9249eae47115e245cd5))
* **search:** unify missing + cutoff-unmet rules across manual, auto and library ([#81](https://github.com/fliks-app/fliks/issues/81)) ([27719fc](https://github.com/fliks-app/fliks/commit/27719fcc969162be5964742fbb933cd8eb4eb4c6))
* **streaming:** admin-selectable HDR→SDR tone-mapping + opencl probe ([#144](https://github.com/fliks-app/fliks/issues/144)) ([5f670a1](https://github.com/fliks-app/fliks/commit/5f670a1c9313e2eb269ef8bdaf1f2760ff9d99c5))
* **streaming:** codec refactor + decoder registry + vpp_qsv tonemap ([b0288ba](https://github.com/fliks-app/fliks/commit/b0288bad5815b98d2dca259c840326b28a775c5e))
* **streaming:** HDR pass-through via HEVC remux variant ([#133](https://github.com/fliks-app/fliks/issues/133)) ([6a82f60](https://github.com/fliks-app/fliks/commit/6a82f60d11c0aa1c4e1192a8d3ece42b5bbdaa9b))
* **transcode:** hardware HDR tonemap via scale_vt on macOS ([#130](https://github.com/fliks-app/fliks/issues/130)) ([967d561](https://github.com/fliks-app/fliks/commit/967d5618e1c511c956bd35dcd0ab0fcf8605bffb))
* **tv:** tvPlatform signal + Tizen/webOS build pipelines + downloads-off-on-TV ([#60](https://github.com/fliks-app/fliks/issues/60)) ([269950a](https://github.com/fliks-app/fliks/commit/269950adc74fda8c9feba7790442e5e21018bcc4))


### Bug Fixes

* 2 s audio echo at rotation seam + media-card badge z-index ([#105](https://github.com/fliks-app/fliks/issues/105)) ([bc2734b](https://github.com/fliks-app/fliks/commit/bc2734bb3585d5a78324b9da90eedaf552adca91))
* **admin:** pass mediaId (not mediaFileId) to getState in streams view ([#72](https://github.com/fliks-app/fliks/issues/72)) ([38938ad](https://github.com/fliks-app/fliks/commit/38938ada56fcbbe2bd5c5a7c8b3a34bbaf514dc7))
* **auth:** unblock login spinner stuck on IDB cache wipe after server switch ([#98](https://github.com/fliks-app/fliks/issues/98)) ([65802e4](https://github.com/fliks-app/fliks/commit/65802e41ef965f9a442bce041b3a6f29bdd1d24b))
* **cache:** wipe server-data caches on logout / switch user / switch server ([#89](https://github.com/fliks-app/fliks/issues/89)) ([3398cfa](https://github.com/fliks-app/fliks/commit/3398cfa124906818391a79bb78a71438fcd421be))
* **cast-receiver:** drop customNamespaces declaration, let addCustomMessageListener auto-register ([#95](https://github.com/fliks-app/fliks/issues/95)) ([9a9974c](https://github.com/fliks-app/fliks/commit/9a9974cc9a6bba9afceeccea7600729bd8345f74))
* **cast:** codec drift respawn + H.264 level fix + cast profile pi from player ([#149](https://github.com/fliks-app/fliks/issues/149)) ([48d2327](https://github.com/fliks-app/fliks/commit/48d232778fb6b42ca7fa1214f577c59bb4c69e71))
* **cast:** drop custom Shaka tuning, use CAF defaults ([#68](https://github.com/fliks-app/fliks/issues/68)) ([a2b6f99](https://github.com/fliks-app/fliks/commit/a2b6f990d16dddc0fb47c9923afd2212016b20df))
* **cast:** drop receiver custom message bus that broke Android sessions ([#71](https://github.com/fliks-app/fliks/issues/71)) ([c1c7de4](https://github.com/fliks-app/fliks/commit/c1c7de4a407d103757562260a555d92a3d85c258))
* **cast:** stop backend session when the cast session drops ([#75](https://github.com/fliks-app/fliks/issues/75)) ([bea6f5f](https://github.com/fliks-app/fliks/commit/bea6f5fa58db717a0220dc334061f20fb70cbf71))
* **collections:** explicit column types + min 2 items filter ([#119](https://github.com/fliks-app/fliks/issues/119)) ([e3c2e00](https://github.com/fliks-app/fliks/commit/e3c2e00dda0c30250f35f7f65d59ec67c16bc5aa))
* **grab:** season grab actually grabs a pack — and uses original title ([#167](https://github.com/fliks-app/fliks/issues/167)) ([4b5e518](https://github.com/fliks-app/fliks/commit/4b5e5183015b58bde55ab3db031c7a0b1b25c7c8))
* **hdr:** detect HDR by transfer function, not bit depth ([#122](https://github.com/fliks-app/fliks/issues/122)) ([494daa8](https://github.com/fliks-app/fliks/commit/494daa88d9dd4d566dc9ca5985ada83236966b85))
* **home:** show play button on Continue Watching cards ([#169](https://github.com/fliks-app/fliks/issues/169)) ([9bc8dcd](https://github.com/fliks-app/fliks/commit/9bc8dcda3b5d46beeb81c5600bebac5624087d47))
* **horizontal-scroller:** hide arrows when content fits without scroll ([#93](https://github.com/fliks-app/fliks/issues/93)) ([6eaff08](https://github.com/fliks-app/fliks/commit/6eaff08546ba564978344b2daf35468b557bd692))
* **indexers:** query Torznab with original title (Radarr/Sonarr-style) ([#163](https://github.com/fliks-app/fliks/issues/163)) ([10a5f7c](https://github.com/fliks-app/fliks/commit/10a5f7cd307bc6e017652d3bd3dd63ba96093dd3))
* **macos:** HDR tonemap on VideoToolbox — full Metal pipeline + build script overwrite fix ([#153](https://github.com/fliks-app/fliks/issues/153)) ([a70b7bc](https://github.com/fliks-app/fliks/commit/a70b7bcabecc32fd3eb558edb4293233ace5feb5))
* **macos:** PG extension libs, backend logs, initdb share dir ([#126](https://github.com/fliks-app/fliks/issues/126)) ([2ec54cf](https://github.com/fliks-app/fliks/commit/2ec54cf8b973deb90e94fff1f8a4f7f8cc87dfcd))
* **media-detail:** hide Grab + Search-releases when not actionable ([#85](https://github.com/fliks-app/fliks/issues/85)) ([b581d4e](https://github.com/fliks-app/fliks/commit/b581d4e4ed947f37f3bf35fdf4c75e5b49dcbbc3))
* **media-detail:** show Grab/Search releases on episode header ([#165](https://github.com/fliks-app/fliks/issues/165)) ([76c90be](https://github.com/fliks-app/fliks/commit/76c90be4369740b7f1c66a0da7ed09fe4ddf6d4b))
* **media:** use upper-bound ceilings on both axes for resolution detection ([#79](https://github.com/fliks-app/fliks/issues/79)) ([146924d](https://github.com/fliks-app/fliks/commit/146924d09f4743380fb6b15875fbf294527f6562))
* **mobile:** keep player controls while a panel is up; never minimise on back ([#91](https://github.com/fliks-app/fliks/issues/91)) ([03829ea](https://github.com/fliks-app/fliks/commit/03829ea6a785fb49a8f452efeeb36c04841f292e))
* **nav:** mirror browser back/forward on the in-app history stack ([#80](https://github.com/fliks-app/fliks/issues/80)) ([7d601b8](https://github.com/fliks-app/fliks/commit/7d601b870656cc2dc44a646c963f6b493835cde8))
* **nav:** suppress back-arrow flash on first dock click ([#86](https://github.com/fliks-app/fliks/issues/86)) ([065c215](https://github.com/fliks-app/fliks/commit/065c215bae731bb8666d7529f484a2a8ce82d4a2))
* **playback:** FK race + propagate episode watched toggle ([#121](https://github.com/fliks-app/fliks/issues/121)) ([fec5dc3](https://github.com/fliks-app/fliks/commit/fec5dc3f18d178cce775b85b5fefbf48597a66f9))
* **player:** Android cold-prepare stall + BT.709 SDR tagging + codec level ([#143](https://github.com/fliks-app/fliks/issues/143)) ([3dfc492](https://github.com/fliks-app/fliks/commit/3dfc49292feb14846258b4ab338a6680cdfd3bdb))
* **player:** audio label now matches media-detail; tighten header rows ([#90](https://github.com/fliks-app/fliks/issues/90)) ([db49ad7](https://github.com/fliks-app/fliks/commit/db49ad7cb48b5fbcdeeab72a958a175b9aaee885))
* **player:** fallback firstFrame on Android when onRenderedFirstFrame stalls ([#142](https://github.com/fliks-app/fliks/issues/142)) ([8021862](https://github.com/fliks-app/fliks/commit/802186214fac6d09bd3ab9b0607f57cb6285e94d))
* **player:** hide controls by default on native + tighter mobile bottom bar ([#108](https://github.com/fliks-app/fliks/issues/108)) ([140ae66](https://github.com/fliks-app/fliks/commit/140ae66530da4f92b6eebf9a04d6dccd1ef1daba))
* **player:** hide PiP button when permission is revoked on Android/iOS ([#110](https://github.com/fliks-app/fliks/issues/110)) ([901d562](https://github.com/fliks-app/fliks/commit/901d562489ed9ef4101f9d088c57067d7707ebb5))
* **player:** increase subtitle lift when controls are visible to 10% ([#113](https://github.com/fliks-app/fliks/issues/113)) ([f50287e](https://github.com/fliks-app/fliks/commit/f50287ea4295ea437ce24a85ac0b45ee997d64e8))
* **player:** iOS spinner, ABR freezes, HDR -12927 ([#132](https://github.com/fliks-app/fliks/issues/132)) ([93e5fb2](https://github.com/fliks-app/fliks/commit/93e5fb23f5835820aa4945d9bd51696a37bff602))
* **player:** keep mobile play/seek buttons above the bottom bar ([#73](https://github.com/fliks-app/fliks/issues/73)) ([bf7e459](https://github.com/fliks-app/fliks/commit/bf7e459c8dc73ce99ae32de689f5fe7966093550))
* **player:** no HDR brightness when tonemapping to SDR ([#120](https://github.com/fliks-app/fliks/issues/120)) ([3ec25c5](https://github.com/fliks-app/fliks/commit/3ec25c5358575ca1a5b3fb7465286c05b04ea1a2))
* **player:** pin master to picked rung + keep audio index on engine switch ([#157](https://github.com/fliks-app/fliks/issues/157)) ([9d8f7d1](https://github.com/fliks-app/fliks/commit/9d8f7d15524eef3814ae283cf47eb68df9ad2385))
* **player:** reapply native subtitle style on orientation change ([#112](https://github.com/fliks-app/fliks/issues/112)) ([0ed3da5](https://github.com/fliks-app/fliks/commit/0ed3da5b219ce026de72e57a1e90df82ddd21e15))
* **player:** Tizen AVPlay stability + cross-platform polish ([#162](https://github.com/fliks-app/fliks/issues/162)) ([ba387ff](https://github.com/fliks-app/fliks/commit/ba387ff9fe56ccafa81d8123b92b3d2564b563f6))
* **qbittorrent:** decode HTML entities in torrent names ([#168](https://github.com/fliks-app/fliks/issues/168)) ([e220c68](https://github.com/fliks-app/fliks/commit/e220c68841c99aed145f0d3911887958ecffd867))
* **search:** capture torrentHash + grabSource on auto-grab DownloadHistory ([#82](https://github.com/fliks-app/fliks/issues/82)) ([67d6126](https://github.com/fliks-app/fliks/commit/67d61262d39902de68e56da901df4b7b24640015))
* **search:** filter Torznab results by show title + use external IDs ([#92](https://github.com/fliks-app/fliks/issues/92)) ([49b50a3](https://github.com/fliks-app/fliks/commit/49b50a31aaf2c08b4ba5991d7bf27c44cb134b18))
* **streaming:** align A/V tfdt on resume with -output_ts_offset ([#67](https://github.com/fliks-app/fliks/issues/67)) ([8850655](https://github.com/fliks-app/fliks/commit/8850655aa4e55bcc12ac20719a30435a1e3739e0))
* **streaming:** audit follow-ups red + orange priority ([#136](https://github.com/fliks-app/fliks/issues/136)) ([b2b8011](https://github.com/fliks-app/fliks/commit/b2b8011ada819ef73e2be6e9fb8f87bfd4b0ded9))
* **streaming:** audit round 2 — dead code + AV1 NVENC HDR crop + scale unification ([#138](https://github.com/fliks-app/fliks/issues/138)) ([11f3680](https://github.com/fliks-app/fliks/commit/11f3680a23756a0f1c57cee73c86e86f0a5e9dbb))
* **streaming:** correct HEVC level in HDR master CODECS for cropped 4K ([#154](https://github.com/fliks-app/fliks/issues/154)) ([42cf02b](https://github.com/fliks-app/fliks/commit/42cf02bbfdc8e70de7b5fa53c7b0839787620e2a))
* **streaming:** emit FRAME-RATE on HDR variants (AVPlayer requires it) ([#155](https://github.com/fliks-app/fliks/issues/155)) ([d2af811](https://github.com/fliks-app/fliks/commit/d2af81173ef7441bf800fcedbdca2a8e10a039f3))
* **streaming:** honour tonemapAlgo when crop + tonemap are both active ([#145](https://github.com/fliks-app/fliks/issues/145)) ([f8d133c](https://github.com/fliks-app/fliks/commit/f8d133cb36de5bc3a162d68f4c4326489bcfb6bb))
* **streaming:** libsvtav1 needs maxrate &gt; b:v under random-access mode ([#150](https://github.com/fliks-app/fliks/issues/150)) ([3e2151b](https://github.com/fliks-app/fliks/commit/3e2151bd953a9bb60cb4ac5258b56712aa5dead5))
* **streaming:** preserve source aspect in QSV scale output ([#159](https://github.com/fliks-app/fliks/issues/159)) ([9409fe1](https://github.com/fliks-app/fliks/commit/9409fe1f95a59162e5515f0bc58c933d3501c4e5))
* **streaming:** probe tonemap_opencl with crop chain too ([#146](https://github.com/fliks-app/fliks/issues/146)) ([bbf931e](https://github.com/fliks-app/fliks/commit/bbf931e07ea9305812b5f07f82ea0689a7effd0e))
* **streaming:** remove 4-session transcoding limit ([#111](https://github.com/fliks-app/fliks/issues/111)) ([8d94aa7](https://github.com/fliks-app/fliks/commit/8d94aa7f905cf426a19a7e22ab7cf634a6e199e9))
* **streaming:** revert hls +temp_file — broke seek-resume init.mp4 ([#141](https://github.com/fliks-app/fliks/issues/141)) ([82f69f3](https://github.com/fliks-app/fliks/commit/82f69f3ff195af1fa35040c41c51c80e0199cfcf))
* **streaming:** rotate ffmpeg by content seconds, not segment count ([#76](https://github.com/fliks-app/fliks/issues/76)) ([d9b5012](https://github.com/fliks-app/fliks/commit/d9b501269aa7bb2aa63a42a85026ee6abea0952f))
* **streaming:** rotate QSV encoder periodically to dodge BRC drift ([#70](https://github.com/fliks-app/fliks/issues/70)) ([342b77a](https://github.com/fliks-app/fliks/commit/342b77afecac1497b906518324531b0ee3d63859))
* **streaming:** serve audio init from var_stream_map on resume ([#65](https://github.com/fliks-app/fliks/issues/65)) ([2837bbf](https://github.com/fliks-app/fliks/commit/2837bbf0ff31de88a0fb56e483fb44e3c1c4b98d))
* **transcode:** drop H.264 level 4.0 constraint on VideoToolbox ([#131](https://github.com/fliks-app/fliks/issues/131)) ([983900b](https://github.com/fliks-app/fliks/commit/983900ba5263319583d0a83253f75b9dcb73cf13))
* **transcode:** fix CPU tonemap chain — drop colorspace filter ([#129](https://github.com/fliks-app/fliks/issues/129)) ([aca6a98](https://github.com/fliks-app/fliks/commit/aca6a984fe2e788fcc2ad63521863a39398edac9))
* **transcode:** move -output_ts_offset after -i to kill 2 s repeat at rotation seam ([#100](https://github.com/fliks-app/fliks/issues/100)) ([849dfcf](https://github.com/fliks-app/fliks/commit/849dfcfa69faf36a46564b8ef57c6704e7d2632b))
* **transcode:** preserve source PTS on every spawn, drop hls_init_time ([#107](https://github.com/fliks-app/fliks/issues/107)) ([b17f409](https://github.com/fliks-app/fliks/commit/b17f409eb9d5ca40f3d29ee89be61b2a837393a8))
* **transcode:** replace zscale tonemap chain with format+colorspace ([#128](https://github.com/fliks-app/fliks/issues/128)) ([d6d3407](https://github.com/fliks-app/fliks/commit/d6d3407db7f3f67bc572982ee8c35a91225ae9cb))
* **transcode:** stable long-running QSV + sample-accurate seek-resume ([#106](https://github.com/fliks-app/fliks/issues/106)) ([051199b](https://github.com/fliks-app/fliks/commit/051199b9dd21d474bfffbd577bd62bc047a54876))
* **transcode:** use hybrid seek on encoder rotation to keep A/V in sync ([#87](https://github.com/fliks-app/fliks/issues/87)) ([e0ea914](https://github.com/fliks-app/fliks/commit/e0ea914570fecc88ec70dceb65bcbc0fc38d693a))


### Performance Improvements

* **client:** multi-platform fixes (web + iOS + Android + TV) ([#140](https://github.com/fliks-app/fliks/issues/140)) ([9e2269d](https://github.com/fliks-app/fliks/commit/9e2269dcd60816634363aca576a5d1622c130104))
* **streaming:** atomic segments via hls temp_file + drop redundant fallback poll ([#139](https://github.com/fliks-app/fliks/issues/139)) ([7f0036c](https://github.com/fliks-app/fliks/commit/7f0036c9f90a16d3197bbe077e561b311c6508ff))

## [1.5.1](https://github.com/fliks-app/fliks/compare/v1.5.0...v1.5.1) (2026-05-06)


### Features

* **cast:** wire audio track switch through native Cast plugin ([#56](https://github.com/fliks-app/fliks/issues/56)) ([846fdf6](https://github.com/fliks-app/fliks/commit/846fdf651c4b4eb5e85a2ade63a77b2307214f04))


### Bug Fixes

* **cast:** align HLS playlist with hls_init_time + tune Shaka receiver ([#57](https://github.com/fliks-app/fliks/issues/57)) ([ed7cbe5](https://github.com/fliks-app/fliks/commit/ed7cbe5e651c2743a9b2ad4f37471e810ae71ba2))


### Miscellaneous Chores

* release as 1.5.1 ([#59](https://github.com/fliks-app/fliks/issues/59)) ([5560aad](https://github.com/fliks-app/fliks/commit/5560aad34a8c565c4ceae8fe5d916d1b13a4561f))

## [1.5.0](https://github.com/fliks-app/fliks/compare/v1.4.0...v1.5.0) (2026-05-05)


### Features

* **cast:** audio rendition switch via custom message bus ([#41](https://github.com/fliks-app/fliks/issues/41)) ([d63ec02](https://github.com/fliks-app/fliks/commit/d63ec02816f66fbefab73d4798eafbfcf8edb2ba))
* **cast:** client-side audio switch + faster startup + cleaner labels ([#50](https://github.com/fliks-app/fliks/issues/50)) ([379e804](https://github.com/fliks-app/fliks/commit/379e8043e1eac53bd933b225f6d3d0d09e6533eb))
* **cast:** expose Shaka audio renditions as CAF tracks ([#46](https://github.com/fliks-app/fliks/issues/46)) ([59bc4cf](https://github.com/fliks-app/fliks/commit/59bc4cfcb8f00388cff47eb14b44a1ebfa8d0471))


### Bug Fixes

* **cast:** add Shaka error surfacing to the receiver ([#39](https://github.com/fliks-app/fliks/issues/39)) ([c6bf4ab](https://github.com/fliks-app/fliks/commit/c6bf4abeae3a1075cf9a68f49800496d1285a2ad))
* **cast:** broadcast media-info update so senders see audio tracks ([#47](https://github.com/fliks-app/fliks/issues/47)) ([3be7529](https://github.com/fliks-app/fliks/commit/3be7529100d02bba2e2c28a78c56a39ce59a16c6))
* **cast:** cap quality dropdown by user's Cast maxQuality setting ([#53](https://github.com/fliks-app/fliks/issues/53)) ([a7b3ebd](https://github.com/fliks-app/fliks/commit/a7b3ebd856dfa20fd9971bc931ab282706d16b54))
* **cast:** handle audio-switch msg as STRING namespace ([#43](https://github.com/fliks-app/fliks/issues/43)) ([3d650c3](https://github.com/fliks-app/fliks/commit/3d650c36f3a13ff48499ca6c8e3243b9404aaa23))
* **cast:** register audio msg listener after context.start ([#44](https://github.com/fliks-app/fliks/issues/44)) ([62d99a4](https://github.com/fliks-app/fliks/commit/62d99a456f832d8280f5e675c39a46a84a495b9c))
* **cast:** route every play button through PlayableMediaService ([#52](https://github.com/fliks-app/fliks/issues/52)) ([c2b50c1](https://github.com/fliks-app/fliks/commit/c2b50c1b0cf77dd0d1233f378c7a2404d2637c08))
* **cast:** serve fMP4 HLS to the Cast device profile ([#40](https://github.com/fliks-app/fliks/issues/40)) ([2040d17](https://github.com/fliks-app/fliks/commit/2040d17b795947a0b8a3e8ae28a91ccfd47bce54))
* **cast:** swap splash PNG for lossless WebP + preload ([#51](https://github.com/fliks-app/fliks/issues/51)) ([8c8806d](https://github.com/fliks-app/fliks/commit/8c8806da9d19a55a75de265d5176b837abf4fbf7))
* **cast:** use Shaka for HLS playback on the receiver ([#35](https://github.com/fliks-app/fliks/issues/35)) ([8905ff2](https://github.com/fliks-app/fliks/commit/8905ff2c45f73f61dcef395b7db9d7b603223d35))
* **playback:** use relation-form criteria in hideFromContinueWatching ([#38](https://github.com/fliks-app/fliks/issues/38)) ([448491f](https://github.com/fliks-app/fliks/commit/448491f65378739ba07f558ca4ba601c8fc07552))

## [1.4.0](https://github.com/fliks-app/fliks/compare/v1.3.1...v1.4.0) (2026-05-04)


### Features

* **providers:** bake TMDB & TVDB keys into image at build time ([#30](https://github.com/fliks-app/fliks/issues/30)) ([e0de203](https://github.com/fliks-app/fliks/commit/e0de2030a7a12387597fa5e07a3d3d83928332f1))


### Bug Fixes

* **i18n:** point empty-state CTA at libraries, not root folders ([#28](https://github.com/fliks-app/fliks/issues/28)) ([b0fd7ac](https://github.com/fliks-app/fliks/commit/b0fd7ac9a35c3d7f4bc6379074990548778aedd2))
* **rescan:** skip non-episode files in series folders, drop orphan rows ([#31](https://github.com/fliks-app/fliks/issues/31)) ([8401901](https://github.com/fliks-app/fliks/commit/8401901419f12f6df9a838dcf78c6464da3edeb9))
* **system:** read version from package.json, not npm env var ([#29](https://github.com/fliks-app/fliks/issues/29)) ([0e64cc8](https://github.com/fliks-app/fliks/commit/0e64cc8d9d051c8e5c3fa2e17e1bef58dcbd7bd0))

## [1.3.1](https://github.com/fliks-app/fliks/compare/v1.3.0...v1.3.1) (2026-05-03)


### Bug Fixes

* **libraries:** resolve library view outside the create/update tx ([#26](https://github.com/fliks-app/fliks/issues/26)) ([4e59ae1](https://github.com/fliks-app/fliks/commit/4e59ae158d6a6be671f300cd437c61eff5f30af9))

## [1.3.0](https://github.com/fliks-app/fliks/compare/v1.2.0...v1.3.0) (2026-05-03)


### Features

* **imports:** path-mapping wizard for Radarr/Sonarr ([#24](https://github.com/fliks-app/fliks/issues/24)) ([f125994](https://github.com/fliks-app/fliks/commit/f1259943ef9a73dd89c6ce9459b55ff532dacba2))


### Bug Fixes

* **subtitles:** always detect embedded subs on rescan and import ([#23](https://github.com/fliks-app/fliks/issues/23)) ([234dc6b](https://github.com/fliks-app/fliks/commit/234dc6b8ae19e46b701e7088969e4ab7a152d293))

## [1.2.0](https://github.com/fliks-app/fliks/compare/v1.1.1...v1.2.0) (2026-05-03)


### Features

* **auth:** auto-generate JWT secret on first boot ([#20](https://github.com/fliks-app/fliks/issues/20)) ([9b75fbc](https://github.com/fliks-app/fliks/commit/9b75fbcf82ac237aec8d36c2ec10cee32721cbcd))


### Bug Fixes

* **ci:** use 'draft' status for Play Store uploads while the app itself is in draft ([#15](https://github.com/fliks-app/fliks/issues/15)) ([f0243d2](https://github.com/fliks-app/fliks/commit/f0243d2e6208cc8823a99206231375da6eb826de))
* **client:** update angular.json buildTarget refs after project rename ([#21](https://github.com/fliks-app/fliks/issues/21)) ([cbc4b73](https://github.com/fliks-app/fliks/commit/cbc4b735c00e2a9f986419ffbc2a493f6e769653))

## [1.1.1](https://github.com/fliks-app/fliks/compare/v1.1.0...v1.1.1) (2026-05-03)


### Miscellaneous Chores

* pin next release as 1.1.1 ([#9](https://github.com/fliks-app/fliks/issues/9)) ([06439ce](https://github.com/fliks-app/fliks/commit/06439ce663a1c30866450b62c10d256d5582a1a6))

## [1.1.0](https://github.com/fliks-app/fliks/compare/v1.0.0...v1.1.0) (2026-05-03)


### Features

* **db:** set up TypeORM migrations with dev/prod gating ([#4](https://github.com/fliks-app/fliks/issues/4)) ([1bd6e1e](https://github.com/fliks-app/fliks/commit/1bd6e1e8cae30a94bd85b38afa5b20b581a9150c))
* **release:** automated versioning via release-please ([#5](https://github.com/fliks-app/fliks/issues/5)) ([a1538ef](https://github.com/fliks-app/fliks/commit/a1538ef020b7bf1b254a1005c8b6ad9966425c53))
