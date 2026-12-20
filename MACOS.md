# Rustify для macOS

Сборка macOS-версии рассчитана на GitHub Actions (macOS runner) или Mac с
Xcode Command Line Tools — на Windows/Linux без Apple SDK собрать `.app` нельзя.

## Сборка через GitHub Actions

Единый workflow лежит в `.github/workflows/release.yml`. Он собирает Windows,
Linux и macOS, а затем автоматически создаёт/обновляет GitHub Release с
готовыми файлами и `SHA256SUMS.txt`.

1. Создай на GitHub репозиторий и запушь содержимое `projects/rustify` (не
   всего `reverse`):

   ```sh
   cd projects/rustify
   git init
   git add .
   git commit -m "Rustify 0.2.0"
   git branch -M main
   git remote add origin git@github.com:<user>/<repo>.git
   git push -u origin main
   ```

2. Запусти сборку:
   - вручную: **Actions → Release → Run workflow**; или
   - создай тег версии: `git tag v0.2.0 && git push origin v0.2.0`.

3. После завершения открой **Releases** — там появятся:
   - `Rustify-<версия>-macos-universal.dmg` и `.zip` (universal: Apple Silicon + Intel);
   - Windows `.exe`;
   - Linux `.deb`, `.rpm`, Arch `.pkg.tar.zst`, AppImage, `.tar.gz` и raw binary;
   - `SHA256SUMS.txt`.

## Запуск на Mac

Распакуй `.dmg`, перетащи **Rustify** в `Applications` и запусти.
Приложение подписано **ad-hoc** (без платного Developer ID), поэтому при
первом запуске macOS может показать «не удалось проверить разработчика»:

- правый клик по `Rustify.app` → **Open** → **Open**; или
- `xattr -dr com.apple.quarantine /Applications/Rustify.app`.

Для распространения без предупреждений Gatekeeper нужен Developer ID +
notarization (`xcrun notarytool submit ...`).

## Автообновление

Приложение проверяет GitHub Releases (`/repos/Davidonchik/rustify/releases/latest`)
и показывает iOS-style окно обновления с кнопками **Update Now** / **Not Now**.
После скачивания и проверки SHA-256 оно обновляет `.app` (zip → `ditto`)
через helper-скрипт, который ждёт закрытия старого процесса, заменяет
`Rustify.app` и открывает новую версию.

## Что уже учтено для macOS

- UI: `rust-glass` (wgpu Metal + winit) с нативными окнами и Cmd-шорткатами;
- звук: `cpal` CoreAudio;
- данные: `~/Library/Application Support/rustify`;
- выбор папок для локальных файлов: `osascript` (NSOpenPanel через AppleScript);
- открытие ссылок: `open` (Report, вход и ссылки в профиле);
- Discord Rich Presence: Unix-сокеты (`$TMPDIR/discord-ipc-*` и
  `~/Library/Application Support/discord*`);
- иконка `.app`: `assets/rustify.icns`, `Info.plist` собирается
  `scripts/package-macos.sh`.

## Ограничения (как и на Linux)

- Canvas-видео (MP4) на macOS пока не декодируется (заглушка вместо Windows
  Media Foundation);
- системные медиа-клавиши (Windows SMTC) не подключены;
- Widevine/MP4-видеодорожки не поддерживаются.
