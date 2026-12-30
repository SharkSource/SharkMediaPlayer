//! As escolhas do usuário, em `%LOCALAPPDATA%\SharkMediaPlayer`.

use crate::biblioteca::endereco;
use crate::equalizador::Ganhos;
use crate::fila::Repetir;
use crate::motor::Saida;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::{env, fs, thread};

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
    /// De quando é o arquivo lido. Outra janela pode gravar nele depois.
    #[serde(skip)]
    marca: Option<SystemTime>,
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
    /// Procurar na internet as capas que faltam nos arquivos.
    pub capas_online: bool,
    pub equalizador: bool,
    /// Em decibéis, na ordem de `equalizador::FAIXAS`.
    pub ganhos: Ganhos,
    /// Mover uma faixa leva junto as vizinhas.
    pub juntas: bool,
    /// De 0 a 1.
    pub volume: f64,
    pub mudo: bool,
    /// Nada é a padrão do Windows.
    pub saida: Option<Saida>,
    pub aleatoria: bool,
    pub repetir: Repetir,
    /// Procurar versão nova uma vez por dia e instalar com o app fechado.
    pub atualizar: bool,
}

impl Default for Dados {
    fn default() -> Self {
        Self {
            marca: None,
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
            // Na loja, mandar o nome do artista para fora depende de a pessoa ligar.
            capas_online: !crate::atualizacao::da_loja(),
            equalizador: false,
            ganhos: Ganhos::default(),
            juntas: true,
            volume: 1.0,
            mudo: false,
            saida: None,
            aleatoria: false,
            repetir: Repetir::Nada,
            atualizar: true,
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
        let arquivo = arquivo();
        Self::gravados(&arquivo).unwrap_or_else(|e| {
            // Estragado: guarda uma cópia, para as listas não se perderem sem aviso.
            if e.kind() == io::ErrorKind::InvalidData {
                _ = fs::rename(&arquivo, pasta().join("dados-com-defeito.json"));
            }
            Self::default()
        })
    }

    fn gravados(arquivo: &Path) -> io::Result<Self> {
        let marca = marca(arquivo);
        let mut lido = fs::read(arquivo);
        // Um antivírus ou uma cópia de segurança pode segurar o arquivo por um instante.
        for _ in 0..5 {
            match &lido {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    thread::sleep(Duration::from_millis(30));
                    lido = fs::read(arquivo);
                }
                _ => break,
            }
        }
        let d: Self = serde_json::from_slice(&lido?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Self { marca, ..d })
    }

    /// Traz o que outra janela gravou depois da última leitura. Diz se havia algo.
    pub fn por_em_dia(&mut self) -> io::Result<bool> {
        self.por_em_dia_com(&arquivo())
    }

    fn por_em_dia_com(&mut self, arquivo: &Path) -> io::Result<bool> {
        let marca = marca(arquivo);
        if marca.is_none() || marca == self.marca {
            return Ok(false);
        }
        match Self::gravados(arquivo) {
            Ok(d) => {
                // O som é de cada janela: a outra pode estar tocando em outro volume.
                *self = Self {
                    volume: self.volume,
                    mudo: self.mudo,
                    saida: self.saida.take(),
                    aleatoria: self.aleatoria,
                    repetir: self.repetir,
                    equalizador: self.equalizador,
                    ganhos: self.ganhos,
                    juntas: self.juntas,
                    ..d
                };
                Ok(true)
            }
            // Estragado ou apagado agora: o que está nesta janela vale mais.
            Err(e) if matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::NotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Muda e grava, por cima do que outra janela tiver gravado: sem isto, a última a gravar desfaria as escolhas da
    /// outra. Diz se veio algo dela.
    pub fn mudar(&mut self, f: impl FnOnce(&mut Self)) -> io::Result<bool> {
        self.mudar_em(&arquivo(), f)
    }

    fn mudar_em(&mut self, arquivo: &Path, f: impl FnOnce(&mut Self)) -> io::Result<bool> {
        let veio = self.por_em_dia_com(arquivo);
        f(self);
        // Se o arquivo existe e não pôde ser lido, gravar apagaria o que há nele.
        let veio = veio?;
        por(arquivo, &serde_json::to_vec_pretty(self)?, true)?;
        self.marca = marca(arquivo);
        Ok(veio)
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

fn arquivo() -> PathBuf {
    pasta().join("dados.json")
}

fn marca(arquivo: &Path) -> Option<SystemTime> {
    fs::metadata(arquivo).and_then(|m| m.modified()).ok()
}

/// Nunca deixa o arquivo pela metade.
pub fn gravar(arquivo: &Path, b: &[u8]) -> io::Result<()> {
    por(arquivo, b, false)
}

/// `duravel` espera o disco: uma queda de energia não deixa o nome novo com o arquivo ainda vazio.
fn por(arquivo: &Path, b: &[u8], duravel: bool) -> io::Result<()> {
    if let Some(p) = arquivo.parent() {
        fs::create_dir_all(p)?;
    }
    // Duas janelas podem gravar ao mesmo tempo; cada uma tem o próprio rascunho.
    let novo = arquivo.with_extension(format!("{}.novo", std::process::id()));
    let mut f = fs::File::create(&novo)?;
    f.write_all(b)?;
    if duravel {
        f.sync_all()?;
    }
    drop(f);
    fs::rename(&novo, arquivo)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn duas_janelas_nao_se_apagam() {
        let pasta = env::temp_dir().join(format!("sharkmediaplayer-dados-{}", std::process::id()));
        let arquivo = pasta.join("dados.json");
        let lista = |nome: &str| Lista {
            nome: nome.into(),
            itens: vec![],
        };
        let (mut a, mut b) = (Dados::default(), Dados::default());
        assert!(!a.mudar_em(&arquivo, |d| d.listas.push(lista("Festa"))).unwrap());
        // Aberta antes da mudança, a outra janela ainda não sabe dela.
        b.volume = 0.3;
        assert!(b.mudar_em(&arquivo, |d| d.listas.push(lista("Viagem"))).unwrap());
        assert_eq!((b.listas.len(), b.volume), (2, 0.3));
        assert!(a.mudar_em(&arquivo, |d| d.volume = 0.8).unwrap());
        assert_eq!((a.listas.len(), a.volume), (2, 0.8));

        // Preso por outro programa, o arquivo não é trocado por um sem as listas.
        use std::os::windows::fs::OpenOptionsExt;
        let preso = fs::File::options().read(true).share_mode(0).open(&arquivo).unwrap();
        let mut c = Dados::default();
        assert!(c.mudar_em(&arquivo, |d| d.mudo = true).is_err());
        drop(preso);
        assert_eq!(Dados::gravados(&arquivo).unwrap().listas.len(), 2);
        fs::remove_dir_all(pasta).unwrap();
    }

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
