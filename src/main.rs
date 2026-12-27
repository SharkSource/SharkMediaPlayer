#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)] // o executável se chama SharkMediaPlayer

mod capas;
mod sistema;
mod ui;

fn main() -> windows_core::Result<()> {
    ui::abrir()
}
