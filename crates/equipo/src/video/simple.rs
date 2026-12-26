//! Video sin tarjeta gráfica: todo lo hace el procesador.
//! Más lento, pero sirve en máquinas virtuales y equipos básicos.

use super::{
    codificador::{Comprimido, leer, poner, tipo_video},
    par,
};
use crate::Resultado;
use std::{mem::ManuallyDrop, time::Duration};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HWND, RECT},
        Graphics::Gdi::*,
        Media::MediaFoundation::*,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
            Variant::VARIANT,
        },
        UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
    },
    core::Interface,
};

const CUADROS_POR_SEGUNDO: u32 = 30;
/// Más calidad que esta cansa al procesador sin que se note.
const BITS_MAXIMO: u32 = 8_000_000;

/// Copia de la pantalla principal con las funciones clásicas de Windows.
pub struct CapturaSimple {
    pantalla: HDC,
    memoria: HDC,
    dibujo: HBITMAP,
    anterior: HGDIOBJ,
    puntos: *const u8,
    origen: (i32, i32),
    ultima: Vec<u8>,
    pub ancho: u32,
    pub alto: u32,
}

impl CapturaSimple {
    pub fn nueva(maximo: (u32, u32)) -> Resultado<Self> {
        // SAFETY: cada objeto se comprueba y lo suelta `drop`. `puntos` es de
        // `dibujo`, vive lo mismo que él y mide ancho × alto × 4 bytes.
        unsafe {
            let origen = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let (ancho, alto) = super::codificador::ajustar(
                (origen.0.max(2) as u32, origen.1.max(2) as u32),
                maximo,
            );
            let mut nueva = Self {
                pantalla: GetDC(None),
                memoria: HDC::default(),
                dibujo: HBITMAP::default(),
                anterior: HGDIOBJ::default(),
                puntos: std::ptr::null(),
                origen,
                ultima: vec![],
                ancho,
                alto,
            };
            if nueva.pantalla.is_invalid() {
                return Err(E_FAIL.into());
            }
            nueva.memoria = CreateCompatibleDC(Some(nueva.pantalla));
            let mut puntos = std::ptr::null_mut();
            nueva.dibujo = CreateDIBSection(
                Some(nueva.pantalla),
                &formato(ancho, alto),
                DIB_RGB_COLORS,
                &mut puntos,
                None,
                0,
            )?;
            if puntos.is_null() || nueva.memoria.is_invalid() {
                return Err(E_FAIL.into());
            }
            nueva.puntos = puntos.cast();
            nueva.anterior = SelectObject(nueva.memoria, nueva.dibujo.into());
            SetStretchBltMode(nueva.memoria, HALFTONE);
            Ok(nueva)
        }
    }

    /// Mira la pantalla otra vez. `false` si no cambió nada.
    pub fn esperar(&mut self, milisegundos: u32) -> Resultado<bool> {
        std::thread::sleep(Duration::from_millis(milisegundos.into()));
        // SAFETY: objetos propios y vivos. `GdiFlush` termina de escribir
        // antes de leer los `ancho × alto × 4` bytes del dibujo.
        let puntos = unsafe {
            let (w, h) = (self.ancho as i32, self.alto as i32);
            if self.origen != (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) {
                return Err(E_FAIL.into()); // Cambió la resolución.
            }
            if self.origen == (w, h) {
                BitBlt(self.memoria, 0, 0, w, h, Some(self.pantalla), 0, 0, SRCCOPY)?;
            } else {
                StretchBlt(
                    self.memoria,
                    0,
                    0,
                    w,
                    h,
                    Some(self.pantalla),
                    0,
                    0,
                    self.origen.0,
                    self.origen.1,
                    SRCCOPY,
                )
                .ok()?;
            }
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.puntos, self.ancho as usize * self.alto as usize * 4)
        };
        if self.ultima == puntos {
            return Ok(false);
        }
        self.ultima.clear();
        self.ultima.extend_from_slice(puntos);
        Ok(true)
    }

    /// Última imagen, en azul, verde, rojo y relleno.
    pub fn imagen(&self) -> &[u8] {
        &self.ultima
    }
}

impl Drop for CapturaSimple {
    fn drop(&mut self) {
        // SAFETY: se suelta una vez, en orden inverso; soltar algo vacío no
        // hace nada.
        unsafe {
            if !self.anterior.is_invalid() {
                SelectObject(self.memoria, self.anterior);
            }
            let _ = DeleteObject(self.dibujo.into());
            let _ = DeleteDC(self.memoria);
            ReleaseDC(None, self.pantalla);
        }
    }
}

fn formato(ancho: u32, alto: u32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: ancho as i32,
            // Negativo: la primera fila es la de arriba.
            biHeight: -(alto as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// H.264 con el procesador, incluido en Windows.
pub struct CodificadorSimple {
    motor: IMFTransform,
    ajustes: ICodecAPI,
    ancho: usize,
    alto: usize,
    nv12: Vec<u8>,
    numero: i64,
}

impl CodificadorSimple {
    pub fn nuevo(ancho: u32, alto: u32, bits: u32) -> Resultado<Self> {
        let bits = bits.min(BITS_MAXIMO);
        let mut error = windows::core::Error::from(MF_E_TOPO_CODEC_NOT_FOUND);
        // Puede haber varios instalados: se usa el primero que acepte.
        for activador in buscar()? {
            match Self::con(&activador, ancho, alto, bits) {
                Ok(codificador) => return Ok(codificador),
                Err(e) => error = e,
            }
        }
        Err(error)
    }

    fn con(activador: &IMFActivate, ancho: u32, alto: u32, bits: u32) -> Resultado<Self> {
        // SAFETY: objetos válidos y variables locales.
        unsafe {
            let motor: IMFTransform = activador.ActivateObject()?;
            let ajustes: ICodecAPI = motor.cast()?;
            for (cual, valor) in [
                (
                    &CODECAPI_AVEncCommonRateControlMode,
                    VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32),
                ),
                (&CODECAPI_AVEncCommonMeanBitRate, VARIANT::from(bits)),
                (&CODECAPI_AVLowLatencyMode, VARIANT::from(true)),
                (&CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32)),
                (&CODECAPI_AVEncMPVGOPSize, VARIANT::from(30 * 60u32)),
                (&CODECAPI_AVEncCommonQualityVsSpeed, VARIANT::from(0u32)),
            ] {
                let _ = poner(&ajustes, cual, valor);
            }
            let salida = tipo_video(&MFVideoFormat_H264, (ancho, alto), CUADROS_POR_SEGUNDO)?;
            salida.SetUINT32(&MF_MT_AVG_BITRATE, bits)?;
            salida.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
            motor.SetOutputType(0, &salida, 0)?;
            let entrada = tipo_video(&MFVideoFormat_NV12, (ancho, alto), CUADROS_POR_SEGUNDO)?;
            motor.SetInputType(0, &entrada, 0)?;
            motor.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            motor.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let (ancho, alto) = (ancho as usize, alto as usize);
            Ok(Self {
                motor,
                ajustes,
                ancho,
                alto,
                nv12: vec![0; ancho * alto * 3 / 2],
                numero: 0,
            })
        }
    }

    pub fn calidad(&self, bits: u32) -> Resultado<()> {
        poner(
            &self.ajustes,
            &CODECAPI_AVEncCommonMeanBitRate,
            bits.min(BITS_MAXIMO).into(),
        )
    }

    pub fn comprimir(&mut self, imagen: &[u8], completo: bool) -> Resultado<Option<Comprimido>> {
        if imagen.len() != self.ancho * self.alto * 4 {
            return Err(E_FAIL.into());
        }
        a_nv12(imagen, self.ancho, self.alto, &mut self.nv12);
        // El primero siempre sale completo, sin pedirlo.
        if completo && self.numero > 0 {
            poner(
                &self.ajustes,
                &CODECAPI_AVEncVideoForceKeyFrame,
                1u32.into(),
            )?;
        }
        let duracion = 10_000_000 / i64::from(CUADROS_POR_SEGUNDO);
        let muestra = muestra_de(&self.nv12)?;
        // SAFETY: muestra recién creada con una imagen completa.
        unsafe {
            muestra.SetSampleTime(self.numero * duracion)?;
            muestra.SetSampleDuration(duracion)?;
            self.motor.ProcessInput(0, &muestra, 0)?;
        }
        self.numero += 1;
        let mut listo: Option<Comprimido> = None;
        while let Some(muestra) = sacar(&self.motor, || self.aceptar_cambio())? {
            // SAFETY: consulta sobre una muestra válida.
            let clave = unsafe { muestra.GetUINT32(&MFSampleExtension_CleanPoint) };
            let datos = leer(&muestra)?;
            let todo = listo.get_or_insert(Comprimido {
                datos: vec![],
                completo: false,
            });
            todo.datos.extend(datos);
            todo.completo |= clave.unwrap_or(0) != 0;
        }
        Ok(listo)
    }

    /// El motor afinó el formato de salida: se acepta el que propone.
    fn aceptar_cambio(&self) -> Resultado<()> {
        // SAFETY: consultas sobre un objeto válido.
        unsafe {
            let tipo = self.motor.GetOutputAvailableType(0, 0)?;
            self.motor.SetOutputType(0, &tipo, 0)
        }
    }
}

fn buscar() -> Resultado<Vec<IMFActivate>> {
    let salida = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    // SAFETY: la lista se recorre con el largo que da Windows; `read` toma
    // cada elemento una sola vez y luego se libera solo la lista.
    unsafe {
        let (mut lista, mut cuantos) = (std::ptr::null_mut(), 0);
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&salida),
            &mut lista,
            &mut cuantos,
        )?;
        let todos = (0..cuantos as usize)
            .filter_map(|i| lista.add(i).read())
            .collect();
        CoTaskMemFree(Some(lista as *const _));
        Ok(todos)
    }
}

fn muestra_de(datos: &[u8]) -> Resultado<IMFSample> {
    let largo = u32::try_from(datos.len()).map_err(|_| E_FAIL)?;
    // SAFETY: se copian `largo` bytes a una memoria pedida de ese tamaño,
    // entre `Lock` y `Unlock`.
    unsafe {
        let memoria = MFCreateMemoryBuffer(largo)?;
        let mut inicio = std::ptr::null_mut();
        memoria.Lock(&mut inicio, None, None)?;
        std::ptr::copy_nonoverlapping(datos.as_ptr(), inicio, datos.len());
        memoria.Unlock()?;
        memoria.SetCurrentLength(largo)?;
        let muestra = MFCreateSample()?;
        muestra.AddBuffer(&memoria)?;
        Ok(muestra)
    }
}

/// Saca un resultado de un motor sin tarjeta, que pide la memoria prestada.
/// `cambio` se llama si el motor avisa de un formato nuevo.
fn sacar(
    motor: &IMFTransform,
    mut cambio: impl FnMut() -> Resultado<()>,
) -> Resultado<Option<IMFSample>> {
    loop {
        // SAFETY: la muestra prestada mide lo que pide el motor. Se recupera
        // de los `ManuallyDrop` justo después, una sola vez.
        unsafe {
            let datos = motor.GetOutputStreamInfo(0)?;
            // Algunos motores traen su propia memoria.
            let propia = MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32;
            let muestra = if datos.dwFlags & propia == 0 {
                let muestra = MFCreateSample()?;
                muestra.AddBuffer(&MFCreateMemoryBuffer(datos.cbSize.max(1))?)?;
                Some(muestra)
            } else {
                None
            };
            let mut salida = [MFT_OUTPUT_DATA_BUFFER {
                pSample: ManuallyDrop::new(muestra),
                ..Default::default()
            }];
            let mut estado = 0;
            let resultado = motor.ProcessOutput(0, &mut salida, &mut estado);
            let [salida] = salida;
            drop(ManuallyDrop::into_inner(salida.pEvents));
            let muestra = ManuallyDrop::into_inner(salida.pSample);
            match resultado {
                Ok(()) => return Ok(muestra),
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => cambio()?,
                Err(e) => return Err(e),
            }
        }
    }
}

/// Descomprime con el procesador y dibuja en una ventana.
pub struct PintorSimple {
    motor: IMFTransform,
    video: (usize, usize),
    /// Ancho de fila y alto reales en memoria (múltiplos de 16).
    memoria: (usize, usize),
    imagen: Vec<u8>,
    numero: i64,
}

impl PintorSimple {
    pub fn nuevo(ancho: u32, alto: u32) -> Resultado<Self> {
        // SAFETY: objetos válidos y variables locales.
        unsafe {
            let motor: IMFTransform =
                CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            motor.GetAttributes()?.SetUINT32(&MF_LOW_LATENCY, 1)?;
            let entrada = MFCreateMediaType()?;
            entrada.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            entrada.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            entrada.SetUINT64(&MF_MT_FRAME_SIZE, par(ancho, alto))?;
            motor.SetInputType(0, &entrada, 0)?;
            let memoria = elegir_nv12(&motor)?;
            motor.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            motor.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let video = (ancho as usize, alto as usize);
            Ok(Self {
                motor,
                video,
                memoria,
                imagen: vec![0; video.0 * video.1 * 4],
                numero: 0,
            })
        }
    }

    /// `true` si hay una imagen nueva para dibujar.
    pub fn descomprimir(&mut self, datos: &[u8]) -> Resultado<bool> {
        let muestra = muestra_de(datos)?;
        // SAFETY: muestra recién creada y válida.
        unsafe {
            muestra.SetSampleTime(self.numero * 333_333)?;
            self.motor.ProcessInput(0, &muestra, 0)?;
        }
        self.numero += 1;
        let mut ultima = None;
        loop {
            let (motor, memoria) = (&self.motor, &mut self.memoria);
            let muestra = sacar(motor, || {
                *memoria = elegir_nv12(motor)?;
                Ok(())
            })?;
            match muestra {
                Some(muestra) => ultima = Some(muestra),
                None => break,
            }
        }
        let Some(muestra) = ultima else {
            return Ok(false);
        };
        let nv12 = leer(&muestra)?;
        let (fila, alto) = self.memoria;
        if nv12.len() < fila * alto * 3 / 2 || fila < self.video.0 || alto < self.video.1 {
            return Err(E_FAIL.into());
        }
        de_nv12(&nv12, fila, alto, self.video, &mut self.imagen);
        Ok(true)
    }

    /// Dibuja la última imagen en `zona`; el resto de la ventana, en negro.
    pub fn dibujar(&self, ventana: HWND, zona: RECT) {
        let (w, h) = (self.video.0 as i32, self.video.1 as i32);
        // SAFETY: `imagen` mide ancho × alto × 4 bytes, como dice `formato`, y
        // el lienzo se devuelve siempre.
        unsafe {
            let lienzo = GetDC(Some(ventana));
            SetStretchBltMode(lienzo, HALFTONE);
            StretchDIBits(
                lienzo,
                zona.left,
                zona.top,
                zona.right - zona.left,
                zona.bottom - zona.top,
                0,
                0,
                w,
                h,
                Some(self.imagen.as_ptr().cast()),
                &formato(w as u32, h as u32),
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ExcludeClipRect(lienzo, zona.left, zona.top, zona.right, zona.bottom);
            let _ = PatBlt(lienzo, 0, 0, 32_767, 32_767, BLACKNESS);
            ReleaseDC(Some(ventana), lienzo);
        }
    }
}

/// Pide la salida en NV12 y devuelve su ancho de fila y alto en memoria.
fn elegir_nv12(motor: &IMFTransform) -> Resultado<(usize, usize)> {
    // SAFETY: consultas sobre objetos válidos.
    unsafe {
        for i in 0.. {
            let tipo = motor.GetOutputAvailableType(0, i)?;
            if tipo.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                motor.SetOutputType(0, &tipo, 0)?;
                let tamano = tipo.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let ancho = (tamano >> 32) as u32;
                let fila = tipo.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(ancho);
                return Ok((fila as usize, (tamano & 0xFFFF_FFFF) as usize));
            }
        }
    }
    Err(E_FAIL.into())
}

/// Colores de pantalla a NV12 (BT.709, rango de video).
fn a_nv12(bgra: &[u8], ancho: usize, alto: usize, nv12: &mut [u8]) {
    let (luz, color) = nv12.split_at_mut(ancho * alto);
    for (fila, salida) in bgra
        .chunks_exact(ancho * 4)
        .zip(luz.chunks_exact_mut(ancho))
    {
        for (p, y) in fila.as_chunks::<4>().0.iter().zip(salida) {
            let (b, g, r) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
            *y = (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16) as u8;
        }
    }
    for (dos, salida) in bgra
        .chunks_exact(ancho * 8)
        .zip(color.chunks_exact_mut(ancho))
    {
        let (arriba, abajo) = dos.split_at(ancho * 4);
        for ((a, c), uv) in arriba
            .as_chunks::<8>()
            .0
            .iter()
            .zip(abajo.as_chunks::<8>().0.iter())
            .zip(salida.as_chunks_mut::<2>().0.iter_mut())
        {
            let suma = |i: usize| {
                i32::from(a[i]) + i32::from(a[i + 4]) + i32::from(c[i]) + i32::from(c[i + 4])
            };
            let (b, g, r) = (suma(0), suma(1), suma(2));
            uv[0] = (((-26 * r - 87 * g + 113 * b + 512) >> 10) + 128) as u8;
            uv[1] = (((112 * r - 102 * g - 10 * b + 512) >> 10) + 128) as u8;
        }
    }
}

/// NV12 a colores de pantalla (BT.709, rango de video).
fn de_nv12(
    nv12: &[u8],
    fila: usize,
    alto_memoria: usize,
    (ancho, _): (usize, usize),
    bgra: &mut [u8],
) {
    let (luz, color) = nv12.split_at(fila * alto_memoria);
    for (y, salida) in bgra.chunks_exact_mut(ancho * 4).enumerate() {
        let luces = &luz[y * fila..][..ancho];
        let colores = &color[y / 2 * fila..][..ancho];
        for ((par, uv), dos) in luces
            .as_chunks::<2>()
            .0
            .iter()
            .zip(colores.as_chunks::<2>().0.iter())
            .zip(salida.as_chunks_mut::<8>().0.iter_mut())
        {
            let (u, v) = (i32::from(uv[0]) - 128, i32::from(uv[1]) - 128);
            for (l, p) in par.iter().zip(dos.as_chunks_mut::<4>().0.iter_mut()) {
                let l = 298 * (i32::from(*l) - 16) + 128;
                p[0] = ((l + 541 * u) >> 8).clamp(0, 255) as u8;
                p[1] = ((l - 55 * u - 136 * v) >> 8).clamp(0, 255) as u8;
                p[2] = ((l + 459 * v) >> 8).clamp(0, 255) as u8;
                p[3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comprime_en_las_pantallas_habituales() {
        let _multimedia = crate::video::Multimedia::encender().unwrap();
        if buscar().unwrap().is_empty() {
            return; // Windows sin H.264, como algunos servidores.
        }
        for (ancho, alto) in [
            (800, 600),
            (1024, 768),
            (1280, 800),
            (1366, 768),
            (1440, 900),
            (1600, 900),
            (1680, 1050),
            (1920, 1080),
            (1920, 1200),
            (1080, 1920),
            (2560, 1440),
        ] {
            let mut codificador = CodificadorSimple::nuevo(ancho, alto, 8_000_000).unwrap();
            let mut pintor = PintorSimple::nuevo(ancho, alto).unwrap();
            // Mitad izquierda roja y mitad derecha azul.
            let imagen: Vec<u8> = (0..ancho * alto)
                .flat_map(|i| {
                    if i % ancho < ancho / 2 {
                        [0, 0, 255, 255]
                    } else {
                        [255, 0, 0, 255]
                    }
                })
                .collect();
            let mut vistas = 0;
            for n in 0..6 {
                let cuadro = codificador.comprimir(&imagen, n == 0 || n == 3).unwrap();
                if let Some(cuadro) = cuadro {
                    vistas += usize::from(pintor.descomprimir(&cuadro.datos).unwrap());
                }
            }
            assert!(vistas >= 4, "{ancho}x{alto}: {vistas}");
            let fila = ancho as usize * 4;
            let medio = &pintor.imagen[fila * (alto as usize - 20)..][..fila];
            let (izquierda, derecha) = (&medio[40..43], &medio[fila - 44..fila - 41]);
            assert!(izquierda[2] > 230 && izquierda[0] < 25, "{ancho}x{alto}");
            assert!(derecha[0] > 230 && derecha[2] < 25, "{ancho}x{alto}");
        }
    }

    #[test]
    fn los_colores_van_y_vuelven() {
        for color in [
            [0, 0, 0],
            [255, 255, 255],
            [0, 0, 255],
            [255, 0, 0],
            [0, 255, 0],
            [191, 95, 31],
        ] {
            let bgra: Vec<u8> = (0..4 * 4)
                .flat_map(|_| [color[0], color[1], color[2], 255])
                .collect();
            let mut nv12 = vec![0; 4 * 4 * 3 / 2];
            a_nv12(&bgra, 4, 4, &mut nv12);
            let mut vuelta = vec![0; 4 * 4 * 4];
            de_nv12(&nv12, 4, 4, (4, 4), &mut vuelta);
            for (a, b) in bgra.iter().zip(&vuelta) {
                assert!(a.abs_diff(*b) <= 5, "{color:?}: {a} y {b}");
            }
        }
    }
}
