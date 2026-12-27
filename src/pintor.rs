//! Desenha uma textura em outra pela placa de vídeo: corta, gira e ajusta brilho, contraste, cor e nitidez.
//!
//! Os blocos `unsafe` são chamadas a objetos COM que o próprio Rust segura enquanto são usados: os ponteiros
//! passados apontam para variáveis locais, vivas até a chamada voltar.

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::*;
use windows::core::{Interface, PCSTR, Result, s};

/// Ajustes da imagem; zero não muda nada, e cada um vai de -1 a 1 (a nitidez, de 0 a 1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Imagem {
    pub brilho: f64,
    pub contraste: f64,
    pub cor: f64,
    pub nitidez: f64,
}

/// O que e onde pintar.
#[derive(Clone, Copy)]
pub(crate) struct Pintura {
    pub tela: (u32, u32),
    /// Tamanho do que aparece, no meio da tela.
    pub visto: (u32, u32),
    /// Tamanho da imagem inteira, já girada; o que passa do `visto` é cortado por igual dos dois lados.
    pub inteiro: (u32, u32),
    /// Quartos de volta para a direita.
    pub giro: u8,
    pub imagem: Imagem,
}

const PROGRAMA: &str = r"
cbuffer Dados : register(b0) {
    float2 parte;
    float2 ponto;
    float brilho, contraste, cor, nitidez;
    uint giro;
    float3 sobra;
};
Texture2D quadro : register(t0);
SamplerState filtro : register(s0);

struct Canto { float4 onde : SV_Position; float2 uv : TEXCOORD0; };

// Um triângulo maior que a tela, sem nenhum buffer de vértices.
Canto vertice(uint n : SV_VertexID) {
    Canto c;
    c.uv = float2((n << 1) & 2, n & 2);
    c.onde = float4(c.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return c;
}

float4 pixel(Canto c) : SV_Target {
    float2 p = (c.uv - 0.5) * parte;
    if (giro == 1) p = float2(p.y, -p.x);
    else if (giro == 2) p = -p;
    else if (giro == 3) p = float2(-p.y, p.x);
    p += 0.5;
    float3 x = quadro.Sample(filtro, p).rgb;
    if (nitidez > 0) {
        float3 volta = quadro.Sample(filtro, p + float2(ponto.x, 0)).rgb
                     + quadro.Sample(filtro, p - float2(ponto.x, 0)).rgb
                     + quadro.Sample(filtro, p + float2(0, ponto.y)).rgb
                     + quadro.Sample(filtro, p - float2(0, ponto.y)).rgb;
        x += (x - volta / 4) * nitidez;
    }
    x = (x - 0.5) * contraste + 0.5 + brilho;
    x = lerp(dot(x, float3(0.2126, 0.7152, 0.0722)).xxx, x, cor);
    return float4(saturate(x), 1);
}
";

/// Na ordem do `cbuffer`, que o Direct3D lê de 16 em 16 bytes.
#[repr(C)]
struct Dados {
    parte: [f32; 2],
    ponto: [f32; 2],
    imagem: [f32; 4],
    giro: u32,
    sobra: [f32; 3],
}

pub(crate) struct Pintor {
    vertice: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    filtro: ID3D11SamplerState,
    dados: ID3D11Buffer,
}

impl Pintor {
    pub fn novo(d: &ID3D11Device) -> Result<Self> {
        let (mut vertice, mut pixel, mut filtro, mut dados) = (None, None, None, None);
        unsafe {
            d.CreateVertexShader(&compilar(s!("vertice"), s!("vs_4_0"))?, None, Some(&mut vertice))?;
            d.CreatePixelShader(&compilar(s!("pixel"), s!("ps_4_0"))?, None, Some(&mut pixel))?;
            d.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                },
                Some(&mut filtro),
            )?;
            d.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Dados>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut dados),
            )?;
        }
        Ok(Self {
            vertice: vertice.unwrap(),
            pixel: pixel.unwrap(),
            filtro: filtro.unwrap(),
            dados: dados.unwrap(),
        })
    }

    /// O resto da tela fica como estava.
    pub fn pintar(
        &self,
        c: &ID3D11DeviceContext,
        de: &ID3D11Texture2D,
        para: &ID3D11Texture2D,
        p: Pintura,
    ) -> Result<()> {
        let (mut quadro, mut alvo) = (None, None);
        let mut d = D3D11_TEXTURE2D_DESC::default();
        let i = p.imagem;
        unsafe {
            let dispositivo = c.GetDevice()?;
            dispositivo.CreateShaderResourceView(de, None, Some(&mut quadro))?;
            dispositivo.CreateRenderTargetView(para, None, Some(&mut alvo))?;
            de.GetDesc(&mut d);
            let dados = Dados {
                parte: [
                    p.visto.0 as f32 / p.inteiro.0 as f32,
                    p.visto.1 as f32 / p.inteiro.1 as f32,
                ],
                ponto: [1.0 / d.Width as f32, 1.0 / d.Height as f32],
                imagem: [
                    (i.brilho * 0.35) as f32,
                    // Dobra ou cai à metade nas pontas.
                    2f64.powf(i.contraste) as f32,
                    (1.0 + i.cor) as f32,
                    (i.nitidez * 2.0) as f32,
                ],
                giro: u32::from(p.giro % 4),
                sobra: [0.0; 3],
            };
            // O Windows usa o mesmo contexto em outras threads: ninguém pode mexer nele no meio do desenho.
            let tranca: ID3D11Multithread = c.cast()?;
            tranca.Enter();
            c.UpdateSubresource(&self.dados, 0, None, (&raw const dados).cast(), 0, 0);
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vertice, None);
            c.PSSetShader(&self.pixel, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.dados.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.filtro.clone())]));
            c.PSSetShaderResources(0, Some(&[quadro]));
            c.RSSetState(None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: ((p.tela.0 - p.visto.0) / 2) as f32,
                TopLeftY: ((p.tela.1 - p.visto.1) / 2) as f32,
                Width: p.visto.0 as f32,
                Height: p.visto.1 as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            c.OMSetBlendState(None, None, u32::MAX);
            c.OMSetDepthStencilState(None, 0);
            c.OMSetRenderTargets(Some(&[alvo]), None);
            c.Draw(3, 0);
            // Soltas, para a próxima cópia poder escrever na textura de origem.
            c.PSSetShaderResources(0, Some(&[None]));
            c.OMSetRenderTargets(None, None);
            tranca.Leave();
        }
        Ok(())
    }
}

fn compilar(entrada: PCSTR, alvo: PCSTR) -> Result<Vec<u8>> {
    let mut b: Option<ID3DBlob> = None;
    unsafe {
        D3DCompile(
            PROGRAMA.as_ptr().cast(),
            PROGRAMA.len(),
            None,
            None,
            None,
            entrada,
            alvo,
            0,
            0,
            &mut b,
            None,
        )?;
        let b = b.unwrap();
        // SAFETY: o blob tem `GetBufferSize` bytes e vive até o fim da cópia.
        Ok(std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()).to_vec())
    }
}
