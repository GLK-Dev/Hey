// Copyright (c) Vitaly Golik (mjojo)

//! Runs the explorer on the real disk, starting in the home folder.

use explorer::fs::RealFs;
use explorer::{update, view, Model};
use hey_shell::App;
use hey_widgets::Date;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let start = home.or_else(|| std::env::current_dir().ok()).unwrap_or_else(|| PathBuf::from("."));
    let days = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0);
    let model = Model::new(Arc::new(RealFs), start, Date::from_days_since_epoch(days as i64));
    let font = concat!(env!("CARGO_MANIFEST_DIR"), "/../../design/fonts/onest/Onest[wght].ttf");
    if let Err(e) = App::new(model).update(update).view(view).font(font).title("Hey — explorer").run() {
        eprintln!("error: {e}");
    }
}
