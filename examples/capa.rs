//! Procura a capa de um álbum na internet: `cargo run --example capa -- <artista> <álbum>`.
fn main() {
    let mut a = std::env::args().skip(1);
    let (artista, album) = (a.next().expect("artista"), a.next().expect("álbum"));
    match nucleo::rede::capa(&artista, &album) {
        Some(b) => println!("{} bytes", b.len()),
        None => println!("sem capa"),
    }
}
