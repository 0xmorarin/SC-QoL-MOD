#![windows_subsystem = "windows"]

use sc_qol_core::table::{Table, PUBLIC};
use sc_qol_core::{features, hint_page, run, App, Row};

fn main() {
    run(App {
        name: env!("CARGO_PKG_NAME"),
        menu: vec![Row::Item(&features::FOG), Row::Item(&features::MAP), hint_page()],
        table: Table::built_in(&[PUBLIC]),
        read_keys: None,
    });
}
