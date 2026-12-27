//! A swapchain do vídeo, mostrada pelo `SwapChainPanel` do WinUI.
//!
//! Os blocos `unsafe` são chamadas a objetos COM que o próprio Rust segura enquanto são usados: os ponteiros
//! passados apontam para variáveis locais, vivas até a chamada voltar. O que foge disto está explicado no lugar.

use crate::pintor::{Imagem, Pintor, Pintura};
use crate::trancar;
use std::sync::Mutex;
use windows::Foundation::Rect;
use windows::Graphics::DirectX::Direct3D11::IDirect3DSurface;
use windows::Media::Playback::MediaPlayer;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface;
use windows::core::{IUnknown, Interface, Result};

const BUFFERS: u32 = 2;

struct Superficie {
    corrente: IDXGISwapChain2,
    tamanho: (u32, u32),
    /// Tamanho pedido pela janela, em pixels, e a escala do monitor.
    pedido: ((u32, u32), (f32, f32)),
    /// Largura e altura do vídeo, antes de girar.
    video: (u32, u32),
    /// Quartos de volta para a direita.
    giro: u8,
    /// Corta as sobras para ocupar a tela toda, em vez de deixar faixas pretas.
    preencher: bool,
    /// Onde o vídeo é desenhado antes do corte e do giro.
    fora: Option<((u32, u32), ID3D11Texture2D)>,
    imagem: Imagem,
    /// Criado na primeira vez em que é preciso.
    pintor: Option<Pintor>,
}

pub struct Tela {
    dispositivo: ID3D11Device,
    contexto: ID3D11DeviceContext,
    superficie: Mutex<Superficie>,
}

// SAFETY: o dispositivo está em modo multithread e a swapchain só é usada com o Mutex fechado.
unsafe impl Send for Tela {}
unsafe impl Sync for Tela {}

impl Tela {
    pub fn nova() -> Result<Self> {
        let (mut dispositivo, mut contexto) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dispositivo),
                None,
                Some(&mut contexto),
            )?;
            let (dispositivo, contexto) = (dispositivo.unwrap(), contexto.unwrap());
            _ = contexto.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let dxgi: IDXGIDevice1 = dispositivo.cast()?;
            let fabrica: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let corrente = fabrica.CreateSwapChainForComposition(
                &dispositivo,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: 16,
                    Height: 16,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: BUFFERS,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Self {
                superficie: Mutex::new(Superficie {
                    corrente: corrente.cast()?,
                    tamanho: (16, 16),
                    pedido: ((16, 16), (1.0, 1.0)),
                    video: (0, 0),
                    giro: 0,
                    preencher: false,
                    fora: None,
                    imagem: Imagem::default(),
                    pintor: None,
                }),
                dispositivo,
                contexto,
            })
        }
    }

    /// Para entregar ao `SwapChainPanel`.
    pub fn corrente(&self) -> IUnknown {
        trancar(&self.superficie).corrente.cast().unwrap()
    }

    /// `true` quando mudou e o quadro parado precisa ser desenhado de novo.
    pub fn redimensionar(&self, pixels: (u32, u32), escala: (f32, f32)) -> bool {
        let novo = ((pixels.0.max(16), pixels.1.max(16)), escala);
        let mut s = trancar(&self.superficie);
        std::mem::replace(&mut s.pedido, novo) != novo
    }

    pub(crate) fn video(&self, tamanho: (u32, u32)) {
        trancar(&self.superficie).video = tamanho;
    }

    pub fn girar(&self, quartos: u8) {
        trancar(&self.superficie).giro = quartos % 4;
    }

    pub fn ajustar(&self, i: Imagem) {
        trancar(&self.superficie).imagem = i;
    }

    pub fn preencher(&self, sim: bool) {
        trancar(&self.superficie).preencher = sim;
    }

    /// Copia o quadro atual do player para a tela, sem mudar a proporção.
    pub(crate) fn mostrar(&self, player: &MediaPlayer) -> Result<()> {
        let mut s = trancar(&self.superficie);
        if s.video.0 == 0 || s.video.1 == 0 {
            return Ok(());
        }
        self.acertar(&mut s)?;
        self.limpar(&s)?;
        unsafe {
            let fundo: ID3D11Texture2D = s.corrente.GetBuffer(0)?;
            let girado = virado(s.video, s.giro);
            let onde = encaixar(girado, s.tamanho);
            let inteiro = if s.preencher {
                cobrir(girado, s.tamanho)
            } else {
                (onde.Width as u32, onde.Height as u32)
            };
            let cabe = !s.preencher || inteiro == s.tamanho;
            if s.giro == 0 && cabe && s.imagem == Imagem::default() {
                player.CopyFrameToVideoSurfaceWithTargetRectangle(&superficie(&fundo)?, onde)?;
            } else {
                let p = Pintura {
                    tela: s.tamanho,
                    visto: (inteiro.0.min(s.tamanho.0), inteiro.1.min(s.tamanho.1)),
                    inteiro,
                    giro: s.giro,
                    imagem: s.imagem,
                };
                self.pintar(&mut s, player, &fundo, p)?;
            }
            s.corrente.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    /// O quadro vai primeiro para fora da tela, no tamanho em que será visto e sem girar: o giro do próprio
    /// player encolhe o vídeo.
    fn pintar(&self, s: &mut Superficie, player: &MediaPlayer, para: &ID3D11Texture2D, p: Pintura) -> Result<()> {
        let origem = virado(p.inteiro, p.giro);
        let fora = self.fora(s, origem)?;
        let todo = Rect {
            X: 0.0,
            Y: 0.0,
            Width: origem.0 as f32,
            Height: origem.1 as f32,
        };
        player.CopyFrameToVideoSurfaceWithTargetRectangle(&superficie(&fora)?, todo)?;
        if s.pintor.is_none() {
            s.pintor = Some(Pintor::novo(&self.dispositivo)?);
        }
        s.pintor.as_ref().unwrap().pintar(&self.contexto, &fora, para, p)
    }

    /// O quadro atual no tamanho do vídeo, com o giro e os ajustes, em BGRA.
    pub(crate) fn quadro(&self, player: &MediaPlayer) -> Result<(u32, u32, Vec<u8>)> {
        let mut s = trancar(&self.superficie);
        let tela = virado(s.video, s.giro);
        if tela.0 == 0 || tela.1 == 0 {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let alvo = self.textura(tela)?;
        let p = Pintura {
            tela,
            visto: tela,
            inteiro: tela,
            giro: s.giro,
            imagem: s.imagem,
        };
        self.pintar(&mut s, player, &alvo, p)?;
        self.copiar(&alvo)
    }

    fn fora(&self, s: &mut Superficie, tamanho: (u32, u32)) -> Result<ID3D11Texture2D> {
        if let Some((t, x)) = &s.fora
            && *t == tamanho
        {
            return Ok(x.clone());
        }
        s.fora = None;
        let x = self.textura(tamanho)?;
        s.fora = Some((tamanho, x.clone()));
        Ok(x)
    }

    fn textura(&self, tamanho: (u32, u32)) -> Result<ID3D11Texture2D> {
        let d = D3D11_TEXTURE2D_DESC {
            Width: tamanho.0,
            Height: tamanho.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let mut x = None;
        unsafe { self.dispositivo.CreateTexture2D(&d, None, Some(&mut x))? };
        Ok(x.unwrap())
    }

    pub fn apagar(&self) {
        let mut s = trancar(&self.superficie);
        s.video = (0, 0);
        s.fora = None;
        if self.acertar(&mut s).is_ok() && self.limpar(&s).is_ok() {
            unsafe { _ = s.corrente.Present(0, DXGI_PRESENT(0)) };
        }
    }

    fn acertar(&self, s: &mut Superficie) -> Result<()> {
        let (tamanho, escala) = s.pedido;
        if s.tamanho == tamanho {
            return Ok(());
        }
        unsafe {
            self.contexto.ClearState();
            self.contexto.Flush();
            s.corrente.ResizeBuffers(
                BUFFERS,
                tamanho.0,
                tamanho.1,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            // O painel mede em pixels lógicos; a imagem já vem em pixels reais.
            s.corrente.SetMatrixTransform(&DXGI_MATRIX_3X2_F {
                _11: 1.0 / escala.0,
                _22: 1.0 / escala.1,
                ..Default::default()
            })?;
        }
        s.tamanho = tamanho;
        Ok(())
    }

    fn limpar(&self, s: &Superficie) -> Result<()> {
        unsafe {
            let fundo: ID3D11Texture2D = s.corrente.GetBuffer(0)?;
            let mut alvo = None;
            self.dispositivo.CreateRenderTargetView(&fundo, None, Some(&mut alvo))?;
            if let Some(alvo) = alvo {
                self.contexto.ClearRenderTargetView(&alvo, &[0.0, 0.0, 0.0, 1.0]);
            }
        }
        Ok(())
    }

    /// Copia a imagem mostrada, em BGRA.
    pub fn foto(&self) -> Result<(u32, u32, Vec<u8>)> {
        let s = trancar(&self.superficie);
        // Depois do Present, a imagem mostrada é o buffer 1.
        self.copiar(&unsafe { s.corrente.GetBuffer(1)? })
    }

    fn copiar(&self, origem: &ID3D11Texture2D) -> Result<(u32, u32, Vec<u8>)> {
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            origem.GetDesc(&mut d);
            d.Usage = D3D11_USAGE_STAGING;
            d.BindFlags = 0;
            d.MiscFlags = 0;
            d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut copia = None;
            self.dispositivo.CreateTexture2D(&d, None, Some(&mut copia))?;
            let copia = copia.unwrap();
            self.contexto.CopyResource(&copia, origem);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.contexto.Map(&copia, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let mut v = Vec::with_capacity((d.Width * d.Height * 4) as usize);
            for y in 0..d.Height as usize {
                // SAFETY: a textura mapeada tem `Height` linhas de `RowPitch` bytes, até o `Unmap`.
                let linha = (m.pData as *const u8).add(y * m.RowPitch as usize);
                v.extend(std::slice::from_raw_parts(linha, d.Width as usize * 4));
            }
            self.contexto.Unmap(&copia, 0);
            Ok((d.Width, d.Height, v))
        }
    }
}

/// Onde o vídeo fica: inteiro e no meio.
fn encaixar(video: (u32, u32), tela: (u32, u32)) -> Rect {
    let (vl, va) = (video.0 as f32, video.1 as f32);
    let (tl, ta) = (tela.0 as f32, tela.1 as f32);
    let e = (tl / vl).min(ta / va);
    let (l, a) = ((vl * e).round().min(tl), (va * e).round().min(ta));
    Rect {
        X: ((tl - l) / 2.0).floor(),
        Y: ((ta - a) / 2.0).floor(),
        Width: l,
        Height: a,
    }
}

fn superficie(t: &ID3D11Texture2D) -> Result<IDirect3DSurface> {
    unsafe { CreateDirect3D11SurfaceFromDXGISurface(&t.cast::<IDXGISurface>()?)?.cast() }
}

fn virado((l, a): (u32, u32), giro: u8) -> (u32, u32) {
    if giro.is_multiple_of(2) { (l, a) } else { (a, l) }
}

/// O menor tamanho que cobre a tela inteira sem mudar a proporção, até o limite da placa de vídeo.
fn cobrir(video: (u32, u32), tela: (u32, u32)) -> (u32, u32) {
    const LIMITE: f64 = 16384.0;
    let (vl, va) = (f64::from(video.0), f64::from(video.1));
    let e = (f64::from(tela.0) / vl).max(f64::from(tela.1) / va);
    let lado = |v: f64, t: u32| ((v * e).round().min(LIMITE) as u32).max(t);
    (lado(vl, tela.0), lado(va, tela.1))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn video_encaixado() {
        let r = |v, t| {
            let r = encaixar(v, t);
            (r.X, r.Y, r.Width, r.Height)
        };
        assert_eq!(r((1920, 1080), (1000, 1000)), (0.0, 218.0, 1000.0, 563.0));
        assert_eq!(r((720, 1280), (1280, 720)), (437.0, 0.0, 405.0, 720.0));
        assert_eq!(r((640, 360), (1280, 720)), (0.0, 0.0, 1280.0, 720.0));
        assert_eq!(cobrir((1920, 1080), (1000, 1000)), (1778, 1000));
        assert_eq!(cobrir((640, 360), (1280, 720)), (1280, 720));
    }
}
