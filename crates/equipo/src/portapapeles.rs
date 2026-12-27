//! Portapapeles compartido durante una sesión.
//!
//! Los archivos del otro equipo se ofrecen a Windows como «archivos
//! virtuales»: hasta que alguien pega no viaja nada, y al pegar es el propio
//! Explorador quien los va leyendo.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    sync::{Arc, mpsc},
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            DV_E_FORMATETC, DV_E_LINDEX, E_FAIL, E_NOTIMPL, FILETIME, GlobalFree, HGLOBAL,
            OLE_E_ADVISENOTSUPPORTED, S_FALSE, S_OK, STG_E_ACCESSDENIED, STG_E_INVALIDFUNCTION,
            STG_E_READFAULT,
        },
        Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
        System::{
            Com::{
                DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IBindCtx, IDataObject,
                IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, ISequentialStream_Impl, IStream,
                IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGMEDIUM, STGMEDIUM_0,
                STGTY_STREAM, STREAM_SEEK, STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
                TYMED_HGLOBAL, TYMED_ISTREAM,
            },
            DataExchange::{
                GetClipboardSequenceNumber, IsClipboardFormatAvailable, RegisterClipboardFormatW,
            },
            Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{DROPEFFECT_COPY, OleInitialize, OleSetClipboard, OleUninitialize},
        },
        UI::{
            Shell::{
                CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, CFSTR_PREFERREDDROPEFFECT,
                FD_ATTRIBUTES, FD_FILESIZE, FD_PROGRESSUI, FD_UNICODE, FD_WRITESTIME,
                FILEDESCRIPTORW, IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl,
                SHCreateStdEnumFmtEtc,
            },
            WindowsAndMessaging::{
                DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
                PeekMessageW, QS_ALLINPUT, TranslateMessage,
            },
        },
    },
    core::{BOOL, HRESULT, PCWSTR, Ref, Result, implement, w},
};

/// Cada cuánto se mira si cambió el portapapeles.
const CADA: u32 = 150;
/// Lo que lleva quieto el portapapeles antes de mirarlo.
const CALMA: Duration = Duration::from_millis(150);
/// Pasado este tiempo, al pegar otra vez se vuelve a preguntar qué hay.
const VALE: Duration = Duration::from_secs(10);

/// Lo que la persona acaba de copiar en este equipo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copiado {
    Texto(String),
    Archivos(Vec<PathBuf>),
}

/// Archivo o carpeta copiado en el otro equipo.
#[derive(Clone, Debug)]
pub struct Ajeno {
    /// Relativa, con `\`. Ya comprobada: no puede salirse de la carpeta.
    pub ruta: String,
    pub carpeta: bool,
    pub tamano: u64,
    /// Milisegundos desde 1970.
    pub modificado: u64,
}

/// De dónde salen los archivos al pegar. Estas llamadas pueden tardar.
pub trait Remoto: Send + Sync {
    fn lista(&self) -> Option<Vec<Ajeno>>;
    /// Llena `bytes` desde ese punto. Cero es el final; `None`, un fallo.
    fn leer(&self, cual: usize, desde: u64, bytes: &mut [u8]) -> Option<usize>;
}

enum Orden {
    Texto(String),
    Ofrecer(Arc<dyn Remoto>, u32),
}

/// Mientras exista, vigila el portapapeles. Al soltarlo retira lo del otro
/// equipo, que ya no se podría pegar.
pub struct Portapapeles {
    ordenes: Option<mpsc::Sender<Orden>>,
    hilo: Option<JoinHandle<()>>,
}

impl Portapapeles {
    /// Con `lo_de_antes` avisa también de lo que ya estaba copiado.
    pub fn abrir(lo_de_antes: bool, avisar: impl Fn(Copiado) + Send + 'static) -> Self {
        let (ordenes, llegan) = mpsc::channel();
        let hilo = std::thread::spawn(move || vigilar(&llegan, lo_de_antes, &avisar));
        Self {
            ordenes: Some(ordenes),
            hilo: Some(hilo),
        }
    }

    fn mandar(&self, orden: Orden) {
        if let Some(ordenes) = &self.ordenes {
            let _ = ordenes.send(orden);
        }
    }

    pub fn poner_texto(&self, texto: String) {
        self.mandar(Orden::Texto(texto));
    }

    /// `cuantos` son los archivos y carpetas que hay, contando los de dentro.
    pub fn ofrecer(&self, remoto: Arc<dyn Remoto>, cuantos: u32) {
        self.mandar(Orden::Ofrecer(remoto, cuantos));
    }
}

impl Drop for Portapapeles {
    fn drop(&mut self) {
        // El hilo termina al ver cerrado su canal. No se le espera: puede
        // estar a mitad de una lectura.
        self.ordenes.take();
        self.hilo.take();
    }
}

fn formato(nombre: PCWSTR) -> u16 {
    // SAFETY: `nombre` es un texto constante. Los formatos registrados caben
    // en 16 bits, según la documentación de Windows.
    unsafe { RegisterClipboardFormatW(nombre) as u16 }
}

fn turno() -> u32 {
    // SAFETY: consulta sin punteros.
    unsafe { GetClipboardSequenceNumber() }
}

/// Lo copió un gestor de contraseñas, o algo que no quiere quedar guardado.
fn secreto() -> bool {
    [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
        w!("Clipboard Viewer Ignore"),
    ]
    .into_iter()
    // SAFETY: consulta sin punteros.
    .any(|f| unsafe { IsClipboardFormatAvailable(formato(f).into()) }.is_ok())
}

/// Marca lo que ofrece Mi Remoto, para no tomarlo por algo copiado aquí.
const MARCA: PCWSTR = w!("MiRemotoOfrecido");

fn es_nuestro() -> bool {
    // SAFETY: consulta sin punteros.
    unsafe { IsClipboardFormatAvailable(formato(MARCA).into()) }.is_ok()
}

fn mirar() -> Option<Copiado> {
    if secreto() {
        return None;
    }
    // Si otro programa lo mira a la vez, Windows contesta «no hay nada» aunque
    // haya: por eso también entonces se insiste.
    insistir(|| {
        let mut portapapeles = arboard::Clipboard::new()?;
        match portapapeles.get().file_list() {
            Ok(rutas) if !rutas.is_empty() => Ok(Copiado::Archivos(rutas)),
            _ => portapapeles.get_text().map(Copiado::Texto),
        }
    })
    .ok()
}

/// Solo un programa a la vez puede usar el portapapeles: si está ocupado, se
/// espera un momento y se prueba otra vez.
fn insistir<T, E>(mut que: impl FnMut() -> std::result::Result<T, E>) -> std::result::Result<T, E> {
    for _ in 0..10 {
        if let Ok(bien) = que() {
            return Ok(bien);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    que()
}

/// Si avisa de lo copiado y si acepta lo del otro equipo. Siempre las dos cosas,
/// salvo al probar dos copias en un PC, que comparten el portapapeles.
fn papeles() -> (bool, bool) {
    #[cfg(debug_assertions)]
    if let Ok(papel) = std::env::var("MIREMOTO_PORTAPAPELES") {
        return (papel == "escucha", papel == "pone");
    }
    (true, true)
}

/// El hilo del portapapeles: atiende a Windows, las órdenes y los cambios.
fn vigilar(ordenes: &mpsc::Receiver<Orden>, lo_de_antes: bool, avisar: &dyn Fn(Copiado)) {
    // SAFETY: OLE se enciende y se apaga en este hilo, y todo lo suyo se
    // suelta antes de apagarlo.
    if unsafe { OleInitialize(None) }.is_err() {
        return;
    }
    let mut ofrecido: Option<IDataObject> = None;
    let mut visto = if lo_de_antes { None } else { Some(turno()) };
    let mut cambio: Option<(u32, Instant)> = None;
    let mut puesto = String::new();
    let (escucha, pone) = papeles();
    'fin: loop {
        // SAFETY: `mensaje` es local; es el ciclo normal de mensajes, que OLE
        // necesita para que otros programas puedan pegar.
        unsafe {
            MsgWaitForMultipleObjectsEx(None, CADA, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut mensaje = MSG::default();
            while PeekMessageW(&mut mensaje, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&mensaje);
                DispatchMessageW(&mensaje);
            }
        }
        loop {
            match ordenes.try_recv() {
                Ok(_) if !pone => {}
                Ok(Orden::Texto(texto)) => {
                    let puesta = insistir(|| {
                        arboard::Clipboard::new().and_then(|mut p| p.set_text(&*texto))
                    });
                    if puesta.is_ok() {
                        (visto, puesto) = (Some(turno()), texto);
                    }
                }
                Ok(Orden::Ofrecer(remoto, cuantos)) => {
                    let nuevo: IDataObject = Ofrecido::nuevo(remoto, cuantos).into();
                    // SAFETY: objeto propio y vivo; Windows guarda su referencia.
                    let puesto_ahi = insistir(|| unsafe { OleSetClipboard(&nuevo) });
                    if puesto_ahi.is_ok() {
                        visto = Some(turno());
                        ofrecido = Some(nuevo);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break 'fin,
            }
        }
        let ahora = turno();
        if visto == Some(ahora) {
            continue;
        }
        // Quien copia lo hace en varios pasos: mirar antes de que acabe le
        // estorbaría y podría hacer fallar su copia.
        if cambio.is_none_or(|(cual, _)| cual != ahora) {
            cambio = Some((ahora, Instant::now()));
        }
        if cambio.is_some_and(|(_, desde)| desde.elapsed() < CALMA) {
            continue;
        }
        visto = Some(ahora);
        if es_nuestro() {
            continue;
        }
        ofrecido = None;
        match mirar() {
            // Lo que llegó del otro equipo no se le devuelve.
            Some(Copiado::Texto(texto)) if texto == puesto || texto.is_empty() => {}
            Some(_) if !escucha => {}
            Some(copiado) => {
                puesto.clear();
                // Solo al probar: el otro lado escribe en este mismo sitio.
                if let (false, Copiado::Texto(texto)) = (pone, &copiado) {
                    puesto.clone_from(texto);
                }
                avisar(copiado);
            }
            None => {}
        }
    }
    // SAFETY: como arriba; vaciarlo solo si sigue siendo lo nuestro.
    unsafe {
        if ofrecido.take().is_some() && es_nuestro() {
            let _ = OleSetClipboard(None);
        }
        OleUninitialize();
    }
}

/// Memoria de Windows con una copia de `bytes`.
fn memoria(bytes: &[u8]) -> Result<STGMEDIUM> {
    // SAFETY: se piden exactamente los bytes que se copian. Quien recibe el
    // resultado suelta la memoria; si algo falla antes, se suelta aquí.
    unsafe {
        let asa: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len().max(1))?;
        let lugar = GlobalLock(asa);
        if lugar.is_null() {
            let _ = GlobalFree(Some(asa));
            return Err(E_FAIL.into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), lugar.cast(), bytes.len());
        let _ = GlobalUnlock(asa);
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: asa },
            ..Default::default()
        })
    }
}

/// Milisegundos desde 1970 a la fecha de Windows, que cuenta desde 1601.
fn fecha(milisegundos: u64) -> FILETIME {
    let pasos = milisegundos
        .saturating_add(11_644_473_600_000)
        .saturating_mul(10_000);
    FILETIME {
        dwLowDateTime: pasos as u32,
        dwHighDateTime: (pasos >> 32) as u32,
    }
}

/// La lista de archivos como la espera el Explorador.
fn describir(lista: &[Ajeno]) -> Vec<u8> {
    let mut bytes = (lista.len() as u32).to_le_bytes().to_vec();
    for ajeno in lista {
        let mut nombre = [0; 260];
        for (lugar, letra) in nombre.iter_mut().zip(ajeno.ruta.encode_utf16()) {
            *lugar = letra;
        }
        let tipo = if ajeno.carpeta {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        let campos = FD_ATTRIBUTES.0 | FD_FILESIZE.0 | FD_WRITESTIME.0 | FD_PROGRESSUI.0;
        let ficha = FILEDESCRIPTORW {
            dwFlags: (campos | FD_UNICODE.0) as u32,
            dwFileAttributes: tipo.0,
            ftLastWriteTime: fecha(ajeno.modificado),
            nFileSizeHigh: (ajeno.tamano >> 32) as u32,
            nFileSizeLow: ajeno.tamano as u32,
            cFileName: nombre,
            ..Default::default()
        };
        // SAFETY: es una estructura sin huecos (packed) y sin punteros: se
        // puede leer como bytes mientras viva.
        bytes.extend_from_slice(unsafe {
            std::slice::from_raw_parts((&raw const ficha).cast::<u8>(), size_of_val(&ficha))
        });
    }
    bytes
}

/// Los archivos del otro equipo, a la espera de que alguien pegue.
#[implement(IDataObject, IDataObjectAsyncCapability, Agile = false)]
struct Ofrecido {
    remoto: Arc<dyn Remoto>,
    cuantos: u32,
    lista: RefCell<Option<(Instant, Vec<Ajeno>)>>,
    pegando: Cell<bool>,
    descripcion: u16,
    contenido: u16,
    efecto: u16,
    marca: u16,
}

impl Ofrecido {
    fn nuevo(remoto: Arc<dyn Remoto>, cuantos: u32) -> Self {
        Self {
            remoto,
            cuantos,
            lista: RefCell::default(),
            pegando: Cell::new(false),
            descripcion: formato(CFSTR_FILEDESCRIPTORW),
            contenido: formato(CFSTR_FILECONTENTS),
            efecto: formato(CFSTR_PREFERREDDROPEFFECT),
            marca: formato(MARCA),
        }
    }

    /// Windows solo deja pedir un archivo si aquí se nombró su lugar.
    fn formatos(&self) -> Vec<FORMATETC> {
        let uno = |cual, lugar, medio: i32| FORMATETC {
            cfFormat: cual,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: lugar,
            tymed: medio as u32,
        };
        let mut todos = vec![
            uno(self.descripcion, -1, TYMED_HGLOBAL.0),
            uno(self.efecto, -1, TYMED_HGLOBAL.0),
            uno(self.marca, -1, TYMED_HGLOBAL.0),
        ];
        let lugares = 0..self.cuantos as i32;
        todos.extend(lugares.map(|i| uno(self.contenido, i, TYMED_ISTREAM.0)));
        todos
    }

    fn admite(&self, pedido: &FORMATETC) -> bool {
        let medio = if pedido.cfFormat == self.contenido {
            TYMED_ISTREAM
        } else if [self.descripcion, self.efecto, self.marca].contains(&pedido.cfFormat) {
            TYMED_HGLOBAL
        } else {
            return false;
        };
        pedido.tymed & medio.0 as u32 != 0
    }

    /// Pregunta al otro equipo qué hay, salvo que se acabe de preguntar.
    fn preguntar(&self) -> Result<()> {
        let vale = self
            .lista
            .borrow()
            .as_ref()
            .is_some_and(|(cuando, _)| self.pegando.get() || cuando.elapsed() < VALE);
        if !vale {
            let lista = self.remoto.lista().ok_or(E_FAIL)?;
            *self.lista.borrow_mut() = Some((Instant::now(), lista));
        }
        Ok(())
    }
}

impl IDataObject_Impl for Ofrecido_Impl {
    fn GetData(&self, pedido: *const FORMATETC) -> Result<STGMEDIUM> {
        // SAFETY: Windows pasa un puntero válido o nulo.
        let pedido = unsafe { pedido.as_ref() }.ok_or(DV_E_FORMATETC)?;
        if !self.admite(pedido) {
            return Err(DV_E_FORMATETC.into());
        }
        if pedido.cfFormat == self.marca {
            return memoria(&[1]);
        }
        if pedido.cfFormat == self.efecto {
            return memoria(&DROPEFFECT_COPY.0.to_le_bytes());
        }
        self.preguntar()?;
        let lista = self.lista.borrow();
        let (_, lista) = lista.as_ref().ok_or(E_FAIL)?;
        if pedido.cfFormat == self.descripcion {
            return memoria(&describir(lista));
        }
        let cual = usize::try_from(pedido.lindex).map_err(|_| DV_E_LINDEX)?;
        let ajeno = lista.get(cual).ok_or(DV_E_LINDEX)?;
        let lector: IStream = Lector {
            remoto: self.remoto.clone(),
            cual,
            tamano: ajeno.tamano,
            lugar: Cell::new(0),
        }
        .into();
        Ok(STGMEDIUM {
            tymed: TYMED_ISTREAM.0 as u32,
            u: STGMEDIUM_0 {
                pstm: std::mem::ManuallyDrop::new(Some(lector)),
            },
            ..Default::default()
        })
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, pedido: *const FORMATETC) -> HRESULT {
        // SAFETY: Windows pasa un puntero válido o nulo.
        match unsafe { pedido.as_ref() } {
            Some(pedido) if self.admite(pedido) => S_OK,
            _ => DV_E_FORMATETC,
        }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }

    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, sentido: u32) -> Result<IEnumFORMATETC> {
        if sentido != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        // SAFETY: Windows copia la lista antes de volver.
        unsafe { SHCreateStdEnumFmtEtc(&self.formatos()) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// Con esto el Explorador pega aparte y su ventana no se queda congelada.
impl IDataObjectAsyncCapability_Impl for Ofrecido_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> Result<()> {
        Ok(())
    }

    fn GetAsyncMode(&self) -> Result<BOOL> {
        Ok(true.into())
    }

    fn StartOperation(&self, _: Ref<IBindCtx>) -> Result<()> {
        self.pegando.set(true);
        Ok(())
    }

    fn InOperation(&self) -> Result<BOOL> {
        Ok(self.pegando.get().into())
    }

    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> Result<()> {
        self.pegando.set(false);
        Ok(())
    }
}

/// Un archivo del otro equipo, que se lee a medida que Windows lo pide.
#[implement(IStream, Agile = false)]
struct Lector {
    remoto: Arc<dyn Remoto>,
    cual: usize,
    tamano: u64,
    lugar: Cell<u64>,
}

impl ISequentialStream_Impl for Lector_Impl {
    fn Read(&self, destino: *mut core::ffi::c_void, largo: u32, leidos: *mut u32) -> HRESULT {
        let mut van = 0;
        let mut estado = S_OK;
        if !destino.is_null() {
            // SAFETY: Windows da `largo` bytes donde escribir. Se ponen a cero
            // antes, para no leer nunca memoria sin estrenar.
            let bytes = unsafe {
                std::ptr::write_bytes(destino.cast::<u8>(), 0, largo as usize);
                std::slice::from_raw_parts_mut(destino.cast::<u8>(), largo as usize)
            };
            while van < bytes.len() && self.lugar.get() < self.tamano {
                let hueco = &mut bytes[van..];
                match self.remoto.leer(self.cual, self.lugar.get(), hueco) {
                    Some(n) if n > 0 => {
                        van += n;
                        self.lugar.set(self.lugar.get() + n as u64);
                    }
                    // También si se acaba antes de tiempo: a medias no sirve.
                    _ => {
                        estado = STG_E_READFAULT;
                        break;
                    }
                }
            }
            if estado == S_OK && van < bytes.len() {
                estado = S_FALSE;
            }
        }
        if !leidos.is_null() {
            // SAFETY: puntero válido que da quien llama.
            unsafe { *leidos = van as u32 };
        }
        estado
    }

    fn Write(&self, _: *const core::ffi::c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_ACCESSDENIED
    }
}

impl IStream_Impl for Lector_Impl {
    fn Seek(&self, cuanto: i64, desde: STREAM_SEEK, nuevo: *mut u64) -> Result<()> {
        let base = match desde {
            STREAM_SEEK_SET => 0,
            STREAM_SEEK_CUR => self.lugar.get(),
            STREAM_SEEK_END => self.tamano,
            _ => return Err(STG_E_INVALIDFUNCTION.into()),
        };
        let lugar = base
            .checked_add_signed(cuanto)
            .ok_or(STG_E_INVALIDFUNCTION)?;
        self.lugar.set(lugar);
        if !nuevo.is_null() {
            // SAFETY: puntero válido que da quien llama.
            unsafe { *nuevo = lugar };
        }
        Ok(())
    }

    fn SetSize(&self, _: u64) -> Result<()> {
        Err(STG_E_ACCESSDENIED.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }

    fn Revert(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(STG_E_INVALIDFUNCTION.into())
    }

    fn Stat(&self, ficha: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if ficha.is_null() {
            return Err(E_FAIL.into());
        }
        let propia = STATSTG {
            r#type: STGTY_STREAM.0 as u32,
            cbSize: self.tamano,
            ..Default::default()
        };
        // SAFETY: puntero válido que da quien llama; se escribe sin leer antes.
        unsafe { ficha.write(propia) };
        Ok(())
    }

    fn Clone(&self) -> Result<IStream> {
        Ok(Lector {
            remoto: self.remoto.clone(),
            cual: self.cual,
            tamano: self.tamano,
            lugar: self.lugar.clone(),
        }
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dos archivos y una carpeta que solo existen aquí.
    struct Falso;

    fn grande() -> Vec<u8> {
        (0..3_000_000u32).map(|i| (i / 7) as u8).collect()
    }

    impl Remoto for Falso {
        fn lista(&self) -> Option<Vec<Ajeno>> {
            let uno = |ruta: &str, carpeta, tamano| Ajeno {
                ruta: ruta.into(),
                carpeta,
                tamano,
                modificado: 1_700_000_000_000,
            };
            Some(vec![
                uno("Año", true, 0),
                uno("Año\\grande.bin", false, 3_000_000),
                uno("vacío.txt", false, 0),
            ])
        }
        fn leer(&self, cual: usize, desde: u64, bytes: &mut [u8]) -> Option<usize> {
            assert_eq!(cual, 1);
            let datos = &grande()[desde as usize..];
            let n = datos.len().min(bytes.len()).min(100_000);
            bytes[..n].copy_from_slice(&datos[..n]);
            Some(n)
        }
    }

    #[test]
    fn la_descripcion_tiene_la_forma_de_windows() {
        let bytes = describir(&Falso.lista().unwrap());
        assert_eq!(bytes.len(), 4 + 3 * 592);
        assert_eq!(bytes[..4], [3, 0, 0, 0]);
        // 2023-11-14 22:13:20 UTC.
        let f = fecha(1_700_000_000_000);
        let pasos = u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime);
        assert_eq!(pasos, 133_444_736_000_000_000);
    }

    #[test]
    fn el_lector_da_los_mismos_bytes() {
        let lector: IStream = Lector {
            remoto: Arc::new(Falso),
            cual: 1,
            tamano: 3_000_000,
            lugar: Cell::new(0),
        }
        .into();
        let (mut todo, mut trozo) = (vec![], vec![0; 262_144]);
        // SAFETY: `trozo` y `leidos` son locales y con su tamaño.
        unsafe {
            loop {
                let mut leidos = 0;
                let largo = trozo.len() as u32;
                let fin = lector.Read(trozo.as_mut_ptr().cast(), largo, Some(&mut leidos));
                fin.ok().unwrap();
                todo.extend_from_slice(&trozo[..leidos as usize]);
                if leidos < largo {
                    break;
                }
            }
            let mut lugar = 0;
            lector.Seek(-1, STREAM_SEEK_END, Some(&mut lugar)).unwrap();
            assert_eq!(lugar, 2_999_999);
        }
        assert!(todo == grande());
    }

    #[test]
    #[ignore = "usa el portapapeles de verdad y pega con el Explorador"]
    fn el_explorador_pega_los_archivos() {
        /// Devuelve lo que la persona tenía copiado, pase lo que pase.
        struct Antes(Option<String>);
        impl Drop for Antes {
            fn drop(&mut self) {
                std::thread::sleep(Duration::from_millis(500));
                let texto = self.0.take().unwrap_or_default();
                let _ = arboard::Clipboard::new().and_then(|mut p| p.set_text(texto));
            }
        }
        // Una imagen o unos archivos no se podrían devolver.
        let antes = arboard::Clipboard::new().unwrap().get_text();
        assert!(antes.is_ok(), "copia antes cualquier texto");
        let _antes = Antes(antes.ok());
        let destino = std::env::temp_dir().join("miremoto-pegar");
        let _ = std::fs::remove_dir_all(&destino);
        std::fs::create_dir_all(&destino).unwrap();
        let (avisa, avisos) = mpsc::channel();
        let portapapeles = Portapapeles::abrir(false, move |c| avisa.send(c).unwrap());
        portapapeles.ofrecer(Arc::new(Falso), 3);
        std::thread::sleep(Duration::from_secs(1));
        // Tiene que ser una ventana del Explorador: desde otro programa, esta
        // misma orden crea las carpetas pero no trae los archivos.
        let orden = format!(
            "$r='{}';$s=New-Object -ComObject Shell.Application;$s.Open($r);foreach($i in 1..40){{Start-Sleep -m 150;$w=$s.Windows()|?{{$_.Document.Folder.Self.Path -eq $r}}|select -First 1;if($w){{break}}}};Start-Sleep -m 500;$w.Document.Folder.Self.InvokeVerb('paste');Start-Sleep 4;$w.Quit()",
            destino.display()
        );
        let bien = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", &orden])
            .status();
        assert!(bien.unwrap().success());
        assert!(std::fs::read(destino.join("Año\\grande.bin")).unwrap() == grande());
        assert_eq!(std::fs::read(destino.join("vacío.txt")).unwrap(), b"");
        // Poner texto no se cuenta como copiado aquí; copiar otro, sí.
        portapapeles.poner_texto("del otro".into());
        std::thread::sleep(Duration::from_millis(500));
        assert!(avisos.try_recv().is_err());
        let mut otro = arboard::Clipboard::new().unwrap();
        assert_eq!(otro.get_text().unwrap(), "del otro");
        otro.set_text("de aquí").unwrap();
        let visto = avisos.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(visto, Copiado::Texto("de aquí".into()));
        let _ = std::fs::remove_dir_all(&destino);
    }
}
