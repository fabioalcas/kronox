//! La terminal remota, en los dos lados. En el otro equipo la mueve el
//! ayudante del modo administrador; aquí es una ventana con texto.
//! Ver docs/protocolo.md, 7.5.

use crate::{
    abrir,
    copias::invisible,
    entrar::{Recuerdo, texto_admin},
    motor::Puertas,
    ventana::VentanaTerminal,
};
use equipo::{
    ErrorWindows,
    terminal::{MARCA, Terminal},
};
use nucleo::mensajes::{Control, EstadoAdmin, MAXIMO_CONTROL, Motivo, Secreto};
use red::{SesionVisor, enviar, recibir};
use slint::{ComponentHandle, Weak};
use std::{
    fs::File,
    io::{BufRead, BufReader},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Notify, mpsc};

/// Lo que puede escribir una orden como mucho. Lo demás se descarta.
const MAXIMO_SALIDA: usize = 1024 * 1024;
/// Cabe de sobra en un mensaje de control.
const TROZO: usize = 16 * 1024;

// ---------- El otro equipo ----------

enum DePowerShell {
    Texto(String),
    Lista(String),
    Fin,
}

/// Lee en su propio hilo hasta que PowerShell se cierre.
fn escuchar(salida: File, vez: u32, avisar: mpsc::Sender<(u32, DePowerShell)>) {
    std::thread::spawn(move || {
        let mut salida = BufReader::with_capacity(TROZO, salida);
        let mut junto = String::new();
        let mut linea = vec![];
        loop {
            linea.clear();
            if !matches!(salida.read_until(b'\n', &mut linea), Ok(1..)) {
                break;
            }
            let texto = String::from_utf8_lossy(&linea);
            let carpeta = texto.trim_end().strip_prefix(MARCA);
            if carpeta.is_none() {
                junto.push_str(&texto);
            }
            // Lo que llega seguido viaja junto.
            if !junto.is_empty()
                && (carpeta.is_some() || junto.len() >= TROZO || salida.buffer().is_empty())
            {
                let texto = DePowerShell::Texto(std::mem::take(&mut junto));
                if avisar.blocking_send((vez, texto)).is_err() {
                    return;
                }
            }
            if let Some(carpeta) = carpeta {
                let lista = DePowerShell::Lista(carpeta.to_owned());
                if avisar.blocking_send((vez, lista)).is_err() {
                    return;
                }
            }
        }
        let _ = avisar.blocking_send((vez, DePowerShell::Fin));
    });
}

/// Parte un texto largo sin romper letras.
fn trozos(mut texto: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let (este, resto) = texto.split_at(texto.floor_char_boundary(TROZO));
        texto = resto;
        (!este.is_empty()).then_some(este)
    })
}

/// Atiende órdenes hasta que se corten o la persona escriba `exit`. Al volver
/// no queda nada abierto.
pub async fn trabajar(
    puertas: Puertas,
    nueva: impl Fn() -> Result<Terminal, ErrorWindows>,
) -> Option<String> {
    let Puertas {
        mut ordenes,
        respuestas,
        ..
    } = puertas;
    let decir = |texto: &str| {
        let _ = respuestas.send(Control::Salida(texto.to_owned()));
    };
    let (avisar, mut avisos) = mpsc::channel(8);
    let mut vez = 0;
    let empezar = |vez| {
        let mut terminal = nueva().ok()?;
        escuchar(terminal.salida()?, vez, avisar.clone());
        Some(terminal)
    };
    let Some(mut terminal) = empezar(vez) else {
        decir("No se pudo abrir PowerShell en ese equipo.\n");
        return None;
    };
    let mut escrito = 0;
    loop {
        tokio::select! {
            orden = ordenes.recv() => match orden {
                Some(Control::Orden(orden)) => {
                    escrito = 0;
                    if terminal.mandar(&orden).is_err() {
                        return None;
                    }
                }
                Some(Control::Interrumpir) => {
                    vez += 1;
                    drop(terminal);
                    decir("\nSe detuvo. Esta es una terminal nueva.\n");
                    terminal = empezar(vez)?;
                    escrito = 0;
                }
                Some(_) => {}
                None => return None,
            },
            Some((suya, aviso)) = avisos.recv() => {
                // Lo que quedaba de una terminal que se detuvo ya no importa.
                if suya != vez {
                    continue;
                }
                match aviso {
                    DePowerShell::Texto(texto) => {
                        let antes = escrito;
                        escrito += texto.len();
                        if escrito <= MAXIMO_SALIDA {
                            trozos(&texto).for_each(&decir);
                        } else if antes <= MAXIMO_SALIDA {
                            decir("\n… Escribe demasiado: el resto no se muestra.\n");
                        }
                    }
                    DePowerShell::Lista(carpeta) => {
                        let _ = respuestas.send(Control::Lista { carpeta });
                    }
                    DePowerShell::Fin => return None,
                }
            }
        }
    }
}

// ---------- Este equipo ----------

/// Letras que se conservan en la ventana.
const MAXIMO_VENTANA: usize = 60_000;
/// Órdenes que se recuerdan con las flechas.
const RECUERDA: usize = 100;

#[derive(Default)]
struct Dentro {
    ordenes: Option<mpsc::UnboundedSender<Control>>,
    texto: String,
    carpeta: String,
    antes: Vec<String>,
    /// Lugar en `antes` al subir y bajar con las flechas.
    lugar: usize,
}

/// La ventana de la terminal.
pub struct Consola {
    ventana: Weak<VentanaTerminal>,
    dentro: Mutex<Dentro>,
    cerrar: Notify,
}

/// Lo que escribe el otro equipo, sin caracteres que muevan o escondan texto.
fn limpiar(texto: &str) -> String {
    texto
        .chars()
        .filter(|c| !invisible(*c) || matches!(c, '\n' | '\t'))
        .collect()
}

/// Quita lo más viejo, por líneas enteras.
fn recortar(texto: &mut String) {
    if texto.len() > MAXIMO_VENTANA {
        let desde = texto.ceil_char_boundary(texto.len() - MAXIMO_VENTANA);
        let linea = texto[desde..].find('\n').map_or(desde, |n| desde + n + 1);
        texto.drain(..linea);
    }
}

impl Consola {
    pub fn nueva(ventana: &VentanaTerminal) -> Arc<Self> {
        let yo = Arc::new(Self {
            ventana: ventana.as_weak(),
            dentro: Mutex::default(),
            cerrar: Notify::new(),
        });
        let y = yo.clone();
        ventana.on_entrar(move |usuario, clave| {
            y.con_ventana(|v| {
                v.set_clave(Default::default());
                v.set_ocupado(true);
                v.set_mensaje("Comprobando la cuenta en el otro equipo…".into());
            });
            y.mandar(Control::Administrador {
                usuario: usuario.chars().take(200).collect(),
                clave: Secreto(clave.chars().take(200).collect()),
            });
        });
        let y = yo.clone();
        ventana.on_orden(move |orden| y.ordenar(&orden));
        let y = yo.clone();
        ventana.on_detener(move || y.mandar(Control::Interrumpir));
        let y = yo.clone();
        ventana.on_anterior(move |paso, escrito| y.anterior(paso, &escrito).into());
        let y = yo.clone();
        ventana.on_cerrar(move || y.cerrar.notify_waiters());
        let y = yo.clone();
        ventana.window().on_close_requested(move || {
            y.cerrar.notify_waiters();
            slint::CloseRequestResponse::HideWindow
        });
        yo
    }

    fn con_ventana(&self, que: impl FnOnce(&VentanaTerminal) + Send + 'static) {
        let _ = self.ventana.upgrade_in_event_loop(move |v| que(&v));
    }

    /// ¿Hay una terminal abierta? Entonces es la ventana que se busca.
    pub fn traer(&self) -> bool {
        let abierta = abrir(&self.dentro).ordenes.is_some();
        if abierta {
            self.con_ventana(|v| {
                v.window().set_minimized(false);
                if let Some(asa) = crate::asa(v.window()) {
                    equipo::ventana::traer(asa);
                }
            });
        }
        abierta
    }

    fn mandar(&self, control: Control) {
        if let Some(ordenes) = &abrir(&self.dentro).ordenes {
            let _ = ordenes.send(control);
        }
    }

    fn ordenar(&self, orden: &str) {
        let limpia = orden.trim().to_lowercase();
        {
            let mut dentro = abrir(&self.dentro);
            if limpia == "cls" || limpia == "clear" {
                dentro.texto.clear();
            } else {
                let linea = format!("\nPS {}> {orden}\n", dentro.carpeta);
                dentro.texto.push_str(&linea);
            }
            if !limpia.is_empty() && dentro.antes.last().is_none_or(|u| u != orden) {
                dentro.antes.push(orden.to_owned());
                let sobran = dentro.antes.len().saturating_sub(RECUERDA);
                dentro.antes.drain(..sobran);
            }
            dentro.lugar = dentro.antes.len();
        }
        if limpia != "cls" && limpia != "clear" && !limpia.is_empty() {
            self.con_ventana(|v| v.set_corriendo(true));
            self.mandar(Control::Orden(orden.to_owned()));
        }
        self.pintar();
    }

    /// Orden de antes (-1) o de después (1).
    fn anterior(&self, paso: i32, escrito: &str) -> String {
        let mut dentro = abrir(&self.dentro);
        let lugar = dentro.lugar.saturating_add_signed(paso as isize);
        if lugar > dentro.antes.len() || dentro.antes.is_empty() {
            return escrito.to_owned();
        }
        dentro.lugar = lugar;
        dentro.antes.get(lugar).cloned().unwrap_or_default()
    }

    fn pintar(&self) {
        let (texto, carpeta) = {
            let mut dentro = abrir(&self.dentro);
            recortar(&mut dentro.texto);
            (dentro.texto.trim_start().to_owned(), dentro.carpeta.clone())
        };
        self.con_ventana(move |v| {
            v.set_texto(texto.into());
            v.set_carpeta(carpeta.into());
        });
    }

    /// Lleva la sesión hasta que alguien la cierre. Dice si se perdió.
    pub async fn atender(
        &self,
        mut sesion: SesionVisor,
        nombre: &str,
        emparejar: bool,
        recordar: &(dyn Fn(Recuerdo) + Sync),
    ) -> bool {
        let (mandar, mut ordenes) = mpsc::unbounded_channel();
        *abrir(&self.dentro) = Dentro {
            ordenes: Some(mandar.clone()),
            ..Default::default()
        };
        if emparejar {
            let _ = mandar.send(Control::Emparejar);
        }
        let _limpia = Limpia(self);
        let nombre = nombre.to_owned();
        self.con_ventana(move |v| {
            v.set_equipo(nombre.into());
            v.set_dentro(false);
            v.set_corriendo(false);
            v.set_ocupado(false);
            v.set_texto(Default::default());
            v.set_mensaje(Default::default());
            v.set_clave(Default::default());
            let _ = v.show();
            if let Some(asa) = crate::asa(v.window()) {
                equipo::ventana::traer(asa);
            }
            v.invoke_enfocar();
        });
        let sale = async {
            while let Some(control) = ordenes.recv().await {
                if enviar(&mut sesion.control, &control, MAXIMO_CONTROL)
                    .await
                    .is_err()
                {
                    return;
                }
            }
        };
        let llega = async {
            loop {
                match recibir(&mut sesion.control_llega, MAXIMO_CONTROL).await {
                    Ok(Control::Emparejado(Some(Secreto(llave)))) => {
                        recordar(Recuerdo::Llave(llave));
                    }
                    Ok(Control::EstadoAdministrador(estado)) => self.estado(estado),
                    Ok(Control::Salida(texto)) => {
                        let mut dentro = abrir(&self.dentro);
                        dentro.texto.push_str(&limpiar(&texto));
                        recortar(&mut dentro.texto);
                    }
                    Ok(Control::Lista { carpeta }) => {
                        abrir(&self.dentro).carpeta = limpiar(&carpeta).replace('\n', "");
                        self.pintar();
                        self.con_ventana(|v| v.set_corriendo(false));
                    }
                    Ok(Control::Adios(_)) | Err(_) => return,
                    Ok(_) => {}
                }
            }
        };
        // Una orden puede escribir miles de líneas: se dibuja de vez en cuando.
        let dibujar = async {
            let mut antes = 0;
            loop {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let ahora = {
                    let dentro = abrir(&self.dentro);
                    (dentro.texto.len(), dentro.texto.as_ptr() as usize)
                };
                let ahora = ahora.0 ^ ahora.1;
                if ahora != antes {
                    antes = ahora;
                    self.pintar();
                }
            }
        };
        tokio::select! {
            () = llega => {}
            () = sale => {}
            () = dibujar => {}
            () = self.cerrar.notified() => {
                let adios = Control::Adios(Motivo::Normal);
                let _ = enviar(&mut sesion.control, &adios, MAXIMO_CONTROL).await;
                let _ = sesion.control.finish();
                let _ = tokio::time::timeout(Duration::from_secs(1), sesion.conexion.closed()).await;
            }
        }
        let perdida = red::se_perdio(&sesion.conexion);
        sesion.conexion.close(Motivo::Normal.codigo().into(), b"");
        perdida
    }

    fn estado(&self, estado: EstadoAdmin) {
        self.con_ventana(move |v| {
            v.set_clave(Default::default());
            v.set_ocupado(estado == EstadoAdmin::EsperaPermiso);
            if estado == EstadoAdmin::Activo {
                v.set_mensaje(Default::default());
                v.set_corriendo(true);
                v.set_dentro(true);
            } else {
                v.set_mensaje(texto_admin(estado).into());
            }
        });
    }
}

/// Esconde la ventana y olvida lo escrito, pase lo que pase.
struct Limpia<'a>(&'a Consola);

impl Drop for Limpia<'_> {
    fn drop(&mut self) {
        *abrir(&self.0.dentro) = Dentro::default();
        self.0.con_ventana(|v| {
            v.set_clave(Default::default());
            v.set_texto(Default::default());
            v.set_dentro(false);
            let _ = v.hide();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::timeout;

    #[tokio::test(flavor = "multi_thread")]
    async fn la_terminal_contesta_se_detiene_y_termina() {
        let (mandar, ordenes) = mpsc::unbounded_channel();
        let (respuestas, mut llegan) = mpsc::unbounded_channel();
        let (cuadros, _video) = mpsc::channel(1);
        let puertas = Puertas {
            ordenes,
            respuestas,
            cuadros,
        };
        let tarea = tokio::spawn(trabajar(puertas, || Terminal::abrir(None)));
        let mut hasta_lista = async || {
            let mut todo = String::new();
            loop {
                match timeout(Duration::from_secs(30), llegan.recv()).await {
                    Ok(Some(Control::Salida(texto))) => todo += &texto,
                    Ok(Some(Control::Lista { carpeta })) => return (todo, carpeta),
                    otro => panic!("{otro:?} tras {todo}"),
                }
            }
        };
        let (_, carpeta) = hasta_lista().await;
        assert!(carpeta.to_lowercase().ends_with("system32"), "{carpeta}");
        let orden = |texto: &str| mandar.send(Control::Orden(texto.into())).unwrap();
        orden("cd C:\\; 'año'");
        assert_eq!(hasta_lista().await, ("año\r\n".into(), "C:\\".into()));
        // Escribe más de lo que se muestra, y sigue sirviendo.
        orden("'x' * 100 * 30000 -replace '(.{99})', \"`$1`n\"");
        let (salida, _) = hasta_lista().await;
        assert!(salida.len() < MAXIMO_SALIDA + 200 && salida.contains("demasiado"));
        orden("Start-Sleep 300");
        mandar.send(Control::Interrumpir).unwrap();
        assert!(hasta_lista().await.0.contains("Se detuvo"));
        orden("exit");
        assert_eq!(
            timeout(Duration::from_secs(10), tarea)
                .await
                .unwrap()
                .unwrap(),
            None
        );
    }

    #[test]
    fn parte_y_recorta_sin_romper_letras() {
        let texto = "ñ".repeat(TROZO);
        let partes: Vec<_> = trozos(&texto).collect();
        assert!(partes.iter().all(|p| p.len() <= TROZO));
        assert_eq!(partes.concat(), texto);
        let mut largo = "ñandú\n".repeat(20_000);
        recortar(&mut largo);
        assert!(largo.len() <= MAXIMO_VENTANA && largo.starts_with("ñandú\n"));
        assert_eq!(limpiar("a\u{1b}[31mb\u{202e}\n"), "a[31mb\n");
    }
}
