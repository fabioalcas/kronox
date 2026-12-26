//! Este equipo mira y controla a otro.

use nucleo::mensajes::{Control, Cuadro, MAXIMO_CONTROL, MAXIMO_VIDEO, Motivo};
use red::{ErrorRed, SesionVisor, enviar, recibir};
use std::time::Duration;
use tokio::sync::mpsc;

/// Muestra la sesión hasta que alguien la cierre.
pub async fn mirar(mut sesion: SesionVisor, nombre: &str) -> Result<(), String> {
    let (avisar, mut avisos) = mpsc::unbounded_channel();
    let titulo = format!("{nombre} - Mi Remoto (pantalla completa: Ctrl + Alt + Enter)");
    let tamano = (u32::from(sesion.ancho), u32::from(sesion.alto));
    let ventana = tokio::task::spawn_blocking(move || {
        equipo::ventana::abrir(titulo, tamano, move |control| {
            let _ = avisar.send(control);
        })
    })
    .await
    .map_err(|_| "No se pudo abrir la ventana.".to_owned())?
    .map_err(|e| format!("Este equipo no pudo mostrar el video: {e}"))?;

    let conexion = sesion.conexion.clone();
    let ver = async {
        let Ok(mut video) = conexion.accept_uni().await else {
            return;
        };
        while let Ok(cuadro) = recibir::<Cuadro>(&mut video, MAXIMO_VIDEO).await {
            ventana.dibujar(cuadro);
        }
    };
    let mandar = async {
        while let Some(control) = avisos.recv().await {
            let salio = enviar(&mut sesion.control, &control, MAXIMO_CONTROL).await;
            if salio.is_err() || matches!(control, Control::Adios(_)) {
                let _ = sesion.control.finish();
                let _ = tokio::time::timeout(Duration::from_secs(1), conexion.closed()).await;
                return;
            }
        }
    };
    let escuchar = async {
        // El anfitrión solo manda `FalloVideo` y `Adios` por aquí.
        let mut detalle = String::new();
        loop {
            match recibir(&mut sesion.control_llega, MAXIMO_CONTROL).await {
                Ok(Control::Adios(motivo)) => return (motivo, detalle),
                Ok(Control::FalloVideo { detalle: d }) => detalle = d,
                Err(_) => return (Motivo::Normal, detalle),
                Ok(_) => {}
            }
        }
    };
    tokio::pin!(escuchar);
    let (motivo, detalle) = tokio::select! {
        // Si se corta el video, puede venir detrás el motivo.
        () = ver => tokio::time::timeout(Duration::from_secs(1), &mut escuchar)
            .await
            .unwrap_or((Motivo::Normal, String::new())),
        () = mandar => (Motivo::Normal, String::new()),
        fin = &mut escuchar => fin,
    };
    conexion.close(Motivo::Normal.codigo().into(), b"");
    match motivo {
        Motivo::Normal => Ok(()),
        otro => Err(format!(
            "{} {}",
            ErrorRed::Rechazo(otro),
            limpiar_detalle(&detalle)
        )),
    }
}

/// Lo escribió el otro equipo: solo letras normales y corto.
fn limpiar_detalle(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| c.is_alphanumeric() || " .:,".contains(*c))
        .take(300)
        .collect()
}
