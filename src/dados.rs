//! As escolhas do usuário, em `%LOCALAPPDATA%\SharkMediaPlayer`.

use crate::biblioteca::endereco;
use crate::equalizador::Ganhos;
use crate::fila::Repetir;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{env, fs, io};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tema {
    #[default]
    Sistema,
    Claro,
    Escuro,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cor {
    /// O azul do mar, dos apps Shark.
    #[default]
    Shark,
    Windows,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CorDaLegenda {
    #[default]
    Branca,
    Amarela,
    Azul,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lista {
    pub nome: String,
    pub itens: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dados {
    /// Nada enquanto o usuário não mexer: valem *Músicas* e *Vídeos*.
    pub pastas_de_musica: Option<Vec<PathBuf>>,
    pub pastas_de_video: Option<Vec<PathBuf>>,
    pub listas: Vec<Lista>,
    /// Os últimos abertos, do mais novo para o mais antigo.
    pub recentes: Vec<PathBuf>,
    /// Vídeos vistos pela metade, com os segundos.
    pub parados: Vec<(PathBuf, f64)>,
    /// Desligado, nada do que é tocado fica registrado.
    pub lembrar: bool,
    pub tema: Tema,
    pub cor: Cor,
    /// Vezes o tamanho normal das letras.
    pub legenda: f64,
    pub cor_da_legenda: CorDaLegenda,
    /// De 0 a 1.
    /// Procurar na internet as capas que faltam nos arquivos.
    pub capas_online: bool,
    pub equalizador: bool,
    /// Em decibéis, na ordem de `equalizador::FAIXAS`.
    pub ganhos: Ganhos,
    /// Mover uma faixa leva junto as vizinhas.
    pub juntas: bool,
    pub volume: f64,
    pub mudo: bool,
    pub aleatoria: bool,
    pub repetir: Repetir,
}

impl Default for Dados {
    fn default() -> Self {
        Self {
            pastas_de_musica: None,
            pastas_de_video: None,
            listas: Vec::new(),
            recentes: Vec::new(),
            parados: Vec::new(),
            lembrar: true,
            tema: Tema::Sistema,
            cor: Cor::Shark,
            legenda: 1.0,
            cor_da_legenda: CorDaLegenda::Branca,
            capas_online: true,
            equalizador: false,
            ganhos: Ganhos::default(),
            juntas: true,
            volume: 1.0,
            mudo: false,
            aleatoria: false,
            repetir: Repetir::Nada,
        }
    }
}

const RECENTES: usize = 40;
const PARADOS: usize = 200;
/// Perto do começo ou do fim, o vídeo abre do início.
const BEIRA: f64 = 15.0;

/// `SHARKMEDIAPLAYER_DADOS` separa os dados de um teste dos reais.
pub fn pasta() -> PathBuf {
    env::var_os("SHARKMEDIAPLAYER_DADOS").map_or_else(
        || PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("SharkMediaPlayer"),
        PathBuf::from,
    )
}

impl Dados {
    pub fn ler() -> Self {
        let arquivo = pasta().join("dados.json");
        let Ok(b) = fs::read(&arquivo) else {
            return Self::default();
        };
        serde_json::from_slice(&b).unwrap_or_else(|_| {
            // Estragado: guarda uma cópia, para as listas não se perderem sem aviso.
            _ = fs::rename(&arquivo, pasta().join("dados-com-defeito.json"));
            Self::default()
        })
    }

    pub fn guardar(&self) -> io::Result<()> {
        gravar(&pasta().join("dados.json"), &serde_json::to_vec_pretty(self)?)
    }

    pub fn por_lembrar(&mut self, sim: bool) {
        self.lembrar = sim;
        if !sim {
            self.recentes.clear();
            self.parados.clear();
        }
    }

    pub fn abriu(&mut self, p: &Path) {
        // Um endereço pode trazer uma senha.
        if !self.lembrar || endereco(p) {
            return;
        }
        self.recentes.retain(|x| x != p);
        self.recentes.insert(0, p.to_path_buf());
        self.recentes.truncate(RECENTES);
    }

    pub fn parou(&mut self, p: &Path, segundos: f64, total: f64) {
        self.parados.retain(|x| x.0 != p);
        if self.lembrar && !endereco(p) && segundos > BEIRA && segundos < total - BEIRA {
            self.parados.insert(0, (p.to_path_buf(), segundos));
            self.parados.truncate(PARADOS);
        }
    }

    pub fn de_onde(&self, p: &Path) -> Option<f64> {
        self.parados.iter().find(|x| x.0 == p).map(|x| x.1)
    }

    /// Um nome que nenhuma outra lista usa.
    pub fn nome_livre(&self, pedido: &str) -> String {
        let base = match pedido.trim() {
            "" => "Lista sem nome",
            n => n,
        };
        let usado = |n: &str| self.listas.iter().any(|l| l.nome.to_lowercase() == n.to_lowercase());
        if !usado(base) {
            return base.into();
        }
        (2..).map(|i| format!("{base} ({i})")).find(|n| !usado(n)).unwrap()
    }
}

/// Nunca deixa o arquivo pela metade.
pub fn gravar(arquivo: &Path, b: &[u8]) -> io::Result<()> {
    if let Some(p) = arquivo.parent() {
        fs::create_dir_all(p)?;
    }
    // Duas janelas podem gravar ao mesmo tempo; cada uma tem o próprio rascunho.
    let novo = arquivo.with_extension(format!("{}.novo", std::process::id()));
    fs::write(&novo, b)?;
    fs::rename(&novo, arquivo)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn retomar_e_recentes() {
        let mut d = Dados::default();
        let (a, b) = (Path::new("a.mp4"), Path::new("b.mp4"));
        d.parou(a, 60.0, 600.0);
        assert_eq!(d.de_onde(a), Some(60.0));
        d.parou(a, 595.0, 600.0);
        assert_eq!(d.de_onde(a), None);
        d.abriu(a);
        d.abriu(b);
        d.abriu(a);
        assert_eq!(d.recentes, [a, b]);
        d.parou(b, 60.0, 600.0);
        d.por_lembrar(false);
        d.abriu(a);
        d.parou(a, 60.0, 600.0);
        assert!(d.recentes.is_empty() && d.parados.is_empty());
    }

    #[test]
    fn nomes_sem_repetir() {
        let mut d = Dados::default();
        for certo in ["Festa", "Festa (2)", "Festa (3)"] {
            let nome = d.nome_livre(" Festa ");
            assert_eq!(nome, certo);
            d.listas.push(Lista { nome, itens: vec![] });
        }
        assert_eq!(d.nome_livre("  "), "Lista sem nome");
    }
}
