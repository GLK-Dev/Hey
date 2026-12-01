// Copyright (c) Vitaly Golik (mjojo)

//! Lazy fallback fonts, system fallback paths and default-ignorable characters in runs.

use hey_text::{layout, system_fallback_paths, Fonts, TextStyle};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts");

#[test]
fn lazy_font_loads_on_first_lookup_and_serves_fallback() {
    let mut f = Fonts::new();
    let onest = f.add_file(format!("{ROOT}/onest/Onest[wght].ttf")).unwrap();
    let mono = f.add_lazy(format!("{ROOT}/jetbrainsmono/JetBrainsMono[wght].ttf"));
    assert!(f.is_loaded(onest));
    assert!(!f.is_loaded(mono));

    // Text fully covered by the first font never touches the lazy one.
    let l = layout(&f, "Привет", &TextStyle::new(vec![onest, mono], 16.0));
    assert!(l.lines[0].glyphs.iter().all(|g| g.font == onest));
    assert!(!f.is_loaded(mono));

    let ch = ('\u{2190}'..'\u{2600}')
        .find(|&c| f.glyph_index(onest, c).is_none() && f.glyph_index(mono, c).is_some())
        .expect("need a character present only in the mono font");
    assert!(f.is_loaded(mono));
    let l = layout(&f, &format!("a{ch}b"), &TextStyle::new(vec![onest, mono], 16.0));
    let fonts: Vec<_> = l.lines[0].glyphs.iter().map(|g| g.font).collect();
    assert_eq!(fonts, [onest, mono, onest]);
    assert!(l.lines[0].glyphs[1].id != 0);
}

#[test]
fn missing_lazy_file_acts_as_empty_font() {
    let mut f = Fonts::new();
    let onest = f.add_file(format!("{ROOT}/onest/Onest[wght].ttf")).unwrap();
    let bad = f.add_lazy(format!("{ROOT}/no-such-font.ttf"));
    assert_eq!(f.glyph_index(bad, 'a'), None);
    assert!(!f.is_loaded(bad));
    assert_eq!(f.advance(bad, 1, 16.0), 0.0);
    assert_eq!(f.bitmap(bad, 1, 16.0).w, 0);
    assert!(f.line_metrics(bad, 10.0).height() > 0.0);
    // The chain still works: the first font's notdef stands in for a missing character.
    assert_eq!(f.pick(&[onest, bad], '\u{4E2D}'), Some((onest, 0)));
    assert!(f.pick(&[bad, onest], 'a').is_some_and(|(id, g)| id == onest && g != 0));
}

#[test]
fn default_ignorables_stay_with_their_base() {
    let mut f = Fonts::new();
    let onest = f.add_file(format!("{ROOT}/onest/Onest[wght].ttf")).unwrap();
    let mono = f.add_file(format!("{ROOT}/jetbrainsmono/JetBrainsMono[wght].ttf")).unwrap();
    // ZWJ, ZWSP, word joiner and VS16 between Latin letters; none may become a separate run or tofu.
    let l = layout(&f, "a\u{200D}b\u{200B}c\u{2060}d\u{FE0F}e", &TextStyle::new(vec![onest, mono], 16.0));
    let g = &l.lines[0].glyphs;
    assert!(g.iter().all(|g| g.font == onest), "{g:?}");
    assert!(g.iter().all(|g| g.id != 0), "{g:?}");
}

#[test]
fn system_fallbacks_cover_cjk_and_emoji_when_installed() {
    let paths = system_fallback_paths();
    assert!(paths.iter().all(|p| p.is_file()));
    let mut f = Fonts::new();
    let onest = f.add_file(format!("{ROOT}/onest/Onest[wght].ttf")).unwrap();
    let ids = f.add_system_fallbacks();
    assert_eq!(ids.len(), paths.len());
    if ids.is_empty() {
        eprintln!("no system fallback fonts installed; skipping coverage checks");
        return;
    }
    let mut chain = vec![onest];
    chain.extend(&ids);
    assert!(ids.iter().all(|&id| !f.is_loaded(id)));
    // Every desktop OS list includes a CJK font; emoji depend on the distribution on Linux.
    let has_cjk = paths.iter().any(|p| {
        let n = p.file_name().unwrap().to_string_lossy().to_lowercase();
        ["msyh", "pingfang", "cjk", "wqy", "droidsansfallback", "hiragino", "simsun", "yugoth", "arial unicode"]
            .iter()
            .any(|k| n.contains(k))
    });
    if has_cjk {
        let (font, glyph) = f.pick(&chain, '\u{4E2D}').unwrap();
        assert!(font != onest && glyph != 0, "中 not covered");
        let l = layout(&f, "Hi 中文", &TextStyle::new(chain.clone(), 16.0));
        assert!(l.lines[0].glyphs.iter().all(|g| g.id != 0), "{:?}", l.lines[0].glyphs);
    }
    if cfg!(windows) && paths.iter().any(|p| p.ends_with("seguiemj.ttf")) {
        let (font, glyph) = f.pick(&chain, '\u{1F600}').unwrap();
        assert!(font != onest && glyph != 0, "emoji not covered");
        let b = f.bitmap(font, glyph, 24.0);
        assert!(b.w > 0 && b.h > 0, "emoji has no outline");
    }
}
