use super::Grafica;
use crate::Resultado;
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::{E_FAIL, RECT},
        Graphics::{
            Direct3D11::*,
            Dxgi::Common::{DXGI_RATIONAL, *},
        },
    },
    core::Interface,
};

/// Cambia tamaño y colores dentro de la tarjeta gráfica.
pub struct Convertidor {
    grafica: Grafica,
    video: ID3D11VideoDevice,
    contexto: ID3D11VideoContext1,
    enumerador: ID3D11VideoProcessorEnumerator,
    procesador: ID3D11VideoProcessor,
    pub entrada: (u32, u32),
    pub salida: (u32, u32),
}

impl Convertidor {
    pub fn nuevo(grafica: &Grafica, entrada: (u32, u32), salida: (u32, u32)) -> Resultado<Self> {
        let cadencia = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        let descripcion = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: cadencia,
            InputWidth: entrada.0,
            InputHeight: entrada.1,
            OutputFrameRate: cadencia,
            OutputWidth: salida.0,
            OutputHeight: salida.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        let video: ID3D11VideoDevice = grafica.equipo.cast()?;
        let contexto: ID3D11VideoContext1 = grafica.contexto.cast()?;
        // SAFETY: objetos válidos y estructura local bien rellenada.
        unsafe {
            let enumerador = video.CreateVideoProcessorEnumerator(&descripcion)?;
            let procesador = video.CreateVideoProcessor(&enumerador, 0)?;
            // Sin «mejoras» automáticas del fabricante, que añaden retraso.
            contexto.VideoProcessorSetStreamAutoProcessingMode(&procesador, 0, false);
            Ok(Self {
                grafica: grafica.clone(),
                video,
                contexto,
                enumerador,
                procesador,
                entrada,
                salida,
            })
        }
    }

    /// Textura de destino con el formato y tamaño de salida.
    pub fn textura(&self, formato: DXGI_FORMAT) -> Resultado<ID3D11Texture2D> {
        let descripcion = D3D11_TEXTURE2D_DESC {
            Width: self.salida.0,
            Height: self.salida.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: formato,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut textura = None;
        // SAFETY: descripción y destino son variables locales.
        unsafe {
            self.grafica
                .equipo
                .CreateTexture2D(&descripcion, None, Some(&mut textura))?;
        }
        Ok(textura.ok_or(E_FAIL)?)
    }

    /// Pasa `origen` a `destino`. `zona` dice en qué parte del destino se
    /// dibuja; el resto queda negro.
    pub fn pasar(
        &self,
        origen: &ID3D11Texture2D,
        capa: u32,
        destino: &ID3D11Texture2D,
        zona: Option<RECT>,
    ) -> Resultado<()> {
        let vista_entrada = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: capa,
                },
            },
        };
        let vista_salida = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let recorte = RECT {
            left: 0,
            top: 0,
            right: self.entrada.0 as i32,
            bottom: self.entrada.1 as i32,
        };
        // SAFETY: las estructuras viven toda la llamada. La vista de entrada
        // va en un `ManuallyDrop` porque Windows no la suelta: la suelta la
        // línea del final, una sola vez, haya salido bien o mal.
        unsafe {
            let (mut entrada, mut salida) = (None, None);
            self.video.CreateVideoProcessorInputView(
                origen,
                &self.enumerador,
                &vista_entrada,
                Some(&mut entrada),
            )?;
            self.video.CreateVideoProcessorOutputView(
                destino,
                &self.enumerador,
                &vista_salida,
                Some(&mut salida),
            )?;
            let salida = salida.ok_or(E_FAIL)?;
            let es_nv12 = |textura: &ID3D11Texture2D| {
                let mut d = D3D11_TEXTURE2D_DESC::default();
                textura.GetDesc(&mut d);
                d.Format == DXGI_FORMAT_NV12
            };
            let color = |nv12| {
                if nv12 {
                    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
                } else {
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709
                }
            };
            self.contexto.VideoProcessorSetStreamColorSpace1(
                &self.procesador,
                0,
                color(es_nv12(origen)),
            );
            self.contexto
                .VideoProcessorSetOutputColorSpace1(&self.procesador, color(es_nv12(destino)));
            self.contexto.VideoProcessorSetStreamSourceRect(
                &self.procesador,
                0,
                true,
                Some(&recorte),
            );
            self.contexto.VideoProcessorSetStreamDestRect(
                &self.procesador,
                0,
                zona.is_some(),
                zona.as_ref().map(std::ptr::from_ref),
            );
            let mut capas = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(entrada),
                ..Default::default()
            }];
            let resultado = self
                .contexto
                .VideoProcessorBlt(&self.procesador, &salida, 0, &capas);
            ManuallyDrop::drop(&mut capas[0].pInputSurface);
            resultado
        }
    }
}
