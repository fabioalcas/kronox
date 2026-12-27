use super::{Grafica, par};
use crate::Resultado;
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::Direct3D11::ID3D11Texture2D,
        Media::MediaFoundation::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::Interface,
};

/// Imagen lista dentro de la tarjeta gráfica. La textura puede tener varias
/// capas; `capa` dice cuál es. `_muestra` la reserva mientras se dibuja.
pub struct Imagen {
    pub textura: ID3D11Texture2D,
    pub capa: u32,
    _muestra: IMFSample,
}

/// H.264 a imagen, por la tarjeta gráfica.
pub struct Decodificador {
    motor: IMFTransform,
    numero: i64,
}

impl Decodificador {
    pub fn nuevo(grafica: &Grafica, ancho: u32, alto: u32) -> Resultado<Self> {
        // SAFETY: todos los objetos son válidos y las variables, locales.
        unsafe {
            let motor: IMFTransform =
                CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let atributos = motor.GetAttributes()?;
            atributos.SetUINT32(&MF_LOW_LATENCY, 1)?;
            motor.ProcessMessage(
                MFT_MESSAGE_SET_D3D_MANAGER,
                grafica.gestor.as_raw() as usize,
            )?;
            let entrada = MFCreateMediaType()?;
            entrada.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            entrada.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            entrada.SetUINT64(&MF_MT_FRAME_SIZE, par(ancho, alto))?;
            motor.SetInputType(0, &entrada, 0)?;
            let nuevo = Self { motor, numero: 0 };
            nuevo.elegir_salida()?;
            nuevo
                .motor
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            nuevo
                .motor
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(nuevo)
        }
    }

    fn elegir_salida(&self) -> Resultado<()> {
        // SAFETY: consultas sobre un objeto válido.
        unsafe {
            for i in 0.. {
                let tipo = self.motor.GetOutputAvailableType(0, i)?;
                if tipo.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    return self.motor.SetOutputType(0, &tipo, 0);
                }
            }
        }
        Err(E_FAIL.into())
    }

    /// Mete un cuadro y devuelve la imagen más nueva que salga.
    pub fn descomprimir(&mut self, datos: &[u8]) -> Resultado<Option<Imagen>> {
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
            muestra.SetSampleTime(self.numero * 166_667)?;
            self.numero += 1;
            self.motor.ProcessInput(0, &muestra, 0)?;
        }
        let mut ultima = None;
        while let Some(imagen) = self.recoger()? {
            ultima = Some(imagen);
        }
        Ok(ultima)
    }

    fn recoger(&self) -> Resultado<Option<Imagen>> {
        loop {
            let mut salida = [MFT_OUTPUT_DATA_BUFFER::default()];
            let mut estado = 0;
            // SAFETY: con tarjeta gráfica el motor entrega su propia muestra;
            // se saca de los `ManuallyDrop` para soltarla una sola vez.
            unsafe {
                let resultado = self.motor.ProcessOutput(0, &mut salida, &mut estado);
                let [salida] = salida;
                drop(ManuallyDrop::into_inner(salida.pEvents));
                let muestra = ManuallyDrop::into_inner(salida.pSample);
                match resultado {
                    Ok(()) => {}
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        self.elegir_salida()?;
                        continue;
                    }
                    Err(e) => return Err(e),
                }
                let muestra = muestra.ok_or(E_FAIL)?;
                let memoria: IMFDXGIBuffer = muestra.GetBufferByIndex(0)?.cast()?;
                let mut textura: Option<ID3D11Texture2D> = None;
                memoria.GetResource(
                    &ID3D11Texture2D::IID,
                    std::ptr::from_mut(&mut textura).cast(),
                )?;
                return Ok(Some(Imagen {
                    textura: textura.ok_or(E_FAIL)?,
                    capa: memoria.GetSubresourceIndex()?,
                    _muestra: muestra,
                }));
            }
        }
    }
}
