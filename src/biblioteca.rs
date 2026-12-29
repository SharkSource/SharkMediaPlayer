//! As músicas e os vídeos das pastas do usuário, com o que as tags dizem deles.

use crate::{casca, dados};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{Accessor, ItemKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;
use std::{fs, io};

const MUSICAS: [&str; 12] = [
    "mp3", "flac", "m4a", "aac", "wav", "wma", "ogg", "oga", "opus", "aif", "aiff", "ac3",
];
const VIDEOS: [&str; 15] = [
    "mp4", "mkv", "avi", "mov", "wmv", "m4v", "webm", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp", "3g2", "asf",
];
/// `OFFLINE`, `RECALL_ON_OPEN` e `RECALL_ON_DATA_ACCESS`.
const NA_NUVEM: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
/// Pastas dentro de pastas além disto são um laço, não uma coleção.
const FUNDO: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tipo {
    Musica,
    Video,
}

pub fn tipo(p: &Path) -> Option<Tipo> {
    let e = p.extension()?.to_str()?.to_ascii_lowercase();
    if MUSICAS.contains(&e.as_str()) {
        Some(Tipo::Musica)
    } else if VIDEOS.contains(&e.as_str()) {
        Some(Tipo::Video)
    } else {
        None
    }
}

pub fn extensoes() -> impl Iterator<Item = &'static str> {
    MUSICAS.into_iter().chain(VIDEOS)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Faixa {
    pub caminho: PathBuf,
    pub tipo: Tipo,
    pub titulo: String,
    pub artista: String,
    pub album: String,
    /// De quem é o álbum, que pode ter faixas de vários artistas.
    pub dono: String,
    pub genero: String,
    pub ano: Option<u32>,
    pub disco: u32,
    pub numero: u32,
    /// Zero quando não se sabe.
    pub segundos: f64,
    /// Data e tamanho do arquivo quando foi lido.
    pub marca: (u64, u64),
}

impl Faixa {
    /// Algo a tocar da internet. O nome é o do arquivo no endereço, ou o do servidor.
    pub fn da_internet(url: &str) -> Option<Self> {
        let caminho = PathBuf::from(url.trim());
        if !endereco(&caminho) {
            return None;
        }
        let sem_pedido = url.trim().split(['?', '#']).next()?;
        let mut partes = sem_pedido.split_once("://")?.1.split('/');
        let servidor = partes.next()?.rsplit('@').next()?.to_string();
        let arquivo = partes.next_back().filter(|n| !n.is_empty());
        Some(Self {
            // Sem extensão conhecida, a tela preta de um vídeo só com som é melhor que um vídeo sem imagem.
            tipo: arquivo.and_then(|n| tipo(Path::new(n))).unwrap_or(Tipo::Video),
            titulo: arquivo.map_or_else(|| servidor.clone(), str::to_string),
            artista: servidor.clone(),
            album: String::new(),
            dono: servidor,
            genero: String::new(),
            ano: None,
            disco: 0,
            numero: 0,
            segundos: 0.0,
            marca: (0, 0),
            caminho,
        })
    }

    /// Lê as tags. Um arquivo sem elas, ou com defeito, fica com o próprio nome.
    pub fn ler(caminho: &Path) -> Option<Self> {
        let tipo = tipo(caminho)?;
        let mut f = Self {
            caminho: caminho.to_path_buf(),
            tipo,
            titulo: caminho.file_stem()?.to_string_lossy().into_owned(),
            artista: String::new(),
            album: String::new(),
            dono: String::new(),
            genero: String::new(),
            ano: None,
            disco: 0,
            numero: 0,
            segundos: 0.0,
            marca: marca(caminho).ok()?,
        };
        if na_nuvem(caminho) {
            // Sem data, as tags são lidas na próxima vez, quando o arquivo já pode estar aqui.
            f.marca.0 = 0;
            return Some(f);
        }
        let Ok(a) = lofty::read_from_path(caminho) else {
            f.segundos = casca::duracao(caminho).unwrap_or(0.0);
            return Some(f);
        };
        f.segundos = a.properties().duration().as_secs_f64();
        if let Some(t) = a.primary_tag().or_else(|| a.first_tag()) {
            let limpo = |v: Option<&str>| v.unwrap_or_default().trim().to_string();
            let titulo = limpo(t.title().as_deref());
            if !titulo.is_empty() {
                f.titulo = titulo;
            }
            f.artista = limpo(t.artist().as_deref());
            f.album = limpo(t.album().as_deref());
            f.genero = limpo(t.genre().as_deref());
            f.dono = limpo(t.get_string(ItemKey::AlbumArtist));
            f.numero = t.track().unwrap_or(0);
            f.disco = t.disk().unwrap_or(0);
            f.ano = [ItemKey::RecordingDate, ItemKey::Year]
                .into_iter()
                .filter_map(|k| t.get_string(k))
                .find_map(|s| s.get(..4)?.parse().ok());
        }
        if f.dono.is_empty() {
            f.dono.clone_from(&f.artista);
        }
        Some(f)
    }
}

/// Se é um endereço da internet, e não um arquivo.
pub fn endereco(p: &Path) -> bool {
    let t = p.as_os_str().to_string_lossy().to_ascii_lowercase();
    ["https://", "http://"]
        .iter()
        .any(|i| t.strip_prefix(i).is_some_and(|r| !r.is_empty() && !r.starts_with('/')))
}

/// Só na nuvem: ler o conteúdo, mesmo que só as tags, baixaria o arquivo inteiro.
pub fn na_nuvem(p: &Path) -> bool {
    fs::metadata(p).is_ok_and(|m| m.file_attributes() & NA_NUVEM != 0)
}

/// A capa guardada dentro do arquivo, ainda em JPEG ou PNG.
pub fn capa(caminho: &Path) -> Option<Vec<u8>> {
    if na_nuvem(caminho) {
        return None;
    }
    let a = lofty::read_from_path(caminho).ok()?;
    let t = a.primary_tag().or_else(|| a.first_tag())?;
    t.pictures().first().map(|p| p.data().to_vec())
}

fn marca(p: &Path) -> io::Result<(u64, u64)> {
    let m = fs::metadata(p)?;
    let quando = m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    Ok((quando, m.len()))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Album {
    pub nome: String,
    pub dono: String,
    pub ano: Option<u32>,
    /// Números das faixas, por disco e posição.
    pub faixas: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Artista {
    pub nome: String,
    pub faixas: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Biblioteca {
    /// Músicas e vídeos por título.
    pub faixas: Vec<Arc<Faixa>>,
    pub albuns: Vec<Album>,
    pub artistas: Vec<Artista>,
}

impl Biblioteca {
    pub fn de(mut faixas: Vec<Arc<Faixa>>) -> Self {
        faixas.sort_by_cached_key(|f| (ordem(&f.titulo), f.caminho.clone()));
        let mut albuns: BTreeMap<(String, String), Album> = BTreeMap::new();
        let mut artistas: BTreeMap<String, Artista> = BTreeMap::new();
        for (i, f) in faixas.iter().enumerate().filter(|(_, f)| f.tipo == Tipo::Musica) {
            if !f.album.is_empty() {
                let a = albuns.entry((ordem(&f.album), ordem(&f.dono))).or_default();
                if a.faixas.is_empty() {
                    (a.nome, a.dono) = (f.album.clone(), f.dono.clone());
                }
                a.ano = a.ano.or(f.ano);
                a.faixas.push(i);
            }
            if !f.dono.is_empty() {
                let a = artistas.entry(ordem(&f.dono)).or_default();
                if a.faixas.is_empty() {
                    a.nome.clone_from(&f.dono);
                }
                a.faixas.push(i);
            }
        }
        let mut albuns: Vec<_> = albuns.into_values().collect();
        for a in &mut albuns {
            a.faixas.sort_by_key(|&i| (faixas[i].disco, faixas[i].numero, i));
        }
        Self {
            albuns,
            artistas: artistas.into_values().collect(),
            faixas,
        }
    }

    /// Lê as pastas, cada uma só com o tipo pedido; o que não mudou desde `antes` não é aberto de novo. `seguir` devolve `false` para parar.
    pub fn varrer(pastas: &[(PathBuf, Option<Tipo>)], antes: &Self, seguir: &dyn Fn() -> bool) -> Option<Self> {
        let velhas: HashMap<&Path, &Arc<Faixa>> = antes.faixas.iter().map(|f| (f.caminho.as_path(), f)).collect();
        let mut arquivos = Vec::new();
        for (p, so) in pastas {
            let mut v = Vec::new();
            juntar(p, FUNDO, &mut v);
            arquivos.extend(v.into_iter().filter(|a| so.is_none() || tipo(a) == *so));
        }
        arquivos.sort_unstable();
        arquivos.dedup();
        let mut faixas = Vec::with_capacity(arquivos.len());
        for a in arquivos {
            if !seguir() {
                return None;
            }
            let velha = velhas
                .get(a.as_path())
                .filter(|f| marca(&a).is_ok_and(|m| m == f.marca));
            match velha {
                Some(f) => faixas.push(Arc::clone(f)),
                None => faixas.extend(Faixa::ler(&a).map(Arc::new)),
            }
        }
        Some(Self::de(faixas))
    }

    /// Do índice em disco, para a janela abrir sem esperar a leitura das pastas.
    pub fn guardada() -> Self {
        let v: Vec<Faixa> = fs::read(dados::pasta().join("biblioteca.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self::de(v.into_iter().map(Arc::new).collect())
    }

    pub fn guardar(&self) -> io::Result<()> {
        let v: Vec<&Faixa> = self.faixas.iter().map(Arc::as_ref).collect();
        dados::gravar(&dados::pasta().join("biblioteca.json"), &serde_json::to_vec(&v)?)
    }

    /// Faixas em que todas as palavras aparecem no título, no artista, no álbum ou no gênero.
    pub fn procurar(&self, busca: &str) -> Vec<usize> {
        let busca = ordem(busca);
        let palavras: Vec<&str> = busca.split_whitespace().collect();
        let tem = |f: &Faixa| {
            let t = ordem(&format!(
                "{}\n{}\n{}\n{}\n{}",
                f.titulo, f.artista, f.album, f.dono, f.genero
            ));
            palavras.iter().all(|p| t.contains(p))
        };
        (0..self.faixas.len()).filter(|&i| tem(&self.faixas[i])).collect()
    }
}

fn juntar(pasta: &Path, fundo: usize, v: &mut Vec<PathBuf>) {
    let Ok(itens) = fs::read_dir(pasta) else {
        return;
    };
    for i in itens.flatten() {
        let Ok(t) = i.file_type() else { continue };
        let p = i.path();
        if t.is_dir() && fundo > 0 {
            juntar(&p, fundo - 1, v);
        } else if t.is_file() && tipo(&p).is_some() {
            v.push(p);
        }
    }
}

/// Minúsculas e sem os acentos do português, para ordenar e procurar.
pub fn ordem(t: &str) -> String {
    t.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn faixa(titulo: &str, dono: &str, album: &str, numero: u32) -> Arc<Faixa> {
        Arc::new(Faixa {
            caminho: format!("C:\\{dono}\\{album}\\{titulo}.mp3").into(),
            tipo: Tipo::Musica,
            titulo: titulo.into(),
            artista: dono.into(),
            album: album.into(),
            dono: dono.into(),
            genero: String::new(),
            ano: None,
            disco: 1,
            numero,
            segundos: 1.0,
            marca: (0, 0),
        })
    }

    #[test]
    fn enderecos() {
        let f = Faixa::da_internet(" https://ana:senha@radio.exemplo/a/onda.mp3?chave=1 ").unwrap();
        assert_eq!(
            (f.tipo, f.titulo.as_str(), f.artista.as_str()),
            (Tipo::Musica, "onda.mp3", "radio.exemplo")
        );
        assert_eq!(
            f.caminho,
            Path::new("https://ana:senha@radio.exemplo/a/onda.mp3?chave=1")
        );
        assert_eq!(Faixa::da_internet("http://radio.exemplo").unwrap().tipo, Tipo::Video);
        for ruim in ["", "https://", "http:///x", "file:///c:/a.mp3", "C:\\a.mp3"] {
            assert!(Faixa::da_internet(ruim).is_none(), "{ruim}");
        }
    }

    #[test]
    fn albuns_e_artistas() {
        let b = Biblioteca::de(vec![
            faixa("Zebra", "Ana", "Mar", 1),
            faixa("Árvore", "ana", "mar", 2),
            faixa("Barco", "Bia", "Mar", 1),
        ]);
        let titulos: Vec<_> = b.faixas.iter().map(|f| f.titulo.as_str()).collect();
        assert_eq!(titulos, ["Árvore", "Barco", "Zebra"]);
        // Mesmo nome, donos diferentes: dois álbuns. Maiúsculas não separam.
        assert_eq!(b.albuns.len(), 2);
        assert_eq!(b.albuns[0].faixas, [2, 0]);
        assert_eq!(b.artistas.len(), 2);
    }

    #[test]
    fn busca_sem_acentos() {
        let b = Biblioteca::de(vec![faixa("Coração", "Ana", "Mar", 1), faixa("Barco", "Bia", "Rio", 1)]);
        assert_eq!(b.procurar("coracao ANA").len(), 1);
        assert_eq!(b.procurar("coracao bia").len(), 0);
        assert_eq!(b.procurar("").len(), 2);
    }

    /// Na versão da loja, é o manifesto que oferece o app no *Abrir com*.
    #[test]
    fn manifesto_da_loja_tem_todos_os_tipos() {
        let manifesto = include_str!("../loja/AppxManifest.xml");
        for e in MUSICAS.iter().chain(&VIDEOS).chain(&["m3u", "m3u8"]) {
            assert!(manifesto.contains(&format!("<uap:FileType>.{e}</uap:FileType>")), "{e}");
        }
    }

    #[test]
    fn varre_e_reaproveita() {
        let raiz = std::env::temp_dir().join(format!("sharkmediaplayer-{}", std::process::id()));
        fs::create_dir_all(raiz.join("dentro")).unwrap();
        // Conteúdo que não é mídia: o arquivo entra com o próprio nome.
        fs::write(raiz.join("dentro").join("um.mp3"), b"nada").unwrap();
        fs::write(raiz.join("dois.txt"), b"nada").unwrap();
        fs::write(raiz.join("tres.mp4"), b"nada").unwrap();
        let pastas = [(raiz.clone(), Some(Tipo::Musica)), (raiz.join("dentro"), None)];
        let a = Biblioteca::varrer(&pastas, &Biblioteca::default(), &|| true).unwrap();
        assert_eq!(a.faixas.len(), 1);
        assert_eq!(a.faixas[0].titulo, "um");
        let b = Biblioteca::varrer(&pastas, &a, &|| true).unwrap();
        assert!(Arc::ptr_eq(&a.faixas[0], &b.faixas[0]));
        assert!(Biblioteca::varrer(&pastas, &a, &|| false).is_none());
        fs::remove_dir_all(raiz).unwrap();
    }
}
