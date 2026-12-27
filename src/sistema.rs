//! Pedidos diretos ao Windows: janela, tela cheia, diálogos e pastas conhecidas.
//!
//! Nos blocos `unsafe`, os textos e as estruturas vivem durante as chamadas e a janela é a do próprio app. O
//! que foge disto está explicado no lugar.

use std::cell::Cell;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect, MonitorFromWindow,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, PCWSTR, w};

/// O mesmo número usado no `build.rs`.
const ICONE: usize = 1;

/// Números próprios do temporizador e do acompanhamento da janela pequena.
const ARRASTE: usize = 71;
const VIGIA_MENOR: usize = 72;

thread_local! {
    /// Onde o usuário deixou a janela pequena.
    static JANELINHA: Cell<Option<RECT>> = const { Cell::new(None) };
    /// O mouse e a janela quando ela foi pega.
    static PEGOU: Cell<Option<(POINT, RECT)>> = const { Cell::new(None) };
    static ANTES: Cell<Option<(isize, WINDOWPLACEMENT)>> = const { Cell::new(None) };
}

fn da(janela: isize) -> HWND {
    HWND(janela as *mut c_void)
}

pub fn por_icone(janela: isize) {
    // SAFETY: o número no lugar do nome é previsto por LoadImageW.
    unsafe {
        let modulo = GetModuleHandleW(None).unwrap_or_default();
        for (tipo, l, a) in [(ICON_SMALL, SM_CXSMICON, SM_CYSMICON), (ICON_BIG, SM_CXICON, SM_CYICON)] {
            if let Ok(i) = LoadImageW(
                Some(modulo.into()),
                PCWSTR(ICONE as *const u16),
                IMAGE_ICON,
                GetSystemMetrics(l),
                GetSystemMetrics(a),
                LR_DEFAULTCOLOR,
            ) {
                SendMessageW(
                    da(janela),
                    WM_SETICON,
                    Some(WPARAM(tipo as usize)),
                    Some(LPARAM(i.0 as isize)),
                );
            }
        }
    }
}

/// Só na thread da janela. Guarda a posição para voltar igual.
pub fn tela_cheia(janela: isize, sim: bool) {
    let h = da(janela);
    unsafe {
        match (sim, ANTES.take()) {
            (true, None) => {
                let estilo = GetWindowLongPtrW(h, GWL_STYLE);
                let mut p = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let mut m = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                _ = GetWindowPlacement(h, &mut p);
                if !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
                    return;
                }
                ANTES.set(Some((estilo, p)));
                SetWindowLongPtrW(h, GWL_STYLE, estilo & !((WS_OVERLAPPEDWINDOW | WS_MAXIMIZE).0 as isize));
                let RECT {
                    left,
                    top,
                    right,
                    bottom,
                } = m.rcMonitor;
                _ = SetWindowPos(
                    h,
                    Some(HWND_TOP),
                    left,
                    top,
                    right - left,
                    bottom - top,
                    SWP_FRAMECHANGED,
                );
            }
            (false, Some((estilo, p))) => {
                SetWindowLongPtrW(h, GWL_STYLE, estilo);
                _ = SetWindowPlacement(h, &p);
                _ = SetWindowPos(
                    h,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
            (_, antes) => ANTES.set(antes),
        }
    }
}

/// Janelinha, em pontos.
const MENOR: (i32, i32) = (480, 270);
const MINIMA: (i32, i32) = (256, 144);

fn por_acima(h: HWND, sim: bool) {
    let onde = if sim { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: só muda a ordem da janela do próprio app.
    unsafe {
        _ = SetWindowPos(h, Some(onde), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Na janelinha, vale um tamanho mínimo menor que o da janela normal.
unsafe extern "system" fn vigiar_menor(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: chamada pelo Windows na thread da janela; nas duas mensagens tratadas, `l` aponta para a
    // estrutura de cada uma, que começa pelo retângulo em WM_NCCALCSIZE.
    unsafe {
        if m == WM_TIMER && w.0 == ARRASTE {
            arrastar(h);
            return LRESULT(0);
        }
        let topo = (m == WM_NCCALCSIZE && l.0 != 0).then(|| (*(l.0 as *const RECT)).top);
        let r = DefSubclassProc(h, m, w, l);
        if let Some(t) = topo {
            // Sem título, sobraria uma faixa clara em cima.
            (*(l.0 as *mut RECT)).top = t;
        }
        if m == WM_GETMINMAXINFO && l.0 != 0 {
            let i = &mut *(l.0 as *mut MINMAXINFO);
            i.ptMinTrackSize = POINT {
                x: em_pixels(h, MINIMA.0),
                y: em_pixels(h, MINIMA.1),
            };
        }
        r
    }
}

fn em_pixels(h: HWND, pontos: i32) -> i32 {
    // SAFETY: só consulta a janela do próprio app.
    pontos * unsafe { GetDpiForWindow(h) }.max(96) as i32 / 96
}

/// Vídeo em uma janela pequena, sem moldura e sempre por cima das outras. Só na thread da janela e
/// fora da tela cheia.
pub fn janelinha(janela: isize, sim: bool) {
    let h = HWND(janela as *mut c_void);
    // SAFETY: a janela é a do próprio app e as estruturas vivem durante as chamadas.
    unsafe {
        match (sim, ANTES.take()) {
            (true, None) => {
                let estilo = GetWindowLongPtrW(h, GWL_STYLE);
                let mut p = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let mut m = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                _ = GetWindowPlacement(h, &mut p);
                if !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
                    return;
                }
                ANTES.set(Some((estilo, p)));
                _ = SetWindowSubclass(h, Some(vigiar_menor), VIGIA_MENOR, 0);
                if estilo & WS_MAXIMIZE.0 as isize != 0 {
                    _ = ShowWindow(h, SW_RESTORE);
                }
                // A borda de redimensionar fica; o título sai.
                let sem = (WS_CAPTION | WS_MAXIMIZE | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0 as isize;
                SetWindowLongPtrW(h, GWL_STYLE, estilo & !sem | WS_THICKFRAME.0 as isize);
                let (l, a) = (em_pixels(h, MENOR.0), em_pixels(h, MENOR.1));
                let folga = em_pixels(h, 16);
                let canto = RECT {
                    left: m.rcWork.right - l - folga,
                    top: m.rcWork.bottom - a - folga,
                    right: m.rcWork.right - folga,
                    bottom: m.rcWork.bottom - folga,
                };
                // Volta para onde o usuário a deixou, se aquela tela ainda existe.
                let r = JANELINHA
                    .get()
                    .filter(|r| !MonitorFromRect(r, MONITOR_DEFAULTTONULL).is_invalid())
                    .unwrap_or(canto);
                _ = SetWindowPos(
                    h,
                    Some(HWND_TOPMOST),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED,
                );
            }
            (false, Some((estilo, p))) => {
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_ok() {
                    JANELINHA.set(Some(r));
                }
                _ = RemoveWindowSubclass(h, Some(vigiar_menor), VIGIA_MENOR);
                PEGOU.set(None);
                por_acima(h, false);
                SetWindowLongPtrW(h, GWL_STYLE, estilo);
                _ = SetWindowPlacement(h, &p);
                _ = SetWindowPos(
                    h,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
            (_, antes) => ANTES.set(antes),
        }
    }
}

/// O botão do mouse desceu sobre a janelinha: ela segue o ponteiro até ele soltar.
pub fn pegar(janela: isize) {
    let h = HWND(janela as *mut c_void);
    let (mut p, mut r) = (POINT::default(), RECT::default());
    // SAFETY: as estruturas vivem durante as chamadas, e a janela é a do próprio app.
    unsafe {
        if GetCursorPos(&mut p).is_ok() && GetWindowRect(h, &mut r).is_ok() {
            PEGOU.set(Some((p, r)));
            SetTimer(Some(h), ARRASTE, 10, None);
        }
    }
}

fn arrastar(h: HWND) {
    let mut p = POINT::default();
    // SAFETY: só consulta o mouse e muda a posição da janela do próprio app.
    unsafe {
        // Para canhotos, o botão principal pode ser o direito.
        let apertado = [VK_LBUTTON, VK_RBUTTON]
            .iter()
            .any(|b| GetAsyncKeyState(i32::from(b.0)) < 0)
            && GetCursorPos(&mut p).is_ok();
        let Some((de, r)) = PEGOU.get().filter(|_| apertado) else {
            PEGOU.set(None);
            _ = KillTimer(Some(h), ARRASTE);
            return;
        };
        // Um clique parado ou um pouco tremido não move.
        if (p.x - de.x).abs() + (p.y - de.y).abs() < 4 {
            return;
        }
        _ = SetWindowPos(
            h,
            None,
            r.left + p.x - de.x,
            r.top + p.y - de.y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Com um vídeo tocando, a tela não apaga. Transmitindo, ela pode apagar, mas o computador não suspende: o aparelho
/// busca o arquivo aqui.
pub fn manter_acesa(tela: bool, computador: bool) {
    let mut como = ES_CONTINUOUS;
    if tela {
        como |= ES_DISPLAY_REQUIRED;
    }
    if computador {
        como |= ES_SYSTEM_REQUIRED;
    }
    unsafe { _ = SetThreadExecutionState(como) };
}

#[derive(Clone, Copy, PartialEq)]
pub enum Escolha {
    Midia,
    Pasta,
    Legenda,
}

/// Bloqueia até o usuário escolher; chame fora da thread da janela.
pub fn escolher(janela: isize, o_que: Escolha) -> Vec<PathBuf> {
    abrir_dialogo(janela, o_que).unwrap_or_default()
}

fn abrir_dialogo(janela: isize, o_que: Escolha) -> windows::core::Result<Vec<PathBuf>> {
    let e: Vec<String> = nucleo::biblioteca::extensoes()
        .chain(["m3u", "m3u8"])
        .map(|e| format!("*.{e}"))
        .collect();
    let e = HSTRING::from(e.join(";"));
    // SAFETY: a thread é própria desta escolha e inicia o COM antes de usá-lo.
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        let modo = match o_que {
            Escolha::Pasta => FOS_PICKFOLDERS,
            Escolha::Midia => FOS_ALLOWMULTISELECT,
            Escolha::Legenda => FILEOPENDIALOGOPTIONS(0),
        };
        d.SetOptions(d.GetOptions()? | modo | FOS_FORCEFILESYSTEM)?;
        if o_que == Escolha::Legenda {
            d.SetFileTypes(&[Common::COMDLG_FILTERSPEC {
                pszName: w!("Legendas"),
                pszSpec: w!("*.srt;*.vtt;*.ttml"),
            }])?;
        }
        if o_que == Escolha::Midia {
            let tipo = |nome, padrao| Common::COMDLG_FILTERSPEC {
                pszName: nome,
                pszSpec: padrao,
            };
            d.SetFileTypes(&[
                tipo(w!("Músicas, vídeos e listas"), PCWSTR(e.as_ptr())),
                tipo(w!("Todos os arquivos"), w!("*.*")),
            ])?;
        }
        d.Show(Some(da(janela)))?;
        let itens = d.GetResults()?;
        let mut v = Vec::new();
        for i in 0..itens.GetCount()? {
            let nome = itens.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            v.extend(nome.to_string().ok().map(PathBuf::from));
            CoTaskMemFree(Some(nome.0 as _));
        }
        Ok(v)
    }
}

/// Pergunta onde salvar, com um nome já sugerido. Bloqueia; chame fora da thread da janela.
pub fn salvar_como(janela: isize, sugestao: &Path) -> Option<PathBuf> {
    let extensao = sugestao.extension()?.to_string_lossy().into_owned();
    let nome = HSTRING::from(sugestao.file_name()?);
    let (tipo, padrao) = (
        HSTRING::from(extensao.to_uppercase()),
        HSTRING::from(format!("*.{extensao}")),
    );
    // SAFETY: a thread é própria desta escolha e inicia o COM antes de usá-lo.
    unsafe {
        _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_ALL).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)
            .ok()?;
        d.SetFileTypes(&[Common::COMDLG_FILTERSPEC {
            pszName: PCWSTR(tipo.as_ptr()),
            pszSpec: PCWSTR(padrao.as_ptr()),
        }])
        .ok()?;
        d.SetDefaultExtension(&HSTRING::from(extensao)).ok()?;
        d.SetFileName(&nome).ok()?;
        if let Some(p) = sugestao.parent()
            && let Ok(p) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p), None)
        {
            _ = d.SetFolder(&p);
        }
        d.Show(Some(da(janela))).ok()?;
        let t = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let p = t.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(t.0 as _));
        p
    }
}

pub fn pasta_de_imagens() -> Option<PathBuf> {
    conhecida(&FOLDERID_Pictures)
}

/// A pasta *Músicas* ou *Vídeos* do usuário.
pub fn pasta_do_usuario(video: bool) -> Vec<PathBuf> {
    let id = if video { &FOLDERID_Videos } else { &FOLDERID_Music };
    conhecida(id).into_iter().collect()
}

/// Abre o Explorador com o arquivo selecionado.
pub fn mostrar_na_pasta(p: &Path) {
    // As aspas vão no meio do argumento, o que o Rust não faria sozinho. Nomes de arquivo não têm aspas.
    _ = Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", p.display()))
        .spawn();
}

fn conhecida(id: &GUID) -> Option<PathBuf> {
    // SAFETY: o Windows aloca o texto, copiado antes de ser liberado.
    unsafe {
        let t = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let c = t.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(t.0 as _));
        c
    }
}
