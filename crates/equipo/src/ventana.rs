//! Ventana del que mira: dibuja cada cuadro apenas llega y recoge el ratón y
//! el teclado mientras tiene el foco. En pantalla completa se queda también con
//! los atajos de Windows. Ver `ganchos`.

use crate::{
    Resultado,
    ganchos::{Gancho, Pulsacion},
    video::{Convertidor, Decodificador, Grafica, Multimedia, PintorSimple},
};
use nucleo::mensajes::{BotonRaton, Control, Cuadro, Motivo};
use std::{
    cell::Cell,
    sync::mpsc::{Receiver, Sender, channel},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D11::ID3D11Texture2D,
            Dxgi::{Common::*, *},
            Gdi::{
                BLACK_BRUSH, ClientToScreen, GetMonitorInfoW, GetStockObject, HBRUSH,
                MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ScreenToClient,
            },
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_HOME, VK_MENU, VK_RETURN,
            },
            Shell::{ITaskbarList, TaskbarList},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

const HAY_ALGO: u32 = WM_APP + 1;
/// Medidas de la barra a escala 100 %.
const ALTO_BARRA: i32 = 40;
const PLEGADA: (i32, i32) = (112, 24);
/// Lo que hay que dejar el ratón arriba para que salga la barra: que no salga
/// al pasar hacia un botón del otro equipo.
const ESPERA_BORDE: Duration = Duration::from_millis(400);
/// Lo que tarda en irse al alejar el ratón.
const RATO_BORDE: Duration = Duration::from_millis(800);
/// Lo que se enseña al entrar en pantalla completa.
const RATO_ENTRAR: Duration = Duration::from_secs(4);
/// Menos ancho no deja ver los botones de la barra.
const MINIMO: (i32, i32) = (960, 540);

/// Lo que cuenta la ventana a quien la abrió.
pub enum Aviso {
    Control(Control),
    /// Entró o salió de pantalla completa.
    Completa(bool),
    /// Se plegó o desplegó la barra.
    Plegada(bool),
}

enum Orden {
    Cuadro(Cuadro),
    /// Ventana de la barra, que va pegada arriba.
    Barra(isize),
    Traer,
    Plegar(bool),
    Completa,
    Enfocar,
    /// Recogida antes que Windows, en pantalla completa.
    Tecla(Pulsacion),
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

    /// Pega arriba esta ventana, que vive en otro hilo del programa.
    pub fn poner_barra(&self, barra: isize) {
        self.mandar(Orden::Barra(barra));
    }

    pub fn plegar(&self, plegada: bool) {
        self.mandar(Orden::Plegar(plegada));
    }

    pub fn pantalla_completa(&self) {
        self.mandar(Orden::Completa);
    }

    /// La pone delante, aunque esté minimizada.
    pub fn traer(&self) {
        self.mandar(Orden::Traer);
    }

    /// Monitor donde está: ancho y alto en puntos reales, y escala en %.
    pub fn monitor(&self) -> Option<(u16, u16, u16)> {
        let ventana = HWND(self.ventana as *mut _);
        let mut datos = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut puntos, mut igual) = (96, 96);
        // SAFETY: estructuras locales con su tamaño. Si la ventana ya no
        // existe, Windows devuelve el monitor más cercano.
        unsafe {
            let monitor = MonitorFromWindow(ventana, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut datos).ok().ok()?;
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut puntos, &mut igual);
        }
        let r = datos.rcMonitor;
        let corto = |n: i32| u16::try_from(n).ok();
        let escala = u16::try_from(puntos * 100 / 96).unwrap_or(100);
        Some((corto(r.right - r.left)?, corto(r.bottom - r.top)?, escala))
    }

    /// El teclado vuelve al otro equipo.
    pub fn enfocar(&self) {
        self.mandar(Orden::Enfocar);
    }

    fn mandar(&self, orden: Orden) {
        mandar(&self.ordenes, self.ventana, orden);
    }
}

fn mandar(ordenes: &Sender<Orden>, ventana: isize, orden: Orden) {
    if ordenes.send(orden).is_ok() {
        // SAFETY: se puede avisar desde cualquier hilo. Si la ventana ya no
        // existe, Windows devuelve un error y no pasa nada.
        unsafe {
            let _ = PostMessageW(
                Some(HWND(ventana as *mut _)),
                HAY_ALGO,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

impl Drop for Asa {
    fn drop(&mut self) {
        self.mandar(Orden::Cerrar);
    }
}

/// Pone una ventana delante y le da el teclado, si Windows lo permite.
pub fn traer(ventana: isize) {
    // SAFETY: si la ventana ya no existe, solo devuelve que no se pudo.
    unsafe {
        let _ = SetForegroundWindow(HWND(ventana as *mut _));
    }
}

/// Quita el botón de una ventana de la barra de tareas. Con dueño, además va
/// siempre delante de él y se minimiza con él.
pub fn sin_boton(ventana: isize, dueno: Option<isize>) {
    let ventana = HWND(ventana as *mut _);
    // SAFETY: ventanas de este programa; si alguna ya no existe, las llamadas
    // solo devuelven error. La lista de tareas se suelta sola.
    unsafe {
        let estilo = GetWindowLongPtrW(ventana, GWL_EXSTYLE);
        let mut nuevo = estilo & !(WS_EX_APPWINDOW.0 as isize);
        match dueno {
            Some(dueno) => {
                SetWindowLongPtrW(ventana, GWLP_HWNDPARENT, dueno);
            }
            None => nuevo |= WS_EX_TOOLWINDOW.0 as isize,
        }
        SetWindowLongPtrW(ventana, GWL_EXSTYLE, nuevo);
        let lista: Resultado<ITaskbarList> =
            CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER);
        if let Ok(lista) = lista
            && lista.HrInit().is_ok()
        {
            let _ = lista.DeleteTab(ventana);
        }
    }
}

/// Pulsarla con el ratón no le quita el teclado a la ventana de la sesión.
pub fn sin_foco(ventana: isize) {
    let ventana = HWND(ventana as *mut _);
    // SAFETY: ventana de este programa; si ya no existe, no hace nada.
    unsafe {
        let estilo = GetWindowLongPtrW(ventana, GWL_EXSTYLE);
        SetWindowLongPtrW(ventana, GWL_EXSTYLE, estilo | WS_EX_NOACTIVATE.0 as isize);
    }
}

/// Abre la ventana en su propio hilo. `avisar` recibe el ratón, el teclado y,
/// al cerrarla, un `Adios`.
pub fn abrir(
    titulo: String,
    tamano: (u32, u32),
    avisar: impl Fn(Aviso) + Send + 'static,
) -> Resultado<Asa> {
    let (ordenes, llegan) = channel();
    let (lista, espera) = channel();
    let propias = ordenes.clone();
    std::thread::Builder::new()
        .name("visor".into())
        .spawn(move || {
            let preparar = || -> Resultado<(Multimedia, Visor)> {
                Ok((
                    Multimedia::encender()?,
                    Visor::nuevo(&titulo, tamano, propias)?,
                ))
            };
            match preparar() {
                Ok((_multimedia, mut visor)) => {
                    let _ = lista.send(Ok(visor.ventana.0 as isize));
                    visor.vivir(&llegan, &avisar);
                    drop(visor);
                    avisar(Aviso::Control(Control::Adios(Motivo::Normal)));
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
    /// ¿Tiene ahora el teclado?
    static CON_FOCO: Cell<bool> = const { Cell::new(false) };
    static OTRO_TAMANO: Cell<bool> = const { Cell::new(false) };
    // Ventana de la barra (0 si no hay) y si está plegada.
    static BARRA: Cell<(isize, bool)> = const { Cell::new((0, false)) };
    /// En pantalla completa salió sola: tapa el video y se irá sola.
    static ASOMADA: Cell<bool> = const { Cell::new(false) };
}

fn escala(ventana: HWND, valor: i32) -> i32 {
    // SAFETY: consulta sobre una ventana propia.
    let puntos = unsafe { GetDpiForWindow(ventana) }.max(96);
    valor * puntos as i32 / 96
}

/// Espacio que la barra le quita al video.
fn tope(ventana: HWND) -> i32 {
    match BARRA.get() {
        (0, _) | (_, true) => 0,
        _ if ASOMADA.get() => 0,
        _ => escala(ventana, ALTO_BARRA),
    }
}

/// Pega la barra arriba. También mientras se arrastra la ventana.
fn colocar_barra(ventana: HWND) {
    let (barra, plegada) = BARRA.get();
    if barra == 0 {
        return;
    }
    let barra = HWND(barra as *mut _);
    // SAFETY: estructuras locales. Si la barra ya no existe, las llamadas
    // fallan sin daño. Es asíncrono para no esperar a su hilo.
    unsafe {
        let (mut zona, mut esquina, mut actual) = Default::default();
        if IsIconic(ventana).as_bool() || GetClientRect(ventana, &mut zona).is_err() {
            return;
        }
        let _ = ClientToScreen(ventana, &mut esquina);
        let (ancho, alto) = if plegada {
            (escala(ventana, PLEGADA.0), escala(ventana, PLEGADA.1))
        } else {
            (zona.right, escala(ventana, ALTO_BARRA))
        };
        let x = esquina.x + (zona.right - ancho) / 2;
        let _ = GetWindowRect(barra, &mut actual);
        let quiere = RECT {
            left: x,
            top: esquina.y,
            right: x + ancho,
            bottom: esquina.y + alto,
        };
        if actual != quiere {
            let _ = SetWindowPos(
                barra,
                None,
                x,
                esquina.y,
                ancho,
                alto,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
            );
        }
    }
}

extern "system" fn atender(ventana: HWND, aviso: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match aviso {
        WM_CLOSE => CERRAR.set(true),
        WM_KILLFOCUS => {
            SIN_FOCO.set(true);
            CON_FOCO.set(false);
        }
        WM_SETFOCUS => CON_FOCO.set(true),
        WM_SIZE => {
            OTRO_TAMANO.set(true);
            colocar_barra(ventana);
        }
        WM_MOVE | WM_TIMER => {
            colocar_barra(ventana);
            return LRESULT(0);
        }
        WM_GETMINMAXINFO => {
            // SAFETY: con este aviso, Windows pasa en `l` una estructura
            // válida para que se rellene.
            let limites = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
            limites.ptMinTrackSize = POINT {
                x: escala(ventana, MINIMO.0),
                y: escala(ventana, MINIMO.1),
            };
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        // La persona cambió el tema de Windows con la sesión abierta.
        WM_SETTINGCHANGE => {
            crate::tema::titulo(ventana.0 as isize);
            return LRESULT(0);
        }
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

    /// `tope` es lo que ocupa arriba la barra.
    fn pintar(
        &mut self,
        ventana: HWND,
        cuadro: &Cuadro,
        lienzo: (u32, u32),
        tope: i32,
    ) -> Resultado<()> {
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
                    pintor.dibujar(ventana, encajar_bajo(tamano, lienzo, tope));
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
                        Some(encajar_bajo(tamano, lienzo, tope)),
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
    ordenes: Sender<Orden>,
    /// Puesto solo en pantalla completa y con el teclado.
    gancho: Option<Gancho>,
    /// Hasta cuándo se queda la barra que salió sola.
    asoma_hasta: Instant,
    /// Desde cuándo está el ratón en el borde de arriba.
    arriba: Option<Instant>,
}

impl Visor {
    fn nuevo(titulo: &str, video: (u32, u32), ordenes: Sender<Orden>) -> Resultado<Self> {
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
            crate::tema::titulo(ventana.0 as isize);
            CERRAR.set(false);
            CON_FOCO.set(false);
            BARRA.set((0, false));
            ASOMADA.set(false);
            // Repasa el lugar de la barra: al cambiar de pantalla cambia la escala.
            SetTimer(Some(ventana), 1, 250, None);
            let visor = Self {
                ventana,
                pintor: Pintor::nuevo(ventana, video),
                video,
                botones: 0,
                antes: None,
                ordenes,
                gancho: None,
                asoma_hasta: Instant::now(),
                arriba: None,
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

    fn vivir(&mut self, llegan: &Receiver<Orden>, avisar: &impl Fn(Aviso)) {
        let mut aviso = MSG::default();
        // SAFETY: `aviso` es local y los mensajes son de este hilo.
        while unsafe { GetMessageW(&mut aviso, None, 0, 0) }.0 > 0 {
            if SIN_FOCO.take() {
                self.botones = 0;
                self.ajustar_gancho();
                avisar(Aviso::Control(Control::SoltarTodo));
            }
            if aviso.message == HAY_ALGO {
                if CERRAR.get() || !self.recibir(llegan, avisar) {
                    return;
                }
                if OTRO_TAMANO.take() {
                    // El próximo cuadro se dibuja con el tamaño nuevo.
                    avisar(Aviso::Control(Control::Repintar));
                }
            } else if !self.entrada(&aviso, avisar) {
                if aviso.message == WM_TIMER {
                    self.vigilar_borde(avisar);
                }
                // SAFETY: el mensaje llegó tal cual de `GetMessageW`.
                unsafe {
                    DispatchMessageW(&aviso);
                }
            }
            self.ajustar_gancho();
        }
    }

    /// Los atajos de Windows son del otro equipo solo en pantalla completa y
    /// con el teclado aquí. Si no, vuelven a este PC enseguida.
    fn ajustar_gancho(&mut self) {
        let quiere = self.antes.is_some() && CON_FOCO.get();
        if quiere == self.gancho.is_some() {
            return;
        }
        self.gancho = None;
        if quiere {
            let (ordenes, ventana) = (self.ordenes.clone(), self.ventana.0 as isize);
            // Si Windows no lo permite, el teclado sigue como sin él.
            self.gancho = Gancho::poner(self.ventana, move |tecla| {
                mandar(&ordenes, ventana, Orden::Tecla(tecla));
            })
            .ok();
        }
    }

    /// Dibuja lo que haya llegado. `false` si hay que cerrar.
    fn recibir(&mut self, llegan: &Receiver<Orden>, avisar: &impl Fn(Aviso)) -> bool {
        while let Ok(orden) = llegan.try_recv() {
            let cuadro = match orden {
                Orden::Cuadro(cuadro) => cuadro,
                Orden::Traer => {
                    // SAFETY: ventana propia, en su hilo.
                    unsafe {
                        if IsIconic(self.ventana).as_bool() {
                            let _ = ShowWindow(self.ventana, SW_RESTORE);
                        }
                        let _ = SetForegroundWindow(self.ventana);
                    }
                    avisar(Aviso::Control(Control::Repintar));
                    continue;
                }
                Orden::Barra(barra) => {
                    BARRA.set((barra, false));
                    // SAFETY: las dos ventanas son de este programa. Con dueño,
                    // la barra va siempre encima del video y se minimiza con él.
                    unsafe {
                        SetWindowLongPtrW(
                            HWND(barra as *mut _),
                            GWLP_HWNDPARENT,
                            self.ventana.0 as isize,
                        );
                    }
                    colocar_barra(self.ventana);
                    avisar(Aviso::Control(Control::Repintar));
                    continue;
                }
                Orden::Plegar(plegada) => {
                    ASOMADA.set(false);
                    self.plegar(plegada, avisar);
                    continue;
                }
                Orden::Completa => {
                    self.pantalla_completa(avisar);
                    continue;
                }
                Orden::Enfocar => {
                    // SAFETY: ventana propia.
                    unsafe {
                        let _ = SetForegroundWindow(self.ventana);
                    }
                    continue;
                }
                Orden::Tecla(tecla) => {
                    // Si el teclado ya se fue, se soltó todo: que no quede pegada.
                    if CON_FOCO.get() {
                        self.tecla(tecla, avisar);
                    }
                    continue;
                }
                Orden::Cerrar => return false,
            };
            if self.dibujar(&cuadro).is_err() {
                // Empieza de cero con un cuadro completo.
                self.pintor.reiniciar();
                avisar(Aviso::Control(Control::CuadroCompleto));
            }
            avisar(Aviso::Control(Control::Visto {
                numero: cuadro.numero,
            }));
        }
        true
    }

    /// Saca la barra por encima del video, un rato.
    fn asomar(&mut self, rato: Duration, avisar: &impl Fn(Aviso)) {
        if BARRA.get().0 != 0 {
            ASOMADA.set(true);
            self.asoma_hasta = Instant::now() + rato;
            self.plegar(false, avisar);
        }
    }

    /// En pantalla completa, la barra sale al dejar el ratón arriba del todo y
    /// se va al alejarlo. Así siempre hay cómo salir sin teclado.
    fn vigilar_borde(&mut self, avisar: &impl Fn(Aviso)) {
        if self.antes.is_none() {
            return;
        }
        let toda = self.monitor().rcMonitor;
        let (barra, plegada) = BARRA.get();
        let (mut raton, mut zona) = Default::default();
        // SAFETY: consultas con estructuras locales sobre ventanas propias.
        let delante = unsafe {
            if GetCursorPos(&mut raton).is_err() {
                return;
            }
            let _ = GetWindowRect(HWND(barra as *mut _), &mut zona);
            GetForegroundWindow()
        };
        let ahora = Instant::now();
        if plegada {
            let en_borde = delante == self.ventana
                && self.botones == 0
                && raton.y <= toda.top + 1
                && (toda.left..toda.right).contains(&raton.x);
            if !en_borde {
                self.arriba = None;
            } else if ahora - *self.arriba.get_or_insert(ahora) >= ESPERA_BORDE {
                self.arriba = None;
                self.asomar(RATO_BORDE, avisar);
            }
        } else if ASOMADA.get() {
            let encima = (zona.left..zona.right).contains(&raton.x)
                && (zona.top..zona.bottom).contains(&raton.y);
            // Delante está la barra, o uno de sus menús: se está usando.
            if encima || delante != self.ventana || self.menu_abierto() {
                self.asoma_hasta = self.asoma_hasta.max(ahora + RATO_BORDE);
            } else if ahora >= self.asoma_hasta {
                ASOMADA.set(false);
                self.plegar(true, avisar);
            }
        }
    }

    /// ¿Hay un menú de Windows abierto por este programa?
    fn menu_abierto(&self) -> bool {
        // SAFETY: búsqueda y consulta con textos fijos y variables locales.
        unsafe {
            let Ok(menu) = FindWindowW(w!("#32768"), None) else {
                return false;
            };
            let mut programa = 0;
            GetWindowThreadProcessId(menu, Some(&mut programa));
            programa == std::process::id() && IsWindowVisible(menu).as_bool()
        }
    }

    fn plegar(&mut self, plegada: bool, avisar: &impl Fn(Aviso)) {
        let (barra, antes) = BARRA.get();
        if barra != 0 && antes != plegada {
            BARRA.set((barra, plegada));
            colocar_barra(self.ventana);
            avisar(Aviso::Plegada(plegada));
            avisar(Aviso::Control(Control::Repintar));
        }
    }

    fn dibujar(&mut self, cuadro: &Cuadro) -> Resultado<()> {
        let tamano = (u32::from(cuadro.ancho), u32::from(cuadro.alto));
        if tamano != self.video {
            self.video = tamano;
            self.pintor.reiniciar();
        }
        let lienzo = self.cliente();
        self.pintor
            .pintar(self.ventana, cuadro, lienzo, tope(self.ventana))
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
    fn entrada(&mut self, aviso: &MSG, avisar: &impl Fn(Aviso)) -> bool {
        let ventana = avisar;
        let avisar = &|control| ventana(Aviso::Control(control));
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
                let con_dos = unsafe {
                    GetKeyState(VK_CONTROL.0.into()) < 0 && GetKeyState(VK_MENU.0.into()) < 0
                };
                let tecla = Pulsacion {
                    virtual_: aviso.wParam.0 as u16,
                    codigo,
                    extendida,
                    pulsada,
                    repetida: aviso.lParam.0 >> 30 & 1 == 1,
                    con_dos,
                };
                self.tecla(tecla, ventana);
            }
            _ => return false,
        }
        true
    }

    /// Los atajos de la sesión se quedan aquí. Lo demás va al otro equipo.
    fn tecla(&mut self, tecla: Pulsacion, avisar: &impl Fn(Aviso)) {
        let Pulsacion {
            codigo,
            extendida,
            pulsada,
            ..
        } = tecla;
        if tecla.con_dos && tecla.virtual_ == VK_HOME.0 {
            // Lleva el teclado a la barra, para usarla sin ratón.
            if pulsada && BARRA.get().0 != 0 {
                avisar(Aviso::Control(Control::SoltarTodo));
                self.plegar(false, avisar);
                // SAFETY: ventana de este mismo programa.
                unsafe {
                    let _ = SetForegroundWindow(HWND(BARRA.get().0 as *mut _));
                }
            }
        } else if tecla.con_dos && tecla.virtual_ == VK_RETURN.0 {
            if pulsada && !tecla.repetida {
                avisar(Aviso::Control(Control::SoltarTodo));
                self.pantalla_completa(avisar);
            }
        } else if codigo != 0 {
            avisar(Aviso::Control(Control::Tecla {
                codigo,
                extendida,
                pulsada,
            }));
        }
    }

    fn mover(&self, lugar: POINT, avisar: &impl Fn(Control)) {
        let zona = encajar_bajo(self.video, self.cliente(), tope(self.ventana));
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
    fn pantalla_completa(&mut self, avisar: &impl Fn(Aviso)) {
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
        // Al cambiar, ninguna tecla debe quedar pulsada en el otro equipo.
        self.ajustar_gancho();
        avisar(Aviso::Control(Control::SoltarTodo));
        // En pantalla completa la barra estorba: se enseña un momento, para que
        // se vea cómo salir, y se va sola.
        let completa = self.antes.is_some();
        avisar(Aviso::Completa(completa));
        self.arriba = None;
        if completa {
            self.asomar(RATO_ENTRAR, avisar);
        } else {
            ASOMADA.set(false);
            self.plegar(false, avisar);
        }
    }
}

impl Drop for Visor {
    fn drop(&mut self) {
        self.gancho = None;
        let barra = BARRA.replace((0, false)).0;
        // SAFETY: ventana propia, destruida una sola vez y en su hilo. Antes
        // se suelta la barra: si no, Windows la destruiría con ella.
        unsafe {
            if barra != 0 {
                SetWindowLongPtrW(HWND(barra as *mut _), GWLP_HWNDPARENT, 0);
            }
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

/// Como `encajar`, dejando libre arriba el sitio de la barra.
fn encajar_bajo(video: (u32, u32), lienzo: (u32, u32), tope: i32) -> RECT {
    let tope = tope.clamp(0, lienzo.1 as i32 / 2);
    let mut zona = encajar(video, (lienzo.0, lienzo.1 - tope as u32));
    zona.top += tope;
    zona.bottom += tope;
    zona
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

    /// Con teclas de verdad: abre una ventana y pulsa Win, Alt + Tab, Win + R…
    #[test]
    #[ignore = "ocupa la pantalla y el teclado dos segundos"]
    fn los_atajos_son_de_la_sesion_solo_en_pantalla_completa() {
        use std::thread::sleep;
        use windows::Win32::UI::Input::{
            KeyboardAndMouse::*, RAWINPUTDEVICE, RegisterRawInputDevices,
        };

        let (avisar, avisos) = channel();
        let asa = abrir("Prueba de atajos".into(), (1280, 720), move |aviso| {
            let _ = avisar.send(aviso);
        })
        .unwrap();
        // Como hace la biblioteca de ventanas de la app: con esto, Windows no
        // llamaba al gancho.
        let crudo = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            ..Default::default()
        };
        // SAFETY: estructura local con su tamaño.
        unsafe { RegisterRawInputDevices(&[crudo], size_of::<RAWINPUTDEVICE>() as u32) }.unwrap();
        let espera = || sleep(Duration::from_millis(400));
        let tecla = |cual: VIRTUAL_KEY, extendida: bool, baja: bool| {
            // SAFETY: consulta sin punteros y un solo elemento bien formado.
            unsafe {
                let mut accion = KEYBD_EVENT_FLAGS::default();
                if extendida {
                    accion |= KEYEVENTF_EXTENDEDKEY;
                }
                if !baja {
                    accion |= KEYEVENTF_KEYUP;
                }
                let entrada = INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: cual,
                            wScan: MapVirtualKeyW(cual.0.into(), MAPVK_VK_TO_VSC) as u16,
                            dwFlags: accion,
                            ..Default::default()
                        },
                    },
                };
                SendInput(&[entrada], size_of::<INPUT>() as i32);
            }
            sleep(Duration::from_millis(30));
        };
        // SAFETY: consulta sin argumentos.
        let delante = || unsafe { GetForegroundWindow() }.0 as isize;
        let llegaron = || -> Vec<(u16, bool)> {
            avisos
                .try_iter()
                .filter_map(|a| match a {
                    Aviso::Control(Control::Tecla {
                        codigo, pulsada, ..
                    }) => Some((codigo, pulsada)),
                    Aviso::Control(Control::SoltarTodo) => Some((0, false)),
                    _ => None,
                })
                .collect()
        };
        espera();
        asa.pantalla_completa();
        espera();
        assert_eq!(delante(), asa.ventana, "la ventana no quedó delante");
        llegaron();
        for (modo, otra) in [
            (VK_LMENU, VK_TAB),
            (VK_LMENU, VK_F4),
            (VK_LCONTROL, VK_ESCAPE),
            (VK_LWIN, VK_D),
            (VK_LWIN, VK_E),
            (VK_LWIN, VK_R),
        ] {
            let ext = modo == VK_LWIN;
            tecla(modo, ext, true);
            tecla(otra, false, true);
            tecla(otra, false, false);
            tecla(modo, ext, false);
            espera();
            let teclas = llegaron();
            assert_eq!(teclas.len(), 4, "{modo:?} + {otra:?}: {teclas:?}");
            assert_eq!(delante(), asa.ventana, "{modo:?} + {otra:?} salió de aquí");
        }
        // Con una tecla pulsada, salir de pantalla completa la suelta allí.
        tecla(VK_LSHIFT, false, true);
        asa.pantalla_completa();
        espera();
        tecla(VK_LSHIFT, false, false);
        espera();
        assert!(llegaron().contains(&(0, false)), "no se soltó");
        // Y los atajos vuelven a ser de este PC.
        tecla(VK_LWIN, true, true);
        tecla(VK_LWIN, true, false);
        espera();
        let mio = delante() != asa.ventana;
        tecla(VK_LWIN, true, true);
        tecla(VK_LWIN, true, false);
        espera();
        assert!(mio, "el menú Inicio no se abrió");
    }

    #[test]
    fn lee_posiciones_negativas() {
        let l = LPARAM(((-5i16 as u16 as isize) << 16) | (-3i16 as u16 as isize));
        assert_eq!(punto(l), POINT { x: -3, y: -5 });
    }
}
