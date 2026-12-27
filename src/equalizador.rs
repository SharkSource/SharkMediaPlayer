//! Equalizador de nove faixas que o `MediaPlayer` do Windows usa como um efeito de som.
//!
//! O Windows cria o efeito pelo nome (`CLASSE`), por `DllGetActivationFactory`; veja o manifesto em `build.rs`.
//! Os ganhos são do app todo, e uma mudança vale no próximo pedaço de som.

use crate::trancar;
use std::f64::consts::PI;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows::Foundation::Collections::{IPropertySet, IVectorView};
use windows::Media::AudioBufferAccessMode;
use windows::Media::Effects::{
    IBasicAudioEffect, IBasicAudioEffect_Impl, MediaEffectClosedReason, ProcessAudioFrameContext,
};
use windows::Media::MediaProperties::AudioEncodingProperties;
use windows::Media::{IMediaExtension, IMediaExtension_Impl};
use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, E_POINTER, S_OK};
use windows::Win32::System::WinRT::{
    IActivationFactory, IActivationFactory_Impl, IMemoryBufferByteAccess, RoGetActivationFactory,
};
use windows::core::{HRESULT, HSTRING, IInspectable, Interface, Ref, Result, h, implement};

pub const CLASSE: &str = "SharkMediaPlayer.Equalizador";
/// O meio de cada faixa, em Hz.
pub const FAIXAS: [f64; 9] = [62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// O maior ganho, em decibéis, para cima e para baixo.
pub const LIMITE: f64 = 12.0;
pub type Ganhos = [f64; FAIXAS.len()];

static GANHOS: Mutex<Ganhos> = Mutex::new([0.0; FAIXAS.len()]);
static VERSAO: AtomicU32 = AtomicU32::new(1);

/// Em decibéis; tudo em zero deixa o som intacto.
pub fn ajustar(g: Ganhos) {
    *trancar(&GANHOS) = g.map(|v| v.clamp(-LIMITE, LIMITE));
    VERSAO.fetch_add(1, Relaxed);
}

/// Leva uma faixa a `v` e, com `juntas`, puxa as vizinhas cada vez menos.
pub fn mover(mut g: Ganhos, i: usize, v: f64, juntas: bool) -> Ganhos {
    let quanto = v - g[i];
    for (j, x) in g.iter_mut().enumerate() {
        let parte = match i.abs_diff(j) {
            0 => 1.0,
            1 if juntas => 0.5,
            2 if juntas => 0.2,
            _ => 0.0,
        };
        *x = (*x + quanto * parte).clamp(-LIMITE, LIMITE);
    }
    g
}

/// Se o Windows encontra o efeito neste executável; sem ele, o `MediaPlayer` não abriria nada.
pub fn existe() -> bool {
    // SAFETY: só pede a fábrica da classe, sem ponteiros nossos.
    unsafe { RoGetActivationFactory::<IActivationFactory>(&HSTRING::from(CLASSE)) }.is_ok()
}

/// Um filtro que reforça ou corta em volta de uma frequência (o "peaking" de Robert Bristow-Johnson).
#[derive(Clone, Copy)]
struct Filtro {
    b: [f64; 3],
    a: [f64; 2],
}

impl Filtro {
    fn novo(centro: f64, ganho: f64, taxa: f64) -> Self {
        // Largura de uma oitava, a distância entre as faixas.
        const Q: f64 = 1.41;
        let a = 10f64.powf(ganho / 40.0);
        let w = 2.0 * PI * centro / taxa;
        let alfa = w.sin() / (2.0 * Q);
        let a0 = 1.0 + alfa / a;
        Self {
            b: [(1.0 + alfa * a) / a0, -2.0 * w.cos() / a0, (1.0 - alfa * a) / a0],
            a: [-2.0 * w.cos() / a0, (1.0 - alfa / a) / a0],
        }
    }
}

#[derive(Default)]
struct Som {
    taxa: f64,
    canais: usize,
    versao: u32,
    /// Redução geral, para o reforço não estourar o som.
    folga: f64,
    filtros: Vec<Filtro>,
    /// As duas memórias de cada filtro, por canal.
    memoria: Vec<[f64; 2]>,
}

impl Som {
    fn acertar(&mut self) {
        let v = VERSAO.load(Relaxed);
        if self.versao == v {
            return;
        }
        self.versao = v;
        let g = *trancar(&GANHOS);
        let antes = self.filtros.len();
        self.filtros = if g.iter().all(|g| g.abs() < 0.05) {
            Vec::new()
        } else {
            // Perto da metade da taxa, o filtro não existe.
            let cabem = FAIXAS.iter().zip(g).filter(|(f, _)| **f < self.taxa * 0.45);
            cabem.map(|(&f, g)| Filtro::novo(f, g, self.taxa)).collect()
        };
        self.folga = 10f64.powf(-g.iter().fold(0.0, |m: f64, g| m.max(*g)) / 20.0);
        if antes != self.filtros.len() {
            self.memoria = vec![[0.0; 2]; self.filtros.len() * self.canais];
        }
    }

    fn passar(&mut self, amostras: &mut [f32]) {
        self.acertar();
        if self.filtros.is_empty() || self.canais == 0 {
            return;
        }
        let n = self.filtros.len();
        for quadro in amostras.chunks_mut(self.canais) {
            for (x, memoria) in quadro.iter_mut().zip(self.memoria.chunks_mut(n)) {
                let mut v = f64::from(*x) * self.folga;
                for (f, m) in self.filtros.iter().zip(memoria) {
                    let s = f.b[0] * v + m[0];
                    m[0] = f.b[1] * v - f.a[0] * s + m[1];
                    m[1] = f.b[2] * v - f.a[1] * s;
                    v = s;
                }
                *x = v as f32;
            }
        }
    }
}

#[implement(IBasicAudioEffect, IMediaExtension)]
struct Efeito(Mutex<Som>);

impl IMediaExtension_Impl for Efeito_Impl {
    fn SetProperties(&self, _: Ref<IPropertySet>) -> Result<()> {
        Ok(())
    }
}

impl IBasicAudioEffect_Impl for Efeito_Impl {
    fn UseInputFrameForOutput(&self) -> Result<bool> {
        Ok(true)
    }

    fn SupportedEncodingProperties(&self) -> Result<IVectorView<AudioEncodingProperties>> {
        let mut v = Vec::new();
        for taxa in [44100, 48000, 88200, 96000, 192000] {
            for canais in [2, 1, 6, 8] {
                let p = AudioEncodingProperties::CreatePcm(taxa, canais, 32)?;
                p.SetSubtype(h!("Float"))?;
                v.push(Some(p));
            }
        }
        Ok(v.into())
    }

    fn SetEncodingProperties(&self, p: Ref<AudioEncodingProperties>) -> Result<()> {
        let p = p.ok()?;
        *trancar(&self.0) = Som {
            taxa: f64::from(p.SampleRate()?),
            canais: p.ChannelCount()? as usize,
            ..Default::default()
        };
        Ok(())
    }

    fn ProcessFrame(&self, c: Ref<ProcessAudioFrameContext>) -> Result<()> {
        let b = c.ok()?.InputFrame()?.LockBuffer(AudioBufferAccessMode::ReadWrite)?;
        let n = b.Length()? as usize / size_of::<f32>();
        let r = b.CreateReference()?;
        let (mut p, mut cabe) = (std::ptr::null_mut(), 0);
        // SAFETY: o Windows garante `cabe` bytes em `p` enquanto `r` viver, alinhados para o formato pedido, e
        // ninguém mais os usa enquanto o pedaço está trancado.
        unsafe {
            r.cast::<IMemoryBufferByteAccess>()?.GetBuffer(&mut p, &mut cabe)?;
            if !p.is_null() {
                let n = n.min(cabe as usize / size_of::<f32>());
                trancar(&self.0).passar(std::slice::from_raw_parts_mut(p.cast::<f32>(), n));
            }
        }
        r.Close()?;
        b.Close()
    }

    fn Close(&self, _: MediaEffectClosedReason) -> Result<()> {
        Ok(())
    }

    fn DiscardQueuedFrames(&self) -> Result<()> {
        // Depois de um salto, o que os filtros lembram não vale mais.
        trancar(&self.0).memoria.fill([0.0; 2]);
        Ok(())
    }
}

#[implement(IActivationFactory)]
struct Fabrica;

impl IActivationFactory_Impl for Fabrica_Impl {
    fn ActivateInstance(&self) -> Result<IInspectable> {
        let e: IBasicAudioEffect = Efeito(Mutex::default()).into();
        e.cast()
    }
}

/// Chamada pelo Windows quando alguém pede `CLASSE`.
///
/// # Safety
///
/// `classe` é um HSTRING válido e `fabrica`, um lugar para um ponteiro, como o Windows garante.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetActivationFactory(
    classe: Ref<HSTRING>,
    fabrica: *mut *mut std::ffi::c_void,
) -> HRESULT {
    if fabrica.is_null() {
        return E_POINTER;
    }
    if (*classe).to_string_lossy() != CLASSE {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let f: IActivationFactory = Fabrica.into();
    // SAFETY: conferido acima; quem recebe passa a ser o dono da referência.
    unsafe { *fabrica = f.into_raw() };
    S_OK
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vizinhas_acompanham() {
        let g = mover([0.0; FAIXAS.len()], 0, 10.0, true);
        assert_eq!(g[..4], [10.0, 5.0, 2.0, 0.0]);
        assert_eq!(mover(g, 0, 0.0, true), [0.0; FAIXAS.len()]);
        assert_eq!(mover(g, 1, 99.0, false)[..3], [10.0, LIMITE, 2.0]);
    }

    /// Quanto um tom muda, em decibéis, depois do equalizador.
    fn medir(hz: f64, ganhos: Ganhos) -> f64 {
        const TAXA: f64 = 48000.0;
        let mut s = Som {
            taxa: TAXA,
            canais: 2,
            versao: VERSAO.load(Relaxed),
            folga: 1.0,
            filtros: FAIXAS
                .iter()
                .zip(ganhos)
                .map(|(&f, g)| Filtro::novo(f, g, TAXA))
                .collect(),
            memoria: vec![[0.0; 2]; FAIXAS.len() * 2],
        };
        let mut v: Vec<f32> = (0..48000)
            .flat_map(|i| [(2.0 * PI * hz * f64::from(i) / TAXA).sin() as f32 * 0.1, 0.0])
            .collect();
        s.passar(&mut v);
        assert!(
            v.iter().skip(1).step_by(2).all(|x| *x == 0.0),
            "um canal vazou no outro"
        );
        // O começo ainda é o filtro se acomodando.
        let maior = v[48000..].iter().fold(0f32, |m, x| m.max(x.abs()));
        20.0 * (f64::from(maior) / 0.1).log10()
    }

    #[test]
    fn cada_faixa_muda_a_sua_frequencia() {
        let mut g = [0.0; FAIXAS.len()];
        g[4] = 12.0;
        assert!((medir(1000.0, g) - 12.0).abs() < 0.2);
        assert!(medir(60.0, g).abs() < 0.2);
        g[4] = -12.0;
        assert!((medir(1000.0, g) + 12.0).abs() < 0.2);
        assert!(medir(1000.0, [0.0; FAIXAS.len()]).abs() < 0.01);
    }
}
