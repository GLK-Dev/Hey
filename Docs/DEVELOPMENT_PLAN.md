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
│  ├─ hey-core/        # Arena, NodeId(gen), Key, Rect/Size/Color, события, Action-шина, без зависимостей от ОС/GPU
│  ├─ hey-layout/      # Layout (свой простой flex → затем taffy), hit-test
│  ├─ hey-text/        # шрифты, shaping, перенос строк, метрики, TextEditState (каретка/выделение/undo)
│  ├─ hey-style/       # Theme, токены, StyleId, WidgetState, анимируемые значения
│  ├─ hey-widgets/     # Button, Tabs, TextInput, List ... (генерируют DrawCmd)
│  ├─ hey-draw/        # DrawCmd, DisplayList, trait UiRenderer, clip-stack, общая геометрия
│  ├─ hey-render-cpu/  # tiny-skia/свой растеризатор + fontdue
│  ├─ hey-render-gpu/  # wgpu, WGSL, атлас, батчинг
│  ├─ hey-shell/       # winit-интеграция: окно, цикл, DPI, курсоры, clipboard, IME
│  └─ hey-test/        # headless-раннер, golden-скриншоты, симуляция ввода
├─ examples/           # counter, todo, gallery, text_editor
├─ assets/             # шрифты, иконки
└─ Docs/
```
Правило зависимостей: `core` ← `layout/style/text/draw` ← `widgets` ← `shell`. `hey-core`, `hey-layout`, `hey-draw`, `hey-widgets` **не зависят** от `winit`, `wgpu`, `tiny-skia`.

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
- [x] `DrawCmd`: `Rect{fill,border,chamfer,shadow}` (срез 45° вместо радиусов, см. 3.4), `Line`, `Text`/`GlyphRun`, `Image`, `ClipPush/Pop`, `Opacity/Layer` (позже).
- [x] `DisplayList` + clip-stack, валидация парности Push/Pop.
- [x] `trait UiRenderer { render(&mut self, &DisplayList, Viewport); resize; }`.
- [x] `CpuRenderer`: скругления, рамки, тени, clip, антиалиасинг по правилам из ADR (рамка центрируется на границе), вывод в `softbuffer`.
- [x] Экспорт кадра в PNG; **headless-рендер без окна** для тестов.
- [x] Golden-тесты: набор эталонных кадров (rect, chamfer, border, shadow, clip; text).

### Фаза 3. Текст (`hey-text`) (3–4 Н)
- [x] Загрузка шрифтов, fallback-цепочка, кэш метрик.
- [x] Layout текста: измерение, перенос строк, выравнивание, многострочность, обрезка с «…».
- [x] Выделить **чистую модель редактирования** `TextEditState` (текст, каретка, выделение, границы слов/графем, undo/redo с коалесингом, clipboard-trait) из прототипа — без зависимостей от UI. Покрыть property-тестами (Unicode, кириллица, эмодзи, комбинируемые символы).
- [x] Курсор по графемам (`unicode-segmentation`), границы слов (`unicode-segmentation`/UAX#29) вместо самодельных.
- [x] Spike: `cosmic-text` as a replacement for fontdue (shaping, bidi) — `tests/cosmic_spike.rs`; decision in ADR-8: adopt when complex scripts are needed, migration inside `hey-text` only. [ ] migration — later.

### Фаза 4. Layout и hit-test (`hey-layout`) (3 Н)
- [x] Контейнеры: `Row`, `Column`, `Stack`, `Spacer`; `gap`, `padding`, `margin`, `align`, `justify`, `flex-grow/shrink`, min/max size.
- [x] Двухпроходный алгоритм (measure → arrange), кэш по dirty-флагам. (память измерений на проход + dirty-флаг целого дерева; покузловой кэш между кадрами — позже)
- [x] Hit-test по дереву с учётом clip и скролла (вместо ручных `HitBox`), z-порядок, popup-слои.
- [x] Скролл-контейнеры (вертикальный/горизонтальный): сдвиг, кламп, `scroll_by`. [ ] инерция, скроллбар-виджет — позже.
- [x] Спайк `taffy` (ADR-7): на сценарии Row+gap+grow результаты совпадают с нашими (`tests/taffy_spike.rs`, taffy — только dev-зависимость). Решение: оставляем свой flex; taffy — эталон для сверки, миграция при появлении grid/wrap. Бенчмарк — [ ] позже.
- [x] Тесты layout (таблица «вход → Rect»).

### Фаза 5. Стили и темы (`hey-style`) (2 Н)
- [x] `Theme` (hey-style): палитра, фаски, фокус, моушн, шрифты, терминал; встроенные industrial-dark/night-ops/zeta-remastered из `design/tokens/themes.json`, `light()`, `compact()`. Типографические размеры — [ ] позже.
- [x] `WidgetState` (битовые флаги) и `Variant` (Primary/Secondary/Danger), `Theme::button_bg/fg`.
- [~] Загрузка темы: `Theme::from_json` готова (формат themes.json, вместо RON/TOML); чтение с диска и hot-reload — [ ].
- [~] `Transition<T>` (f32, Color) + `Easing` (cubic-bezier) готовы; тик-источник для `request_redraw` — [ ].

### Фаза 6. Виджеты (`hey-widgets`) (5–6 Н)
Порядок и критерии (каждый — API, состояния, клавиатура, a11y-роль, golden-тест, пример):
1. [x] Label, Button (`normal→hovered→pressed`, активация Enter/Space).
2. [x] Panel / WindowFrame (рамка не «съедает» контент: `border_width` входит в padding).
3. [x] Tabs (слияние активного таба с рамкой панели, навигация ←/→/Home/End, фокус-рамка).
4. [x] TextInput + TextArea (скролл, drag, двойной клик, Esc)
5. [~] List (виртуализация, выбор, клавиши, колесо, индикатор — готово; TODO: ScrollView-контейнер, ключи элементов, drag скроллбара)
6. [x] Checkbox, Radio (RadioGroup), Toggle, Slider (мышь+drag+клавиши), ProgressBar.
7. [x] Dropdown/ComboBox, Menu/ContextMenu, Tooltip, Modal — через отдельный **overlay-слой** (z-порядок, закрытие по Esc/клику вне).
8. [x] Реализовать **focus manager** на уровне фреймворка: порядок фокуса строится из дерева (замена ручного `focus_order`), focus trap для модалок.

### Фаза 7. Reconcile и API приложения (`hey-shell`, фасад `hey-ui`) (3 Н)
- [x] Диффинг дерева по `Key`: сохранение локального состояния виджетов между пересборками.
- [x] Публичный API: `App::new(model).update(fn).view(fn).theme(...).run()`; `Command`/`Task` для фоновых задач (каналы → `Msg`), состояния idle/loading/success/error.
- [x] Интеграция `winit`: [x] `ApplicationHandler` + трансляция ввода в `UiEvent` (мышь, колесо, клавиши, текст, IME, фокус), `ShellApp::event`; осталось: ControlFlow (Wait/WaitUntil), курсоры, мульти-окна (позже), Drag-and-drop файлов, системный clipboard (`arboard`), диалоги файлов (`rfd`).
- [x] Примеры: `counter`, `todo` (повторяет прототип на новом API), `gallery`.

### Фаза 8. GPU-бэкенд (`hey-render-gpu`) (4–5 Н)
- [x] Окно через wgpu `Surface` в `hey-shell`: lost/outdated/resize, `Fifo`, адаптер по `compatible_surface`, non-sRGB формат, fallback на CPU при ошибке. [x] окклюзия/сворачивание (`WindowEvent::Occluded`, нулевой размер — кадр пропускается) и `present_mode` из конфига (`App::vsync`, `HEY_VSYNC=0|1`; без vsync — Mailbox → Immediate → Fifo).
- [x] Instanced SDF-пайплайн (rect/chamfer/border/shadow/line), `bytemuck` + проверка размера инстанса (64 B), единый буфер инстансов. [ ] ring-буферы — позже.
- [x] Атлас глифов (R8 1024², shelf-упаковка, кэш по (шрифт, глиф, размер), сброс страницы при переполнении, `textureLoad` без фильтрации). [ ] LRU-вытеснение, несколько страниц, подпиксельное позиционирование, SDF/MSDF-вариант для масштабирования (опционально).
- [x] Батчинг по scissor (смежные команды с одним клипом = один draw). [ ] минимизация смен текстур — вместе с атласом.
- [x] Изображения: `hey-draw::ImageStore` (RGBA, id = индекс), `DrawCmd::Image` на CPU (эталон) и GPU (текстура на изображение, nearest, целочисленная выборка — пиксель-в-пиксель). [x] SVG-иконки: крейт `hey-icons` (`resvg`, `rasterize`/`add_svg` → straight-alpha RGBA в `ImageStore`, опциональный tint). [x] `IconCache`: именованные SVG, кэш (имя, физ. размер, tint) → `ImageId`, перерастеризация при смене масштаба. [x] Виджет `Icon` (`Env::icons: IconHost`, `ShellApp::images()`, шелл перезагружает хранилище в рендерер при смене `Arc`). [ ] Упаковка в один атлас (нужны под-прямоугольники в `DrawCmd::Image`), фильтрация/9-slice.
- [x] Golden-сравнение GPU↔CPU с допуском: `crates/hey-render-gpu/tests/parity.rs`, фигуры совпадают с точностью ≤ 1/255 на канал. текст и изображения совпадают пиксель-в-пиксель (`parity_text`, `parity_image`).
- [x] Рантайм-переключение CPU↔GPU: [x] флаг запуска `HEY_RENDERER=cpu|gpu` (по умолчанию GPU с fallback на CPU), [x] горячая клавиша Ctrl+Shift+F12 (пересоздаёт поверхность окна; при сбое GPU остаётся CPU).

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
- [~] `cargo doc`, гайд «Начало работы», Cookbook, API-ревью, semver-политика, CHANGELOG. Done: `cargo doc` без предупреждений, `Docs/GETTING_STARTED.md`, `Docs/COOKBOOK.md`, `Docs/API_POLICY.md` (semver + чеклист), `CHANGELOG.md`. Deferred: фактический API-ревью по чеклисту (`#[non_exhaustive]`, типизированные ошибки, docs на всех pub-элементах).
- [~] Лицензия, публикация на crates.io (`0.1` → `0.x` → `1.0`). Done: `LICENSE.md` (GUIL 1.0, non-commercial; was MIT), package metadata (description, repository, keywords), path deps with versions, assets embedded inside crates (`hey-text/assets` font, `hey-style/assets/themes.json`, sync tests vs `design/`), `cargo package -p hey-core` verified. Deferred: actual `cargo publish` in dependency order (needs owner approval), API review before 0.2.

Release plan after 0.2.1 (0.3.0 to 1.0, with goals and acceptance criteria): `Docs/ROADMAP.md`.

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
  - Автоматический плавный морфинг `Rect`, фаски `chamfer`, цвета и прозрачности при перемещении узла между контейнерами по общему `Key` в `Reconcile`.
  - Status: position done (`View::morph`, also across parents); size, chamfer, colour and opacity are open.
  - Planned: 0.7.0 (see `Docs/ROADMAP.md`).
- [~] **MSDF/SDF-глифы и вариативные шрифты (Variable Fonts) на GPU:**
  - Многоканальные SDF-глифы для бесконечного зума и плавных анимаций масштаба/поворота текста без перерастеризации атласа.
  - Поддержка осей вариативных шрифтов (`wght`, `wdth`, `opsz`, `slnt`) с привязкой к пружинной физике, ховеру, скорости скролла и ширине контейнера.
  - Status: single-channel SDF glyphs (`Fonts::sdf`, GPU SDF text from 48 px, `GpuRenderer::set_sdf_text`) and variable-font instances (`Fonts::axes`, `Fonts::add_instance`) done; multi-channel MSDF and binding axes to springs/hover/scroll are open.
  - Planned: 0.7.0 (see `Docs/ROADMAP.md`).

### Фаза 13. Гибридный рендер-стек: SDF + Compute Vector + 2.5D/3D и Tile Damage Tracking
*Цель: один `DisplayList` обслуживает и лёгкие UI-виджеты, и сложнейшую векторную/3D-графику на 120–240 FPS.*

- [ ] **Трёхуровневый рендер-пайплайн за единым `UiRenderer`:**
  - *Fast Path:* текущий instanced SDF-пайплайн для стандартных UI-примитивов (минимум draw calls).
  - *Rich Vector Path:* опциональный бэкенд/слой на базе `vello` / `vello_hybrid` (GPU compute shaders) для произвольных кривых Безье, сложных SVG, графиков и CAD-элементов.
  - *2.5D/3D Spatial & Custom Viewport Layer:* перспективные 2.5D-трансформации карточек (tilt, глубина, z-тени) и `DrawCmd::CustomPass` / `Scene3D` для бесшовного встраивания пользовательских `wgpu`-вьюпортов (3D-сцены, графики на миллионы точек, видео) с общим клиппингом и оверлеями.
- [ ] **Tile-based Dirty-Rect & Damage Tracking:**
  - Разбиение кадра на тайлы с кэшированием неизменившихся участков и частичным рендером/композитингом (радикальная экономия CPU/GPU и батареи на 4K/HiDPI).
  - Planned: 0.5.0 (see `Docs/ROADMAP.md`); the three-tier pipeline above comes after 1.0.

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
| Unit | арена, геометрия, TextEditState, layout-таблицы | `cargo test` |
| Property/Fuzz | Unicode-редактирование, undo/redo-инварианты (`undo∘redo = id`), арена | `proptest`, `cargo-fuzz` |
| Golden | пиксельные эталоны CPU; GPU↔CPU с допуском | `hey-test`, `image` |
| Интеграция | сценарии ввода на headless-раннере | `hey-test` |
| Perf | бенчмарки кадров/layout | `criterion` |
| Ручные | HiDPI 100/125/150/200%, 2 монитора, dark/light, кириллица, IME | чек-лист в `Docs/QA.md` |

Золотое правило: изменения рендера без обновления эталонов не мержатся; изменения эталонов требуют ревью.

---

## 7. Риски и меры

| Риск | Вероятность | Мера |
|---|---|---|
| Расхождение CPU/GPU в антиалиасинге | высокая | Единые правила в ADR, golden-тесты с допуском, CPU как эталон |
| Текст: shaping/bidi/IME сложнее ожиданий | высокая | Ранний спайк `cosmic-text`, текстовый layout изолирован в `hey-text` |
| Дрейф API `wgpu`/`winit` | средняя | Пин версий, обновление раз в квартал отдельной задачей |
| Переусложнение (scope creep) | высокая | Вертикальные срезы, обязательный демо-пример на каждую фазу, не-цели из §2 |
| Borrow-checker в коллбэках | средняя | `Msg`-очередь вместо замыканий с захватом `&mut`, арена с ID |
| Surface lost / ресайз / сворачивание на GPU | средняя | Централизованный recreate-путь, тесты ресайза, fallback на CPU |
| Производительность при больших списках | средняя | Виртуализация списка, dirty-tracking layout, батчинг |
| Один разработчик — bus factor | средняя | ADR, документация, CI с первого дня |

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
| **M11** (Ф15) | сетевой `DisplayList` (`hey-remote`) | headless-сервер рендерится в удалённом клиенте на 4K/60+ FPS при трафике дельт в килобайты |
| **M12** (Ф16) | `InfiniteCanvas`, DevTools, WASM | 50k+ узлов на бесконечном холсте, live-reload шейдеров, веб-демо на WebGPU |
| **M13** (Ф17) | Linux QA, native queries, release workflow | Ubuntu QA checklist passes; v0.3.0 published by the tag workflow |
| **M14** (Ф18) | `Table`, `TreeView`, menus, command palette | `examples/explorer` built only from library widgets, clean audit |
| **M15** (Ф19) | virtualization, tile damage, perf budget in CI | 100k-row table at 16 ms or less on CPU at 1080p; partial updates repaint under 50% of pixels |
| **M16** (Ф20) | roving tab index, screen reader QA | NVDA session completes `examples/explorer` |
| **M17** (Ф21) | morph, MSDF, RTL and dock polish | every item covered by a test and shown in `gallery` |
**| **M18** (Ф22) | API freeze candidate, crates.io | `cargo-semver-checks` green, crates published |
**| **LastM** (1.0) | stable Public tier | two minor releases without breaking changes |

---

## 9. Next steps (0.3.0)

Full scope and acceptance: `Docs/ROADMAP.md`, "Release plan after 0.2.1".

1. Ubuntu manual QA (GNOME Wayland and X11): file dialogs, drag and drop, clipboard, multi-window, ibus IME, `auto_theme`; record results in `Docs/ROADMAP.md`.
2. Windows manual QA: dark title bar on a light OS theme, Ctrl+Shift+F12, minimize/restore, `HEY_VSYNC=0`, IME, Narrator/NVDA smoke test.
3. Linux high contrast and reduced motion from the XDG portal (`org.freedesktop.appearance`) and GNOME `enable-animations`.
4. First-frame marker in `Runtime::stats`; Linux cold start and idle numbers.
5. CI: `cargo doc` warnings gate and `cargo package` dry run; a release workflow on `v*` tags with notes from `CHANGELOG.md`.
6. Document macOS as unsupported until hardware is available; cut v0.3.0 through the workflow.

---

## 10. Definition of Done (для любой задачи)
- Код соответствует `cargo fmt` и `clippy -D warnings`; без `unwrap()/expect()` в библиотечных крейтах (допустимо в тестах).
- Есть тесты (unit и, где применимо, golden).
- Публичный API задокументирован (`///` + пример).
- Поведение проверено на CPU и GPU бэкендах, при 100% и ≥150% DPI.
- Нет «тихих» ошибок: любое асинхронное действие имеет состояния idle/loading/success/error.
- Заявления «собирается/проходит тесты» делаются только после реального запуска `cargo check` / `cargo test`.
