# Changelog

## 0.1.0 (2026-12-21)


### Features

* activity log (daemon, pamctl and GUI page) and drag and drop voice priority ([#40](https://github.com/bevancoleman/priority-audio-mixer/issues/40)) ([f8465bf](https://github.com/bevancoleman/priority-audio-mixer/commit/f8465bfe66a1c193f94c0df3338c9ed8cd864550))
* app icons, running state, unclaimed apps onto a role, and a profiles menu ([#43](https://github.com/bevancoleman/priority-audio-mixer/issues/43)) ([5f93b62](https://github.com/bevancoleman/priority-audio-mixer/commit/5f93b62808e3000d94788f8c737277e980dc9c21))
* **checks:** add the setup checks as a pure crate ([#30](https://github.com/bevancoleman/priority-audio-mixer/issues/30)) ([e9698e2](https://github.com/bevancoleman/priority-audio-mixer/commit/e9698e2112023590a6ba207d92fe08514168566f))
* **config:** add config model, TOML parsing and S12 validation ([#6](https://github.com/bevancoleman/priority-audio-mixer/issues/6)) ([18b185a](https://github.com/bevancoleman/priority-audio-mixer/commit/18b185af3a4ca883c594298655708a8a2fb62361))
* **config:** make the speech detector thresholds settings, and log the start level ([#24](https://github.com/bevancoleman/priority-audio-mixer/issues/24)) ([403b54c](https://github.com/bevancoleman/priority-audio-mixer/commit/403b54c1fb70cb96cc7508ae303279d618819a88))
* **engine:** add base-volume tracker with WirePlumber restart handling ([#7](https://github.com/bevancoleman/priority-audio-mixer/issues/7)) ([223377a](https://github.com/bevancoleman/priority-audio-mixer/commit/223377a7a69a1c3ee4719a22ae834a16bd0fc17a))
* **engine:** add ducking rules 1-3 (ranking, triggers, target gain) ([#3](https://github.com/bevancoleman/priority-audio-mixer/issues/3)) ([3922afe](https://github.com/bevancoleman/priority-audio-mixer/commit/3922afe79cc75b55458f2beabe4bc2b27c322ab2))
* **engine:** add speech detector and gain fader ([#9](https://github.com/bevancoleman/priority-audio-mixer/issues/9)) ([4e2d23d](https://github.com/bevancoleman/priority-audio-mixer/commit/4e2d23d010978c3929c308703615763532310a5f))
* **graph:** add Graph trait, in-memory fake, and stream matcher ([#8](https://github.com/bevancoleman/priority-audio-mixer/issues/8)) ([98ed6e1](https://github.com/bevancoleman/priority-audio-mixer/commit/98ed6e119e33684020570f201c903ced32cfaaf6))
* **gui:** a Kirigami window with the Now page ([#36](https://github.com/bevancoleman/priority-audio-mixer/issues/36)) ([b29da91](https://github.com/bevancoleman/priority-audio-mixer/commit/b29da91cce677efe1d9174b2c968a3e3266e420e))
* **hotkeys:** add portal and evdev hotkey backends and wire them into pamd ([#20](https://github.com/bevancoleman/priority-audio-mixer/issues/20)) ([00079e1](https://github.com/bevancoleman/priority-audio-mixer/commit/00079e1c33d3ca03508080b191b0b9a7572922ab))
* **packaging:** start pamd with the graphical session and do not loop on errors a restart cannot fix ([#32](https://github.com/bevancoleman/priority-audio-mixer/issues/32)) ([d409912](https://github.com/bevancoleman/priority-audio-mixer/commit/d40991246be943adeeb6ca85aad871847315e067))
* **pamctl:** pick the speech thresholds from a recording of typing and one of speech ([#34](https://github.com/bevancoleman/priority-audio-mixer/issues/34)) ([40fb588](https://github.com/bevancoleman/priority-audio-mixer/commit/40fb58831643494f8870a9f527bb7314e6603251))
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
* recognise sandboxed apps by their Flatpak id, and detect Flatpak games ([#45](https://github.com/bevancoleman/priority-audio-mixer/issues/45)) ([b1e0522](https://github.com/bevancoleman/priority-audio-mixer/commit/b1e0522480e69e4cf334a59990ae9b4b01b97d32))
* remove apps, keep a game's icon, and read a program's identity from its client ([#48](https://github.com/bevancoleman/priority-audio-mixer/issues/48)) ([e399b5e](https://github.com/bevancoleman/priority-audio-mixer/commit/e399b5ecfb65c2bc54dc8e4299c25969276cecae))
* **runtime:** drive ducking from graph events with read-back ([#10](https://github.com/bevancoleman/priority-audio-mixer/issues/10)) ([13ae1e5](https://github.com/bevancoleman/priority-audio-mixer/commit/13ae1e5fa2c2a69669e5d773853a09836d9d1641))
* sections as drop targets, Steam icons, merged speech-dispatcher, microphone hotkeys ([#46](https://github.com/bevancoleman/priority-audio-mixer/issues/46)) ([0811d0c](https://github.com/bevancoleman/priority-audio-mixer/commit/0811d0c04cb0063c572544b41e4fc6e499ca1679))
* **state:** add crash-recovery state file for lowered volumes and mutes ([#12](https://github.com/bevancoleman/priority-audio-mixer/issues/12)) ([c760ce4](https://github.com/bevancoleman/priority-audio-mixer/commit/c760ce420f5f5c0465c2b25a4c217b02cb7ab9f5))
* **talk:** add talk target, hotkey stack and mute tracking ([#11](https://github.com/bevancoleman/priority-audio-mixer/issues/11)) ([d7639e4](https://github.com/bevancoleman/priority-audio-mixer/commit/d7639e427f9f70b4edf052917cb206c2c0864576))


### Bug Fixes

* **ci:** release 0.1.0 first and refresh Cargo.lock on the release branch ([#5](https://github.com/bevancoleman/priority-audio-mixer/issues/5)) ([979b50e](https://github.com/bevancoleman/priority-audio-mixer/commit/979b50e1d3454a46f6e882423e1358df4a8f0c65))
* **config:** default the speech thresholds to levels that ignore keyboard noise ([#26](https://github.com/bevancoleman/priority-audio-mixer/issues/26)) ([7e13ffd](https://github.com/bevancoleman/priority-audio-mixer/commit/7e13ffd85e0f4e64a529928719fabe5df81124c7))
* **gui:** draw the drag grip, use a text menu button, add the volume percentage ([#41](https://github.com/bevancoleman/priority-audio-mixer/issues/41)) ([6dac920](https://github.com/bevancoleman/priority-audio-mixer/commit/6dac920d27db2b93545677e23be7c5c4894ae8a6))
