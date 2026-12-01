// Copyright (c) Vitaly Golik (mjojo)

use hey_core::{Color, Oklch};
use hey_style::{Appearance, Easing, OklchGradient, Theme, Transition};

#[test]
fn generated_oklch_themes_pass_wcag_and_apca_across_all_hues() {
    let modes = [
        Appearance { dark: true, high_contrast: false, reduce_motion: false, text_scale: 100 },
        Appearance { dark: false, high_contrast: false, reduce_motion: false, text_scale: 100 },
        Appearance { dark: true, high_contrast: true, reduce_motion: false, text_scale: 100 },
        Appearance { dark: false, high_contrast: true, reduce_motion: true, text_scale: 125 },
    ];
    for step in 0..12 {
        let hue = step as f32 * 30.0;
        let seed = Oklch::new(0.72, 0.18, hue);
        for (mi, app) in modes.iter().copied().enumerate() {
            let theme = Theme::from_accent_oklch(format!("gen-{step}-{mi}"), "Generated", seed, None, app);
            let wcag = theme.audit_contrast();
            assert!(wcag.is_empty(), "WCAG failed for hue={hue} mode={mi}: {wcag:?}");
            let apca = theme.audit_apca();
            assert!(apca.is_empty(), "APCA failed for hue={hue} mode={mi}: {apca:?}");
            if app.reduce_motion {
                assert_eq!(theme.fast_ms, 0.0);
            }
        }
    }
}

#[test]
fn oklch_gradient_and_transition_preserve_vibrancy() {
    let grad = OklchGradient::two_stop(Color::hex(0x0066FF), Color::hex(0xFFAA00));
    let mid = grad.sample_oklch(0.5);
    assert!(mid.c > 0.12, "midpoint stays vibrant: {mid:?}");

    let mut tr = Transition::new(Oklch::new(0.4, 0.15, 350.0), 100.0, Easing::Linear);
    tr.set(Oklch::new(0.8, 0.15, 10.0));
    tr.tick(50.0);
    // Shortest hue arc from 350 deg to 10 deg passes through 0 deg (not 180 deg!).
    let h = tr.value().h;
    assert!(h <= 5.0 || h >= 355.0, "shortest hue arc expected ~0 deg, got {h}");
}
