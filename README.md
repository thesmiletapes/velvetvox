# VELVETVOX

[![CI](https://github.com/thesmiletapes/velvetvox/actions/workflows/ci.yml/badge.svg)](https://github.com/thesmiletapes/velvetvox/actions/workflows/ci.yml)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D6?style=flat)
![Rust](https://img.shields.io/badge/rust-1.85%2B%20(2024)-B7410E?style=flat)
![DSP](https://img.shields.io/badge/audio-48%20kHz%20zero--lookahead-27AE60?style=flat)
![License](https://img.shields.io/badge/license-MIT-3DAEE9?style=flat)

Легкое нативное Windows-приложение на Rust для обработки голоса с околонулевой задержкой в реальном времени. Забирает моно-сигнал с микрофона через внешнюю звуковую карту или USB-вход, пропускает через 8-звенную `f32` DSP-цепочку на частоте `48 000 Гц` и подает дублированный моно (`L = R`) на виртуальный микрофон `VB-Cable` (`CABLE Input`).

![Интерфейс VelvetVox](docs/assets/screenshot.png)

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

1. Запустите `VelvetVox` и проверьте маршрут в верхней карточке: физический микрофон и канал (`Кан. 1` для XLR-микрофона или обычного USB-микрофона, `Кан. 2` для второго входа стереоинтерфейса) -> виртуальный выход (`CABLE Input`).
2. Откройте блок `Проверка звука`, выберите наушники и нажмите `Слышать себя` (прослушивание в реальном времени) или `Запись 10 с` + `Слушать` (цикличная проверка без микрофона).
3. Подстройте тембр на вкладке `Базовый` (`Тепло`, `Четкость речи`, `Шумоподавление`, `Плотность`, `Входной трим`) или переключитесь на `Точный DSP` для детального управления всеми звеньями.
4. Используйте кнопку `Сравнить` (временно отключает обработку "До / После") и `Заглушить` (мгновенно отключает подачу голоса в звонки без сброса настроек).
5. В Zoom, Google Meet, Discord или Telegram выберите микрофон `"CABLE Output (VB-Audio Virtual Cable)"`.
6. Закрытие окна (`X`) сворачивает приложение в системный трей без остановки звука.

## УПРАВЛЕНИЕ И ГОРЯЧИЕ КЛАВИШИ

- `Shift` + перетаскивание слайдера - плавная точная подстройка параметра с уменьшенным шагом.
- Двойной клик по слайдеру - сброс выбранного параметра к значению по умолчанию.
- `Ctrl + Z` - отмена последнего изменения DSP-настроек (работает в том числе при русской раскладке клавиатуры).
- `Ctrl + Shift + Z` (или `Ctrl + Y`) - повтор отмененного изменения.
- Наведение курсора на любой элемент или индикатор показывает подробную подсказку по его назначению.

## КОНФИГУРАЦИЯ И ПРОВЕРКИ

- Параметры и выбранные устройства автоматически сохраняются в `%APPDATA%\velvetvox\config.toml`.
- Автозапуск управляется переключателем в нижней строке окна через `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (выключен по умолчанию).

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npx --yes markdownlint-cli2 "**/*.md"
```
