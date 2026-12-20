# Компоненты и авторство

Проект MyRustDock создал [kotlovm9](https://github.com/kotlovm9) при участии ChatGPT и Codex. Знак и постер подготовлены в ChatGPT. Приложение независимо от Microsoft, Apple и проекта Rust.

В поставку входят MyRustDock.exe, созданная для проекта библиотека quay_tray.dll и загрузчик Microsoft Edge WebView2 для x64. Условия Microsoft распространяются на [WebView2](https://www.nuget.org/packages/Microsoft.Web.WebView2/). Сама среда выполнения устанавливается отдельно.

В [Cargo.lock](Cargo.lock) зафиксированы версии зависимостей. Прямые зависимости — [windows и windows-sys](https://github.com/microsoft/windows-rs), [webview2-com](https://github.com/wravery/webview2-rs), [image](https://github.com/image-rs/image), [serde_json](https://github.com/serde-rs/json) и [base64](https://github.com/marshallpierce/rust-base64). Доступные тексты лицензий поставляются в каталоге notices.

Приложения из шаблона профиля и их значки устанавливаются отдельно. Изображения для закреплённых программ загружаются из установленного приложения или из PNG, который выбрал пользователь. Названия сторонних программ принадлежат их владельцам.

## Мониторинг устройств в версии 1.0

В папке BatteryHub поставляется [BatteryHub Portable 1.1.4](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/releases/tag/v1.1.4) без изменений, включая [HeadsetControl 4.3.0](https://github.com/Sapd/HeadsetControl/releases/tag/4.3.0). Это отдельные программы. MyRustDock получает показания через стандартный вывод или файл состояния.

- В [LICENSE.txt](BatteryHub/LICENSE.txt) приведена GNU GPL v3. Сведения об авторах и других компонентах находятся в [THIRD_PARTY_NOTICES.txt](BatteryHub/THIRD_PARTY_NOTICES.txt).
- Исходные тексты включены в [BatteryHub-1.1.4-source.zip](sources/BatteryHub-1.1.4-source.zip) и [headsetcontrol-4.3.0.tar.gz](sources/headsetcontrol-4.3.0.tar.gz).
- SHA-256 исходного портативного архива BatteryHub равен 79bf48add45651fe11eaa38f097aeba5cfe369388b57779682641bfccd3e460c.
