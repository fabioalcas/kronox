//! El trabajo de una sesión en el equipo que se deja ver: captura la pantalla,
//! la comprime y aplica el ratón y el teclado. No sabe nada de la red: lo usan
//! igual la app y el ayudante del modo administrador.

use crate::{abrir, caudal::Caudal};
use equipo::{
    Pantalla,
    frente::{self, Frente},
    mando::Mando,
    servicio::{Administrador, seguir_escritorio},
    video::{Camara, Fallo, Medio, Multimedia},
};
use nucleo::mensajes::{Accion, Calidad, Control, Cuadro, Tamano};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

/// Cuadros extra al quedar quieta la pantalla, para que se vea nítida.
const REPASOS: u32 = 15;

/// Con qué permisos trabaja.
pub enum Permisos {
    /// Los de la persona que usa el PC.
    Persona,
    /// Ve y maneja todo, pero no abre programas.
    Sistema,
    /// Lo mismo, y abre programas con esa cuenta.
    Administrador(Administrador),
}

/// Por dónde habla el motor con quien lo usa.
pub struct Puertas {
    /// Lo que manda el visor. Al cerrarse, el motor termina.
    pub ordenes: mpsc::UnboundedReceiver<Control>,
    pub respuestas: mpsc::UnboundedSender<Control>,
    pub cuadros: mpsc::Sender<Cuadro>,
}

/// Lo que comparten el hilo del video y los mensajes de control.
struct Flujo {
    caudal: Mutex<Caudal>,
    completo: AtomicBool,
    /// Mandar un cuadro aunque nada cambie: el visor tiene que repintar.
    repintar: AtomicBool,
    vista: Mutex<Vista>,
    /// Sube cada vez que cambia `vista`.
    cambios: AtomicU32,
    fin: AtomicBool,
    /// Por qué no se pudo sacar ni una imagen.
    sin_video: Mutex<Option<String>>,
    /// Con permisos altos se sigue a Windows a la pantalla de permisos o de
    /// bloqueo.
    privilegiado: bool,
}

/// Qué se filma.
#[derive(Clone, Copy)]
struct Vista {
    pantalla: Option<Pantalla>,
    /// Altura máxima que pidió el visor; 0 es la original.
    altura: u16,
    calidad: Calidad,
}

/// Altura que cabe en la red, en automático. 0 es la original.
struct Escalon {
    altura: u16,
    desde: Instant,
}

impl Escalon {
    /// Con holgura al subir y sin cambiar a cada rato: cada cambio se nota.
    fn revisar(&mut self, bits: u32, ahora: Instant) -> bool {
        let nueva = match (self.altura, bits) {
            (_, ..1_500_000) => 720,
            (720, ..3_000_000) => 720,
            (_, ..3_500_000) => 1080,
            (720 | 1080, ..7_000_000) => 1080,
            _ => 0,
        };
        if nueva == self.altura || ahora - self.desde < Duration::from_secs(4) {
            return false;
        }
        (self.altura, self.desde) = (nueva, ahora);
        true
    }
}

impl Vista {
    fn automatica(&self) -> bool {
        self.calidad == Calidad::Automatica && self.altura == 0
    }

    fn altura(&self, escalon: &Escalon) -> u16 {
        match (self.calidad, self.altura) {
            (Calidad::Automatica, 0) => escalon.altura,
            (Calidad::Fluida, 0) => 1080,
            (Calidad::Fluida, altura) => altura.min(1080),
            (_, altura) => altura,
        }
    }
}

impl Flujo {
    fn cambiar(&self, cambio: impl FnOnce(&mut Vista)) {
        cambio(&mut abrir(&self.vista));
        self.cambios.fetch_add(1, Relaxed);
    }
}

/// Lista de pantallas para el visor.
fn contar_pantallas(lista: &[Pantalla], elegida: Option<Pantalla>) -> Control {
    let corto = |n: u32| u16::try_from(n).unwrap_or(u16::MAX);
    Control::Pantallas {
        lista: lista
            .iter()
            .map(|p| Tamano {
                ancho: corto(p.ancho),
                alto: corto(p.alto),
            })
            .collect(),
        elegida: lista
            .iter()
            .position(|p| Some(*p) == elegida)
            .unwrap_or_default() as u8,
    }
}

enum Mover {
    Control(Control),
    Pantalla(Option<Pantalla>),
}

/// Ratón y teclado, en su propio hilo. Al cerrarse el canal suelta las teclas.
fn mover(privilegiado: bool, llegan: &std::sync::mpsc::Receiver<Mover>) {
    let mut mando = Mando::default();
    while let Ok(orden) = llegan.recv() {
        if privilegiado {
            seguir_escritorio();
        }
        match orden {
            Mover::Control(control) => mando.aplicar(control),
            Mover::Pantalla(pantalla) => mando.poner_pantalla(pantalla),
        }
    }
}

/// Trabaja hasta que se cierren las órdenes. Si no hubo video, dice por qué.
pub async fn trabajar(puertas: Puertas, permisos: Permisos) -> Option<String> {
    let Puertas {
        mut ordenes,
        respuestas,
        cuadros,
    } = puertas;
    let privilegiado = !matches!(permisos, Permisos::Persona);
    let permisos = Arc::new(permisos);
    let mut lista = equipo::pantallas();
    let flujo = Arc::new(Flujo {
        caudal: Caudal::nuevo(Instant::now()).into(),
        completo: true.into(),
        repintar: false.into(),
        fin: false.into(),
        sin_video: Mutex::default(),
        vista: Mutex::new(Vista {
            pantalla: lista.first().copied(),
            altura: 0,
            calidad: Calidad::Automatica,
        }),
        cambios: 0.into(),
        privilegiado,
    });
    let (mandar, llegan) = std::sync::mpsc::channel();
    std::thread::spawn(move || mover(privilegiado, &llegan));
    let poner_pantalla = |pantalla: Option<Pantalla>| {
        let _ = mandar.send(Mover::Pantalla(pantalla));
        flujo.cambiar(|v| v.pantalla = pantalla);
    };
    poner_pantalla(lista.first().copied());
    let _ = respuestas.send(contar_pantallas(&lista, lista.first().copied()));

    let del_video = flujo.clone();
    let mut video = tokio::task::spawn_blocking(move || filmar(&del_video, &cuadros));
    let obedecer = async {
        while let Some(orden) = ordenes.recv().await {
            match orden {
                Control::Visto { numero } => abrir(&flujo.caudal).visto(numero, Instant::now()),
                Control::CuadroCompleto => flujo.completo.store(true, Relaxed),
                Control::Repintar => flujo.repintar.store(true, Relaxed),
                Control::ElegirPantalla { cual } => {
                    let lista = equipo::pantallas();
                    if let Some(pantalla) = lista.get(usize::from(cual)) {
                        poner_pantalla(Some(*pantalla));
                        let _ = respuestas.send(contar_pantallas(&lista, Some(*pantalla)));
                    }
                }
                Control::ElegirAltura { maximo } => flujo.cambiar(|v| v.altura = maximo),
                Control::Calidad(calidad) => {
                    abrir(&flujo.caudal).preferir(calidad);
                    flujo.cambiar(|v| v.calidad = calidad);
                }
                Control::Hacer(accion) => {
                    let permisos = permisos.clone();
                    // Abrir un programa puede tardar: el ratón no espera.
                    std::thread::spawn(move || {
                        let _ = match (&*permisos, accion) {
                            (Permisos::Administrador(a), Accion::AdministradorTareas) => {
                                a.abrir("Taskmgr.exe")
                            }
                            (Permisos::Administrador(a), Accion::Consola) => a.abrir("cmd.exe"),
                            // Sin cuenta, el sistema no abre nada: lo hace la
                            // app, con los permisos de la persona.
                            (Permisos::Persona, _) | (_, Accion::Escritorio) => {
                                equipo::hacer(accion)
                            }
                            _ => Ok(()),
                        };
                    });
                }
                Control::Mover { .. }
                | Control::Boton { .. }
                | Control::Rueda { .. }
                | Control::Tecla { .. }
                | Control::SoltarTodo => {
                    let _ = mandar.send(Mover::Control(orden));
                }
                _ => {}
            }
        }
    };
    let (mut dicho, mut visto, mut veces) = (None, Frente::Libre, 0u32);
    let mut protegida = None;
    // Cuando Windows no deja usar el ratón, lo recupera si puede y si no avisa.
    let mut mirar_frente = || {
        if privilegiado {
            return;
        }
        // Aquí no se puede filmar: se explica por qué no hay imagen.
        let delante = frente::protegida();
        if delante != protegida {
            protegida = delante;
            let _ = respuestas.send(Control::Protegida(delante));
        }
        let ahora = frente::estado();
        veces = if ahora == visto { veces + 1 } else { 1 };
        visto = ahora;
        // Al cambiar de ventana hay instantes raros: hacen falta dos miradas.
        if veces == 2
            && (ahora == Frente::Oculto
                || ahora == Frente::Administrador && frente::recien_minimizada())
        {
            std::thread::spawn(frente::recuperar);
            return;
        }
        // Si no se recuperó, hay que decirlo.
        if veces >= 2 && (ahora != Frente::Oculto || veces >= 6) {
            let tapa = (ahora != Frente::Libre)
                .then(|| frente::programa().unwrap_or_else(|| "desconocido".into()));
            if tapa != dicho {
                dicho.clone_from(&tapa);
                let _ = respuestas.send(Control::Tapado(tapa));
            }
        }
    };
    // Conectar, quitar o cambiar una pantalla a mitad de la sesión.
    let vigilar = async {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            mirar_frente();
            let nuevas = equipo::pantallas();
            if nuevas == lista {
                continue;
            }
            lista = nuevas;
            let mut elegida = abrir(&flujo.vista).pantalla;
            if !elegida.is_some_and(|p| lista.contains(&p)) {
                // La misma con otra resolución, o la principal si ya no está.
                elegida = lista
                    .iter()
                    .find(|p| elegida.is_some_and(|e| e.es(p)))
                    .or(lista.first())
                    .copied();
                poner_pantalla(elegida);
            }
            let _ = respuestas.send(contar_pantallas(&lista, elegida));
        }
    };
    let acabo = tokio::select! {
        () = obedecer => false,
        () = vigilar => false,
        _ = &mut video => true,
    };
    flujo.fin.store(true, Relaxed);
    if !acabo {
        let _ = video.await;
    }
    abrir(&flujo.sin_video).take()
}

/// Rondas sin ninguna imagen antes de rendirse.
const RONDAS: usize = 10;

/// Hilo del video: captura, comprime y entrega, sin acumular nunca.
fn filmar(flujo: &Flujo, cuadros: &mpsc::Sender<Cuadro>) {
    let rendirse = |detalle: String| {
        *abrir(&flujo.sin_video) = Some(detalle.chars().take(300).collect());
    };
    if flujo.privilegiado {
        seguir_escritorio();
    }
    let _multimedia = match Multimedia::encender() {
        Ok(multimedia) => multimedia,
        Err(error) => return rendirse(format!("encender el video 0x{:08X}", error.code().0)),
    };
    // Al pasar de un motor a otro, los números no se repiten.
    let inicio = std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |t| t.as_millis() as u32);
    let mut numero = inicio;
    let mut ronda = 0;
    let mut escalon = Escalon {
        altura: 0,
        desde: Instant::now(),
    };
    // El que ya dio una imagen se queda hasta que cambie lo que se filma.
    let mut elegido = None;
    let mut base = numero;
    'otra: while !flujo.fin.load(Relaxed) {
        let medios: &[Medio] = match &elegido {
            Some(medio) => std::slice::from_ref(medio),
            None => &[Medio::Tarjeta, Medio::Procesador],
        };
        let mut fallos = vec![];
        for medio in medios {
            flujo.completo.store(true, Relaxed);
            // Un error es normal al cambiar la resolución o bloquear la
            // pantalla: se vuelve a empezar.
            match toma(flujo, cuadros, &mut numero, &mut escalon, *medio) {
                Ok(true) => {
                    (elegido, base) = (None, numero);
                    continue 'otra;
                }
                Ok(false) => return,
                Err(fallo) => fallos.push(format!("{medio:?}: {fallo}")),
            }
            if numero != base {
                elegido = Some(*medio);
                break;
            }
        }
        if flujo.privilegiado && seguir_escritorio() {
            // Windows cambió de pantalla: se filma la nueva enseguida.
            (elegido, base) = (None, numero);
            continue;
        }
        if !flujo.privilegiado && frente::protegida().is_some() {
            // No es un fallo: habrá imagen al desbloquear, contestar el aviso
            // de permiso o entrar como administrador.
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        ronda += 1;
        if numero == inicio && ronda == RONDAS {
            return rendirse(fallos.join(". "));
        }
        let pausa = if numero == inicio { 500 } else { 150 };
        std::thread::sleep(Duration::from_millis(pausa));
    }
}

/// Cuadros seguidos sin resultado antes de dar por malo un medio.
const VACIOS: u32 = 30;

/// Filma hasta que termine la sesión (`false`) o cambie lo que se filma (`true`).
fn toma(
    flujo: &Flujo,
    cuadros: &mpsc::Sender<Cuadro>,
    numero: &mut u32,
    escalon: &mut Escalon,
    medio: Medio,
) -> Result<bool, Fallo> {
    let mut bits = abrir(&flujo.caudal).bits();
    let cambios = flujo.cambios.load(Relaxed);
    let vista = *abrir(&flujo.vista);
    let Some(pantalla) = vista.pantalla else {
        return Err(Fallo::vacio());
    };
    let mut camara = Camara::nueva(&pantalla, vista.altura(escalon), bits, medio)?;
    let mut vacios = 0;
    let (ancho, alto) = camara.tamano();
    let mut repasos = 0;
    let mut repaso_escritorio = Instant::now();
    while !flujo.fin.load(Relaxed) {
        if flujo.cambios.load(Relaxed) != cambios {
            return Ok(true);
        }
        if flujo.privilegiado && repaso_escritorio.elapsed() > Duration::from_millis(100) {
            repaso_escritorio = Instant::now();
            if seguir_escritorio() {
                return Ok(true);
            }
        }
        if camara.esperar()? {
            repasos = REPASOS;
        }
        if flujo.repintar.swap(false, Relaxed) {
            repasos = repasos.max(1);
        }
        let completo = flujo.completo.load(Relaxed);
        if repasos == 0 && !completo {
            continue;
        }
        let (cabe, quiere) = {
            let caudal = abrir(&flujo.caudal);
            (caudal.cabe_otro(), caudal.bits())
        };
        if !cabe {
            // La red va llena: se espera y luego se manda lo más nuevo.
            repasos = repasos.max(1);
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        if vista.automatica() && escalon.revisar(quiere, Instant::now()) {
            return Ok(true);
        }
        if quiere != bits && camara.calidad(quiere).is_ok() {
            bits = quiere;
        }
        flujo.completo.store(false, Relaxed);
        let comprimido = camara.comprimir(completo)?;
        repasos = repasos.saturating_sub(1);
        let Some(comprimido) = comprimido else {
            vacios += 1;
            if vacios == VACIOS {
                return Err(Fallo::vacio());
            }
            // Aún no salió nada: se insiste aunque la pantalla no cambie.
            repasos = repasos.max(1);
            continue;
        };
        vacios = 0;
        *numero = numero.wrapping_add(1);
        abrir(&flujo.caudal).enviado(*numero, comprimido.datos.len(), Instant::now());
        let cuadro = Cuadro {
            numero: *numero,
            completo: comprimido.completo || completo,
            ancho: ancho as u16,
            alto: alto as u16,
            datos: comprimido.datos,
        };
        if cuadros.blocking_send(cuadro).is_err() {
            return Ok(false);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_altura_baja_con_poca_red_y_no_baila() {
        let inicio = Instant::now();
        let s = |n| inicio + Duration::from_secs(n);
        let mut escalon = Escalon {
            altura: 0,
            desde: inicio,
        };
        assert!(!escalon.revisar(1_000_000, s(1)), "demasiado pronto");
        assert!(escalon.revisar(3_000_000, s(5)));
        assert_eq!(escalon.altura, 1080);
        assert!(!escalon.revisar(5_000_000, s(10)), "falta holgura");
        assert!(escalon.revisar(1_000_000, s(11)));
        assert_eq!(escalon.altura, 720);
        assert!(!escalon.revisar(2_500_000, s(20)));
        assert!(escalon.revisar(8_000_000, s(21)));
        assert_eq!(escalon.altura, 0);
    }
}
