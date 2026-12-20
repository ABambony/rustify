# Rustify

Независимый нативный клиент Spotify на Rust с собственным движком воспроизведения и интерфейсом в стиле Liquid Glass на `rust-glass`.

Rustify не связан со Spotify AB. Воспроизведение, вход, каталог, кэш и обработка звука реализованы в проекте; приложение не требует установленного клиента Spotify.

## Возможности

- вход через OAuth device flow;
- Home с фильтрами, поиск, библиотека, плейлисты, альбомы, артисты, подкасты;
- очередь, shuffle, repeat, autoplay, плавные переходы треков;
- Ogg Vorbis / FLAC / локальные файлы, кэш аудио, стриминг длинных записей;
- эквалайзер Basic/Pro (6/12 полос), пресеты, Auto preamp, лимитер, спектр и эффекты: Underwater, Underwater Wave, Lo-Fi, Telephone, Echo, Chorus, Reverb;
- Lyrics, Canvas (Windows), Discord Rich Presence со встроенным приложением;
- автообновление из GitHub Releases в iOS-стиле: **Update Now / Not Now**, загрузка с прогрессом/паузой и SHA-256 проверкой;
- Windows: `Rustify.exe` с иконкой и версией; Linux: `.deb`, `.rpm`, `.pkg.tar.zst`, AppImage, `.tar.gz`.

## Платформы

| ОС | Сборка / запуск |
| --- | --- |
| Windows | `cargo build --release --offline --workspace`, запуск `target\release\Rustify.exe` |
| Linux | Сборка из исходников (`cargo build --release --workspace`), зависимости и запуск — в [LINUX.md](LINUX.md) |
| macOS | GitHub Actions workflow `.github/workflows/release.yml` собирает universal `.app`/`.dmg`/`.zip`; подробности в [MACOS.md](MACOS.md) |

## Сборка из исходников

Нужен Rust (edition 2021) и системные аудио/графические библиотеки:

- Linux: `libasound2-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`, `libvulkan-dev`, `pkg-config`;
- macOS: Xcode Command Line Tools (CI использует `macos-latest`);
- Windows: MSVC toolchain и Windows SDK.

```sh
cargo build --release --workspace
cargo test --offline --workspace
```

## Данные и приватность

Токены и настройки хранятся локально:

- Windows: `%LOCALAPPDATA%\rustify`
- Linux: `~/.local/share/rustify` (`$XDG_DATA_HOME/rustify`)
- macOS: `~/Library/Application Support/rustify`

Токены, ключи и `session.json` не коммитятся в репозиторий.

## Ограничения

- Widevine / MP4-видеодорожки (музыкальные видео, видео-подкасты) не поддерживаются;
- аудиокниги на free-аккаунте могут требовать Premium (PlayPlay license 403);
- Canvas-видео пока только в Windows-сборке;
- Connect/Jam и удалённое управление воспроизведением не реализованы;
- отправка истории прослушиваний на сервер отсутствует (чтение Recents есть).

## Лицензия и сторонние ресурсы

Код проекта распространяется под [MIT](LICENSE). В бинарник встроены clean-room PlayPlay-ресурсы из [SpotiRip-Lossless](https://github.com/mcbabel/SpotiRip-Lossless), распространяемые под CC BY-NC-SA 4.0; подробности — в `crates/rustify-core/src/playplay/data/NOTICE.md`.
