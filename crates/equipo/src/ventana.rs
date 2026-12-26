//! Ventana del que mira: dibuja cada cuadro apenas llega y recoge el ratón y
//! el teclado mientras tiene el foco. No usa ganchos globales de teclado.

use crate::{
    Resultado,
    video::{Convertidor, Decodificador, Grafica, Multimedia, PintorSimple},
};
use nucleo::mensajes::{BotonRaton, Control, Cuadro, Motivo};
use std::{
    cell::Cell,
    sync::mpsc::{Receiver, Sender, channel},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D11::ID3D11Texture2D,
            Dxgi::{Common::*, *},
            Gdi::{
                BLACK_BRUSH, GetMonitorInfoW, GetStockObject, HBRUSH, MONITOR_DEFAULTTONEAREST,
                MONITORINFO, MonitorFromWindow, ScreenToClient,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_MENU, VK_RETURN,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

const HAY_ALGO: u32 = WM_APP + 1;

enum Orden {
    Cuadro(Cuadro),
    Cerrar,
}

/// Mando a distancia de la ventana, para usar desde otros hilos.
pub struct Asa {
    ordenes: Sender<Orden>,
    ventana: isize,
}

impl Asa {
    pub fn dibujar(&self, cuadro: Cuadro) {
        self.mandar(Orden::Cuadro(cuadro));
    }

    fn mandar(&self, orden: Orden) {
        if self.ordenes.send(orden).is_ok() {
            // SAFETY: se puede avisar desde cualquier hilo. Si la ventana ya
            // no existe, Windows devuelve un error y no pasa nada.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.ventana as *mut _)),
                    HAY_ALGO,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

impl Drop for Asa {
    fn drop(&mut self) {
        self.mandar(Orden::Cerrar);
    }
}

/// Abre la ventana en su propio hilo. `avisar` recibe el ratón, el teclado y,
/// al cerrarla, un `Adios`.
pub fn abrir(
    titulo: String,
    tamano: (u32, u32),
    avisar: impl Fn(Control) + Send + 'static,
) -> Resultado<Asa> {
    let (ordenes, llegan) = channel();
    let (lista, espera) = channel();
    std::thread::Builder::new()
        .name("visor".into())
        .spawn(move || {
            let preparar = || -> Resultado<(Multimedia, Visor)> {
                Ok((Multimedia::encender()?, Visor::nuevo(&titulo, tamano)?))
            };
            match preparar() {
                Ok((_multimedia, mut visor)) => {
                    let _ = lista.send(Ok(visor.ventana.0 as isize));
                    visor.vivir(&llegan, &avisar);
                    drop(visor);
                    avisar(Control::Adios(Motivo::Normal));
                }
                Err(error) => {
                    let _ = lista.send(Err(error));
                }
            }
        })
        .map_err(|_| E_FAIL)?;
    let ventana = espera.recv().map_err(|_| E_FAIL)??;
    Ok(Asa { ordenes, ventana })
}

thread_local! {
    // Avisos que Windows entrega por `atender`, para tratarlos en `vivir`.
    static CERRAR: Cell<bool> = const { Cell::new(false) };
    static SIN_FOCO: Cell<bool> = const { Cell::new(false) };
    static OTRO_TAMANO: Cell<bool> = const { Cell::new(false) };
}

extern "system" fn atender(ventana: HWND, aviso: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match aviso {
        WM_CLOSE => CERRAR.set(true),
        WM_KILLFOCUS => SIN_FOCO.set(true),
        WM_SIZE => OTRO_TAMANO.set(true),
        WM_ERASEBKGND => return LRESULT(1),
        // SAFETY: se devuelven a Windows los mismos valores que entregó.
        _ => return unsafe { DefWindowProcW(ventana, aviso, w, l) },
    }
    // SAFETY: despierta el ciclo de `vivir` en este mismo hilo.
    unsafe {
        let _ = PostMessageW(Some(ventana), HAY_ALGO, WPARAM(0), LPARAM(0));
    }
    LRESULT(0)
}

/// Forma de mostrar el video, según lo que tenga este PC.
enum Pintor {
    Tarjeta {
        grafica: Grafica,
        cadena: IDXGISwapChain1,
        decodificador: Option<Decodificador>,
        convertidor: Option<Convertidor>,
        lienzo: (u32, u32),
    },
    Procesador(Option<PintorSimple>),
}

impl Pintor {
    fn nuevo(ventana: HWND, video: (u32, u32)) -> Self {
        let con_tarjeta = || -> Resultado<Self> {
            let grafica = Grafica::principal()?;
            // Prueba todas las piezas antes de confiar en la tarjeta.
            Convertidor::nuevo(&grafica, video, video)?;
            Decodificador::nuevo(&grafica, video.0, video.1)?;
            Ok(Self::Tarjeta {
                cadena: crear_cadena(&grafica, ventana)?,
                grafica,
                decodificador: None,
                convertidor: None,
                lienzo: (0, 0),
            })
        };
        if crate::video::sin_tarjeta() {
            return Self::Procesador(None);
        }
        con_tarjeta().unwrap_or(Self::Procesador(None))
    }

    /// Olvida lo anterior: el próximo cuadro tiene que ser completo.
    fn reiniciar(&mut self) {
        match self {
            Self::Tarjeta {
                decodificador,
                convertidor,
                ..
            } => {
                *decodificador = None;
                *convertidor = None;
            }
            Self::Procesador(pintor) => *pintor = None,
        }
    }

    fn pintar(&mut self, ventana: HWND, cuadro: &Cuadro, lienzo: (u32, u32)) -> Resultado<()> {
        let tamano = (u32::from(cuadro.ancho), u32::from(cuadro.alto));
        let visible = lienzo.0 > 0 && lienzo.1 > 0;
        match self {
            Self::Procesador(pintor) => {
                let pintor = match pintor {
                    Some(pintor) => pintor,
                    None if cuadro.completo => {
                        pintor.insert(PintorSimple::nuevo(tamano.0, tamano.1)?)
                    }
                    None => return Err(E_FAIL.into()),
                };
                if pintor.descomprimir(&cuadro.datos)? && visible {
                    pintor.dibujar(ventana, encajar(tamano, lienzo));
                }
                Ok(())
            }
            Self::Tarjeta {
                grafica,
                cadena,
                decodificador,
                convertidor,
                lienzo: anterior,
            } => {
                let decodificador = match decodificador {
                    Some(decodificador) => decodificador,
                    None if cuadro.completo => {
                        decodificador.insert(Decodificador::nuevo(grafica, tamano.0, tamano.1)?)
                    }
                    // Sin un cuadro completo no hay por dónde empezar.
                    None => return Err(E_FAIL.into()),
                };
                let imagen = match decodificador.descomprimir(&cuadro.datos)? {
                    Some(imagen) if visible => imagen,
                    _ => return Ok(()),
                };
                // SAFETY: no queda ninguna referencia a las imágenes de la
                // cadena cuando se cambia su tamaño, como exige Windows.
                unsafe {
                    if lienzo != *anterior {
                        cadena.ResizeBuffers(
                            0,
                            lienzo.0,
                            lienzo.1,
                            DXGI_FORMAT_UNKNOWN,
                            DXGI_SWAP_CHAIN_FLAG(0),
                        )?;
                        *anterior = lienzo;
                    }
                    let convertidor = match convertidor {
                        Some(c) if c.entrada == tamano && c.salida == lienzo => c,
                        otro => otro.insert(Convertidor::nuevo(grafica, tamano, lienzo)?),
                    };
                    let fondo: ID3D11Texture2D = cadena.GetBuffer(0)?;
                    convertidor.pasar(
                        &imagen.textura,
                        imagen.capa,
                        &fondo,
                        Some(encajar(tamano, lienzo)),
                    )?;
                    drop(fondo);
                    cadena.Present(0, DXGI_PRESENT(0)).ok()
                }
            }
        }
    }
}

struct Visor {
    ventana: HWND,
    pintor: Pintor,
    video: (u32, u32),
    botones: u32,
    /// Tamaño y lugar de antes de la pantalla completa.
    antes: Option<WINDOWPLACEMENT>,
}

impl Visor {
    fn nuevo(titulo: &str, video: (u32, u32)) -> Resultado<Self> {
        // SAFETY: los textos y estructuras viven toda la llamada. Registrar la
        // clase otra vez falla sin daño: se usa la que ya existe.
        unsafe {
            let modulo = GetModuleHandleW(None)?;
            let clase = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(atender),
                hInstance: modulo.into(),
                hIcon: LoadIconW(Some(modulo.into()), PCWSTR(std::ptr::without_provenance(1)))
                    .unwrap_or_default(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: w!("MiRemotoVisor"),
                ..Default::default()
            };
            RegisterClassExW(&clase);
            let ventana = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("MiRemotoVisor"),
                &HSTRING::from(titulo),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                None,
                None,
                Some(modulo.into()),
                None,
            )?;
            CERRAR.set(false);
            let visor = Self {
                ventana,
                pintor: Pintor::nuevo(ventana, video),
                video,
                botones: 0,
                antes: None,
            };
            visor.acomodar()?;
            let _ = ShowWindow(ventana, SW_SHOW);
            let _ = SetForegroundWindow(ventana);
            Ok(visor)
        }
    }

    fn monitor(&self) -> MONITORINFO {
        let mut datos = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `datos` lleva su tamaño y vive toda la llamada.
        unsafe {
            let monitor = MonitorFromWindow(self.ventana, MONITOR_DEFAULTTONEAREST);
            let _ = GetMonitorInfoW(monitor, &mut datos);
        }
        datos
    }

    /// Centra la ventana, sin pasar del 85 % de la pantalla.
    fn acomodar(&self) -> Resultado<()> {
        let libre = self.monitor().rcWork;
        let (w, h) = (libre.right - libre.left, libre.bottom - libre.top);
        let (vw, vh) = (self.video.0.max(1) as f32, self.video.1.max(1) as f32);
        let escala = (w as f32 * 0.85 / vw).min(h as f32 * 0.85 / vh).min(1.0);
        let (ancho, alto) = ((vw * escala) as i32, (vh * escala) as i32);
        // SAFETY: ventana propia y viva.
        unsafe {
            SetWindowPos(
                self.ventana,
                None,
                libre.left + (w - ancho) / 2,
                libre.top + (h - alto) / 2,
                ancho,
                alto,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
    }

    fn vivir(&mut self, llegan: &Receiver<Orden>, avisar: &impl Fn(Control)) {
        let mut aviso = MSG::default();
        // SAFETY: `aviso` es local y los mensajes son de este hilo.
        while unsafe { GetMessageW(&mut aviso, None, 0, 0) }.0 > 0 {
            if SIN_FOCO.take() {
                self.botones = 0;
                avisar(Control::SoltarTodo);
            }
            if aviso.message == HAY_ALGO {
                if CERRAR.get() || !self.recibir(llegan, avisar) {
                    return;
                }
                if OTRO_TAMANO.take() {
                    // El próximo cuadro se dibuja con el tamaño nuevo.
                    avisar(Control::CuadroCompleto);
                }
            } else if !self.entrada(&aviso, avisar) {
                // SAFETY: el mensaje llegó tal cual de `GetMessageW`.
                unsafe {
                    DispatchMessageW(&aviso);
                }
            }
        }
    }

    /// Dibuja lo que haya llegado. `false` si hay que cerrar.
    fn recibir(&mut self, llegan: &Receiver<Orden>, avisar: &impl Fn(Control)) -> bool {
        while let Ok(orden) = llegan.try_recv() {
            let Orden::Cuadro(cuadro) = orden else {
                return false;
            };
            if self.dibujar(&cuadro).is_err() {
                // Empieza de cero con un cuadro completo.
                self.pintor.reiniciar();
                avisar(Control::CuadroCompleto);
            }
            avisar(Control::Visto {
                numero: cuadro.numero,
            });
        }
        true
    }

    fn dibujar(&mut self, cuadro: &Cuadro) -> Resultado<()> {
        let tamano = (u32::from(cuadro.ancho), u32::from(cuadro.alto));
        if tamano != self.video {
            self.video = tamano;
            self.pintor.reiniciar();
        }
        let lienzo = self.cliente();
        self.pintor.pintar(self.ventana, cuadro, lienzo)
    }

    fn cliente(&self) -> (u32, u32) {
        let mut zona = RECT::default();
        // SAFETY: ventana propia y `zona` local.
        unsafe {
            let _ = GetClientRect(self.ventana, &mut zona);
        }
        (zona.right.max(0) as u32, zona.bottom.max(0) as u32)
    }

    /// Ratón y teclado. `false` si el mensaje no es de entrada.
    fn entrada(&mut self, aviso: &MSG, avisar: &impl Fn(Control)) -> bool {
        use BotonRaton::*;
        let boton_x = || match (aviso.wParam.0 >> 16) as u16 {
            XBUTTON1 => Atras,
            _ => Adelante,
        };
        let giro = (aviso.wParam.0 >> 16) as u16 as i16;
        match aviso.message {
            WM_MOUSEMOVE => self.mover(punto(aviso.lParam), avisar),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => self.boton(Izquierdo, true, aviso, avisar),
            WM_LBUTTONUP => self.boton(Izquierdo, false, aviso, avisar),
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => self.boton(Derecho, true, aviso, avisar),
            WM_RBUTTONUP => self.boton(Derecho, false, aviso, avisar),
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => self.boton(Medio, true, aviso, avisar),
            WM_MBUTTONUP => self.boton(Medio, false, aviso, avisar),
            WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => self.boton(boton_x(), true, aviso, avisar),
            WM_XBUTTONUP => self.boton(boton_x(), false, aviso, avisar),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let mut lugar = punto(aviso.lParam);
                // SAFETY: ventana propia y `lugar` local.
                unsafe {
                    let _ = ScreenToClient(self.ventana, &mut lugar);
                }
                self.mover(lugar, avisar);
                avisar(if aviso.message == WM_MOUSEWHEEL {
                    Control::Rueda {
                        vertical: giro,
                        horizontal: 0,
                    }
                } else {
                    Control::Rueda {
                        vertical: 0,
                        horizontal: giro,
                    }
                });
            }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
                let pulsada = matches!(aviso.message, WM_KEYDOWN | WM_SYSKEYDOWN);
                let codigo = (aviso.lParam.0 >> 16 & 0xFF) as u16;
                let extendida = aviso.lParam.0 >> 24 & 1 == 1;
                // SAFETY: consultas del estado del teclado de este hilo.
                let atajo = unsafe {
                    aviso.wParam.0 == usize::from(VK_RETURN.0)
                        && GetKeyState(VK_CONTROL.0.into()) < 0
                        && GetKeyState(VK_MENU.0.into()) < 0
                };
                if atajo {
                    if pulsada && aviso.lParam.0 >> 30 & 1 == 0 {
                        avisar(Control::SoltarTodo);
                        self.pantalla_completa();
                    }
                } else if codigo != 0 {
                    avisar(Control::Tecla {
                        codigo,
                        extendida,
                        pulsada,
                    });
                }
            }
            _ => return false,
        }
        true
    }

    fn mover(&self, lugar: POINT, avisar: &impl Fn(Control)) {
        let zona = encajar(self.video, self.cliente());
        let escala = |valor: i32, inicio: i32, fin: i32| {
            let largo = (fin - inicio - 1).max(1);
            ((valor - inicio).clamp(0, largo) as i64 * 65535 / largo as i64) as u16
        };
        avisar(Control::Mover {
            x: escala(lugar.x, zona.left, zona.right),
            y: escala(lugar.y, zona.top, zona.bottom),
        });
    }

    fn boton(&mut self, cual: BotonRaton, pulsado: bool, aviso: &MSG, avisar: &impl Fn(Control)) {
        self.mover(punto(aviso.lParam), avisar);
        avisar(Control::Boton { cual, pulsado });
        // Mientras haya un botón pulsado, el ratón sigue siendo nuestro
        // aunque salga de la ventana: así funciona arrastrar.
        // SAFETY: ventana propia, en su mismo hilo.
        unsafe {
            if pulsado {
                self.botones += 1;
                SetCapture(self.ventana);
            } else {
                self.botones = self.botones.saturating_sub(1);
                if self.botones == 0 {
                    let _ = ReleaseCapture();
                }
            }
        }
    }

    /// Entra o sale de pantalla completa (Ctrl + Alt + Enter).
    fn pantalla_completa(&mut self) {
        // SAFETY: ventana propia y estructuras locales con su tamaño.
        unsafe {
            if let Some(antes) = self.antes.take() {
                SetWindowLongPtrW(
                    self.ventana,
                    GWL_STYLE,
                    (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize,
                );
                let _ = SetWindowPlacement(self.ventana, &antes);
                let _ = SetWindowPos(
                    self.ventana,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            } else {
                let mut lugar = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(self.ventana, &mut lugar).is_err() {
                    return;
                }
                self.antes = Some(lugar);
                let toda = self.monitor().rcMonitor;
                SetWindowLongPtrW(self.ventana, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
                let _ = SetWindowPos(
                    self.ventana,
                    Some(HWND_TOP),
                    toda.left,
                    toda.top,
                    toda.right - toda.left,
                    toda.bottom - toda.top,
                    SWP_FRAMECHANGED,
                );
            }
        }
    }
}

impl Drop for Visor {
    fn drop(&mut self) {
        // SAFETY: ventana propia, destruida una sola vez y en su hilo.
        unsafe {
            let _ = DestroyWindow(self.ventana);
        }
    }
}

fn crear_cadena(grafica: &Grafica, ventana: HWND) -> Resultado<IDXGISwapChain1> {
    let descripcion = DXGI_SWAP_CHAIN_DESC1 {
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        ..Default::default()
    };
    // SAFETY: objetos válidos y estructura local.
    unsafe {
        let equipo: IDXGIDevice1 = grafica.equipo.cast()?;
        equipo.SetMaximumFrameLatency(1)?;
        let fabrica: IDXGIFactory2 = equipo.GetAdapter()?.GetParent()?;
        let cadena =
            fabrica.CreateSwapChainForHwnd(&grafica.equipo, ventana, &descripcion, None, None)?;
        fabrica.MakeWindowAssociation(ventana, DXGI_MWA_NO_ALT_ENTER)?;
        Ok(cadena)
    }
}

fn punto(l: LPARAM) -> POINT {
    POINT {
        x: i32::from(l.0 as u16 as i16),
        y: i32::from((l.0 >> 16) as u16 as i16),
    }
}

/// Zona más grande que cabe en el lienzo sin deformar el video.
fn encajar(video: (u32, u32), lienzo: (u32, u32)) -> RECT {
    let [vw, vh, lw, lh] = [video.0, video.1, lienzo.0, lienzo.1].map(|n| i64::from(n.max(1)));
    let (w, h) = if lw * vh > lh * vw {
        (lh * vw / vh, lh)
    } else {
        (lw, lw * vh / vw)
    };
    let (w, h) = (w.max(1), h.max(1));
    let (x, y) = ((lw - w) / 2, (lh - h) / 2);
    RECT {
        left: x as i32,
        top: y as i32,
        right: (x + w) as i32,
        bottom: (y + h) as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_video_cabe_centrado() {
        let r = encajar((1920, 1080), (1920, 1200));
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 60, 1920, 1140));
        let r = encajar((1000, 1000), (2000, 1000));
        assert_eq!((r.left, r.top, r.right, r.bottom), (500, 0, 1500, 1000));
    }

    #[test]
    fn lee_posiciones_negativas() {
        let l = LPARAM(((-5i16 as u16 as isize) << 16) | (-3i16 as u16 as isize));
        assert_eq!(punto(l), POINT { x: -3, y: -5 });
    }
}
