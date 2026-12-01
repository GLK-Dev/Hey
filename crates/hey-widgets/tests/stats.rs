// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{MsgSink, Size};
use hey_layout::Style;
use hey_style::Theme;
use hey_text::Fonts;
use hey_widgets::{FrameStats, Label, Ui};

fn ui() -> Ui<()> {
    let mut f = Fonts::new();
    let onest = f.add_file(concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf")).unwrap();
    Ui::new(Theme::dark(), std::sync::Arc::new(f), vec![onest], MsgSink::new())
}

#[test]
fn stats_describe_the_last_paint() {
    let mut ui = ui();
    assert_eq!(ui.stats(), FrameStats::default());
    let root = ui.root();
    let col = ui.add_container(root, Style::column());
    Label::add(&mut ui, col, "Hello");
    Label::add(&mut ui, col, "World");
    let list = ui.paint(Size::new(200.0, 100.0));
    let s = ui.stats();
    assert_eq!(s.frames, 1);
    assert_eq!(s.cmds, list.counts());
    assert_eq!(s.cmds.total(), list.len());
    assert!(s.cmds.texts >= 2 && s.cmds.glyphs >= 10, "{s:?}");
    assert!(s.widgets >= 2, "{s:?}");
    assert!(s.paint >= s.layout);
    ui.paint(Size::new(200.0, 100.0));
    assert_eq!(ui.stats().frames, 2);
}
