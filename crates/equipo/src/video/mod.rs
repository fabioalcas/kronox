//! Video de la pantalla: por la tarjeta gráfica o, si no hay, por el procesador.

mod camara;
mod captura;
mod codificador;
mod convertidor;
mod decodificador;
mod simple;

pub use camara::{Camara, Fallo, Medio};
pub use captura::Captura;
pub use codificador::{Codificador, Comprimido};
pub use convertidor::Convertidor;
pub use decodificador::Decodificador;
pub use simple::PintorSimple;
pub use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D as Textura;

use crate::Resultado;
use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN},
            Direct3D11::*,
            Dxgi::IDXGIAdapter1,
        },
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    },
    core::Interface,
};

/// COM y Media Foundation encendidos en este hilo mientras exista.
pub struct Multimedia {
    /// Impide pasarla a otro hilo: hay que apagarla donde se encendió.
    _hilo: std::marker::PhantomData<*const ()>,
}

impl Multimedia {
    pub fn encender() -> Resultado<Self> {
        // SAFETY: llamadas sin punteros. Cada encendido que sale bien se
        // empareja con su apagado, aquí mismo o en `drop`.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                CoUninitialize();
                return Err(error);
            }
        }
        Ok(Self {
            _hilo: std::marker::PhantomData,
        })
    }
}

impl Drop for Multimedia {
    fn drop(&mut self) {
        // SAFETY: empareja lo que encendió `encender` en este mismo hilo.
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

/// Tarjeta gráfica lista para video.
#[derive(Clone)]
pub struct Grafica {
    pub(crate) equipo: ID3D11Device,
    pub(crate) contexto: ID3D11DeviceContext,
    pub(crate) gestor: IMFDXGIDeviceManager,
}

impl Grafica {
    /// Sin adaptador, usa la principal de Windows.
    pub(crate) fn nueva(adaptador: Option<&IDXGIAdapter1>) -> Resultado<Self> {
        let tipo = match adaptador {
            Some(_) => D3D_DRIVER_TYPE_UNKNOWN,
            None => D3D_DRIVER_TYPE_HARDWARE,
        };
        let (mut equipo, mut contexto) = (None, None);
        // SAFETY: los punteros de salida son variables locales vivas durante
        // la llamada, y solo se usan si Windows dice que salió bien.
        unsafe {
            D3D11CreateDevice(
                adaptador
                    .map(|a| a.cast::<windows::Win32::Graphics::Dxgi::IDXGIAdapter>())
                    .transpose()?
                    .as_ref(),
                tipo,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut equipo),
                None,
                Some(&mut contexto),
            )?;
        }
        let (Some(equipo), Some(contexto)) = (equipo, contexto) else {
            return Err(E_FAIL.into());
        };
        // SAFETY: objetos recién creados y válidos; `ficha` es una variable
        // local. La protección entre hilos la pide Media Foundation, que usa
        // la tarjeta desde sus propios hilos.
        let gestor = unsafe {
            let _ = contexto
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let (mut ficha, mut gestor) = (0, None);
            MFCreateDXGIDeviceManager(&mut ficha, &mut gestor)?;
            let gestor = gestor.ok_or(E_FAIL)?;
            gestor.ResetDevice(&equipo, ficha)?;
            gestor
        };
        Ok(Self {
            equipo,
            contexto,
            gestor,
        })
    }

    pub fn principal() -> Resultado<Self> {
        Self::nueva(None)
    }
}

/// Junta dos números de 32 bits, como los pide Media Foundation.
fn par(alto: u32, bajo: u32) -> u64 {
    u64::from(alto) << 32 | u64::from(bajo)
}

/// Solo en desarrollo: finge que no hay tarjeta gráfica.
pub(crate) fn sin_tarjeta() -> bool {
    fingir().is_some()
}

/// Solo en desarrollo, qué fallo fingir: con `tarde`, la tarjeta arranca pero
/// no comprime; con `nada`, tampoco sirve el procesador.
fn fingir() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("MIREMOTO_SIN_TARJETA").ok()
    } else {
        None
    }
}
