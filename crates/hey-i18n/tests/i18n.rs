use hey_i18n::{direction_of, first_weekday, format_date, format_number, month_names, parse_number, weekday_names, Arg, Direction, I18n};

#[test]
fn numbers_parse_back_in_every_locale() {
    for loc in ["en", "ru", "de", "fr", "ar"] {
        for n in [0.0, -1.5, 1234567.25, -0.25] {
            let text = format_number(loc, n, 2);
            assert_eq!(parse_number(loc, &text), Some(n), "{loc}: {text}");
        }
    }
    assert_eq!(parse_number("ru", "3,5"), Some(3.5));
    assert_eq!(parse_number("ru", "\u{2212}7"), Some(-7.0));
    assert_eq!(parse_number("de", "1.000"), Some(1000.0), "a dot groups digits in German");
    assert_eq!(parse_number("en", "+42"), Some(42.0));
    for bad in ["", "-", "1-2", "abc", "1,2,3.4.5", "."] {
        assert_eq!(parse_number("en", bad), None, "{bad:?}");
    }
}

#[test]
fn calendars_know_their_first_day_and_names() {
    assert_eq!(first_weekday("en-US"), 6);
    assert_eq!(first_weekday("en"), 6);
    assert_eq!(first_weekday("en-GB"), 0);
    assert_eq!(first_weekday("ru"), 0);
    assert_eq!(first_weekday("ar-EG"), 5);
    assert_eq!(first_weekday("he"), 6);
    assert_eq!(month_names("ru")[2], "Март");
    assert_eq!(month_names("xx")[11], "December");
    assert_eq!(weekday_names("de")[0], "Mo");
}

fn sample() -> I18n {
    let mut i = I18n::new("en");
    i.add_ftl(
        "en",
        "hello = Hello\ngreet = Hi, { $name }!\nonly-en = English only\nitems = { $n ->\n    [one] { $n } item\n   *[other] { $n } items\n}\n",
    )
    .unwrap();
    i.add_ftl("ru", "hello = Привет\ngreet = Привет, { $name }!\n").unwrap();
    i
}

#[test]
fn translates_with_fallback_chain() {
    let mut i = sample();
    assert_eq!(i.tr("hello"), "Hello");
    i.set_locale("ru-RU");
    assert_eq!(i.tr("hello"), "Привет"); // region falls back to the language bundle
    assert_eq!(i.tr("only-en"), "English only"); // missing in ru -> default locale
    assert_eq!(i.tr("nope"), "nope"); // missing everywhere -> key
    assert_eq!(i.tr_args("greet", &[("name", Arg::from("Vit"))]), "Привет, Vit!");
}

#[test]
fn plural_selectors_work() {
    let i = sample();
    assert_eq!(i.tr_args("items", &[("n", Arg::from(1i64))]), "1 item");
    assert_eq!(i.tr_args("items", &[("n", Arg::from(5i64))]), "5 items");
}

#[test]
fn rejects_bad_input() {
    let mut i = I18n::new("en");
    assert!(i.add_ftl("en", "broken = { $").is_err());
    assert!(i.add_ftl("not a locale!!", "a = b").is_err());
}

#[test]
fn numbers_and_dates_follow_locale() {
    assert_eq!(format_number("en-US", 1234567.891, 2), "1,234,567.89");
    assert_eq!(format_number("ru", 1234567.891, 2), "1\u{a0}234\u{a0}567,89");
    assert_eq!(format_number("de", -1234.5, 1), "-1.234,5");
    assert_eq!(format_number("en", -0.0001, 2), "0.00");
    assert_eq!(format_number("en", 999.0, 0), "999");
    assert_eq!(format_date("en-US", 2026, 3, 7), "03/07/2026");
    assert_eq!(format_date("en-GB", 2026, 3, 7), "07/03/2026");
    assert_eq!(format_date("ru", 2026, 3, 7), "07.03.2026");
    assert_eq!(format_date("ja", 2026, 3, 7), "2026-03-07");
}

#[test]
fn rtl_detection() {
    assert_eq!(direction_of("ar-EG"), Direction::Rtl);
    assert_eq!(direction_of("he"), Direction::Rtl);
    assert_eq!(direction_of("ru"), Direction::Ltr);
    let mut i = sample();
    i.set_locale("ar");
    assert_eq!(i.direction(), Direction::Rtl);
}

#[test]
fn pseudo_locale_expands_and_brackets() {
    assert_eq!(hey_i18n::pseudo_localize("Save"), "[Šàʋé ~~]");
    assert_eq!(hey_i18n::pseudo_localize(""), "[]");
    let mut i = sample().pseudo();
    assert!(i.is_pseudo());
    let plain = {
        let mut p = sample();
        p.set_pseudo(false);
        p.tr("hello")
    };
    let fake = i.tr("hello");
    assert!(fake.starts_with('[') && fake.ends_with(']'));
    assert!(fake.chars().count() as f32 >= plain.chars().count() as f32 * 1.4);
    assert_eq!(i.tr("no-such-key"), "no-such-key", "missing keys stay visible");
    i.set_pseudo(false);
    assert_eq!(i.tr("hello"), plain);
}
