# План разработки: собственный декларативный UI-фреймворк на Rust (CPU + GPU)

Рабочее название: **Hey UI** (крейт-прототип в идее называется `custom_ui_engine`).
Источник: `Thinks/idea.md` (диалог-исследование + рабочий монолитный прототип ~7300 строк).
Автор концепции: Vitaly Golik (mjojo / GLK-Dev).

---

## 1. Суть идеи

Собственный UI-фреймворк для desktop-приложений на Rust с собственным дизайном (окна, рамки, табы, кнопки, поля ввода, списки), где:

1. **Семантика и вид разделены.** Дерево описывает *что* на экране и в каком состоянии (`WidgetState`), а `Theme` + рендерер решают *как* это выглядит.
2. **Однонаправленный поток данных (MVU/Elm):** `Event -> Action -> update(AppState) -> view -> Layout -> DrawCmd -> Backend`.
3. **Единый список команд отрисовки `DrawCmd`**, не зависящий от `winit`/`wgpu`/`tiny-skia`.
4. **Два взаимозаменяемых бэкенда:** `CpuBackend` (tiny-skia/fontdue → `softbuffer`) и `GpuBackend` (`wgpu`: instanced SDF-прямоугольники, атлас глифов, scissor). Переключение на лету.
5. **Единая система координат — физические пиксели** (HiDPI применяется один раз при построении UI).
6. **Арена-дерево (`NodeId` + generation)** вместо `Rc<RefCell>`, чтобы не воевать с borrow checker.

### Что уже есть в прототипе (из idea.md)
| Область | Состояние |
|---|---|
| Arena + `Action` + `AppState`, консольный рендер | есть (этап 0) |
| `DrawCmd` (Rect/ClipPush/ClipPop/Text), `Theme` | есть |
| CPU-бэкенд (скругления, рамки, clip, fontdue) | есть |
| GPU-бэкенд (WGSL SDF, атлас 1024², scissor, тень) | есть |
| HiDPI `scale_factor`, вертикальный скролл + скроллбар | есть |
| Текстовое поле: каретка, выделение мышью/Shift, буфер обмена, dbl/triple click, DnD текста, автоскролл, Esc-отмена | есть |
| Undo/Redo с коалесингом, Ctrl+Backspace/Delete, Ctrl+←/→ | есть |
| Фокус: Tab/Shift+Tab, Enter/Space/F2, фокус-индикатор, навигация по табам (←/→/Home/End) | есть |

### Главная проблема прототипа
Всё в одном `main.rs`: `AppState` знает про конкретное приложение (todo-список), `Action` — монолитный enum, виджеты захардкожены в `build_ui`, нет layout-движка (позиции считаются вручную), нет тестов. **Основная работа плана — превратить прототип в переиспользуемую библиотеку.**

---

## 2. Цели и не-цели

**Цели v1.0**
- Библиотека + демо-приложения для Windows (основная платформа), Linux, macOS.
- Набор виджетов: Label, Button, Checkbox, Radio, Toggle, Slider, TextInput, TextArea, List/ScrollView, Tabs, Panel/WindowFrame, Dropdown, Tooltip, Modal/Popup, Menu.
- Layout (flex-подобный), темы-токены, анимации, клавиатурная доступность, IME, копи-паст, DnD.
- Golden-тесты для визуального паритета CPU ↔ GPU.

**Не-цели**
- Не делаем CSS-совместимость и HTML.
- Не пишем свой compute-растеризатор Безье уровня Vello (путь Vello — опциональный будущий бэкенд).
- Не делаем веб/мобильные таргеты в v1 (оставляем архитектурный задел под wasm).

---

## 3. Архитектура (целевая)

### 3.1 Cargo workspace
```
hey-ui/
├─ crates/
│  ├─ hey-core/        # Arena, NodeId(gen), Key, Rect/Size/Color (Oklab/OKLCH/HDR), UiEvent, Callback — без ОС/GPU
│  ├─ hey-draw/        # DrawCmd (Rect/chamfer, Line, Text, Image, Material, Clip), DisplayList, UiRenderer
│  ├─ hey-layout/      # Layout (Flex Row/Column, Stack, RTL; в 0.4.1 — FlexWrap, Grid), hit-test
│  ├─ hey-style/       # Theme, токены themes.json, Highlight-эффекты, OKLCH/APCA-аудит, экспорт CSS/Figma
│  ├─ hey-motion/      # Аналитические пружины Spring, Motion<T>, Decay, rubber_band, Scroller
│  ├─ hey-text/        # Шрифты, harfrust-shaping, UAX#9 bidi, цветные эмодзи, SDF/Variable Fonts, TextEditState
│  ├─ hey-i18n/        # Fluent-локализация, псевдолокализация, числа и календарь
│  ├─ hey-icons/       # SVG-растеризация (resvg), IconCache (в 0.6.0 — компактный декодер HVIF)
│  ├─ hey-materials/   # Оптические SDF-материалы (Liquid Glass, Crystal, Metal, Neon Edge), GlassPanel
│  ├─ hey-render-cpu/  # Детерминированный CPU-растеризатор (эталон) + тайловый damage tracking 64 px
│  ├─ hey-render-gpu/  # wgpu instanced SDF, bitmap/SDF/RGBA-атласы, WGSL-оптика, Rgba16Float HDR
│  ├─ hey-widgets/     # Виджеты (Button, Tabs, TextInput/Area, List, Table, TreeView, Menu, Dock, Canvas ...)
│  ├─ hey-shell/       # winit, мульти-окна, async GPU-handover, MVU Runtime/Command, Time-Travel, AccessKit
│  ├─ hey-test/        # Headless Harness, TestApp, Session Replay, a11y/layout-аудит, golden-скриншоты
│  ├─ hey-agent/       # SemanticTree, селекторы, встроенный MCP-сервер (stdio/TCP), UiPatch, SelfHealingRunner
│  └─ (план 0.5–0.7)   # hey-charts (графики charts.json), hey-export (SVG/PDF), hey-term (ANSI-терминал)
├─ examples/           # counter, todo, gallery, explorer, prototype_monolith
├─ design/             # Токены, шрифты, иконки (SVG + HVIF), курсоры, графики, звуки, макеты и планшетные доски
└─ Docs/               # Архитектура, ADR, API_POLICY, ROADMAP, PLAN_AUDIT_REPORT, COOKBOOK
```
Правило зависимостей: `hey-core` ← `hey-layout / hey-style / hey-motion / hey-text / hey-i18n / hey-draw` ← `hey-icons / hey-materials` ← `hey-widgets` ← `hey-shell`. `hey-core`, `hey-layout`, `hey-draw`, `hey-widgets` **не зависят** от `winit`, `wgpu`, `tiny-skia`. Уровни стабильности зафиксированы в [API_POLICY.md](API_POLICY.md).

### 3.2 Конвейер кадра
```
OS event (winit) → Input normalizer → HitTest/Focus → Action/Msg
   → update(&mut Model) → view(&Model) -> Element tree
   → Reconcile (diff по Key, перенос локального состояния виджетов)
   → Layout (Rect для каждого узла, физические пиксели)
   → Paint (Theme × WidgetState → DisplayList/DrawCmd)
   → Backend.render(DisplayList, Viewport)
```
Перерисовка **только** по: изменению состояния, ресайзу, активной анимации, таймеру курсора (`ControlFlow::WaitUntil`).

### 3.3 Ключевые решения (ADR-черновик)
| # | Решение | Обоснование |
|---|---|---|
| ADR-1 | MVU + арена; сигналы — опциональный слой позже | Дружелюбно к borrow checker, проще отлаживать |
| ADR-2 | `NodeId { index, generation }` | Безопасное удаление поддеревьев |
| ADR-3 | Координаты — физические пиксели в `DrawCmd` | Нет путаницы hit-test/рендер |
| ADR-4 | Приложение определяет свой `Msg`; фреймворк — только `UiEvent` + `Callback<Msg>` | Убираем захардкоженный todo-`Action` |
| ADR-5 | Текстовый layout (позиции глифов) делается один раз в `hey-text`, оба бэкенда потребляют готовые глифы | Паритет CPU/GPU |
| ADR-6 | Сначала CPU-бэкенд как эталон, GPU сверяется с ним golden-тестами | Отладка и регрессии |
| ADR-7 | Layout: свой минимальный flex → миграция на `taffy` при росте требований | Не блокировать ранние этапы |
| ADR-8 | Текст: `fontdue` для старта → `cosmic-text`/`parley` (shaping, bidi, fallback, IME) | Кириллица ок, но сложные скрипты требуют shaping |

### 3.4 Дизайн (заимствован из другого проекта) и влияние на архитектуру
Источник истины — `design/tokens/*.json` (`tokens.json`, `themes.json`, `charts.json`); инструкция — `design/themes/README.md`.
- **Срез вместо скругления.** `DrawCmd::Rect` получает `chamfer` (срез 45° сверху-слева и снизу-справа; размеры small/medium/large) вместо `radii`. Нужны поддержка в SDF-шейдере (GPU) и в CPU-растеризаторе (многоугольник из 6 точек, как `ChamferedRect` в `heos_design.h`).
- **Три темы:** `industrial-dark` (flat), `night-ops` (outline, свечение ≤ 8 px), `zeta-remastered` (bevel). `Theme` содержит `ControlStyle {Flat, Outline, Bevel}`, `WindowEffect`, `chamfer`, `motion_ms`, `bevel`, ANSI-палитру. Размеры и отступы общие, отличается только отрисовка виджета.
- **Тест токенов:** golden-тест сверяет `Theme` всех тем с `themes.json` (по образцу `tests/step1.rs` из дизайна).
- **Шрифты:** Onest (UI, есть кириллица), JetBrains Mono (моно), Space Grotesk (только латиница, бренд), Noto Sans Arabic и Noto Sans Hebrew (RTL-фолбэк, golden-тесты) — `design/fonts`, лицензия OFL.
- **Анимации:** тайминги и кривые из темы; режим «уменьшить движение» отключает блик/мигание/развёртку; перерисовка только при активной анимации.
- **Иконки:** SVG из `design/icons` (рендер через `resvg`/`tiny-skia` в атлас), курсоры — `design/cursors` (горячие точки в README).
- **Слой стыковки окон («нейронная связь»)** — отдельный оверлей поверх окон; задача для фазы 9+.

РЕШЕНО: размеры срезов (`chamfer`) задаются per-theme из `themes.json` (`industrial-dark` и `night-ops`: `8/16/18`, `zeta-remastered`: `4/8/14`), синхронизировано с `design/themes/README.md` и golden-тестом в `crates/hey-style/tests/style.rs`.
РЕШЕНО: фон рабочего стола Industrial Dark — `#0B0C10` (`tokens.json`).

---

### 3.5 Сквозные инженерные инварианты: Высокая производительность, Стабильная работа и Безопасность

Все существующие и новые крейты развиваются при строгом соблюдении трёх сквозных столпов:

1. **Высокая производительность (FPS, память, батарея, старт):**
   - **Zero-allocation горячий путь кадра:** переиспользование буферов `DisplayList`, GPU-инстансов и `SmallVec` в `GlyphRun` между кадрами; контроль числа аллокаций в куче через кастомный `GlobalAlloc`-гейт в CI.
   - **Контроль хвостовой задержки (`p99`) и энергопотребления:** отслеживание не только средних значений, но и `p99` времени кадра; `wgpu::PowerPreference::LowPower` по умолчанию (чтобы не будить дискретную dGPU на гибридных ноутбуках для обычного 2D UI, с явным `App::gpu_power` для тяжёлых сцен); дисковый кэш шейдеров `wgpu::PipelineCache`; векторизованная (AVX2/NEON) и опционально многопоточная отрисовка тайлов 64×64 px на CPU в 4K.
2. **Стабильная работа (отказоустойчивость 24/7):**
   - **Живое восстановление после потери GPU (`Device Lost` / TDR / OOM):** перехват `device.on_uncaptured_error` и `set_device_lost_callback` в `hey-render-gpu` с автоматическим пересозданием пайплайнов/атласов из `Fonts` и `ImageStore` либо горячим откатом на `CpuRenderer` посреди сессии без потери окна и `Model`.
   - **Конечная геометрия и неблокирующие вызовы ОС:** санитизация `NaN` / `±Infinity` / вырожденных вьюпортов `0×0` в релизных сборках `hey-layout`, `hey-draw` и рендереров; строгие тайм-ауты (≤ 100 мс в фоновом потоке) для системных утилит (`gdbus`/`gsettings`); изоляция паник фоновых задач (`catch_unwind` / drop-guard канала) и `CancellationToken` в `Command`, исключающие вечный `TaskState::Loading`; регулярные soak-тесты на 100 000+ кадров (`RSS == const`).
3. **Безопасность (память, парсеры, агентный мост, цепочка поставок):**
   - **Компиляторный запрет `unsafe`:** `#![forbid(unsafe_code)]` во всех 14 платформонезависимых и рендер-крейтах; в `hey-shell` — `#![deny(unsafe_code)]` и `#![deny(clippy::undocumented_unsafe_blocks)]` с локализацией FFI в приватном модуле `os`.
   - **Квоты ресурсов (`ResourceLimits`) против бомб декомпрессии и OOM:** верхние лимиты размеров, байтового бюджета (`checked_mul`) и глубины рекурсии во всех декодерах недоверенных данных (PNG, SVG, HVIF, шрифты/`COLR v1`, JSON тем и реплеев).
   - **Защищённый MCP-мост и гигиена секретов:** привязка `McpTcpBridge` только к loopback/IPC по умолчанию, сессионный токен авторизации, лимит кадра, тайм-ауты чтения и разделение прав `ReadOnly` / `Interactive`; зануление памяти (`zeroize`) в `TextInput::sensitive()`, исключение посимвольной диктовки паролей, редактирование секретов в реплеях/`.heybug`/Time-Travel и опция защиты окна от захвата экрана `WindowConfig::content_protected(true)`.
   - **Защита цепочки поставок и фаззинг:** обязательные гейты `cargo-deny` + `cargo-audit` в CI и фаззинг всех входных парсеров (`fuzz/`).

---

## 4. Дорожная карта по фазам

Оценки — для одного разработчика, ориентировочно (чел.-недели, Н). Итого ≈ 30–38 Н до v1.0.

### Фаза 0. Подготовка и фиксация базы (1 Н)
- [x] Создать workspace (корневой `Cargo.toml`). - [x] CI (GitHub Actions: `cargo fmt --check`, `clippy -D warnings`, `cargo test`, Windows+Linux).
- [x] Перенести прототип из `idea.md` в `examples/prototype_monolith` (компилируется; запуск не проверен; правки: `CachedGlyph: Clone+Copy`, лишний `&` у bind group).
- [x] Зафиксировать версии зависимостей (`winit 0.30`, `wgpu 24`, `softbuffer 0.4`, `fontdue 0.9`, `bytemuck`, `pollster`).
- [x] Написать `Docs/ARCHITECTURE.md` и `Docs/ADR/*` по таблице 3.3.
- [x] Шрифт по умолчанию: Onest (OFL, кириллица) из `design/fonts` — решено дизайном.

**Критерий готовности:** монолит собирается и запускается, CI зелёный.

### Фаза 1. Ядро: типы, арена, события (2 Н) — `hey-core`
- [x] `Rect`, `Size`, `Point`, `Color`, `Insets`, `Edges`.
- [x] `Arena<Node>` с `NodeId{index,gen}`, вставка/удаление поддеревьев, free-list, итераторы обхода.
- [x] `Key` для узлов; `WidgetStateStore` (локальное состояние по ключу: скролл, каретка).
- [x] Нормализованные события `UiEvent` (Pointer{Move,Down,Up,Wheel}, Key, Text, Focus, Resize, ScaleFactor).
- [x] Обобщить `Action` → пользовательский `Msg`; `Callback<Msg>`/`MsgSink`.
- [x] Unit-тесты арены (удаление, переиспользование слотов, устаревшие ID).

### Фаза 2. Draw-слой (`hey-draw`) и CPU-бэкенд эталон (3 Н)
- [x] `DrawCmd`: `Rect{fill,border,chamfer,shadow}` (срез 45° вместо радиусов, см. 3.4), `Line`, `Text`/`GlyphRun`, `Image`, `Material`, `ClipPush/Pop`. [ ] `PushLayer { opacity, blend } / PopLayer` и 2D `PushTransform` — запланированы в `0.3.4`.
- [x] `DisplayList` + clip-stack, валидация парности Push/Pop.
- [x] `trait UiRenderer { render(&mut self, &DisplayList, Viewport); resize; }`.
- [x] `CpuRenderer`: скругления, рамки, тени, clip, антиалиасинг по правилам из ADR (рамка центрируется на границе), вывод в `softbuffer`.
- [x] Экспорт кадра в PNG; **headless-рендер без окна** для тестов.
- [x] Golden-тесты: набор эталонных кадров (rect, chamfer, border, shadow, clip; text).

### Фаза 3. Текст (`hey-text`) (3–4 Н)
- [x] Загрузка шрифтов, fallback-цепочка (включая ленивые системные CJK/символы/эмодзи), кэш метрик.
- [x] Layout текста: измерение, перенос строк, выравнивание, многострочность, обрезка с «…».
- [x] Выделить **чистую модель редактирования** `TextEditState` (текст, каретка, выделение, границы слов/графем, undo/redo с коалесингом, clipboard-trait) из прототипа — без зависимостей от UI. Покрыть property-тестами (Unicode, кириллица, эмодзи, комбинируемые символы).
- [x] Курсор по графемам (`unicode-segmentation`), границы слов (`unicode-segmentation`/UAX#29) вместо самодельных.
- [x] Реальный шейпинг через `harfrust` внутри `hey-text` (кернинг, лигатуры, арабская вязь, цветные эмодзи `COLR` v0/v1, `CBDT`, `sbix`; ADR-8). [ ] Шейпинг через пробелы и `y_offset` (полная диакритика иврита/арабского) — `0.3.4`.

### Фаза 4. Layout и hit-test (`hey-layout`) (3 Н)
- [x] Контейнеры: `Row`, `Column`, `Stack`, `Spacer`; `gap`, `padding`, `margin`, `align`, `justify`, `flex-grow/shrink`, min/max size, RTL-зеркалирование (`Direction::Rtl`).
- [x] Двухпроходный алгоритм (measure → arrange), кэш по dirty-флагам дерева. [ ] Поузловой межкадровый кэш измерений — `0.4.1`.
- [x] Hit-test по дереву с учётом clip и скролла (вместо ручных `HitBox`), z-порядок, popup-слои.
- [x] Скролл-контейнеры (вертикальный/горизонтальный): сдвиг, кламп, `scroll_by`, скроллбар с drag ползунка, пружинный плавный скролл (`hey-motion::Scroller`).
- [x] Спайк `taffy` (ADR-7): на сценарии Row+gap+grow результаты совпадают с нашими (`tests/taffy_spike.rs`, taffy — только dev-зависимость). [ ] `FlexWrap`, 2D `Grid`, `Dim::Percent` и `aspect_ratio` — `0.4.1`.
- [x] Тесты layout (таблица «вход → Rect») и бенчмарк на 10k узлов (`crates/hey-layout/benches/layout.rs`).

### Фаза 5. Стили и темы (`hey-style`) (2 Н)
- [x] `Theme` (`hey-style`): палитра, фаски, фокус, моушн, эффекты `Highlight`, шрифты, терминал; встроенные `industrial-dark`/`night-ops`/`zeta-remastered` из `design/tokens/themes.json`, `light()`, `compact()`, OKLCH-генератор и аудит контраста WCAG/APCA.
- [x] `WidgetState` (битовые флаги) и `Variant` (Primary/Secondary/Danger), `Theme::button_bg/fg`.
- [x] Загрузка темы с диска и горячая перезагрузка (`Theme::from_file`, `App::watch_theme`).
- [x] `Transition<T>` (`f32`, `Color`) + `Easing` (cubic-bezier, `Steps`) + тик-источник в шелле (`Ui::tick`, `Ui::animating`, `ControlFlow::WaitUntil`).

### Фаза 6. Виджеты (`hey-widgets`) (5–6 Н)
Порядок и критерии (каждый — API, состояния, клавиатура, a11y-роль, golden-тест, пример):
1. [x] Label, Button (`normal→hovered→pressed`, активация Enter/Space).
2. [x] Panel / WindowFrame (рамка не «съедает» контент: `border_width` входит в padding).
3. [x] Tabs (слияние активного таба с рамкой панели, навигация ←/→/Home/End, фокус-рамка, RTL).
4. [x] TextInput + TextArea (инкрементальный layout абзацев, скролл, drag, двойной клик, Esc, submit).
5. [x] List (`add_keyed`, ленивая виртуализация `add_lazy`), Scroll-контейнер с drag скроллбара, а также расширенный прикладной набор `0.3.1`: `Table` (`lazy` 100k+ строк), `TreeView` (`cached` + `lazy`), `Splitter`, `NumberInput`, `DatePicker`, `Dock`, `Canvas`.
6. [x] Checkbox, Radio (RadioGroup с `Roving` tab index), Toggle, Slider (мышь+drag+клавиши), ProgressBar (вкл. indeterminate).
7. [x] Dropdown/ComboBox, Menu/MenuBar/ContextMenu, CommandPalette, Tooltip, Modal, Toast — через **overlay-слой** (z-порядок, закрытие по Esc/клику вне, polite live-region для статусов).
8. [x] **Focus manager** на уровне фреймворка: порядок фокуса из дерева, focus trap для модалок, `Roving` для составных виджетов, проверка `KeyboardUnreachable` в `Harness::audit`.

### Фаза 7. Reconcile и API приложения (`hey-shell`) (3 Н)
- [x] Диффинг дерева по `Key`: сохранение локального состояния виджетов между пересборками.
- [x] Публичный API: `App::new(model).update(fn).view(fn).theme(...).run()`; `Command` (`perform`, `stream`, `after`), `App::every`, кросс-поточный `MsgSender`. [ ] Композиция подмоделей `View::map` / `Command::map` и `Future`-мост — `0.6.0`.
- [x] Интеграция `winit`: `ApplicationHandler`, `ControlFlow::Wait`/`WaitUntil`, системные курсоры, мульти-окна (`window_view`, `open_window`/`close_window`), приём файлов `DroppedFile`, системный clipboard (`arboard`), диалоги файлов (`rfd`). [ ] Кастомные курсоры из `design/cursors`, frameless-рамка и трей — `0.6.0`.
- [x] Примеры: `counter`, `todo`, `gallery`, `explorer`, `multi_window`, `docking`.

### Фаза 8. GPU-бэкенд (`hey-render-gpu`) (4–5 Н)
- [x] Окно через wgpu `Surface` в `hey-shell`: быстрый старт на CPU с фоновой инициализацией GPU (`GpuRenderer::new_detached` → `attach_window`, первый кадр ~40 мс), lost/outdated/resize, `Fifo`/Mailbox/Immediate (`HEY_VSYNC`), пропуск при окклюзии/сворачивании.
- [x] Instanced SDF-пайплайн (rect/chamfer/border/shadow/line), `bytemuck` + проверка размера инстанса (64 B), единый буфер инстансов.
- [x] Атласы глифов: R8 bitmap, R8 SDF (от 48 px) и RGBA для цветных эмодзи. [ ] Многостраничные атласы с LRU-вытеснением — `0.5.0`; многоканальный MSDF — `0.3.4`.
- [x] Батчинг по scissor (смежные команды с одним клипом = один draw). [ ] Частичная перерисовка тайлов по scissor на GPU — `0.5.0`.
- [x] Изображения и иконки: `hey-draw::ImageStore`, `hey-icons` (`resvg`, `IconCache`), виджет `Icon`. [ ] Фоновое декодирование и LRU-бюджет `ImageStore` — `0.5.0`; компактный декодер HVIF — `0.6.0`.
- [x] Golden-сравнение GPU↔CPU с допуском (`crates/hey-render-gpu/tests/parity.rs` — фигуры ≤ 1/255, оптика ≤ 2/255, текст и изображения пиксель-в-пиксель).
- [x] Рантайм-переключение CPU↔GPU: `HEY_RENDERER=cpu|gpu` и горячая клавиша Ctrl+Shift+F12.

### Фаза 9. Доступность, i18n, платформа (3–4 Н)
- [x] **IME** (`WindowEvent::Ime`): preedit/commit (`UiEvent::Preedit`, подчёркивание в `TextInput`/`TextArea`), позиция окна кандидатов (`ShellApp::ime_cursor_area`). Пропущены как неоправданные: ring-буферы, упаковка атласа, 9-slice (Ф8).
- [x] a11y через `accesskit` (роли/имена/состояния узлов, навигация экранным диктором).
- [x] Локализация (`fluent`), форматирование чисел/дат — крейт `hey-i18n`.
- [x] RTL/bidi в `hey-text` (reordering UAX #9, `Align::Start/End`, каретка и hit-test; без зеркалирования глифов и арабского shaping — ждёт cosmic-text; однострочный `TextInput` пока LTR).
- [x] Системные темы (dark/light auto), High-contrast, `prefers-reduced-motion`. Done: `Appearance`, `Theme::for_appearance`/`high_contrast_*`/`reduced_motion`, `Ui::set_theme`, `App::auto_theme`, winit `ThemeChanged`. High contrast and reduced motion come from `HEY_HIGH_CONTRAST`/`HEY_REDUCE_MOTION` env vars; native OS queries were added later for Windows (`SystemParametersInfoW`) and Linux (XDG portal, GNOME settings fallback). Widgets do not animate yet, so reduced motion only zeroes theme durations.
- [~] Платформенные нюансы: Cmd вместо Ctrl сделан (см. ниже). Deferred, not implemented: Windows DPI awareness manifest and DWM/custom titlebar, macOS native menu, Wayland/X11 clipboard and DnD (need per-OS testing).
- [x] Стандартные шорткаты по платформе: `Modifiers::command()` (Cmd on macOS, else Ctrl) and `word()` (Option on macOS, else Ctrl) used by `TextInput`/`TextArea`; Shift+Z = redo.

### Фаза 10. Качество, производительность, документация (3 Н)
- [~] Бенчмарки (`criterion`): layout 10k узлов, paint, CPU-растеризация 4K. Done: `hey-layout/benches/layout.rs`, `hey-widgets/benches/frame.rs` (`cargo bench -p hey-layout --bench layout`, `-p hey-widgets --bench frame`). GPU frame: `hey-render-gpu/benches/gpu_frame.rs`. `tracing` spans behind `hey-shell/profiling` (`cargo run -p counter --features hey-shell/profiling`, filter via `RUST_LOG`); Tracy/puffin attach as a `tracing` layer.
  - Baseline (Linux, WSL2 Ubuntu, Ryzen 9 5950X, release): layout 10k full 2.0 ms, cached 3 ns, hit-test 117 µs, build 10k 0.46 ms; typical UI paint 3.2 ms; GPU 2000 rects 12 ms at 1080p, 37 ms at 4K (Mesa software path in WSL2, so not representative of real GPUs). The Windows UI-paint number below is stale: it measures 4.6 ms today.
  - Baseline (Windows, release): layout 10k full 1.34 ms, cached 2 ns, hit-test 57 µs; typical UI paint 0.27 ms, CPU frame 1080p 8.6 ms; synthetic 2000 bordered chamfered rects: 70 ms at 1080p, 275 ms at 4K (rect rasterizer is the hotspot, optimize later).
- [~] Цели (измерено на Windows, см. `Docs/ROADMAP.md`; Linux/macOS не измерены): ввод→кадр ≤ 16 мс при 1080p/60 FPS на CPU-бэкенде для типового UI; холостой CPU ≈ 0%; холодный старт < 300 мс.
- [x] Fuzz/property-тесты текстового редактора и арены. Done: `proptest` suites (`hey-text/tests/edit_props.rs`, `hey-core/tests/arena_props.rs`). `cargo-fuzz` targets in `fuzz/` (`text_edit`, `arena`).
- [x] Симуляция ввода в `hey-test` (сценарии «клик → ввод → undo → скриншот»): `Harness` (click/type/key/undo/redo/screenshot с golden PNG).
- [x] `cargo doc` с гейтом `-D warnings` во всех 15 крейтах, `Docs/GETTING_STARTED.md`, `Docs/COOKBOOK.md`, `Docs/API_POLICY.md` (три уровня стабильности + чеклист), `CHANGELOG.md`, `cargo package` dry-run и perf-гейт в CI. [ ] Финальный API-замораживающий аудит и `cargo-semver-checks` — `0.8.0`.
- [~] Лицензия, публикация на crates.io (`0.8.0` → `0.9.0` → `1.0.0`). Done: `LICENSE.md` (GUIL 1.0, non-commercial), package metadata, встроенные ассеты и sync-тесты с `design/`, релизный workflow `.github/workflows/release.yml`. Deferred to `0.8.0`: проверка имён и `cargo publish` в порядке зависимостей (нужно подтверждение владельца и токен).

Детальный план релизов `0.3.0` → `1.0.0` и после `1.0`: [ROADMAP.md](ROADMAP.md); полный аудит пробелов от `2026-12-06`: [PLAN_AUDIT_REPORT.md](PLAN_AUDIT_REPORT.md).

### Инновационная программа (после v1.0): «фреймворк, которого нет ни у кого»

#### Исследование ландшафта (2025–2026) и уникальное преимущество Hey UI

| Фреймворк / движок | Сильная сторона | Ограничение / пробел |
|---|---|---|
| **GPUI (Zed)** | Быстрый retained GPU, отличный текст и IDE-скорость | Слабая поддержка сложных шейдеров/векторов, нет CPU-эталона, time-travel и agent-протокола |
| **Vello / Xilem** | Compute-шейдерный 2D-вектор на GPU, разделение View/Masonry | Нет встроенных оптических SDF-материалов, CPU↔GPU golden-контракта и стриминга DisplayList |
| **Makepad** | Live-DSL, свои шейдеры, единый стек на все платформы | Закрытая экосистема, нет детерминированного headless-тестирования, a11y-гейтов и MVU time-travel |
| **Slint** | `.slint`-разметка, AOT-компиляция, embedded | Традиционный рендер без шейдерных материалов, пространственного холста и AI-agent протокола |
| **Iced** | Чистый Rust MVU, несколько бэкендов | Нет встроенного time-travel, session replay, SDF-оптики, MCP-интеграции и удалённого DisplayList |
| **Skia Graphite / Web** | Зрелый многопоточный рендер / огромный охват | Тяжёлый стек, недетерминированный рендер, нет нативной связки MVU + Arena + SDF-материалы |

**Нечестное преимущество Hey UI (фундамент, которого нет целиком ни у кого):**
чистый сериализуемый `DisplayList` + побайтово детерминированный CPU-эталон + WGSL instanced SDF GPU-бэкенд (с паритетом ≤ 1/255) + MVU с ареной, встроенным Time-Travel, Session Replay, инспектором diff'ов и `AccessKit`-деревом.

Следующие фазы строятся **поверх этого фундамента**, не ломая инварианты §1 и §3 (чистое ядро без зависимостей от ОС/GPU, физические пиксели, CPU-fallback и golden-проверяемость).

---

### Фаза 11. Оптические SDF-материалы, OKLCH и HDR (`hey-materials`, `hey-style`, `hey-render-gpu`)
*Цель: визуальный уровень выше традиционного flat/glassmorphism — физически-вдохновлённая «жидкая оптика» на аналитических SDF.*

- [x] **Оптические SDF-материалы (Liquid Glass / Chamfered Crystal / Brushed Metal / Neon Edge):**
  - Преломление фона (refraction) по градиенту SDF-геометрии фаски (`chamfer` и `radii`) без запечённых текстур.
  - Хроматическая дисперсия (RGB-split на гранях линзы), глубина-зависимое размытие фона (Dual Kawase / depth-aware backdrop blur) с даунскейлом для 120 FPS.
  - Динамический Fresnel и specular-блик по граням, реагирующий на позицию курсора и виртуальный источник света.
- [x] **Декларативная система материалов (`hey-materials`):**
  - Подключаемые пользовательские WGSL-материалы к любому виджету/панели через `DrawCmd::Material`.
  - Автоматический детерминированный fallback на CPU-бэкенде (плоская/приближённая проекция для слабых GPU и golden-тестов) + уважение `prefers-reduced-motion` и `eco-mode`.
- [x] **Перцептивный цвет OKLCH / Oklab в `hey-style`:**
  - Хранение и интерполяция токенов/градиентов в OKLCH (без «грязного серого» в переходах).
  - Автоматическая генерация гармоничных светлых/тёмных/высококонтрастных тем из 1–2 акцентных цветов с математической проверкой APCA/WCAG-контраста.
- [x] **HDR и Wide Color Gamut (Display-P3 / scRGB, 10-bit surface в `wgpu`):**
  - Линейный цветовой конвейер и опциональный HDR-вывод: светящиеся акценты (`night-ops` glow > 100 nits) и реалистичные блики на HDR-дисплеях с корректным tone-mapping на SDR.

### Фаза 12. Физический движок движения и «живая» типографика (`hey-motion`, `hey-text`)
*Цель: тактильный, физически непрерывный отклик и бесконечная чёткость текста при любом масштабе.*

- [x] **Пружинная физика (`hey-motion`):**
  - Замена/расширение `Transition(ms)` на затухающие гармонические пружины (stiffness, damping, mass) с сохранением импульса при прерывании клика, драга или скролла.
  - Инерционный скролл с физическим трением и опциональными резиновыми границами.
  - Status: done (`Spring`, `Motion<T>`, `Decay`, `rubber_band`, `Scroller`; `Ui::set_smooth_scroll`). The shell does not feed touch drags or fling velocity into `Scroller` yet.
- [~] **Shared-Element / Layout Morphing поверх MVU-арены:**
  - Автоматический плавный морфинг `Rect`, фаски `chamfer`, цвета и прозрачности при перемещении узла между контейнерами по общему `Key` в `Reconcile` (совместно с `PushLayer` / `PushTransform` в `hey-draw`).
  - Status: position done (`View::morph`, also across parents); size, chamfer, colour and opacity are open.
  - Planned: `0.3.4` (см. [ROADMAP.md](ROADMAP.md)).
- [~] **MSDF/SDF-глифы и вариативные шрифты (Variable Fonts) на GPU:**
  - Многоканальные SDF-глифы для бесконечного зума и плавных анимаций масштаба/поворота текста без перерастеризации атласа.
  - Поддержка осей вариативных шрифтов (`wght`, `wdth`, `opsz`, `slnt`) с привязкой к пружинной физике, ховеру, скорости скролла и ширине контейнера.
  - Status: single-channel SDF glyphs (`Fonts::sdf`, GPU SDF text from 48 px, `GpuRenderer::set_sdf_text`) and variable-font instances (`Fonts::axes`, `Fonts::add_instance`) done; multi-channel MSDF and binding axes to springs/hover/scroll are open.
  - Planned: `0.3.4` (см. [ROADMAP.md](ROADMAP.md)).

### Фаза 13. Гибридный рендер-стек: SDF + Compute Vector + 2.5D/3D и Tile Damage Tracking
*Цель: один `DisplayList` обслуживает и лёгкие UI-виджеты, и сложнейшую векторную/3D-графику на 120–240 FPS.*

- [ ] **Трёхуровневый рендер-пайплайн за единым `UiRenderer` (после `1.0`, но с лёгким `Polyline` уже в `0.4.3`):**
  - *Fast Path:* текущий instanced SDF-пайплайн для стандартных UI-примитивов + аналитическая/instanced ломаная `Polyline` (`0.4.3`).
  - *Rich Vector Path (After 1.0):* опциональный бэкенд/слой на базе `vello` / `vello_hybrid` (GPU compute shaders) для произвольных кривых Безье, сложных SVG и CAD-элементов.
  - *2.5D/3D Spatial & Custom Viewport Layer (After 1.0):* перспективные 2.5D-трансформации карточек и `DrawCmd::CustomPass` / `Scene3D` + видео-синк для бесшовного встраивания пользовательских `wgpu`-вьюпортов с общим клиппингом и оверлеями.
- [~] **Tile-based Dirty-Rect & Damage Tracking:**
  - На CPU (`hey-render-cpu`, тайлы 64 px) реализовано в `0.3.2` с побайтовым совпадением с полным кадром; scissored partial redraw на GPU запланирован в `0.5.0` (см. [ROADMAP.md](ROADMAP.md)).

### Фаза 14. AI-Native & Agent-First UI (`hey-agent`)
*Цель: первое нативное Rust-семейство приложений, которое AI-агенты понимают и контролируют нативно, без хрупкого парсинга скриншотов.*

- [x] **Встроенный MCP-сервер в каждом приложении (опциональный feature `hey-agent/mcp`):**
  - Экспозиция сжатого семантического дерева (поверх `AccessKit` + стабильных `NodeId`/`Key`), состояния виджетов и допустимых действий.
  - Детерминированные инструменты для агента: `inspect_tree`, `click(key)`, `type_text(key, text)`, `dispatch_action`, `render_png` (через `Ui::render_png`), `audit_a11y` (через `Harness::audit`).
- [x] **Безопасный декларативный Generative UI:**
  - Типизированный протокол `UiPatch` / `GenerativeCard` (JSON/RON-схема без исполнения произвольного кода) для рендера динамических карточек, таблиц, графиков и форм подтверждения (human-in-the-loop).
  - Встроенные «примитивы доверия» (источники данных, индикатор уверенности, кнопка мгновенного отката через `App::time_travel`).
- [x] **Агентное самовосстанавливающееся тестирование:**
  - Связка `Recording` (Session Replay) + `hey-agent` для автоматического воспроизведения багов, генерации golden-тестов и починки устаревших UI-сценариев.

### Фаза 15. Сетевой `DisplayList` и многопользовательский UI (`hey-remote`)
*Цель: «телепортация» нативного Rust UI по сети с качеством локального 4K/120 FPS и трафиком в килобайты.*

- [ ] **Дельта-стриминг `DisplayList` (QUIC / WebSocket / SSH):**
  - Бинарная сериализация `DisplayList` и передача только дельт между кадрами (на базе механизма diff из инспектора) + кэш глифов/изображений на клиенте.
  - Headless Rust-приложение работает на сервере (даже без GPU), а тонкий клиент (десктоп или браузер на WASM + WebGPU) рендерит векторный/SDF UI локально с идеальным текстом и без артефактов видеокодека (в отличие от VNC/RDP/WebRTC).
- [ ] **Multiplayer / Collaborative UI поверх MVU:**
  - Синхронизация потока `Msg` (или CRDT-снимков модели) между клиентами с детерминированным разрешением конфликтов.
  - Оверлей совместной работы: живые курсоры, выделения и «нейронные связи» между панелями/окнами (§3.4).

### Фаза 16. Пространственный холст (`InfiniteCanvas`), Live DX и мультиплатформа
*Цель: инструменты уровня Figma/Blender/Unreal прямо из коробки и лучший Developer Experience в Rust.*

- [ ] **Пространственный бесконечный холст (`InfiniteCanvas` + Node-Graph):**
  - Камера (pan/zoom с LOD), пространственный индекс (R-tree / quadtree), кривые Безье-связи, сотни тысяч интерактивных узлов на 120 FPS (связка SDF + MSDF + Vello) — база для нод-редакторов, AI-холстов (`AgentCanvas`), дашбордов и IDE.
- [ ] **Live Hot-Reload и выразительный DX:**
  - Горячая перезагрузка не только `themes.json`, но и WGSL-шейдеров материалов и декларативных лейаутов без перезапуска состояния приложения.
  - Опциональные реактивные сигналы поверх MVU и эргономичный `ui!{}` DSL / proc-macro.
- [ ] **DevTools-студия (эволюция инспектора Ctrl+Shift+F10):**
  - 3D-взрыв слоёв (exploded layer view), тепловая карта перерисовок и overdraw, живой тюнер OKLCH-токенов и пружинной физики, ветвящийся Time-Travel и экспорт полного баг-репорта в один файл `.heyrec` (события + кадры + профиль).
- [ ] **Универсальные таргеты:**
  - Web (`wasm32` + WebGPU + тонкий клиент `hey-remote`), мобильные платформы (iOS/Android), embedded / headless-серверы.

#### Архитектурные решения и порядок реализации (Ф11–Ф16)

РЕШЕНО (Фаза 11 — CPU-эталон для SDF-материалов): **двухуровневый CPU-режим (`MaterialQuality`)**, сохраняющий одновременно скорость и golden-контракт ADR-6:
- `MaterialQuality::Fast` (по умолчанию в интерактивном CPU-бэкенде): быстрый детерминированный fallback — даунскейл box/Kawase blur + tint + аналитический specular-ободок по SDF-фаске, чтобы оставаться в бюджете ≤ 16 мс без GPU.
- `MaterialQuality::Exact` (в `hey-test` и CI): точный программный эталон той же математической формулы SDF-градиента, UV-преломления и RGB-дисперсии, что и в WGSL-шейдере; используется в `parity_materials` (GPU ↔ CPU с допуском ≤ 2/255).

РЕШЕНО (Фаза 15 — транспорт `hey-remote`): **транспорт-независимый бинарный протокол** (`trait RemoteTransport`: дельты `DisplayList`, кэш глифов/изображений, события ввода):
- **Первичный транспорт (v1):** `WebSocket (wss://)` + локальный Unix/Named Pipe и SSH-туннель — работает везде из коробки (браузерный WASM-клиент, десктоп, корпоративные прокси/фаерволы, `ssh -L` без настройки UDP).
- **Второй транспорт (v2, feature `quic`):** `WebTransport (HTTP/3 поверх QUIC)` — единый низколатентный стандарт без head-of-line blocking (отдельные потоки/датаграммы для курсоров и кадров) для десктопа и браузера.

**Оптимальный порядок реализации (не линейный 11→16, а по максимальному эффекту и зависимостям):**

| Порядок | Фаза / этап | Почему именно сейчас | Что разблокирует |
|---|---|---|---|
| **1** | **Фаза 14 (`hey-agent` + MCP)** | Вся база (`AccessKit`, `DisplayList`, `Ui::render_png`, `Harness::audit`, `Recording`, `time_travel`) уже готова; не трогает рендер | Уникальность на рынке сразу + AI-агент сам тестирует следующие графические фазы |
| **2** | **Фаза 11 (`OKLCH` → `hey-materials` → `HDR`)** | Сначала `OKLCH` (база цветов/градиентов), затем Liquid Glass (`Fast`/`Exact`), затем 10-bit HDR | Главный визуальный «вау»-эффект для `gallery` и сайта |
| **3** | **Фаза 12 (`hey-motion` + MSDF/Variable Fonts)** | Пружинная физика опирается на OKLCH-интерполяцию и оживляет блики SDF-материалов | Бесконечный зум текста и layout-морфинг для `InfiniteCanvas` |
| **4** | **Фаза 13 (Tile Damage → 2.5D/3D → Vello)** | Сначала Tile Damage Tracking (возвращает FPS-бюджет после Ф11–Ф12 в 4K), затем `CustomPass`/2.5D и `vello_hybrid` | Стабильные 120 FPS на тяжёлых сценах и сложной векторной графике |
| **5** | **Фаза 16 (`InfiniteCanvas` + Live DX + WASM/WebGPU)** | К этому шагу готовы SDF, MSDF, пружины, Vello и Tile Damage — всё, что нужно для холста и DevTools-студии | Продукты уровня Figma/нод-редакторов и веб-таргет |
| **6** | **Фаза 15 (`hey-remote` + Multiplayer)** | Формат `DisplayList` (с `Material`, `MSDF`, `CustomPass`) уже стабилен — сетевой протокол не придётся ломать | Тонкий десктоп/WASM-клиент для headless Rust-серверов и совместная работа |

---

### Предрелизные фазы экосистемы и стабилизации до v1.0 (Ф17–Ф26, сопоставление с `ROADMAP.md`)

Чтобы связать архитектурные фазы с конкретными минорными релизами на пути к `1.0` (подробные чек-листы — в [ROADMAP.md](ROADMAP.md) и [PLAN_AUDIT_REPORT.md](PLAN_AUDIT_REPORT.md)):

- **Ф17 (`0.3.0`, выпущен):** Linux XDG/GNOME запросы доступности, метрика `first_frame`, гейты `cargo doc` / `cargo package` и автоматический релиз по тегам `v*`.
- **Ф18 (`0.3.1`, в `main`):** десктоп-виджеты для сложных приложений (`Table`, `TreeView`, `MenuBar`, `CommandPalette`, `Splitter`, `NumberInput`, `DatePicker`) и `examples/explorer`.
- **Ф19 (`0.3.2`, в `main`):** виртуализация 100k+ элементов, CPU tile damage tracking (64 px), инкрементальный layout абзацев в `TextArea`, perf-бюджет в CI.
- **Ф20 (`0.3.3`, в `main` кроме ручного QA дикторов):** `Roving` tab index, аудит `KeyboardUnreachable`, polite live-regions (`Role::Status`), системный масштаб текста ОС.
- **Ф21 (`0.3.4`, выпущен):** `#![forbid(unsafe_code)]`, релизная санитизация геометрии (`NaN`/`±Inf`), неблокирующие запросы ОС с тайм-аутом, слои `PushLayer` / `PushTransform` в `hey-draw`, полный layout-морфинг (`Oklab` + `PushLayer`), многоканальный 3-цветный MSDF, пружинные оси вариативных шрифтов, RTL-полировка, перетаскивание вкладок `Dock`, шейпинг сквозь пробелы и `y_offset` в `hey-text`.
- **Ф21.5 (`0.3.5`):** жидкое оптическое слияние SDF-поверхностей `GlassCluster` (`smin` smooth-union на CPU и GPU), перцептивные 2D бикубические градиенты `DrawCmd::MeshGradient` в `Oklab` и общее пространственное световое поле курсора `LightRig`.
- **Ф21.6 (`0.3.6`):** компонентные Container Queries (`View::container_query` внутри `Dock`/`Splitter`), декларативные таймлайны прокрутки (`ScrollTimeline` / `ViewTimeline`), якорное позиционирование оверлеев (`Anchor` с авто-обходом коллизий `flip -> shift -> arrow`) и хореография ухода/каскада (`View::morph_exit`, `Stagger`).
- **Ф21.7 (`0.3.7`):** векторные стейт-машины микро-анимаций иконок `VectorMachine` (`trim_path`, data-binding, *Magic Replace* морфинг иконок), магнитный ореол курсора `MagneticReticle` и процедурный микро-аудио DSP-синтезатор `SoundSynth` (0 байт ассетов, модуляция высоты/громкости от `Motion::velocity()`).
- **Ф21.8 (`0.3.8`):** инкрементальная мемоизация поддеревьев `View::memo(key, deps, build)`, бесконечный пространственный граф узлов `NodeGraph` + `Minimap` (45° фасочные трассы и кривые Безье), многодорожечный `TimelineScrubber`, `DiffView`, многошаговые аккорды клавиш (Keychords) и `OmniBar`.
- **Ф21.9 (`0.3.9`):** потоковый генеративный протокол `A2UI` / `AG-UI` поверх MCP в `hey-agent` (инкрементальный JSONL-стриминг нативных виджетов с пружинным морфингом и Human-in-the-Loop дифф-подтверждением) и интерактивная DevTools-студия по `Ctrl+Shift+F10` (box-model, dirty-tile heatmap, live OKLCH/Spring тюнер с экспортом в `themes.json` и кодогенерация `#[test]` из `App::time_travel`).
- **Ф22 (`0.4.0 – 0.4.5`):** планшетный и стилус-трек (`PointerEvent`, арена жестов, `FlexWrap` + `Grid` + `Percent` в `hey-layout`, классы размеров окна, `OnScreenKeyboard`, `Polyline` + `InkCanvas`, `LowPower` GPU по умолчанию).
- **Ф23 (`0.5.0`):** высокая производительность, отказоустойчивость GPU и данные — горячее восстановление после `Device Lost`, дисковый `PipelineCache`, zero-alloc кадр, SIMD/многопоточные тайлы CPU, квоты декодеров `ResourceLimits`, GPU scissored tile damage, LRU-атласы и фоновый `ImageStore`, OKLCH-градиенты, крейт графиков **`hey-charts`** и векторный экспорт **`hey-export`** (SVG/PDF).
- **Ф24 (`0.6.0`):** безопасная десктоп-интеграция и масштабирование MVU — закалка `McpTcpBridge` (токен, лимиты, роли), `TextInput::sensitive()` + `zeroize` + `content_protected`, изоляция паник и `CancellationToken` в `Command`, типизированный внутренний Drag-and-Drop, `RichText`, `VirtualGrid`, `ColorPicker`, декодер `HVIF` и курсоры, frameless-окна, System Tray, уведомления ОС, `View::map` / `Command::map` и `Command::future`.
- **Ф25 (`0.7.0`):** верификация надёжности, безопасности и DX — гейты `cargo-deny` / `cargo-audit`, расширенный фаззинг всех парсеров, soak-тест на 100k кадров + `p99`/alloc-гейт, «чёрный ящик» багов `.heybug`, лимит памяти `App::time_travel`, симуляция дальтонизма `Harness::audit_vision`, крейт терминала **`hey-term`**, матрица `Docs/QA.md`, macOS в CI.
- **Ф26 (`0.8.0` → `0.9.0` → `1.0.0`):** **API Freeze Candidate** (`0.8.0`), фиксация MSRV, `cargo-semver-checks`, публикация на `crates.io`, RC-стабилизация (`0.9.0`) и выпуск **`1.0.0`**.

---

## 5. Рефакторинг прототипа: карта миграции

| Кусок монолита | Куда переезжает |
|---|---|
| `Arena`, `NodeId`, `Node` | `hey-core` (+generation) |
| `DrawCmd`, clip-stack | `hey-draw` |
| `CpuBackend` | `hey-render-cpu` |
| `GpuBackend`, WGSL, атлас | `hey-render-gpu` |
| `Theme` | `hey-style` |
| `TextInputState`, selection, word boundaries, `EditHistory`, coalescing | `hey-text::TextEditState` (чистая логика, без UI) |
| `Action::*` для текста (KeyHome, DeleteWord…) | внутренние команды `TextEditCommand` + маппинг клавиш в `hey-widgets` |
| `FocusTarget`, `focus_order`, `CycleTab`, `FocusTabEdge` | `hey-widgets::focus` (менеджер фокуса, строится из дерева) |
| `HitBox` | заменяется hit-test по дереву в `hey-layout` |
| `todo_scroll_y`, drag/autoscroll поля | `WidgetStateStore` по `Key` |
| `ApplicationHandler`, `about_to_wait`, мигание каретки | `hey-shell` |
| todo-логика | `examples/todo` |

Порядок: сначала выносим чистые, легко тестируемые части (text edit, arena, draw), затем бэкенды, затем layout/виджеты. После каждого шага — прототип/пример должен продолжать запускаться.

---

## 6. Тестовая стратегия

| Уровень | Что проверяем | Инструмент |
|---|---|---|
| Unit | арена, геометрия (вкл. `NaN`/`±Inf`), `TextEditState`, layout-таблицы, `ResourceLimits` | `cargo test` |
| Property/Fuzz | Unicode-редактирование, арена, MCP JSON-RPC, `UiPatch`, `Theme`, `Recording`, `HVIF`, `COLR` | `proptest`, `cargo-fuzz` |
| Golden | пиксельные эталоны CPU; GPU↔CPU с допуском; симуляция дальтонизма | `hey-test`, `png` |
| Интеграция и Soak | сценарии ввода, fault-injection потери GPU, 100k-кадровый soak-тест (`RSS == const`) | `hey-test` (`Harness`, `TestApp`) |
| Perf & Alloc | среднее и `p99` время кадра/layout, счётчик кучных аллокаций на кадр, размер бинарника | `criterion`, `GlobalAlloc` гейт |
| Security & Supply Chain | запрет `unsafe`, уязвимости зависимостей, совместимость лицензий с `GUIL 1.0`, редактирование секретов | `forbid(unsafe_code)`, `cargo-deny`, `cargo-audit` |
| Ручные | HiDPI 100/125/150/200%, 2 монитора, dark/light, кириллица, IME, экранные дикторы | чек-лист в `Docs/QA.md` |

Золотое правило: изменения рендера без обновления эталонов не мержатся; изменения эталонов требуют ревью.

---

## 7. Риски и меры

| Риск | Вероятность | Мера |
|---|---|---|
| Расхождение CPU/GPU в антиалиасинге | высокая | Единые правила в ADR, golden-тесты с допуском, CPU как эталон |
| Текст: shaping/bidi/IME сложнее ожиданий | высокая | Изолированный layout в `hey-text`, `harfrust`, property/fuzz-тесты и матрица RTL |
| Дрейф API `wgpu`/`winit` | средняя | Пин версий, обновление раз в квартал отдельной задачей |
| Переусложнение (scope creep) | высокая | Вертикальные срезы, обязательный демо-пример на каждую фазу, не-цели из §2 |
| Borrow-checker в коллбэках | средняя | `Msg`-очередь вместо замыканий с захватом `&mut`, арена с ID |
| Потеря GPU (`Device Lost` / TDR / OOM) на лету | средняя | Коллбэки `on_uncaptured_error` / `device_lost`, пересборка атласов или горячий откат на `CpuRenderer` |
| Бомбы декомпрессии и вредоносные входы (PNG/SVG/MCP) | средняя | Строгие `ResourceLimits` + `checked_mul`, токен/лимиты в `McpTcpBridge`, регулярный `cargo-fuzz` |
| Фризы UI из-за внешних процессов ОС или паники воркеров | средняя | Фоновые тайм-ауты ≤ 100 мс для утилит ОС, изоляция паник и `CancellationToken` в `Command` |
| Микрофризы GC/аллокатора и перерасход батареи ноутбука | средняя | Zero-alloc горячий цикл кадра, контроль `p99`, `PowerPreference::LowPower` по умолчанию |
| Производительность при больших списках и ассетах | средняя | Виртуализация 100k+ строк, тайловый damage tracking, LRU-бюджеты атласов и `ImageStore` |
| Один разработчик — bus factor | средняя | ADR, `PLAN_AUDIT_REPORT.md`, автоматические гейты CI и VOS-память проекта |

---

## 8. Вехи и критерии приёмки

| Веха | Содержание | Критерий |
|---|---|---|
| **M0** (конец Ф0) | workspace, CI, монолит собран | CI зелёный |
| **M1** (Ф1–2) | core + draw + CPU headless | golden-тесты проходят, PNG-рендер примера |
| **M2** (Ф3–5) | текст, layout, темы | экран с панелью/табами/кнопками собран без ручных координат |
| **M3** (Ф6–7) | виджеты + публичный API | `examples/todo` полностью на новом API, паритет с прототипом |
| **M4** (Ф8) | GPU-бэкенд | GPU↔CPU golden в допуске, переключение на лету |
| **M5** (Ф9) | IME, a11y, платформы | сквозной QA-чек-лист на Windows/Linux/macOS |
| **M6** (Ф10) | релиз 0.1 → 1.0 | бенчмарки в целях, документация, crates.io |
| **M7** (Ф11) | SDF-материалы, OKLCH, HDR | Liquid Glass / Crystal в `gallery` на 120 FPS, CPU-fallback и APCA-аудит тем |
| **M8** (Ф12) | пружинная физика, MSDF, variable fonts | прерываемые анимации, layout-морфинг по `Key`, бесконечный зум текста |
| **M9** (Ф13) | гибридный рендер + tile damage | Vello-слой и 3D-вьюпорт внутри `DisplayList`, экономия >50% пикселей при частичном обновлении |
| **M10** (Ф14) | AI-Native (`hey-agent` + MCP) | внешний AI-агент проходит сквозной сценарий в приложении через встроенный MCP без скриншотов |
| **M11** (Ф15, After 1.0) | сетевой `DisplayList` (`hey-remote`) | headless-сервер рендерится в удалённом клиенте на 4K/60+ FPS при трафике дельт в килобайты |
| **M12** (Ф16, After 1.0) | `InfiniteCanvas`, DevTools, WASM, плагины `UiPatch` | 50k+ узлов на бесконечном холсте, live-reload шейдеров, веб-демо на WebGPU |
| **M13** (Ф17, `0.3.0`) | Linux native queries, `first_frame`, release workflow | v0.3.0 опубликован через tag-workflow; базовый скриптовый QA на Windows пройден |
| **M14** (Ф18, `0.3.1`) | `Table`, `TreeView`, меню, `CommandPalette`, `DatePicker` | `examples/explorer` собран только из библиотечных виджетов и проходит `Harness::audit` |
| **M15** (Ф19, `0.3.2`) | виртуализация, CPU tile damage, perf-бюджет в CI | таблица 100k строк ≤ 16 мс на CPU в 1080p (~3.9 мс); частичное обновление перерисовывает < 50% пикселей |
| **M16** (Ф20, `0.3.3`) | `Roving` tab index, `KeyboardUnreachable`, live-regions | каждый контрол достижим с клавиатуры по аудиту CI; NVDA озвучивает основные сценарии `explorer` |
| **M17** (Ф21, `0.3.4`) | `forbid(unsafe_code)`, санитизация, `PushLayer`, морфинг, MSDF | 0 неподтверждённых `unsafe`/`.expect()`, v0.3.4 выпущен, все эффекты в `gallery` |
| **M17.5** (Ф21.5, `0.3.5`) | `GlassCluster` SDF smooth-union, 2D `MeshGradient`, `LightRig` | CPU↔GPU паритет жидкого слияния стеклянных контролов и 2D OKLCH mesh-фона в `gallery` |
| **M17.6** (Ф21.6, `0.3.6`) | Container Queries, `ScrollTimeline`, `Anchor`, `morph_exit` + `Stagger` | авто-перестроение карточек в `Splitter`, flip/shift поповеров у краёв и чистое затухание удаляемых ключей |
| **M17.7** (Ф21.7, `0.3.7`) | `VectorMachine` иконки, `MagneticReticle`, DSP `SoundSynth` | детерминированные `trim_path` / Magic Replace переходы и процедурный звук от скорости пружин |
| **M17.8** (Ф21.8, `0.3.8`) | `View::memo`, `NodeGraph` + `Minimap`, `TimelineScrubber`, `DiffView`, Keychords | пропуск 5k неизменённых узлов < 100 мкс (0 аллокаций `View`), интерактивный нод-граф и аккорды клавиш |
| **M17.9** (Ф21.9, `0.3.9`) | стриминг `A2UI` / `AG-UI` в `hey-agent`, Live DevTools Studio | потоковая сборка UI от агента с гейтом подтверждения; экспорт `themes.json` и `#[test]` прямо из `Ctrl+Shift+F10` |
| **M18** (Ф22, `0.4.0–0.4.5`) | тач, перо `InkCanvas`, `FlexWrap`/`Grid`, `LowPower` GPU | `explorer` и `tablet-demo` чисты по `audit` во всех классах размеров и режимах ввода |
| **M19** (Ф23, `0.5.0`) | GPU recovery, zero-alloc, `ResourceLimits`, `hey-charts` | дашборд 60+ FPS (0 кучных аллокаций на частичном кадре), выживание при `Device Lost`, отказ на PNG-бомбах |
| **M20** (Ф24, `0.6.0`) | защищённый MCP, `sensitive`/`zeroize`, DnD, `RichText`, HVIF | `explorer` с плитками и DnD; неавторизованный MCP отклоняется; паника воркера не вешает UI |
| **M21** (Ф25, `0.7.0`) | `cargo-deny`, фаззинг, 100k soak-тест, `.heybug`, `hey-term` | 100k кадров без роста RSS, зелёные гейты безопасности CI, дамп `.heybug` генерирует тест |
| **M22** (Ф26, `0.8.0`) | **API Freeze Candidate**, MSRV, `crates.io` | `cargo-semver-checks` и MSRV зелёные в CI; крейты опубликованы в порядке зависимостей |
| **M23** (`0.9.0`) | Release Candidate (фиксация багов и ручной QA) | закрыт чек-лист `Docs/QA.md`, 0 ломающих изменений в Public-слое |
| **M24** (`1.0.0`) | стабильный Public-слой | два минорных релиза подряд (`0.8.0`, `0.9.0`) без ломающих изменений |

---

## 9. Ближайшие шаги (актуально на 2026-12-14, после релиза `v0.3.4`)

Полный объём релизов и критерии приёмки: [ROADMAP.md](ROADMAP.md); отчёт ревизии плана: [PLAN_AUDIT_REPORT.md](PLAN_AUDIT_REPORT.md).

1. **Реализовать инновационный аддитивный трек `0.3.5–0.3.9` (Ф21.5–Ф21.9) перед `0.4.0`:**
   - `0.3.5`: `GlassCluster` (SDF smooth-union слияние оптических поверхностей), 2D OKLCH `MeshGradient` и световое поле `LightRig`;
   - `0.3.6`: компонентные Container Queries, `ScrollTimeline` / `ViewTimeline`, якорные оверлеи `Anchor` и `morph_exit` + `Stagger`;
   - `0.3.7`: векторные стейт-машины иконок `VectorMachine`, магнитный курсор `MagneticReticle` и процедурный DSP-синтезатор `SoundSynth`;
   - `0.3.8`: мемоизация поддеревьев `View::memo`, бесконечный `NodeGraph` + `Minimap`, `TimelineScrubber`, `DiffView`, Keychords и `OmniBar`;
   - `0.3.9`: стриминговый генеративный протокол `A2UI` / `AG-UI` в `hey-agent` и интерактивная DevTools-студия (`Ctrl+Shift+F10`).
2. **Параллельно закрыть ручной платформенный QA `0.3.x`:** сессии с экранными дикторами (NVDA/Narrator на Windows, Orca на Linux), системный IME, переключение системной темы на лету и проверка Wayland/X11 файловых диалогов и DnD.
3. **Реализовать планшетный и адаптивный трек `0.4.0–0.4.5` (Ф22):** расширить `hey-layout` (`FlexWrap`, `Grid`, `Percent`), внедрить `PointerEvent`, арену жестов, классы размеров окна, `OnScreenKeyboard`, `Polyline`, `InkCanvas` и `LowPower` GPU по умолчанию.
4. **Пройти трек производительности, безопасности и экосистемы `0.5.0–0.7.0` (Ф23–Ф25):** восстановление после `Device Lost`, `PipelineCache`, zero-alloc кадр, `ResourceLimits` декодеров, GPU tile damage, `hey-charts`, `hey-export`, защита `McpTcpBridge`, `sensitive` + `zeroize`, изоляция сбоев `Command`, внутренний DnD, `RichText`, HVIF, `cargo-deny`/`cargo-fuzz`, 100k soak-тест, `.heybug`, `hey-term` и `Docs/QA.md`.
5. **Заморозить API в `0.8.0` и выпустить `1.0.0` (Ф26):** финальное ревью по [API_POLICY.md](API_POLICY.md), `cargo-semver-checks`, фиксация MSRV и публикация на `crates.io`.

---

## 10. Definition of Done (для любой задачи)
- Код соответствует `cargo fmt` и `clippy -D warnings`; `#![forbid(unsafe_code)]` соблюдается (в `hey-shell` каждый FFI-вызов документирован `// SAFETY:`); без `unwrap()/expect()` в библиотечных крейтах.
- Все внешние входы и декодеры проверяют `ResourceLimits` (`checked_mul`) и деградируют с типизированным `Result`, не вызывая OOM или панику на `NaN`/`±Inf`.
- Чувствительные поля (`sensitive`) не попадают открытым текстом в логи, записи реплеев, снапшоты Time-Travel и дерево агента.
- Горячий цикл кадра не деградирует по бюджету времени (`p99`) и числу кучных аллокаций.
- Есть тесты (unit, при работе с парсерами — property/fuzz, при работе с рендером — golden и проверка CPU↔GPU при 100% и ≥150% DPI).
- Публичный API задокументирован (`///` + пример).
- Нет «тихих» ошибок и вечных зависаний: любое фоновое действие имеет тайм-аут/отмену и состояния idle/loading/success/error.
- Заявления «собирается/проходит тесты» делаются только после реального запуска `cargo check` / `cargo test`.
