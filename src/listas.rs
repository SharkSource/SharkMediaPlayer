//! Listas de reprodução em arquivos M3U, que outros players também abrem.

use std::path::{Component, Path, PathBuf};
use std::{fs, io};

/// Os arquivos de uma lista, na ordem. Endereços da internet são ignorados: o app só abre os que o usuário digita.
pub fn ler(lista: &Path) -> io::Result<Vec<PathBuf>> {
    let b = fs::read(lista)?;
    Ok(interpretar(&texto(&b), lista.parent().unwrap_or(Path::new(""))))
}

/// `.m3u8` é UTF-8; um `.m3u` antigo pode estar em Latin-1.
fn texto(b: &[u8]) -> String {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(t) => t.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

fn interpretar(t: &str, pasta: &Path) -> Vec<PathBuf> {
    t.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.contains("://"))
        .map(|l| arrumar(&pasta.join(l)))
        .collect()
}

/// Resolve `.` e `..` sem consultar o disco, que pode estar desligado.
fn arrumar(p: &Path) -> PathBuf {
    let mut r = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => _ = r.pop(),
            c => r.push(c),
        }
    }
    r
}

/// Título, duração em segundos e caminho de cada item.
pub fn escrever<'a>(itens: impl IntoIterator<Item = (&'a str, f64, &'a Path)>) -> String {
    let mut t = String::from("#EXTM3U\n");
    for (nome, segundos, caminho) in itens {
        let nome = nome.replace(['\r', '\n'], " ");
        t += &format!("#EXTINF:{},{nome}\n{}\n", segundos.round() as i64, caminho.display());
    }
    t
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn caminhos() {
        let t = "#EXTM3U\r\n#EXTINF:3,Um\r\num.mp3\r\n\r\n..\\b\\dois.flac\r\nhttp://x/y.mp3\r\nE:\\tres.wav\r\n";
        assert_eq!(
            interpretar(t, Path::new("C:\\a")),
            ["C:\\a\\um.mp3", "C:\\b\\dois.flac", "E:\\tres.wav"].map(PathBuf::from)
        );
    }

    #[test]
    fn ida_e_volta() {
        let p = Path::new("C:\\Músicas\\Ação.mp3");
        let t = escrever([("Ação\nboa", 12.6, p)]);
        assert!(t.contains("#EXTINF:13,Ação boa\n"));
        assert_eq!(interpretar(&t, Path::new("D:\\")), [p]);
        assert_eq!(texto(b"A\xE7\xE3o.mp3"), "Ação.mp3");
    }
}
