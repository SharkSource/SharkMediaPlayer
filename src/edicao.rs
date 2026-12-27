//! Edição simples: cortar, calar, girar e salvar uma cópia. O arquivo original nunca é alterado.
//!
//! O vídeo é montado de pedaços do original pelo `MediaComposition` do Windows, que o grava em MP4.

use crate::trancar;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use std::{fs, thread};
use windows::Foundation::{PropertyValue, TimeSpan};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
use windows::Media::Editing::{MediaClip, MediaComposition, MediaTrimmingPreference};
use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::TranscodeFailureReason;
use windows::Storage::FileProperties::VideoOrientation;
use windows::Storage::StorageFile;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Win32::Foundation::E_FAIL;
use windows::core::{Error, GUID, HSTRING, Result};
use windows_future::{AsyncOperationProgressHandler, AsyncStatus};

const DENOMINADOR_DO_MKV: u32 = 100_000_000;
/// Do `mfapi.h`.
const MF_MT_VIDEO_ROTATION: GUID = GUID::from_u128(0xc380465d_2271_428c_9b83_ecea3b4a85c1);
/// Pedaços menores que isto, em segundos, são sobra de arredondamento.
const MENOR: f64 = 0.05;

/// O que o usuário fez com um trecho, em segundos do arquivo original.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mudanca {
    Manter(f64, f64),
    Tirar(f64, f64),
    Calar(f64, f64),
}

/// Um pedaço do original que vai para a cópia.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parte {
    pub de: f64,
    pub ate: f64,
    pub mudo: bool,
}

/// O que sobra do arquivo depois das mudanças, na ordem.
pub fn partes(total: f64, mudancas: &[Mudanca]) -> Vec<Parte> {
    let mut v = vec![Parte {
        de: 0.0,
        ate: total,
        mudo: false,
    }];
    for m in mudancas {
        let (Mudanca::Manter(a, b) | Mudanca::Tirar(a, b) | Mudanca::Calar(a, b)) = *m;
        v = v
            .into_iter()
            .flat_map(|p| {
                let (a, b) = (a.clamp(p.de, p.ate), b.clamp(p.de, p.ate));
                let fora = !matches!(m, Mudanca::Manter(..));
                let dentro = !matches!(m, Mudanca::Tirar(..));
                let calar = matches!(m, Mudanca::Calar(..));
                [
                    fora.then_some(Parte { ate: a, ..p }),
                    dentro.then_some(Parte {
                        de: a,
                        ate: b,
                        mudo: p.mudo || calar,
                    }),
                    fora.then_some(Parte { de: b, ..p }),
                ]
            })
            .flatten()
            .filter(|p| p.ate - p.de > MENOR)
            .collect();
    }
    // Vizinhos iguais viram um só: cada emenda pode dar um estalo no som.
    v.dedup_by(|b, a| {
        let junta = a.mudo == b.mudo && (b.de - a.ate).abs() < 1e-6;
        if junta {
            a.ate = b.ate;
        }
        junta
    });
    v
}

#[derive(Clone, Debug, Default)]
pub struct Copia {
    pub origem: PathBuf,
    pub destino: PathBuf,
    pub partes: Vec<Parte>,
    /// Quartos de volta para a direita.
    pub giro: u8,
    pub sem_som: bool,
    /// Só o som, em M4A.
    pub so_som: bool,
}

/// `Ok(false)` quando `parar` interrompeu. Demora, e bloqueia; `progresso` vai de 0 a 100.
pub fn salvar(c: &Copia, progresso: impl Fn(f64) + Send + 'static, parar: &AtomicBool) -> Result<bool> {
    let mesmo = |a: &Path, b: &Path| a.canonicalize().is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b));
    if mesmo(&c.origem, &c.destino) {
        return Err(Error::new(
            E_FAIL,
            "Escolha outro nome: o arquivo original não é alterado.",
        ));
    }
    gravar_em(&c.destino, |rascunho| {
        let op = montar(c)?.RenderToFileWithProfileAsync(rascunho, MediaTrimmingPreference::Precise, &perfil(c)?)?;
        let progresso = Mutex::new(progresso);
        op.SetProgress(&AsyncOperationProgressHandler::new(move |_, p: f64| {
            trancar(&progresso)(p);
            Ok(())
        }))?;
        while op.Status()? == AsyncStatus::Started {
            if parar.load(Relaxed) {
                op.Cancel()?;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if op.Status()? == AsyncStatus::Canceled {
            return Ok(false);
        }
        match op.GetResults()? {
            TranscodeFailureReason::None => Ok(true),
            _ => Err(Error::new(E_FAIL, "O Windows não sabe converter este arquivo.")),
        }
    })
}

fn gravar_em(destino: &Path, f: impl FnOnce(&StorageFile) -> Result<bool>) -> Result<bool> {
    // A cópia só ganha o nome pedido quando está inteira.
    let extensao = destino.extension().unwrap_or_default().to_string_lossy();
    let rascunho = destino.with_extension(format!("{}.parte.{extensao}", std::process::id()));
    fs::File::create(&rascunho)?;
    let r = arquivo(&rascunho).and_then(|a| f(&a));
    if matches!(r, Ok(true)) {
        fs::rename(&rascunho, destino)?;
    } else {
        _ = fs::remove_file(&rascunho);
    }
    r
}

fn montar(c: &Copia) -> Result<MediaComposition> {
    let composicao = MediaComposition::new()?;
    let original = arquivo(&c.origem)?;
    for p in &c.partes {
        let clipe = MediaClip::CreateFromFileAsync(&original)?.join()?;
        let total = clipe.OriginalDuration()?.duration as f64 / SEGUNDO;
        clipe.SetTrimTimeFromStart(tempo(p.de))?;
        clipe.SetTrimTimeFromEnd(tempo(total - p.ate))?;
        if p.mudo || c.sem_som {
            clipe.SetVolume(0.0)?;
        }
        composicao.Clips()?.Append(&clipe)?;
    }
    Ok(composicao)
}

/// MP4 com o tamanho, os quadros por segundo e a qualidade do original.
fn perfil(c: &Copia) -> Result<MediaEncodingProfile> {
    if c.so_som {
        return MediaEncodingProfile::CreateM4a(AudioEncodingQuality::High);
    }
    let original = MediaEncodingProfile::CreateFromFileAsync(&arquivo(&c.origem)?)?.join()?;
    let (de, perfil) = (
        original.Video()?,
        MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?,
    );
    let v = perfil.Video()?;
    // O H.264 só aceita medidas pares.
    let (mut l, mut a) = (de.Width()? & !1, de.Height()? & !1);
    // Vídeo de celular em pé: o arquivo guarda os quadros deitados, e a montagem já os entrega de pé.
    let de_lado = [VideoOrientation::Rotate90, VideoOrientation::Rotate270];
    if de_lado.contains(
        &arquivo(&c.origem)?
            .Properties()?
            .GetVideoPropertiesAsync()?
            .join()?
            .Orientation()?,
    ) {
        (l, a) = (a, l);
    }
    v.SetWidth(l)?;
    v.SetHeight(a)?;
    let (mut n, mut d) = (de.FrameRate()?.Numerator()?, de.FrameRate()?.Denominator()?);
    if d == DENOMINADOR_DO_MKV {
        // Em MKV e WebM, o Windows informa sempre a metade.
        (n, d) = (n / 100_000 * 2, d / 100_000);
    }
    if n > 0 && d > 0 {
        v.FrameRate()?.SetNumerator(n)?;
        v.FrameRate()?.SetDenominator(d)?;
    }
    let quadros = if n > 0 && d > 0 {
        f64::from(n) / f64::from(d)
    } else {
        30.0
    };
    // Regravar perde um pouco: a taxa fica folgada, mesmo quando o original era mais apertado.
    let bastante = f64::from(l) * f64::from(a) * quadros * 0.12;
    v.SetBitrate(bastante.max(f64::from(de.Bitrate()?) * 1.2).clamp(1e6, 80e6) as u32)?;
    if c.giro != 0 {
        // Uma anotação no arquivo, que os players seguem; os quadros continuam como estavam.
        let graus = PropertyValue::CreateUInt32(u32::from(c.giro) * 90)?;
        v.Properties()?.Insert(MF_MT_VIDEO_ROTATION, &graus)?;
    }
    if c.sem_som {
        perfil.SetAudio(None)?;
    }
    Ok(perfil)
}

/// Grava o quadro (BGRA, de cima para baixo) em PNG.
pub fn salvar_foto(destino: &Path, (l, a): (u32, u32), bgra: &[u8]) -> Result<()> {
    let s = InMemoryRandomAccessStream::new()?;
    let e = BitmapEncoder::CreateAsync(BitmapEncoder::PngEncoderId()?, &s)?.join()?;
    e.SetPixelData(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Ignore,
        l,
        a,
        96.0,
        96.0,
        bgra,
    )?;
    e.FlushAsync()?.join()?;
    let mut b = vec![0; s.Size()? as usize];
    let r = DataReader::CreateDataReader(&s.GetInputStreamAt(0)?)?;
    r.LoadAsync(b.len() as u32)?.join()?;
    r.ReadBytes(&mut b)?;
    Ok(crate::dados::gravar(destino, &b)?)
}

const SEGUNDO: f64 = 1e7;

fn tempo(s: f64) -> TimeSpan {
    TimeSpan {
        duration: (s.max(0.0) * SEGUNDO).round() as i64,
    }
}

fn arquivo(p: &Path) -> Result<StorageFile> {
    StorageFile::GetFileFromPathAsync(&HSTRING::from(p))?.join()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(de: f64, ate: f64, mudo: bool) -> Parte {
        Parte { de, ate, mudo }
    }

    #[test]
    fn trechos() {
        use Mudanca::*;
        assert_eq!(partes(60.0, &[]), [p(0.0, 60.0, false)]);
        assert_eq!(partes(60.0, &[Manter(10.0, 20.0)]), [p(10.0, 20.0, false)]);
        assert_eq!(
            partes(60.0, &[Tirar(10.0, 20.0), Calar(15.0, 30.0)]),
            [p(0.0, 10.0, false), p(20.0, 30.0, true), p(30.0, 60.0, false)]
        );
        // Calado duas vezes, ainda é um pedaço só.
        assert_eq!(
            partes(60.0, &[Calar(5.0, 10.0), Calar(10.0, 99.0)]),
            [p(0.0, 5.0, false), p(5.0, 60.0, true)]
        );
        assert!(partes(60.0, &[Tirar(0.0, 60.0)]).is_empty());
    }
}
