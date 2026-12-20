# Rustify для Linux

## Сборка из исходников

Нужны Rust (edition 2021), `pkg-config` и dev-пакеты:

```sh
sudo apt install build-essential pkg-config libasound2-dev libssl-dev \
  libxkbcommon-dev libwayland-dev libx11-dev libvulkan-dev libzstd-dev zlib1g-dev
cargo build --release --workspace
./target/release/Rustify
```

Для установки в `~/.local` можно использовать `dist/linux/install.sh` (если
пакет/архив собран через `scripts/package-linux` или вручную).

## Зависимости для запуска (Ubuntu/Debian)

```sh
sudo apt install libasound2t64 libssl3t64 libxkbcommon0 libwayland-client0 \
  libx11-6 libvulkan1 libzstd1 zlib1g zenity xdg-utils
```

## Данные

Настройки, сессия и кэш: `~/.local/share/rustify` (`$XDG_DATA_HOME/rustify`).
Вход выполняется через OAuth device-flow в приложении; Windows-сессия Spotify
и `dbrts` на Linux не используются.

## Что работает

- каталог, поиск, библиотека, плейлисты, лайки, очередь, автоплей, лирика;
- воспроизведение Ogg/FLAC/локальных файлов через ALSA (`cpal`);
- эквалайзер Basic/Pro и эффекты Underwater, Underwater Wave, Lo-Fi, Telephone, Echo, Chorus, Reverb;
- стеклянный UI (Vulkan через wgpu, Wayland/X11 через winit);
- открытие ссылок через `xdg-open`, выбор папок через `zenity`/`kdialog`;
- Discord Rich Presence через Unix-сокеты (`$XDG_RUNTIME_DIR`/`$TMPDIR`/`/tmp`).

## Ограничения

- Canvas-видео (MP4) пока не декодируется (заглушка вместо Windows Media Foundation);
- системные медиа-клавиши Windows (SMTC) не подключены;
- Widevine/MP4-видеодорожки не поддерживаются;
- сборка требует glibc того дистрибутива, на котором собрана.
