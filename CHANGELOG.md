# CHANGELOG

Все значимые изменения проекта фиксируются по правилам `SemVer`.

## [0.1.0] - 2026-12-15

### ДОБАВЛЕНО

- Каркас Cargo workspace (`velvetvox-core` + `velvetvox-gui`), конфиги линтеров и GitHub Actions CI.
- 8-звенная `f32` mono DSP-цепочка без lookahead и аллокаций на RT-потоке (Input Trim & DC-Block, HPF 24 dB/oct, Soft Gate, 4-band Parametric EQ под `Maono AU-A03`, De-Esser, Voice Compressor, Analog Color, Safety Limiter `-1.0 dBFS`).
- `WASAPI Low-Latency` (`IAudioClient3`) аудио-движок с SPSC кольцевым буфером, компенсацией дрейфа часов и авто-переподключением.
- Встроенный `Sound Check`: живой `Sidetone` и 10-секундный `Loop Check` с проверкой `A/B Bypass`.
- Нативный интерфейс `eframe`/`egui` в стиле KDE Breeze Dark (`Noto Sans` + `Hack`), тихая точка статуса, системный трей, `%APPDATA%\velvetvox\config.toml` и тумблер автозапуска `HKCU Run`.
