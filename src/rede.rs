//! A capa de um álbum que não a traz no arquivo. O nome do artista e o do álbum vão para o MusicBrainz, e a
//! imagem vem do Cover Art Archive. Desliga-se em *Ajustes*. Fora a atualização do app (`atualizacao.rs`), é a
//! única consulta feita sem pedir.

use crate::{biblioteca, dados, trancar};
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, thread};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// O MusicBrainz aceita uma consulta por segundo de cada endereço.
const INTERVALO: Duration = Duration::from_millis(1100);
const TENTATIVAS: u32 = 4;
const MAIOR_CAPA: u64 = 8 * 1024 * 1024;
/// Depois disto, um álbum sem capa é procurado de novo.
const DESISTE_POR: Duration = Duration::from_secs(30 * 24 * 3600);
/// Semelhança mínima, de 0 a 100, para o álbum achado ser o mesmo.
const CERTEZA: u64 = 90;

static CLIENTE: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .https_only(true)
        .user_agent(concat!("SharkMediaPlayer/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into()
});
static FALHAS: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);
static ULTIMA: Mutex<Option<Instant>> = Mutex::new(None);

/// Do disco ou, na primeira vez, da internet. Bloqueia: chame em uma thread própria.
pub fn capa(artista: &str, album: &str) -> Option<Vec<u8>> {
    if artista.trim().is_empty() || album.trim().is_empty() {
        return None;
    }
    let arquivo = guardada(artista, album);
    if let Ok(b) = fs::read(&arquivo) {
        if eh_imagem(&b) {
            return Some(b);
        }
        // Vazio: já foi procurada e não existe.
        let idade = fs::metadata(&arquivo)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok());
        if idade.is_some_and(|i| i < DESISTE_POR) {
            return None;
        }
    }
    // Sem internet, nada é guardado, e a busca só se repete quando o app abrir de novo.
    if trancar(&FALHAS).contains(&arquivo) {
        return None;
    }
    let achada = match buscar(artista, album) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("capa: {e}");
            trancar(&FALHAS).insert(arquivo);
            return None;
        }
    };
    _ = dados::gravar(&arquivo, achada.as_deref().unwrap_or_default());
    achada
}

/// Espera a vez e consulta; o serviço responde 503 quando está cheio, e aí vale tentar de novo mais tarde.
fn consultar(artista: &str, album: &str) -> Result<String, ureq::Error> {
    let mut tentativa = 1;
    loop {
        {
            let mut u = trancar(&ULTIMA);
            if let Some(falta) = u.and_then(|u| INTERVALO.checked_sub(u.elapsed())) {
                thread::sleep(falta);
            }
            *u = Some(Instant::now());
        }
        let r = CLIENTE
            .get("https://musicbrainz.org/ws/2/release-group/")
            .query("query", consulta(artista, album))
            .query("fmt", "json")
            .query("limit", "3")
            .call();
        match r {
            Err(ureq::Error::StatusCode(503)) if tentativa < TENTATIVAS => {
                thread::sleep(INTERVALO * 2 * tentativa);
                tentativa += 1;
            }
            r => return r?.body_mut().read_to_string(),
        }
    }
}

fn buscar(artista: &str, album: &str) -> Result<Option<Vec<u8>>, ureq::Error> {
    let r = consultar(artista, album)?;
    for id in escolher(&r) {
        match CLIENTE
            .get(format!("https://coverartarchive.org/release-group/{id}/front-500"))
            .call()
        {
            Ok(mut r) => {
                let b = r.body_mut().with_config().limit(MAIOR_CAPA).read_to_vec()?;
                if eh_imagem(&b) {
                    return Ok(Some(b));
                }
            }
            Err(ureq::Error::StatusCode(404)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

fn consulta(artista: &str, album: &str) -> String {
    // Dentro das aspas, só a barra e as próprias aspas têm significado.
    let limpo = |t: &str| t.trim().replace('\\', "\\\\").replace('"', "\\\"");
    format!("releasegroup:\"{}\" AND artist:\"{}\"", limpo(album), limpo(artista))
}

/// Os números dos álbuns parecidos o bastante, do mais para o menos.
fn escolher(resposta: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(resposta).unwrap_or_default();
    v["release-groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| g["score"].as_u64().is_some_and(|s| s >= CERTEZA))
        .filter_map(|g| g["id"].as_str())
        .filter(|id| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .map(str::to_string)
        .collect()
}

fn eh_imagem(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF]) || b.starts_with(b"\x89PNG")
}

fn guardada(artista: &str, album: &str) -> PathBuf {
    // FNV-1a: o mesmo nome em qualquer versão do Rust, ao contrário do que a biblioteca padrão oferece.
    let chave = format!("{}\n{}", biblioteca::ordem(artista), biblioteca::ordem(album));
    let h = chave.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    dados::pasta().join("capas").join(format!("{h:016x}"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_albuns_parecidos() {
        let id = "0123abcd-0000-1111-2222-333344445555";
        let r = format!(
            r#"{{"release-groups":[{{"id":"{id}","score":100}},{{"id":"../x","score":99}},{{"id":"{id}","score":40}}]}}"#
        );
        assert_eq!(escolher(&r), [id]);
        assert!(escolher("<html>").is_empty());
    }

    #[test]
    fn nomes_com_aspas() {
        assert_eq!(
            consulta("A \"B\"", " C\\D "),
            r#"releasegroup:"C\\D" AND artist:"A \"B\"""#
        );
        assert_eq!(guardada("ANA", "Maré"), guardada("ana", "mare"));
        assert_ne!(guardada("ana", "mar"), guardada("mar", "ana"));
    }
}
