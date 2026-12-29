#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)] // o executável se chama SharkMediaPlayer

mod capas;
mod cor;
mod sistema;
mod ui;

fn main() -> windows_core::Result<()> {
    if nucleo::atualizacao::comecar() {
        return Ok(());
    }
    nucleo::atualizacao::vigiar();
    ui::abrir()
}
