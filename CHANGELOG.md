# Changelog

## [0.1.9](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.8...v0.1.9) (2027-01-01)


### Bug Fixes

* **deps:** upgrade zbus for RUSTSEC-2026-0752 ([#133](https://github.com/bevancoleman/priority-audio-mixer/issues/133)) ([afbee35](https://github.com/bevancoleman/priority-audio-mixer/commit/afbee3522a941aed8541187399d699aad8dd3c82))
* volume sliders lag behind the drag ([#131](https://github.com/bevancoleman/priority-audio-mixer/issues/131)) ([ff4d643](https://github.com/bevancoleman/priority-audio-mixer/commit/ff4d643f08cadd8285996bfb4b39b61c35192e20))

## [0.1.8](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.7...v0.1.8) (2026-12-31)


### Features

* **gui:** set app volumes from the Mixer page ([#129](https://github.com/bevancoleman/priority-audio-mixer/issues/129)) ([2035c16](https://github.com/bevancoleman/priority-audio-mixer/commit/2035c16d38eeadedf8e9f89e4ce446fed45fb091))


### Bug Fixes

* **daemon:** find the icon of a game that is not from Steam or Flatpak ([2035c16](https://github.com/bevancoleman/priority-audio-mixer/commit/2035c16d38eeadedf8e9f89e4ce446fed45fb091))
* **gui:** the Leave alone padlock is closed only while the app is left alone ([2035c16](https://github.com/bevancoleman/priority-audio-mixer/commit/2035c16d38eeadedf8e9f89e4ce446fed45fb091))
* **gui:** the volume bars show an app's real volume, not the ducking share ([2035c16](https://github.com/bevancoleman/priority-audio-mixer/commit/2035c16d38eeadedf8e9f89e4ce446fed45fb091))

## [0.1.7](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.6...v0.1.7) (2026-12-31)


### Features

* **gui:** a sidebar for the pages ([#127](https://github.com/bevancoleman/priority-audio-mixer/issues/127)) ([0b692d4](https://github.com/bevancoleman/priority-audio-mixer/commit/0b692d459ed0a23294e04b80e0183a6e2d82c40b))


### Bug Fixes

* **gui:** the tray menu no longer shows itself over the window when the daemon starts or stops ([0b692d4](https://github.com/bevancoleman/priority-audio-mixer/commit/0b692d459ed0a23294e04b80e0183a6e2d82c40b))
* **hotkeys:** register an app id with the desktop portal, which refuses global shortcuts without one ([0b692d4](https://github.com/bevancoleman/priority-audio-mixer/commit/0b692d459ed0a23294e04b80e0183a6e2d82c40b))

## [0.1.6](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.5...v0.1.6) (2026-12-31)


### Features

* publish a signed pacman repository on GitHub releases ([#123](https://github.com/bevancoleman/priority-audio-mixer/issues/123)) ([71427f0](https://github.com/bevancoleman/priority-audio-mixer/commit/71427f0ea8a9a74c4077b042d93b3d73c0a88083))

## [0.1.5](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.4...v0.1.5) (2026-12-23)


### Features

* **gui:** a visible Leave alone button on game and media cards ([#115](https://github.com/bevancoleman/priority-audio-mixer/issues/115)) ([0b95b72](https://github.com/bevancoleman/priority-audio-mixer/commit/0b95b720fb1099b1edbc08fe4663c7e9b273d0b6))
* Plasma integration (on-screen message, launcher actions, KRunner) ([#118](https://github.com/bevancoleman/priority-audio-mixer/issues/118)) ([7498dd6](https://github.com/bevancoleman/priority-audio-mixer/commit/7498dd68dc96a543607167199a11bb6bbde4c701))

## [0.1.4](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.3...v0.1.4) (2026-12-22)


### Bug Fixes

* **config:** ship gentler Command and control duck levels (chat 75%, game 90%) ([#111](https://github.com/bevancoleman/priority-audio-mixer/issues/111)) ([0bdf887](https://github.com/bevancoleman/priority-audio-mixer/commit/0bdf887b6fe1663956463ce6faf1027ae19c8a2d))

## [0.1.3](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.2...v0.1.3) (2026-12-22)


### Features

* **gui:** choose the default microphone on the chat cards, and drop the separate row ([#105](https://github.com/bevancoleman/priority-audio-mixer/issues/105)) ([34fc10f](https://github.com/bevancoleman/priority-audio-mixer/commit/34fc10f89a8f6f3f16457c423dd91c393e8b3565))
* **gui:** give the window and the tray the app's own icon ([#107](https://github.com/bevancoleman/priority-audio-mixer/issues/107)) ([5213f27](https://github.com/bevancoleman/priority-audio-mixer/commit/5213f273531edfa0039601b6e13a700d7b61c9f3))
* **gui:** put your voice in one row and the hotkeys in the footer ([#109](https://github.com/bevancoleman/priority-audio-mixer/issues/109)) ([4378cc3](https://github.com/bevancoleman/priority-audio-mixer/commit/4378cc3e274a06d01417b4233b89f78389e41c1d))


### Bug Fixes

* **config:** ship the Mumble whisper key unbound ([#106](https://github.com/bevancoleman/priority-audio-mixer/issues/106)) ([4edccb3](https://github.com/bevancoleman/priority-audio-mixer/commit/4edccb37ad13d82448ef52b40f8fdb03ea328171))
* **gui:** make a voice chat card as tall as what is in it ([#102](https://github.com/bevancoleman/priority-audio-mixer/issues/102)) ([76fd14f](https://github.com/bevancoleman/priority-audio-mixer/commit/76fd14fb7a7bdf2e02321d58797f4f8ee4c65239))
* stop the S6 warning on a first press, and log ducking only for apps that are playing ([#108](https://github.com/bevancoleman/priority-audio-mixer/issues/108)) ([dab2a25](https://github.com/bevancoleman/priority-audio-mixer/commit/dab2a25289d2f1a46a509a8aeb0cc24c02031110))

## [0.1.2](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.1...v0.1.2) (2026-12-22)


### Features

* **gui:** start and stop the daemon from the window, through its systemd unit only ([#97](https://github.com/bevancoleman/priority-audio-mixer/issues/97)) ([62ad275](https://github.com/bevancoleman/priority-audio-mixer/commit/62ad275c5347f25116366de2876c1efbaf63d1be))


### Bug Fixes

* **packaging:** tell people how to enable the daemon after installing ([#99](https://github.com/bevancoleman/priority-audio-mixer/issues/99)) ([b4b5b60](https://github.com/bevancoleman/priority-audio-mixer/commit/b4b5b60ae63e15fc3382ca800fbcb03a14084ae4))

## [0.1.1](https://github.com/bevancoleman/priority-audio-mixer/compare/v0.1.0...v0.1.1) (2026-12-22)


### Features

* **checks:** warn when another app has the same key in Plasma (S17) ([#95](https://github.com/bevancoleman/priority-audio-mixer/issues/95)) ([50add0a](https://github.com/bevancoleman/priority-audio-mixer/commit/50add0a1a672fcff0efe81ac7d9932e723c43ae7))

## 0.1.0 (2026-12-22)


### Features

* a Ducking page, and a beep that says which chat has the microphone ([#61](https://github.com/bevancoleman/priority-audio-mixer/issues/61)) ([a32f1ea](https://github.com/bevancoleman/priority-audio-mixer/commit/a32f1ea7b714f38bdb958d3bcdd803ccc8b7c847))
* a Hotkeys page to see, add, change and remove hotkeys ([#66](https://github.com/bevancoleman/priority-audio-mixer/issues/66)) ([32834c0](https://github.com/bevancoleman/priority-audio-mixer/commit/32834c0bcf04409e890f53f8b81cbe8967cbf724))
* a profile can leave an app alone ([#73](https://github.com/bevancoleman/priority-audio-mixer/issues/73)) ([79b16e1](https://github.com/bevancoleman/priority-audio-mixer/commit/79b16e1148d73b1fdb6f4845256398c1da393824))
* a short guided setup on first run ([#70](https://github.com/bevancoleman/priority-audio-mixer/issues/70)) ([1dba1a8](https://github.com/bevancoleman/priority-audio-mixer/commit/1dba1a805e77cf8813c83598361ea92a6a491cb0))
* activity log (daemon, pamctl and GUI page) and drag and drop voice priority ([#40](https://github.com/bevancoleman/priority-audio-mixer/issues/40)) ([f8465bf](https://github.com/bevancoleman/priority-audio-mixer/commit/f8465bfe66a1c193f94c0df3338c9ed8cd864550))
* app icons, running state, unclaimed apps onto a role, and a profiles menu ([#43](https://github.com/bevancoleman/priority-audio-mixer/issues/43)) ([5f93b62](https://github.com/bevancoleman/priority-audio-mixer/commit/5f93b62808e3000d94788f8c737277e980dc9c21))
* beep controls, Start it button, and Ignore for programs ([#62](https://github.com/bevancoleman/priority-audio-mixer/issues/62)) ([22b34cd](https://github.com/bevancoleman/priority-audio-mixer/commit/22b34cd0688db8565186b79247e4a331f5df18b5))
* **checks:** add the setup checks as a pure crate ([#30](https://github.com/bevancoleman/priority-audio-mixer/issues/30)) ([e9698e2](https://github.com/bevancoleman/priority-audio-mixer/commit/e9698e2112023590a6ba207d92fe08514168566f))
* close the window to a tray icon, with a setting to quit instead ([#68](https://github.com/bevancoleman/priority-audio-mixer/issues/68)) ([0510213](https://github.com/bevancoleman/priority-audio-mixer/commit/0510213865098f86b970c98770f0bc38270b8db5))
* **config:** add config model, TOML parsing and S12 validation ([#6](https://github.com/bevancoleman/priority-audio-mixer/issues/6)) ([18b185a](https://github.com/bevancoleman/priority-audio-mixer/commit/18b185af3a4ca883c594298655708a8a2fb62361))
* **config:** make the speech detector thresholds settings, and log the start level ([#24](https://github.com/bevancoleman/priority-audio-mixer/issues/24)) ([403b54c](https://github.com/bevancoleman/priority-audio-mixer/commit/403b54c1fb70cb96cc7508ae303279d618819a88))
* edit an app, and do not suggest Steam tools as games ([#56](https://github.com/bevancoleman/priority-audio-mixer/issues/56)) ([22d5586](https://github.com/bevancoleman/priority-audio-mixer/commit/22d5586654335fe4c0c98dd1150634dce0360c38))
* **engine:** add base-volume tracker with WirePlumber restart handling ([#7](https://github.com/bevancoleman/priority-audio-mixer/issues/7)) ([223377a](https://github.com/bevancoleman/priority-audio-mixer/commit/223377a7a69a1c3ee4719a22ae834a16bd0fc17a))
* **engine:** add ducking rules 1-3 (ranking, triggers, target gain) ([#3](https://github.com/bevancoleman/priority-audio-mixer/issues/3)) ([3922afe](https://github.com/bevancoleman/priority-audio-mixer/commit/3922afe79cc75b55458f2beabe4bc2b27c322ab2))
* **engine:** add speech detector and gain fader ([#9](https://github.com/bevancoleman/priority-audio-mixer/issues/9)) ([4e2d23d](https://github.com/bevancoleman/priority-audio-mixer/commit/4e2d23d010978c3929c308703615763532310a5f))
* **graph:** add Graph trait, in-memory fake, and stream matcher ([#8](https://github.com/bevancoleman/priority-audio-mixer/issues/8)) ([98ed6e1](https://github.com/bevancoleman/priority-audio-mixer/commit/98ed6e119e33684020570f201c903ced32cfaaf6))
* **gui:** --screenshot, and keep the Start and Keep chips apart ([#53](https://github.com/bevancoleman/priority-audio-mixer/issues/53)) ([d12991a](https://github.com/bevancoleman/priority-audio-mixer/commit/d12991a6fdf54f3151683e6b0563ae4793ab64d7))
* **gui:** --size WxH, so a picture can show a whole long page ([#54](https://github.com/bevancoleman/priority-audio-mixer/issues/54)) ([16718df](https://github.com/bevancoleman/priority-audio-mixer/commit/16718df45af9d69a33627f8001a7ccd927fd091d))
* **gui:** a Kirigami window with the Now page ([#36](https://github.com/bevancoleman/priority-audio-mixer/issues/36)) ([b29da91](https://github.com/bevancoleman/priority-audio-mixer/commit/b29da91cce677efe1d9174b2c968a3e3266e420e))
* **gui:** a Speech detection page with a live chart, draggable lines and Tune it for me ([#52](https://github.com/bevancoleman/priority-audio-mixer/issues/52)) ([ec3613c](https://github.com/bevancoleman/priority-audio-mixer/commit/ec3613c2ba9b3d848ffad4a1eb893950f6dc8c69))
* **hotkeys:** add portal and evdev hotkey backends and wire them into pamd ([#20](https://github.com/bevancoleman/priority-audio-mixer/issues/20)) ([00079e1](https://github.com/bevancoleman/priority-audio-mixer/commit/00079e1c33d3ca03508080b191b0b9a7572922ab))
* nobody hears you when the talk target is missing, and pause really pauses ([#83](https://github.com/bevancoleman/priority-audio-mixer/issues/83)) ([5a14dc2](https://github.com/bevancoleman/priority-audio-mixer/commit/5a14dc22fb4bc34f937811ec2bd8f4de9c184c2f))
* only one window at a time ([#72](https://github.com/bevancoleman/priority-audio-mixer/issues/72)) ([4795c9e](https://github.com/bevancoleman/priority-audio-mixer/commit/4795c9efda4c68e40df3e1712da84e26fcb4e1b4))
* **packaging:** start pamd with the graphical session and do not loop on errors a restart cannot fix ([#32](https://github.com/bevancoleman/priority-audio-mixer/issues/32)) ([d409912](https://github.com/bevancoleman/priority-audio-mixer/commit/d40991246be943adeeb6ca85aad871847315e067))
* **pamctl:** pick the speech thresholds from a recording of typing and one of speech ([#34](https://github.com/bevancoleman/priority-audio-mixer/issues/34)) ([40fb588](https://github.com/bevancoleman/priority-audio-mixer/commit/40fb58831643494f8870a9f527bb7314e6603251))
* **pamctl:** say what pause now does, and show it in status ([#84](https://github.com/bevancoleman/priority-audio-mixer/issues/84)) ([5e4cd75](https://github.com/bevancoleman/priority-audio-mixer/commit/5e4cd75f0da88d9f46b67cb855d1bad15edf9738))
* **pamd:** add live chat levels over D-Bus and a pamctl levels meter ([#31](https://github.com/bevancoleman/priority-audio-mixer/issues/31)) ([30b3979](https://github.com/bevancoleman/priority-audio-mixer/commit/30b397983b0d6de0438826e497e9ea7478caeb8e))
* **pamd:** add the D-Bus control interface and a working pamctl ([#28](https://github.com/bevancoleman/priority-audio-mixer/issues/28)) ([d6f04c1](https://github.com/bevancoleman/priority-audio-mixer/commit/d6f04c15822fe6448f3bb0137a50acf22bed9171))
* **pamd:** add the daemon loop, with fixes found running it for real ([#18](https://github.com/bevancoleman/priority-audio-mixer/issues/18)) ([a1d5ed2](https://github.com/bevancoleman/priority-audio-mixer/commit/a1d5ed236f4df3fe7f3a4601b4a004036db8a4c8))
* **pamd:** add, clone, rename and delete profiles ([#39](https://github.com/bevancoleman/priority-audio-mixer/issues/39)) ([04fc827](https://github.com/bevancoleman/priority-audio-mixer/commit/04fc827a96281fb76fbd082d2c53e9499cd0d332))
* **pamd:** apply config edits while running ([#27](https://github.com/bevancoleman/priority-audio-mixer/issues/27)) ([0a0ba56](https://github.com/bevancoleman/priority-audio-mixer/commit/0a0ba56460b75645336cbb3ce7ba1c8c80571a64))
* **pamd:** change settings from pamctl and save them without touching comments ([#29](https://github.com/bevancoleman/priority-audio-mixer/issues/29)) ([6c0aaa5](https://github.com/bevancoleman/priority-audio-mixer/commit/6c0aaa5a2a9b7d2efb81a4de74840992f3f2adc9))
* **pamd:** log speech, talk target, mute and duck decisions; honour RUST_LOG ([#21](https://github.com/bevancoleman/priority-audio-mixer/issues/21)) ([f48a449](https://github.com/bevancoleman/priority-audio-mixer/commit/f48a449f979a0c69eaf531c30086b1be332f9581))
* **pamd:** run the setup checks and report them over D-Bus and pamctl check ([#33](https://github.com/bevancoleman/priority-audio-mixer/issues/33)) ([8dd4e5a](https://github.com/bevancoleman/priority-audio-mixer/commit/8dd4e5a62e29cefe9719d2d152c8ef0aaeae2db0))
* **pamd:** suggest that a program playing sound is a game ([#44](https://github.com/bevancoleman/priority-audio-mixer/issues/44)) ([f1721ce](https://github.com/bevancoleman/priority-audio-mixer/commit/f1721ce8aa2489e4853e54ea8d52a554f0007986))
* **pulse:** add libpulse backend for the Graph trait ([#13](https://github.com/bevancoleman/priority-audio-mixer/issues/13)) ([e1e510a](https://github.com/bevancoleman/priority-audio-mixer/commit/e1e510ae617840437c40aaaffffff807a4653c80))
* **pulse:** add per-stream peak levels for speech detection ([#17](https://github.com/bevancoleman/priority-audio-mixer/issues/17)) ([f83ba40](https://github.com/bevancoleman/priority-audio-mixer/commit/f83ba405ce8822420e7e3dc0765fd01d10b25c07))
* real app icons when closed, compact idle games and media, honest state words ([#47](https://github.com/bevancoleman/priority-audio-mixer/issues/47)) ([6757147](https://github.com/bevancoleman/priority-audio-mixer/commit/675714708e82d35f89822c4a5bb44d94182e6451))
* recognise games run under GameMode or gamescope ([#64](https://github.com/bevancoleman/priority-audio-mixer/issues/64)) ([93ee9cc](https://github.com/bevancoleman/priority-audio-mixer/commit/93ee9cc575a6c63e3b12b9aa8b274b42b96ac6ed))
* recognise sandboxed apps by their Flatpak id, and detect Flatpak games ([#45](https://github.com/bevancoleman/priority-audio-mixer/issues/45)) ([b1e0522](https://github.com/bevancoleman/priority-audio-mixer/commit/b1e0522480e69e4cf334a59990ae9b4b01b97d32))
* remove apps, keep a game's icon, and read a program's identity from its client ([#48](https://github.com/bevancoleman/priority-audio-mixer/issues/48)) ([e399b5e](https://github.com/bevancoleman/priority-audio-mixer/commit/e399b5ecfb65c2bc54dc8e4299c25969276cecae))
* **runtime:** drive ducking from graph events with read-back ([#10](https://github.com/bevancoleman/priority-audio-mixer/issues/10)) ([13ae1e5](https://github.com/bevancoleman/priority-audio-mixer/commit/13ae1e5fa2c2a69669e5d773853a09836d9d1641))
* S13 microphone check, other Steam libraries, and a GUI package ([#63](https://github.com/bevancoleman/priority-audio-mixer/issues/63)) ([d3877d6](https://github.com/bevancoleman/priority-audio-mixer/commit/d3877d63d99c50797855b4c13cd52e62024ba5cc))
* sections as drop targets, Steam icons, merged speech-dispatcher, microphone hotkeys ([#46](https://github.com/bevancoleman/priority-audio-mixer/issues/46)) ([0811d0c](https://github.com/bevancoleman/priority-audio-mixer/commit/0811d0c04cb0063c572544b41e4fc6e499ca1679))
* show where the microphone really goes, and warn when a chat's is muted ([#60](https://github.com/bevancoleman/priority-audio-mixer/issues/60)) ([7294913](https://github.com/bevancoleman/priority-audio-mixer/commit/729491392508cbd5d3b6519835cc79a47ff2dd3c))
* show your own microphone level on the Now screen ([#82](https://github.com/bevancoleman/priority-audio-mixer/issues/82)) ([6b82dc8](https://github.com/bevancoleman/priority-audio-mixer/commit/6b82dc8256431cef5bbb4324c9320cd4b1e9aa34))
* **state:** add crash-recovery state file for lowered volumes and mutes ([#12](https://github.com/bevancoleman/priority-audio-mixer/issues/12)) ([c760ce4](https://github.com/bevancoleman/priority-audio-mixer/commit/c760ce420f5f5c0465c2b25a4c217b02cb7ab9f5))
* **talk:** add talk target, hotkey stack and mute tracking ([#11](https://github.com/bevancoleman/priority-audio-mixer/issues/11)) ([d7639e4](https://github.com/bevancoleman/priority-audio-mixer/commit/d7639e427f9f70b4edf052917cb206c2c0864576))
* warn about a muted microphone only when you are heard speaking into it ([#65](https://github.com/bevancoleman/priority-audio-mixer/issues/65)) ([2a1ddd3](https://github.com/bevancoleman/priority-audio-mixer/commit/2a1ddd36d0d6d15f71f2d9fd7e82f81d887b5a15))


### Bug Fixes

* **ci:** release 0.1.0 first and refresh Cargo.lock on the release branch ([#5](https://github.com/bevancoleman/priority-audio-mixer/issues/5)) ([979b50e](https://github.com/bevancoleman/priority-audio-mixer/commit/979b50e1d3454a46f6e882423e1358df4a8f0c65))
* **config:** default the speech thresholds to levels that ignore keyboard noise ([#26](https://github.com/bevancoleman/priority-audio-mixer/issues/26)) ([7e13ffd](https://github.com/bevancoleman/priority-audio-mixer/commit/7e13ffd85e0f4e64a529928719fabe5df81124c7))
* **gui:** draw the drag grip, use a text menu button, add the volume percentage ([#41](https://github.com/bevancoleman/priority-audio-mixer/issues/41)) ([6dac920](https://github.com/bevancoleman/priority-audio-mixer/commit/6dac920d27db2b93545677e23be7c5c4894ae8a6))
* **gui:** idle Games and Media tiles are the same width ([#55](https://github.com/bevancoleman/priority-audio-mixer/issues/55)) ([3b5fcb6](https://github.com/bevancoleman/priority-audio-mixer/commit/3b5fcb62dcdccdbe0a0d8d08edc43ffbd9750d5c))
* **gui:** KDE Qt Quick style, wider profile list, idle-card grid, View colour set ([#49](https://github.com/bevancoleman/priority-audio-mixer/issues/49)) ([951b122](https://github.com/bevancoleman/priority-audio-mixer/commit/951b1228bbe68eb3742d0adf29b6ca09299c0be7))
* **gui:** say that speech detection hears incoming voices, not the microphone ([#81](https://github.com/bevancoleman/priority-audio-mixer/issues/81)) ([6fc4311](https://github.com/bevancoleman/priority-audio-mixer/commit/6fc4311b1177a3b83aa12320281d8b9493a61f0b))
* **gui:** start a QApplication so the tray icon does not abort the window ([#80](https://github.com/bevancoleman/priority-audio-mixer/issues/80)) ([d24a5e1](https://github.com/bevancoleman/priority-audio-mixer/commit/d24a5e1a81c0916d1baaa5f712bbd498a044bb66))
* name the profile properly on the Speech and Ducking pages ([#74](https://github.com/bevancoleman/priority-audio-mixer/issues/74)) ([d07709f](https://github.com/bevancoleman/priority-audio-mixer/commit/d07709f10277adbc0407c6d82a2322d818ce20c4))
