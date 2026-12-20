# Rustify для macOS

Сборка macOS-версии рассчитана на GitHub Actions (macOS runner) или Mac с
Xcode Command Line Tools — на Windows/Linux без Apple SDK собрать `.app` нельзя.

## Сборка через GitHub Actions

Workflow уже лежит в `.github/workflows/macos.yml`. Он собирает universal
бинарник (`arm64` + `x86_64`), подписывает `.app` ad-hoc, делает
`Rustify-0.1.0-macos-universal.dmg` и `.zip`, а также `SHA256SUMS.txt`.

1. Создай на GitHub пустой репозиторий (можно приватный).
2. Запушь туда содержимое папки `projects/rustify` (не всего `reverse`):

   ```sh
   cd projects/rustify
   git init
   git add .
   git commit -m "Rustify 0.1.0"
   git branch -M main
   git remote add origin git@github.com:<user>/<repo>.git
   git push -u origin main
   ```

3. В репозитории открой **Actions → Build macOS → Run workflow**.
4. После завершения скачай артефакт `Rustify-macos-universal` — внутри
   `.dmg`, `.zip` и `SHA256SUMS.txt`.

`.gitignore` исключает `target/`, `dist/mac/` и `dist/macos/`, так что
локальные сборочные файлы и Windows/Linux-пакеты в Git не попадут.

## Запуск на Mac

Распакуй `.dmg`, перетащи **Rustify** в `Applications` и запусти.
Приложение подписано **ad-hoc** (без платного Developer ID), поэтому при
первом запуске macOS может показать «не удалось проверить разработчика»:

- правый клик по `Rustify.app` → **Open** → **Open**; или
- `xattr -dr com.apple.quarantine /Applications/Rustify.app`.

Для распространения без предупреждений Gatekeeper нужен Developer ID +
notarization (`xcrun notarytool submit ...`).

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
