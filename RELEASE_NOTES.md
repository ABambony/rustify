# Rustify 0.2.0

Обновление с автоматическим апдейтером и новыми эффектами эквалайзера.

## Новое

- **Автообновление из GitHub Releases**: при запуске проверяется последний релиз; показывается iOS-style окно **Update Now / Not Now**. После нажатия Update Now файл скачивается с прогрессом (можно поставить на паузу или отменить), проверяется по SHA-256 из `SHA256SUMS.txt`, устанавливается и приложение перезапускается.
  - Windows: замена `Rustify.exe` с резервной копией.
  - Linux: обновление AppImage или бинарника; для системных пакетов — пользовательский бинарник в `~/.local/share/rustify/updates` и `.desktop`-ярлык.
  - macOS: распаковка нового `Rustify.app` и замена через helper-скрипт с перезапуском.
- **Эффекты эквалайзера**: Underwater (статичный muffled low-pass), Underwater Wave, Lo-Fi, Telephone, Echo, Chorus, Reverb.
- Ускорены старт треков и префетч (общие кэши SpClient, постоянный prefetch-воркер).

## Сборки

- Windows x64: `Rustify-0.2.0-windows-x86_64.exe`.
- macOS universal: `Rustify-0.2.0-macos-universal.dmg` / `.zip` (macOS 12+). Подпись ad-hoc: при первом запуске правый клик → Open, либо `xattr -dr com.apple.quarantine /Applications/Rustify.app`.
- Linux x86_64 (собрано на Ubuntu 24.04, **glibc ≥ 2.39**):
  - `rustify_0.2.0_amd64.deb` — `sudo apt install ./rustify_0.2.0_amd64.deb`
  - `rustify-0.2.0-1.x86_64.rpm` — `sudo dnf install ./rustify-0.2.0-1.x86_64.rpm`
  - `rustify-0.2.0-1-x86_64.pkg.tar.zst` — `sudo pacman -U ./rustify-0.2.0-1-x86_64.pkg.tar.zst`
  - `Rustify-0.2.0-x86_64.AppImage`
  - `rustify-0.2.0-linux-x86_64.tar.gz`
  - `Rustify-0.2.0-linux-x86_64` — raw binary для автообновления.
- `SHA256SUMS.txt` — контрольные суммы всех файлов.

## Ограничения

- Widevine/MP4-видеодорожки не поддерживаются;
- Canvas-видео пока только в Windows-сборке;
- аудиокниги на free-аккаунте могут требовать Premium;
- системные медиа-клавиши Windows SMTC на Linux/macOS не подключены.

Код: https://github.com/Davidonchik/rustify (MIT; PlayPlay clean-room ресурсы — CC BY-NC-SA 4.0).
