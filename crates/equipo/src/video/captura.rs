use super::Grafica;
use crate::Resultado;
use windows::{
    Win32::{
        Foundation::{E_FAIL, POINT},
        Graphics::{
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint},
        },
    },
    core::Interface,
};

/// Copia de la pantalla principal (DXGI Desktop Duplication).
pub struct Captura {
    pub grafica: Grafica,
    copia: IDXGIOutputDuplication,
    ultima: ID3D11Texture2D,
    pub ancho: u32,
    pub alto: u32,
}

impl Captura {
    pub fn nueva() -> Resultado<Self> {
        let (adaptador, salida) = pantalla_principal()?;
        let grafica = Grafica::nueva(Some(&adaptador))?;
        // SAFETY: objetos válidos recién creados; las estructuras son locales.
        unsafe {
            let copia = salida.DuplicateOutput(&grafica.equipo)?;
            let modo = copia.GetDesc().ModeDesc;
            let descripcion = D3D11_TEXTURE2D_DESC {
                Width: modo.Width,
                Height: modo.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let mut ultima = None;
            grafica
                .equipo
                .CreateTexture2D(&descripcion, None, Some(&mut ultima))?;
            Ok(Self {
                grafica,
                copia,
                ultima: ultima.ok_or(E_FAIL)?,
                ancho: modo.Width,
                alto: modo.Height,
            })
        }
    }

    /// Espera un cambio en la pantalla. `false` si no cambió nada a tiempo.
    /// Con error hay que crear otra `Captura` (cambió la resolución, salió
    /// la pantalla de bloqueo o un aviso de administrador).
    pub fn esperar(&mut self, milisegundos: u32) -> Resultado<bool> {
        let mut datos = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut recurso = None;
        // SAFETY: punteros a variables locales. Cada cuadro tomado se suelta
        // antes de salir, y la textura copiada tiene el mismo tamaño y formato.
        unsafe {
            match self
                .copia
                .AcquireNextFrame(milisegundos, &mut datos, &mut recurso)
            {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
                Err(e) => return Err(e),
            }
            // Con tiempo 0 solo se movió el ratón; la imagen es la misma.
            let hay_imagen = datos.LastPresentTime != 0;
            let copiada = match (&recurso, hay_imagen) {
                (Some(recurso), true) => recurso.cast::<ID3D11Texture2D>().map(|textura| {
                    self.grafica.contexto.CopyResource(&self.ultima, &textura);
                }),
                _ => Ok(()),
            };
            self.copia.ReleaseFrame()?;
            copiada?;
            Ok(hay_imagen)
        }
    }

    /// La última imagen capturada.
    pub fn imagen(&self) -> &ID3D11Texture2D {
        &self.ultima
    }
}

fn pantalla_principal() -> Resultado<(IDXGIAdapter1, IDXGIOutput1)> {
    // SAFETY: consultas sin punteros nuestros; cada objeto se comprueba.
    unsafe {
        let principal = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let fabrica: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. {
            let Ok(adaptador) = fabrica.EnumAdapters1(a) else {
                break;
            };
            for s in 0.. {
                let Ok(salida) = adaptador.EnumOutputs(s) else {
                    break;
                };
                if salida.GetDesc()?.Monitor == principal {
                    return Ok((adaptador, salida.cast()?));
                }
            }
        }
    }
    Err(DXGI_ERROR_NOT_FOUND.into())
}
