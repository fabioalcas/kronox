use super::{Convertidor, Grafica, par};
use crate::Resultado;
use std::{
    mem::ManuallyDrop,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{
            Direct3D11::ID3D11Texture2D,
            Dxgi::{Common::DXGI_FORMAT_NV12, IDXGIDevice},
        },
        Media::MediaFoundation::*,
        System::{Com::CoTaskMemFree, Variant::VARIANT},
    },
    core::{GUID, Interface},
};

const CUADROS_POR_SEGUNDO: u32 = 60;
pub(super) const MAXIMO: (u32, u32) = (3840, 2160);
/// Texturas que se turnan mientras la tarjeta termina con las anteriores.
const TURNOS: usize = 6;

pub struct Comprimido {
    pub datos: Vec<u8>,
    pub completo: bool,
}

/// H.264 por la tarjeta gráfica (NVENC, AMF o Quick Sync), sin esperas.
pub struct Codificador {
    motor: IMFTransform,
    sucesos: IMFMediaEventGenerator,
    ajustes: ICodecAPI,
    convertidor: Convertidor,
    texturas: Vec<ID3D11Texture2D>,
    turno: usize,
    numero: i64,
    permisos: u32,
    pub nombre: String,
}

impl Codificador {
    pub fn nuevo(
        grafica: &Grafica,
        entrada: (u32, u32),
        maximo: (u32, u32),
        bits: u32,
    ) -> Resultado<Self> {
        let salida = ajustar(entrada, maximo);
        let convertidor = Convertidor::nuevo(grafica, entrada, salida)?;
        let texturas = (0..TURNOS)
            .map(|_| convertidor.textura(DXGI_FORMAT_NV12))
            .collect::<Resultado<Vec<_>>>()?;

        let mut error = windows::core::Error::from(MF_E_TOPO_CODEC_NOT_FOUND);
        for (activador, nombre) in buscar(grafica)? {
            match preparar(&activador, grafica, salida, bits) {
                Ok(motor) => {
                    return Ok(Self {
                        sucesos: motor.cast()?,
                        ajustes: motor.cast()?,
                        motor,
                        convertidor,
                        texturas,
                        turno: 0,
                        numero: 0,
                        permisos: 0,
                        nombre,
                    });
                }
                Err(e) => error = e,
            }
        }
        Err(error)
    }

    pub fn tamano(&self) -> (u32, u32) {
        self.convertidor.salida
    }

    /// Cambia la calidad sobre la marcha.
    pub fn calidad(&self, bits: u32) -> Resultado<()> {
        poner(&self.ajustes, &CODECAPI_AVEncCommonMeanBitRate, bits.into())
    }

    /// Comprime una imagen. `None` si la tarjeta aún no entregó el resultado:
    /// saldrá con la siguiente.
    pub fn comprimir(
        &mut self,
        imagen: &ID3D11Texture2D,
        completo: bool,
    ) -> Resultado<Option<Comprimido>> {
        let limite = Instant::now() + Duration::from_millis(250);
        let mut listo = None;
        while self.permisos == 0 {
            self.atender(&mut listo)?;
            if Instant::now() > limite {
                return Err(MF_E_TRANSFORM_STREAM_CHANGE.into());
            }
        }
        if completo {
            poner(&self.ajustes, &CODECAPI_AVEncVideoForceKeyFrame, 1.into())?;
        }
        let textura = &self.texturas[self.turno];
        self.turno = (self.turno + 1) % TURNOS;
        self.convertidor.pasar(imagen, 0, textura, None)?;
        let duracion = 10_000_000 / i64::from(CUADROS_POR_SEGUNDO);
        // SAFETY: la textura es válida y es NV12, como espera el motor. La
        // muestra mantiene viva la textura mientras el motor la usa.
        unsafe {
            let memoria = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, textura, 0, false)?;
            memoria.SetCurrentLength(memoria.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            let muestra = MFCreateSample()?;
            muestra.AddBuffer(&memoria)?;
            muestra.SetSampleTime(self.numero * duracion)?;
            muestra.SetSampleDuration(duracion)?;
            self.motor.ProcessInput(0, &muestra, 0)?;
        }
        self.numero += 1;
        self.permisos -= 1;

        let limite = Instant::now() + Duration::from_millis(60);
        while listo.is_none() && Instant::now() < limite {
            self.atender(&mut listo)?;
        }
        Ok(listo)
    }

    /// Atiende un aviso del motor, o descansa un instante si no hay.
    fn atender(&mut self, listo: &mut Option<Comprimido>) -> Resultado<()> {
        // SAFETY: consulta sin espera sobre un objeto válido.
        let suceso = match unsafe { self.sucesos.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
            Ok(suceso) => suceso,
            Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                std::thread::sleep(Duration::from_micros(300));
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        // SAFETY: el suceso acaba de llegar y es válido.
        let tipo = MF_EVENT_TYPE(unsafe { suceso.GetType()? } as i32);
        if tipo == METransformNeedInput {
            self.permisos += 1;
        } else if tipo == METransformHaveOutput
            && let Some(nuevo) = self.recoger()?
        {
            match listo {
                // Dos seguidos: se mandan juntos, en orden.
                Some(anterior) => {
                    anterior.datos.extend(nuevo.datos);
                    anterior.completo |= nuevo.completo;
                }
                None => *listo = Some(nuevo),
            }
        }
        Ok(())
    }

    fn recoger(&self) -> Resultado<Option<Comprimido>> {
        let mut salida = [MFT_OUTPUT_DATA_BUFFER::default()];
        let mut estado = 0;
        // SAFETY: los motores de tarjeta entregan su propia muestra. Se saca
        // de los `ManuallyDrop` justo después para soltarla una sola vez. La
        // memoria se copia entre `Lock` y `Unlock`, con el largo que da Windows.
        unsafe {
            let resultado = self.motor.ProcessOutput(0, &mut salida, &mut estado);
            let [salida] = salida;
            drop(ManuallyDrop::into_inner(salida.pEvents));
            let muestra = ManuallyDrop::into_inner(salida.pSample);
            match resultado {
                Ok(()) => {}
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let tipo = self.motor.GetOutputAvailableType(0, 0)?;
                    self.motor.SetOutputType(0, &tipo, 0)?;
                    return Ok(None);
                }
                Err(e) => return Err(e),
            }
            let muestra = muestra.ok_or(E_FAIL)?;
            let completo = muestra
                .GetUINT32(&MFSampleExtension_CleanPoint)
                .unwrap_or(0)
                != 0;
            let datos = leer(&muestra)?;
            Ok(Some(Comprimido { datos, completo }))
        }
    }
}

impl Drop for Codificador {
    fn drop(&mut self) {
        // SAFETY: avisos de fin a un objeto válido; si fallan, se suelta igual.
        unsafe {
            let _ = self.motor.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self
                .motor
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(cierre) = self.motor.cast::<IMFShutdown>() {
                let _ = cierre.Shutdown();
            }
        }
    }
}

/// Copia los bytes de una muestra.
pub(super) fn leer(muestra: &IMFSample) -> Resultado<Vec<u8>> {
    // SAFETY: entre `Lock` y `Unlock` Windows garantiza `largo` bytes legibles.
    unsafe {
        let memoria = muestra.ConvertToContiguousBuffer()?;
        let (mut inicio, mut largo) = (std::ptr::null_mut(), 0);
        memoria.Lock(&mut inicio, None, Some(&mut largo))?;
        let datos = std::slice::from_raw_parts(inicio, largo as usize).to_vec();
        memoria.Unlock()?;
        Ok(datos)
    }
}

/// Tamaño del video: par y no mayor que el máximo, sin deformar la imagen.
pub(super) fn ajustar(
    (ancho, alto): (u32, u32),
    (ancho_maximo, alto_maximo): (u32, u32),
) -> (u32, u32) {
    let (a, b) = (u64::from(ancho.max(2)), u64::from(alto.max(2)));
    let (ma, mb) = (u64::from(ancho_maximo), u64::from(alto_maximo));
    let (a, b) = if a <= ma && b <= mb {
        (a, b)
    } else if a * mb > b * ma {
        (ma, b * ma / a)
    } else {
        (a * mb / b, mb)
    };
    ((a as u32 & !1).max(2), (b as u32 & !1).max(2))
}

/// Codificadores H.264 de la misma tarjeta que captura la pantalla.
fn buscar(grafica: &Grafica) -> Resultado<Vec<(IMFActivate, String)>> {
    let entrada = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_NV12,
    };
    let salida = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    // SAFETY: las estructuras viven toda la llamada. La lista que entrega
    // Windows se recorre con el largo que él dice; `read` pasa cada elemento
    // a nuestras manos una sola vez y luego se libera solo la lista.
    unsafe {
        let luid = grafica
            .equipo
            .cast::<IDXGIDevice>()?
            .GetAdapter()?
            .GetDesc()?
            .AdapterLuid;
        let mut filtro = None;
        MFCreateAttributes(&mut filtro, 1)?;
        let filtro = filtro.ok_or(E_FAIL)?;
        let mut bytes = [0; 8];
        bytes[..4].copy_from_slice(&luid.LowPart.to_ne_bytes());
        bytes[4..].copy_from_slice(&luid.HighPart.to_ne_bytes());
        filtro.SetBlob(&MFT_ENUM_ADAPTER_LUID, &bytes)?;
        let (mut lista, mut cuantos) = (std::ptr::null_mut(), 0);
        MFTEnum2(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&entrada),
            Some(&salida),
            &filtro,
            &mut lista,
            &mut cuantos,
        )?;
        let mut hallados = vec![];
        for i in 0..cuantos as usize {
            if let Some(activador) = lista.add(i).read() {
                let mut texto = [0; 128];
                let _ = activador.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut texto, None);
                let fin = texto.iter().position(|c| *c == 0).unwrap_or(0);
                hallados.push((activador, String::from_utf16_lossy(&texto[..fin])));
            }
        }
        CoTaskMemFree(Some(lista as *const _));
        Ok(hallados)
    }
}

fn preparar(
    activador: &IMFActivate,
    grafica: &Grafica,
    (ancho, alto): (u32, u32),
    bits: u32,
) -> Resultado<IMFTransform> {
    // SAFETY: todos los objetos son válidos y las estructuras, locales. El
    // gestor sigue vivo: el motor guarda su propia referencia.
    unsafe {
        let motor: IMFTransform = activador.ActivateObject()?;
        let atributos = motor.GetAttributes()?;
        atributos.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
        let _ = atributos.SetUINT32(&MF_LOW_LATENCY, 1);
        motor.ProcessMessage(
            MFT_MESSAGE_SET_D3D_MANAGER,
            grafica.gestor.as_raw() as usize,
        )?;

        let ajustes: ICodecAPI = motor.cast()?;
        // No todas las marcas aceptan todos los ajustes: los que falten se omiten.
        for (cual, valor) in [
            (
                &CODECAPI_AVEncCommonRateControlMode,
                VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32),
            ),
            (&CODECAPI_AVEncCommonMeanBitRate, VARIANT::from(bits)),
            (&CODECAPI_AVLowLatencyMode, VARIANT::from(true)),
            (&CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32)),
            (&CODECAPI_AVEncMPVGOPSize, VARIANT::from(60 * 60u32)),
            (&CODECAPI_AVEncCommonQualityVsSpeed, VARIANT::from(33u32)),
        ] {
            let _ = poner(&ajustes, cual, valor);
        }

        let salida = tipo_video(&MFVideoFormat_H264, (ancho, alto), CUADROS_POR_SEGUNDO)?;
        salida.SetUINT32(&MF_MT_AVG_BITRATE, bits)?;
        salida.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        motor.SetOutputType(0, &salida, 0)?;
        let entrada = tipo_video(&MFVideoFormat_NV12, (ancho, alto), CUADROS_POR_SEGUNDO)?;
        motor.SetInputType(0, &entrada, 0)?;
        motor.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        motor.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        Ok(motor)
    }
}

/// Descripción de un video: formato, tamaño, cadencia y colores.
pub(super) fn tipo_video(
    formato: &GUID,
    (ancho, alto): (u32, u32),
    cadencia: u32,
) -> Resultado<IMFMediaType> {
    // SAFETY: objeto recién creado y valores simples.
    unsafe {
        let tipo = MFCreateMediaType()?;
        tipo.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        tipo.SetGUID(&MF_MT_SUBTYPE, formato)?;
        tipo.SetUINT64(&MF_MT_FRAME_SIZE, par(ancho, alto))?;
        tipo.SetUINT64(&MF_MT_FRAME_RATE, par(cadencia, 1))?;
        tipo.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, par(1, 1))?;
        tipo.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        tipo.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        tipo.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        Ok(tipo)
    }
}

pub(super) fn poner(ajustes: &ICodecAPI, cual: &GUID, valor: VARIANT) -> Resultado<()> {
    // SAFETY: ambos punteros son a variables vivas durante la llamada.
    unsafe { ajustes.SetValue(cual, &valor) }
}

#[cfg(test)]
mod tests {
    use super::{MAXIMO, ajustar};

    #[test]
    fn el_tamano_cabe_y_no_se_deforma() {
        assert_eq!(ajustar((1920, 1080), MAXIMO), (1920, 1080));
        assert_eq!(ajustar((2560, 1600), MAXIMO), (2560, 1600));
        assert_eq!(ajustar((1367, 769), MAXIMO), (1366, 768));
        assert_eq!(ajustar((7680, 4320), MAXIMO), (3840, 2160));
        assert_eq!(ajustar((5120, 1440), MAXIMO), (3840, 1080));
        assert_eq!(ajustar((2160, 3840), MAXIMO), (1214, 2160));
    }
}
