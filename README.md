# VELVETVOX

Легкое нативное Windows-приложение на Rust для обработки голоса с околонулевой задержкой в реальном времени. Забирает моно-сигнал с `Maono AU-A03` (XLR, канал 1 на `Scarlett Solo USB`), пропускает через 8-звенную `f32` DSP-цепочку на частоте `48 000 Гц` и подает дублированный моно (`L = R`) на виртуальный микрофон `VB-Cable` (`CABLE Input`).

## ТРЕБОВАНИЯ И ПОДГОТОВКА

- Windows 10 / 11 (x64)
- [VB-Cable Virtual Audio Device](https://vb-audio.com/Cable/) (после установки требуется перезагрузка Windows, чтобы появились `CABLE Input` и `CABLE Output`)
- Rust toolchain (`1.85+`, edition `2024`)

## СБОРКА И ЗАПУСК

```powershell
cargo build --release -p velvetvox-gui
```

Исполняемый файл: `target\release\velvetvox.exe`.

Для фонового запуска свернутым в системный трей:

```powershell
.\target\release\velvetvox.exe --minimized
```

## НАСТРОЙКА ДЛЯ СОЗВОНОВ

1. Запустите `VelvetVox` и убедитесь, что в маршруте выбраны `Analogue 1 + 2 (Focusrite USB Audio)` (`Ch 1`) -> `CABLE Input`.
2. Используйте `Sound Check` (`Sidetone` или `Запись 10 с` + `Слушать Loop`), чтобы настроить голос под себя и проверить разницу через `A/B Bypass`.
3. В Zoom, Google Meet, Discord или Telegram выберите микрофон `"CABLE Output (VB-Audio Virtual Cable)"`.
4. Закрытие окна (`X`) сворачивает приложение в системный трей без остановки звука.

## КОНФИГУРАЦИЯ И ПРОВЕРКИ

- Параметры и выбранные устройства автоматически сохраняются в `%APPDATA%\velvetvox\config.toml`.
- Автозапуск управляется переключателем в интерфейсе через `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (выключен по умолчанию).

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npx --yes markdownlint-cli2 "**/*.md"
```
