# Отчёт об аудите плана разработки и архитектуры Hey UI

**Дата проверки:** 2026-12-06  
**Базовый срез:** ветка `main` (`66faf1b`, рабочая версия workspace `0.3.0` + нереализованный в теге задел `0.3.1–0.3.3`)  
**Проверенные артефакты:** [ROADMAP.md](ROADMAP.md), [DEVELOPMENT_PLAN.md](DEVELOPMENT_PLAN.md), [API_POLICY.md](API_POLICY.md), `CHANGELOG.md`, `Cargo.toml` (15 библиотечных крейтов), каталог дизайна `design/CATALOG.md`, макеты `design/mockups/README.md`, спецификация графиков `design/charts/README.md` и граф памяти проекта VOS (`vos status hey`).

---

## 1. Резюме проверки

Кодовая база **Hey UI** существенно опередила первоначальный план монолита: закрыты фазы 0–9 и основная часть фазы 10, досрочно реализованы ключевые инновационные треки (фаза 11 — оптические SDF-материалы, OKLCH и HDR; ядро фазы 12 — пружины `hey-motion`, скроллер, базовый layout-морфинг и SDF/вариативные шрифты; фаза 14 — `hey-agent`, MCP-сервер, `GenerativeCard` и самовосстанавливающийся реплей), а в ветке `main` уже готовы прикладные виджеты `0.3.1`, виртуализация и CPU tile damage `0.3.2` и клавиатурный аудит `0.3.3`.

Вместе с тем аудит выявил **четыре системных пробела**:
1. **Рассинхрон между документами планирования** (`ROADMAP.md`, `DEVELOPMENT_PLAN.md`, `API_POLICY.md`), преждевременная позиция заморозки API (`0.3.5` до тач-трека `0.4.x`) и «дыра» в версиях `0.5.0–0.8.0`.
2. **Неохваченные планом готовые дизайн-спецификации в `design/`** (графики `charts.json`, векторные иконки `HVIF`, кастомные курсоры, звуки интерфейса, скошенный заголовок окна и оверлей стыковки окон).
3. **Инженерные блокеры для крупных десктоп-приложений до `1.0`** (отсутствие `FlexWrap`/`Grid` в `hey-layout/src/style.rs`, групповой прозрачности `PushLayer` и 2D-трансформаций в `hey-draw/src/cmd.rs`, LRU-вытеснения в атласах и `ImageStore`, внутреннего Drag-and-Drop, `RichText`, защиты секретов `TextInput::sensitive()` и композиции подмоделей `View::map` / `Command::map`).
4. **Зоны повышенного документационного риска по метрикам VOS** в центральных хабах зависимостей (`crates/hey-core/src/lib.rs`, `crates/hey-layout/src/style.rs`, `crates/hey-draw/src/lib.rs`, `crates/hey-shell/src/lib.rs`, `crates/hey-test/src/lib.rs`).

---

## 2. Инвентаризация 15 крейтов и уровней стабильности

| Крейт | Слой архитектуры | Фактическое состояние в `main` | Уровень в `API_POLICY.md` |
|---|---|---|---|
| `hey-core` | Фундамент (`crates/hey-core/src/lib.rs`) | Арена с поколениями, геометрия, Oklab/OKLCH/APCA/HDR-цвет, `UiEvent`, `Callback` | **Public** |
| `hey-layout` | Геометрия (`crates/hey-layout/src/style.rs`) | Двухпроходный Flex (`Row`/`Column`), `Stack`, RTL-зеркалирование, скролл-оффсеты, hit-test | **Public** |
| `hey-style` | Дизайн-система (`crates/hey-style/src/lib.rs`) | Темы из `themes.json`, hot-reload, эффекты `Highlight`, OKLCH-генерация, экспорт CSS/Figma | **Public** |
| `hey-motion` | Физика движения (`crates/hey-motion/src/lib.rs`) | Аналитические пружины `Spring`, `Motion<T>`, `Decay`, `rubber_band`, `Scroller` | **Public** *(добавлен при ревизии)* |
| `hey-i18n` | Локализация (`crates/hey-i18n/src/lib.rs`) | Fluent, псевдолокализация, парсинг/формат чисел, локализованный календарь | **Public** |
| `hey-widgets` | Виджеты (`crates/hey-widgets/src/lib.rs`) | Полный базовый и десктоп-набор (`Table`, `TreeView`, `MenuBar`, `CommandPalette`, `Dock`, `Splitter`, `DatePicker`, `NumberInput`, `Canvas`, `Roving`) | **Public** |
| `hey-shell` | Платформа и MVU (`crates/hey-shell/src/lib.rs`) | `winit` + асинхронный старт GPU поверх CPU, мульти-окна, `Command`, `MsgSender`, Time-Travel, AccessKit, XDG/Win32-запросы ОС | **Public** |
| `hey-test` | Верификация (`crates/hey-test/src/lib.rs`) | `Harness`, `TestApp`, `Recording`/Replay, `audit` (контраст, таргеты, порядок фокуса, `KeyboardUnreachable`), матрицы масштаба и RTL | **Public** |
| `hey-draw` | Команды отрисовки (`crates/hey-draw/src/cmd.rs`) | `DisplayList`, `DrawCmd` (`Rect` с `chamfer`, `Line`, `Text`, `Image`, `Material`, `Clip`), `UiRenderer` | **Backend** |
| `hey-text` | Типографика (`crates/hey-text/src/lib.rs`) | `harfrust`-шейпинг, UAX#9 bidi, цветные эмодзи (`COLR` v0/v1, `CBDT`, `sbix`), SDF и вариативные оси, ленивые системные шрифты, `TextEditState` | **Backend** |
| `hey-icons` | Иконки (`crates/hey-icons/src/lib.rs`) | Растеризация SVG через `resvg`, `IconCache` с поддержкой tint и смены DPI | **Backend** |
| `hey-materials` | Оптика (`crates/hey-materials/src/lib.rs`) | Пресеты Liquid Glass / Chamfered Crystal / Brushed Metal / Neon Edge, адаптация под a11y/eco, `GlassPanel` | **Backend** *(добавлен при ревизии)* |
| `hey-render-cpu` | Эталонный рендер (`crates/hey-render-cpu/src/lib.rs`) | Детерминированный растеризатор, `MaterialQuality::{Fast, Exact}`, тайловый damage tracking 64 px | **Backend** |
| `hey-render-gpu` | GPU-рендер (`crates/hey-render-gpu/src/lib.rs`) | `wgpu` instanced SDF, bitmap/SDF/RGBA-атласы, WGSL-оптика, `Rgba16Float` HDR, detached-инициализация | **Backend** |
| `hey-agent` | AI / MCP (`crates/hey-agent/src/lib.rs`) | `SemanticTree`, селекторы, MCP-сервер (stdio/TCP), `UiPatch` / `GenerativeCard`, `SelfHealingRunner` | **Experimental** *(добавлен при ревизии)* |

---

## 3. Устранённые расхождения в документации

В ходе аудита выявлены и синхронизированы следующие несоответствия:

1. **Позиция API Freeze (`0.3.5` → `0.8.0`):**
   - *Проблема:* в [ROADMAP.md](ROADMAP.md) заморозка публичного API (`0.3.5`) стояла *до* планшетного трека `0.4.0–0.4.5`, при этом ниже после `0.4.5` оставалась черновая приписка `and 0.3.5 after that release` и неструктурированный список пожеланий.
   - *Решение:* API Freeze перенесён в **`0.8.0`** — после завершения тач/стилус-трека (`0.4.x`), графики и графиков данных (`0.5.0`), десктопной интеграции (`0.6.0`) и инструментов надёжности (`0.7.0`). Подготовительный пункт с `#[non_exhaustive]` сохранён как выполненная предпосылка перед `0.4.0`.
2. **Синхронизация версий между `ROADMAP.md` и `DEVELOPMENT_PLAN.md`:**
   - *Проблема:* в [DEVELOPMENT_PLAN.md](DEVELOPMENT_PLAN.md) оставались старые пометки `Planned: 0.7.0` у задач морфинга и MSDF (которые в `ROADMAP.md` отнесены к `0.3.4`), устаревший раздел `9. Next steps (0.3.0)`, опечатки разметки в таблице вех (`**| **M18**`) и вехи `M13–M18` без описания соответствующих фаз.
   - *Решение:* версии, статусы чек-листов фаз 2–13, таблица вех `M0–M24` и раздел ближайших шагов приведены к единой шкале `0.3.4 → 0.4.x → 0.5.0 → 0.6.0 → 0.7.0 → 0.8.0 → 0.9.0 → 1.0.0`.
3. **Актуализация `API_POLICY.md`:**
   - *Проблема:* отсутствовали `hey-materials`, `hey-motion`, `hey-agent`; в `Known review items` утверждалось, что `#![warn(missing_docs)]` включён только в 4 крейтах (фактически — во всех 15).
   - *Решение:* добавлен уровень `Experimental`, распределены все 15 существующих и планируемые до `1.0` крейты, обновлены чек-лист ревью и список открытых вопросов API перед `0.8.0`.

---

## 4. Неохваченные ранее артефакты `design/` (включены в план `0.5.0–0.6.0`)

| Папка / спецификация в `design/` | Что уже готово в дизайне | Чего не хватало в коде и плане | Целевой релиз |
|---|---|---|---|
| `design/charts/` + `design/tokens/charts.json` | 6 категориальных рядов (ΔE ≥ 16.8 при дальтонизме, контраст ≥ 3:1), шкалы `sequential`/`diverging`/`status`, геометрия меток под 3 темы | Декларативный крейт **`hey-charts`** (`Sparkline`, `LineChart`, `AreaChart`, `BarChart`, `Heatmap`, `Gauge`) + валидация `charts.json` | **`0.5.0`** |
| `design/icons/hvif/` + `design/tools/svg2hvif/` | 134 системные и файловые иконки в компактном бинарном векторном формате Haiku HVIF | Нативный лёгкий декодер HVIF в `hey-icons` для встраивания полного пака иконок без веса SVG/XML | **`0.6.0`** |
| `design/cursors/` | Набор фирменных курсоров (стрелка, текст, рука, ожидание, ресайз, запрет) с хотспотами | Поддержка тематических `CustomCursor` в `hey-shell` с учётом масштаба DPI | **`0.6.0`** |
| `design/tokens/` + `design/motion/window-link.*` | Заголовок-вкладка окна со скосами 45° и анимация «нейронной связи» при стыковке рамок окон | Frameless window chrome с нативным hit-test зон (`Caption`, ресайз-границы, системный Snap) и оверлей магнитной стыковки | **`0.6.0`** |
| `design/sounds/` | 13 синтезированных звуков событий v2 на общем мотиве | Опциональные трейты `SoundSink` / `HapticSink` в `hey-shell` с автоотключением при системном mute и `reduce_motion` | **`0.6.0`** |
| `design/mockups/` | Каталог из 76 досок макетов для визуальной сверки приложений и состояний | Использование эталонных экранов как приёмочных сценариев для `hey-charts`, `VirtualGrid` и `hey-term` | **`0.5.0–0.7.0`** |

---

## 5. Ключевые технические пробелы и новые идеи, вошедшие в дорожную карту

### 5.1. Ядро Layout и графического конвейера
- **Расширение `hey-layout` (`0.4.1`):** в `crates/hey-layout/src/style.rs` отсутствуют перенос строк контейнера (`FlexWrap`), двумерная сетка (`Grid` с `Fr`/`MinMax`), процентные размеры `Dim::Percent(f32)`, `aspect_ratio` и межкадровый кэш измерений узлов. Без них адаптивная вёрстка под классы размеров окна потребует ручных пересчётов в `view`.
- **Композитинг и геометрия в `hey-draw` (`0.3.4` – `0.5.0`):**
  - `PushLayer { opacity, blend } / PopLayer` (`0.3.4`) — обязателен для корректного затухания поддеревьев без просвечивания внутренних слоёв (alpha bleeding) при layout-морфинге.
  - `PushTransform` (`0.3.4`) — аффинные 2D-преобразования (поворот, масштаб) для анимаций, иконок и зума.
  - Аналитическая/инстансированная ломаная `Polyline` / `StrokePath` (`0.4.3`) — закрывает рукописный ввод пером `InkCanvas` и линейные графики `hey-charts` без ожидания тяжёлых compute-шейдеров `vello`.
  - OKLCH-градиенты на `DrawCmd::Rect`, scissored partial redraw на GPU и LRU-управление памятью глиф-атласов и `ImageStore` с фоновым декодированием изображений (`0.5.0`).

### 5.2. Прикладные виджеты, безопасность и масштабирование MVU (`0.6.0`)
- **Внутренний типизированный Drag-and-Drop:** `DragSource` / `DropTarget`, индикаторы вставки между строками `List`/`Table`/`TreeView`, автоскролл у края контейнера и отрыв вкладки `Dock` в отдельное окно `hey-shell`.
- **Богатый текст и секреты:** `RichText` и стилизованные спаны в `Label`/`TextArea` (ссылки, инлайн-код, хук токенизатора подсветки синтаксиса); `TextInput::sensitive()` с гарантированной фильтрацией паролей/токенов из `Recording`, `App::time_travel` и `hey-agent`.
- **Набор недостающих виджетов:** `VirtualGrid` (плитки/миниатюры), `ColorPicker` (OKLCH + живой бейдж контраста APCA), `Popover`, `Breadcrumbs`, `Chips` / `TagInput`.
- **Масштабируемость архитектуры MVU и ОС:** `View::map` и `Command::map` для вложенных подмоделей без гигантского корневого `Msg`; мост `Command::future` для асинхронных задач без лишних ОС-потоков; System Tray, системные уведомления, буфер обмена для изображений/файлов и сохранение геометрии окон между перезапусками.

### 5.3. Уникальные дифференциаторы Hey UI (`0.5.0` – `0.7.0` и после `1.0`)
1. **Капсула бага `.heybug` / Flight Recorder (`0.7.0`):** кольцевой буфер последних событий и внешних сообщений с автосбросом при панике (и маскированием `sensitive`-полей), побайтово воспроизводимый локально и конвертируемый одной командой в регрессионный тест `hey-test`.
2. **Экономичный `App::time_travel` (`0.7.0`):** бюджет памяти и гибридная схема «ключевые снапшоты каждые $K$ шагов + детерминированный прогон `update` между ними».
3. **Виджет терминала `hey-term` (`0.7.0`):** виртуализированная GPU/CPU-сетка моноширинных символов с парсером ANSI/VT и гиперссылками OSC 8 поверх уже встроенной в `Theme` 16-цветной ANSI-палитры и шрифта `JetBrains Mono`.
4. **Аудит и симуляция особенностей зрения (`0.7.0`):** фильтры протанопии, дейтеранопии, тританопии и сниженной остроты зрения в инспекторе (`Ctrl+Shift+F10`) и автоматический гейт `Harness::audit_vision` в CI.
5. **Векторный экспорт `hey-export` (`0.5.0`):** прямая сериализация `DisplayList` в чистый векторный SVG и печатный PDF без сторонних браузерных движков.
6. **Песочница плагинов на базе `UiPatch` + WASI (`After 1.0`):** безопасные расширения для десктоп-приложений, рендерящиеся нативно в 120 FPS без доступа плагина к ОС.

### 5.4. Сквозные столпы инженерии: Высокая производительность, Стабильная работа и Безопасность
- **Безопасность (`0.3.4` – `0.7.0`):**
  - `#![forbid(unsafe_code)]` во всех 14 платформонезависимых/рендер-крейтах и `#![deny(unsafe_code)]` + `clippy::undocumented_unsafe_blocks` в `crates/hey-shell/src/os.rs` (`0.3.4`).
  - Квоты `ResourceLimits` и `checked_mul` во всех декодерах недоверенных данных (`Framebuffer::decode_png` в `crates/hey-render-cpu/src/lib.rs`, SVG в `hey-icons`, шрифты/`COLR v1` в `hey-text`, JSON тем и реплеев) для защиты от бомб декомпрессии и OOM (`0.5.0`).
  - Защита `McpTcpBridge` в `crates/hey-agent/src/mcp.rs`: привязка к loopback/IPC по умолчанию, сессионный токен авторизации, лимит длины кадра и тайм-ауты чтения, разделение ролей `ReadOnly` и `Interactive` (`0.6.0`).
  - Зануление памяти (`zeroize`) в `TextInput::sensitive()`, защита от посимвольного чтения экранным диктором и опция защиты окна от захвата экрана `WindowConfig::content_protected(true)` (`0.6.0`).
  - Автоматический гейт `cargo-deny` + `cargo-audit` в `.github/workflows/ci.yml` и расширение `fuzz/` на MCP, `UiPatch`, `Theme`, `Recording`, `HVIF` и шейпинг текста (`0.7.0`).
- **Стабильная работа (`0.3.4` – `0.7.0`):**
  - Санитизация `NaN` / `±Infinity` / нулевых и экстремальных окон в релизной сборке `hey-layout`, `hey-draw` и `hey-render-cpu`, замена оставшихся `.expect()` в `encode_png` на `Result` и фоновые тайм-ауты (≤ 100 мс) для `gdbus`/`gsettings` на Linux (`0.3.4`).
  - Горячее восстановление после потери видеокарты (`device.on_uncaptured_error` / `set_device_lost_callback` в `crates/hey-render-gpu/src/lib.rs`) с пересозданием пайплайна или бесшовным откатом на `CpuRenderer` без потери состояния `Model` (`0.5.0`).
  - Изоляция паник фоновых потоков (`catch_unwind` / drop-guard) и кооперативная отмена `CancellationToken` в `Command::perform` / `Command::stream`, чтобы UI никогда не зависал в вечном `TaskState::Loading` (`0.6.0`).
  - Нагрузочные Soak-тесты на 100 000+ кадров (`RSS == const`, 0 утечек слотов арены и `WidgetStateStore`) и инъекция сбоев GPU/вьюпорта в `hey-test` (`0.7.0`).
- **Высокая производительность (`0.4.5` – `0.7.0`):**
  - `wgpu::PowerPreference::LowPower` по умолчанию (с опцией `App::gpu_power` для тяжёлых сцен) ради экономии 10–15 Вт на гибридных ноутбуках (`0.4.5`), плюс дисковый `wgpu::PipelineCache` и гранулярные Cargo-фичи бинарного размера (`0.5.0`).
  - Zero-allocation горячий цикл кадра (переиспользование буферов `DisplayList`, `SmallVec` в `GlyphRun`, инстанс-буферов GPU) и векторизованная/многопоточная растеризация тайлов 64×64 px в `hey-render-cpu` на 4K (`0.5.0`).
  - Контроль хвостовой задержки `p99` frame time и тест-гейт с кастомным счётчиком аллокаций `GlobalAlloc` в CI (`0.7.0`).

---

## 6. Сводная шкала релизов до `1.0.0`

| Версия | Фокус релиза | Ключевой критерий приёмки |
|---|---|---|
| **`0.3.4`** | `#![forbid(unsafe_code)]`, санитизация геометрии, тайм-ауты ОС, `PushLayer`/`PushTransform`, полный морфинг, MSDF, RTL, `y_offset` | 0 неподтверждённых `unsafe`/`.expect()`, golden/поведенческие тесты + демонстрация в `gallery` |
| **`0.4.0–0.4.5`** | Планшеты, мультитач, стилус (`InkCanvas` + `Polyline`), `FlexWrap`/`Grid`, классы размеров окна, `LowPower` GPU по умолчанию | `examples/explorer` и `tablet-demo` проходят `Harness::audit` во всех классах размеров и режимах ввода |
| **`0.5.0`** | GPU live-recovery, `PipelineCache`, zero-alloc кадр, SIMD/параллельные тайлы CPU, `ResourceLimits`, GPU tile damage, **`hey-charts`**, **`hey-export`** | Дашборд `hey-charts` 60+ FPS (0 кучных аллокаций на частичном кадре), выживание при `Device Lost`, отказ на PNG-бомбах |
| **`0.6.0`** | Защищённый `McpTcpBridge`, `sensitive` + `zeroize`, изоляция паник и отмена `Command`, внутренний DnD, `RichText`, `VirtualGrid`, HVIF, трей, `map` | `explorer` с плитками и DnD; неавторизованные/огромные MCP-пакеты отклоняются; сбой задачи не вешает UI |
| **`0.7.0`** | `cargo-deny`/`cargo-audit`, расширенный фаззинг, 100k-frame soak-тест + `p99`/alloc-гейт, `.heybug`, `hey-term`, `Harness::audit_vision`, `Docs/QA.md` | Soak-тест без роста RSS, зелёные гейты безопасности и фаззинга в CI, `.heybug` конвертируется в тест |
| **`0.8.0`** | **API Freeze Candidate** и публикация на `crates.io`: ревью всех крейтов по `API_POLICY.md`, фиксация MSRV, `cargo-semver-checks` в CI | Semver-гейт и MSRV зелёные в CI; публичные крейты опубликованы в порядке зависимостей |
| **`0.9.0`** | Release Candidate: закрытие ручного QA (Windows, Linux Wayland/X11, экранные дикторы), стабилизация и документация | 0 ломающих изменений в Public-слое; закрыт чек-лист `Docs/QA.md` |
| **`1.0.0`** | Стабильный релиз первого поколения | Два минорных релиза подряд (`0.8.0`, `0.9.0`) без ломающих изменений в Public-слое |
