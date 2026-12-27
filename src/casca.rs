//! O que o próprio Windows já sabe dos arquivos: a miniatura e a duração, do mesmo cache do Explorador.
//!
//! Nos blocos `unsafe`, as estruturas vivem durante as chamadas, e a imagem é liberada depois de copiada.

use std::path::Path;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Media_Duration;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::*;
use windows::core::{HSTRING, Interface};

thread_local! {
    // SAFETY: inicia o COM uma vez por thread; em uma que já o iniciou, nada muda.
    static COM: () = unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
}

fn item(p: &Path) -> Option<IShellItem2> {
    COM.with(|()| {});
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(p), None).ok() }
}

/// Em segundos.
pub fn duracao(p: &Path) -> Option<f64> {
    let n = unsafe { item(p)?.GetUInt64(&PKEY_Media_Duration).ok()? };
    Some(n as f64 / 1e7)
}

/// Um BMP com até `largura` pontos de largura.
pub fn miniatura(p: &Path, largura: i32) -> Option<Vec<u8>> {
    let fabrica: IShellItemImageFactory = item(p)?.cast().ok()?;
    unsafe {
        let tamanho = SIZE {
            cx: largura,
            cy: largura,
        };
        let h = fabrica
            .GetImage(tamanho, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;
        let b = em_bmp(h);
        _ = DeleteObject(h.into());
        b
    }
}

unsafe fn em_bmp(h: HBITMAP) -> Option<Vec<u8>> {
    const ARQUIVO: usize = 14;
    const INFO: usize = size_of::<BITMAPINFOHEADER>();
    let mut b = BITMAP::default();
    // SAFETY: `h` é uma imagem válida e o destino tem o tamanho informado.
    unsafe { GetObjectW(h.into(), size_of::<BITMAP>() as i32, Some((&raw mut b).cast())) };
    if b.bmWidth <= 0 || b.bmHeight <= 0 {
        return None;
    }
    // Três bytes por ponto: a transparência das miniaturas nem sempre vem preenchida.
    let linha = (b.bmWidth as usize * 3).next_multiple_of(4);
    let total = linha * b.bmHeight as usize;
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: INFO as u32,
            biWidth: b.bmWidth,
            biHeight: b.bmHeight,
            biPlanes: 1,
            biBitCount: 24,
            biCompression: BI_RGB.0,
            biSizeImage: total as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut v = Vec::with_capacity(ARQUIVO + INFO + total);
    v.extend(b"BM");
    v.extend(((ARQUIVO + INFO + total) as u32).to_le_bytes());
    v.extend([0; 4]);
    v.extend(((ARQUIVO + INFO) as u32).to_le_bytes());
    // SAFETY: o cabeçalho é só de números, sem espaços entre eles.
    v.extend(unsafe { std::slice::from_raw_parts((&raw const info.bmiHeader).cast::<u8>(), INFO) });
    v.resize(ARQUIVO + INFO + total, 0);
    // SAFETY: `v` tem `total` bytes livres depois dos cabeçalhos, o que estas linhas ocupam.
    let lidas = unsafe {
        let dc = CreateCompatibleDC(None);
        let destino = v[ARQUIVO + INFO..].as_mut_ptr().cast();
        let n = GetDIBits(dc, h, 0, b.bmHeight as u32, Some(destino), &mut info, DIB_RGB_COLORS);
        _ = DeleteDC(dc);
        n
    };
    (lidas == b.bmHeight).then_some(v)
}
