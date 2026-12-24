# Rustify для iOS: сборка и запуск

Нативное приложение для iPhone и iPad (iOS 16+). Проект Xcode уже в исходниках; CocoaPods, XcodeGen, Apple ID, Spotify-токен или сертификаты для **симулятора** не нужны. Аудио не входит в комплект. Объём переноса и отличия от десктопа: [PORT.md](PORT.md), [происхождение кода](UPSTREAM.md).

## Запустить на симуляторе

1. На Mac установите полный Xcode с iOS SDK и хотя бы одним iPhone Simulator. Для нативного Liquid Glass используйте Xcode 26+ и симулятор iOS 26+. Установите Rust через rustup и Python 3.9+. Запустите Xcode один раз, чтобы завершить установку компонентов. Если установлено несколько версий, выберите нужную в Xcode → Settings → Locations → Command Line Tools.
2. Из каталога, содержащего папку `ios/`, подготовьте общий код:
   ```bash
   rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
   bash ios/rust-core/build-xcframework.sh
   open ios/RustifyIOS.xcodeproj
   ```
   Первая команда получает стандартные библиотеки Rust. Дальнейшая сборка ядра офлайн: три локальных статических среза, исходный C-заголовок и module map. После изменения Rust-кода повторите вторую команду. Ошибка `No such module 'RustifyCore'` обычно означает, что XCFramework ещё не собран.
3. Выберите схему **RustifyIOS**, устройство **iPhone Simulator** и нажмите **Run**. Кнопка **Import audio** открывает системные «Файлы». Выберите свои аудиофайлы; безопаснее начать с локального MP3, M4A или WAV.

## Свой iPhone

Подключите и разблокируйте телефон. В Xcode добавьте свой Apple Account, откройте **RustifyIOS → Signing & Capabilities**, выберите свою команду и при необходимости **свой уникальный Bundle Identifier**. Выберите iPhone и нажмите Run. На устройстве может потребоваться режим разработчика. Подпись выполняется локально: в репозитории нет ключей, сертификатов или профилей. Для нового устройства нужен Xcode, который его поддерживает. [Запуск на устройстве](https://developer.apple.com/documentation/xcode/running-your-app-in-simulator-or-on-a-device).

## Автоматические проверки и IPA

```bash
bash ios/rust-core/test.sh           # Rust и настоящий C-линк на хосте
bash ios/rust-core/build-xcframework.sh
bash ios/scripts/test-simulator.sh    # Xcode: hosted XCTest и XCUITest на iPhone Simulator
bash ios/scripts/package-device.sh   # arm64 iPhoneOS; не подписывает, ничего не публикует
```

- Результат: `ios/build/Rustify-iOS-unsigned.ipa` и `.sha256`. Это **неподписанный** пакет для iPhone, не бинарник симулятора и не установщик в один тап. Подпишите своим сертификатом/профилем либо запустите из Xcode по шагам выше. ZIP со всем исходным кодом переименовывать в IPA нельзя.
- GitHub Actions (`Rustify iOS`) проверяет наличие iPhone SDK 26+, запускает тесты на стандартном macOS-раннере, затем отдельно собирает Release для `generic/platform=iOS`. IPA и контрольная сумма появляются в Artifacts **только после успешных тестов**. Проверяются arm64, платформа IOS у Mach-O, структура ZIP и системная информация приложения. Срок хранения IPA в Actions: 14 дней. Результаты XCTest и логи доступны отдельно 7 дней, в том числе при ошибке теста.
- Вручную можно указать существующий симулятор: `SIMULATOR_UDID=<UUID> bash ios/scripts/test-simulator.sh`. Скрипт не стирает симуляторы. Проверки не подключают Spotify, не используют реальные аккаунты и не загружают музыку.
- После **добавления/удаления** Swift-файлов или локализаций выполните `python3 ios/scripts/generate-project.py` и сохраните обновлённый проект. Проверка `--check` ничего не меняет. Проект открывается обычным Xcode, отдельная IDE-надстройка не нужна.

CI не подтверждает физические Bluetooth-наушники, поведение блокировки конкретного телефона или успешную установку с вашей подписью. Это отдельная ручная проверка.
