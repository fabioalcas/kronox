//! Túneles abiertos desde este PC. Ver docs/protocolo.md, punto 7.2.

use crate::{abrir, ventana::TunelAbierto};
use nucleo::mensajes::{AbrirTunel, Control, MAXIMO_CONTROL, Motivo};
use red::{Connection, SesionVisor, recibir};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::{net::TcpListener, task::AbortHandle};

/// Lo que la persona pidió en «Abrir túnel».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pedido {
    pub hacia: AbrirTunel,
    pub local: u16,
}

struct Abierto {
    id: i32,
    /// Equipo por el que sale, como se escribió para conectar.
    equipo: String,
    nombre: String,
    pedido: Pedido,
    tarea: AbortHandle,
}

#[derive(Default)]
struct Estado {
    abiertos: Vec<Abierto>,
    sesiones: HashMap<String, Connection>,
    ultimo: i32,
}

#[derive(Clone)]
pub struct Tuneles {
    estado: Arc<Mutex<Estado>>,
    /// Se llama con cada cambio, para ponerlo en la ventana.
    avisar: Arc<dyn Fn(Vec<TunelAbierto>) + Send + Sync>,
}

impl Tuneles {
    pub fn nuevos(avisar: impl Fn(Vec<TunelAbierto>) + Send + Sync + 'static) -> Self {
        Self {
            estado: Arc::default(),
            avisar: Arc::new(avisar),
        }
    }

    /// Conexión de túnel ya abierta con ese equipo.
    pub fn sesion(&self, equipo: &str) -> Option<Connection> {
        abrir(&self.estado)
            .sesiones
            .get(equipo)
            .filter(|c| c.close_reason().is_none())
            .cloned()
    }

    /// Guarda una sesión nueva. `al_cortar` se llama si termina con túneles abiertos.
    pub fn poner_sesion(
        &self,
        equipo: &str,
        sesion: SesionVisor,
        al_cortar: impl FnOnce() + Send + 'static,
    ) -> Connection {
        let conexion = sesion.conexion.clone();
        abrir(&self.estado)
            .sesiones
            .insert(equipo.to_owned(), conexion.clone());
        let (yo, equipo) = (self.clone(), equipo.to_owned());
        tokio::spawn(async move {
            // Entera: si se soltara `control`, el otro equipo la daría por terminada.
            let mut sesion = sesion;
            // Por el control solo puede llegar `Adios`.
            while let Ok(mensaje) =
                recibir::<Control>(&mut sesion.control_llega, MAXIMO_CONTROL).await
            {
                if matches!(mensaje, Control::Adios(_)) {
                    break;
                }
            }
            sesion.conexion.close(Motivo::Normal.codigo().into(), b"");
            let mut estado = abrir(&yo.estado);
            let vigente = estado
                .sesiones
                .get(&equipo)
                .is_some_and(|c| c.stable_id() == sesion.conexion.stable_id());
            if !vigente {
                return;
            }
            estado.sesiones.remove(&equipo);
            let antes = estado.abiertos.len();
            estado.abiertos.retain(|a| {
                if a.equipo == equipo {
                    a.tarea.abort();
                }
                a.equipo != equipo
            });
            let cortados = estado.abiertos.len() != antes;
            drop(estado);
            if cortados {
                yo.contar();
                al_cortar();
            }
        });
        conexion
    }

    /// `false` si la sesión se cortó mientras tanto.
    pub fn poner(
        &self,
        equipo: &str,
        nombre: &str,
        conexion: &Connection,
        oyente: TcpListener,
        pedido: Pedido,
    ) -> bool {
        let mut estado = abrir(&self.estado);
        let viva = estado
            .sesiones
            .get(equipo)
            .is_some_and(|c| c.stable_id() == conexion.stable_id() && c.close_reason().is_none());
        if !viva {
            return false;
        }
        let tarea = tokio::spawn(red::llevar(conexion.clone(), oyente, pedido.hacia.clone()));
        estado.ultimo += 1;
        let abierto = Abierto {
            id: estado.ultimo,
            equipo: equipo.to_owned(),
            nombre: nombre.to_owned(),
            pedido,
            tarea: tarea.abort_handle(),
        };
        estado.abiertos.push(abierto);
        drop(estado);
        self.contar();
        true
    }

    pub fn cerrar(&self, id: i32) {
        let mut estado = abrir(&self.estado);
        let Some(lugar) = estado.abiertos.iter().position(|a| a.id == id) else {
            return;
        };
        let cerrado = estado.abiertos.remove(lugar);
        cerrado.tarea.abort();
        // Sin túneles, la sesión sobra: el otro equipo deja de ver el aviso.
        if !estado.abiertos.iter().any(|a| a.equipo == cerrado.equipo)
            && let Some(conexion) = estado.sesiones.remove(&cerrado.equipo)
        {
            conexion.close(Motivo::Normal.codigo().into(), b"");
        }
        drop(estado);
        self.contar();
    }

    /// Cierra la sesión si al final no quedó ningún túnel en ella.
    pub fn soltar_vacia(&self, equipo: &str) {
        let mut estado = abrir(&self.estado);
        if !estado.abiertos.iter().any(|a| a.equipo == equipo)
            && let Some(conexion) = estado.sesiones.remove(equipo)
        {
            conexion.close(Motivo::Normal.codigo().into(), b"");
        }
    }

    fn contar(&self) {
        let lista = abrir(&self.estado)
            .abiertos
            .iter()
            .map(|a| TunelAbierto {
                id: a.id,
                local: format!("localhost:{}", a.pedido.local).into(),
                hacia: format!(
                    "Lleva a {}:{} por {}",
                    a.pedido.hacia.destino, a.pedido.hacia.puerto, a.nombre
                )
                .into(),
            })
            .collect();
        (self.avisar)(lista);
    }
}

/// Puerto local que se propone para un destino: el 3389 pasa a 13389.
pub fn sugerir(destino: &str) -> String {
    let puerto = destino.rsplit_once(':').and_then(|(_, p)| p.parse().ok());
    match puerto {
        Some(0) | None => String::new(),
        Some(p @ 1..=55_535u16) => (p + 10_000).to_string(),
        Some(p) => p.to_string(),
    }
}

/// Lee lo escrito en la ventana.
pub fn leer(destino: &str, local: &str) -> Result<Pedido, String> {
    let hacia = red::leer_destino(destino)?;
    match local.trim().parse() {
        Ok(local) if local != 0 => Ok(Pedido { hacia, local }),
        _ => Err("El puerto de este PC va de 1 a 65535. Ejemplo: 13389".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nucleo::{NumeroEquipo, acceso::Verificador, mensajes::Proposito};
    use std::time::Duration;

    struct Anfitrion;

    impl red::Portero for Anfitrion {
        fn verificadores(&self) -> [Verificador; 2] {
            [
                Verificador::nuevo("vpPQFix2Xv").unwrap(),
                Verificador::imposible().unwrap(),
            ]
        }
        fn cambiar_clave(&self) {}
        fn registrar(&self, _: &red::Visitante, _: red::Suceso) {}
        async fn decidir(&self, _: &red::Visitante, _: red::Entrada) -> red::Decision {
            red::Decision::Aceptar { ancho: 1, alto: 1 }
        }
        /// Como el de verdad: termina si se corta el canal de control.
        async fn sesion(&self, mut sesion: red::SesionAnfitrion) -> Motivo {
            let conexion = sesion.conexion.clone();
            tokio::select! {
                () = red::servir_tuneles(&conexion, |_| true) => {}
                _ = recibir::<Control>(&mut sesion.control_llega, MAXIMO_CONTROL) => {}
            }
            Motivo::Normal
        }
    }

    async fn equipo(semilla: u8) -> red::Red {
        let ajustes = red::AjustesRed {
            llave: [semilla; 32],
            numero: NumeroEquipo::try_from(300_000_000 + u32::from(semilla)).unwrap(),
            red_local: Some(0),
            rele: red::Rele::Ninguno,
            nombre: "Prueba".into(),
        };
        red::Red::iniciar(ajustes).await.unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn la_sesion_dura_mientras_haya_tuneles() {
        let anfitrion = equipo(1).await;
        let puerto = anfitrion.puerto();
        tokio::spawn(async move { anfitrion.atender(Arc::new(Anfitrion)).await });
        let visor = equipo(2).await;
        let quien = red::Quien {
            equipo: "PC".into(),
            usuario: "fabio".into(),
            para: Proposito::Tunel,
        };
        let clave = red::Credencial::Clave("vpPQFix2Xv");
        let sesion = visor
            .conectar_a_puerto("127.0.0.1", puerto, clave, &quien, || {})
            .await
            .unwrap();
        let cuantos = Arc::new(Mutex::new(0));
        let c = cuantos.clone();
        let tuneles = Tuneles::nuevos(move |lista| *abrir(&c) = lista.len());
        let conexion = tuneles.poner_sesion("otro", sesion, || {});
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(tuneles.sesion("otro").is_some(), "se cortó sola");

        let poner = async || {
            let oyente = red::escuchar(0).await.unwrap();
            let pedido = leer("127.0.0.1:9", "1").unwrap();
            tuneles.poner("otro", "Otro", &conexion, oyente, pedido)
        };
        assert!(poner().await);
        assert_eq!(*abrir(&cuantos), 1);
        tuneles.cerrar(1);
        assert_eq!(*abrir(&cuantos), 0);
        assert!(conexion.close_reason().is_some());
        // Con la sesión cortada no queda un túnel muerto en la lista.
        assert!(!poner().await);
        assert_eq!(*abrir(&cuantos), 0);
    }

    #[test]
    fn propone_y_lee_puertos() {
        assert_eq!(sugerir("10.20.10.140:3389"), "13389");
        assert_eq!(sugerir("servidor:60000"), "60000");
        assert_eq!(sugerir("servidor"), "");
        assert_eq!(leer("a:80", " 8080 ").unwrap().local, 8080);
        assert!(leer("a:80", "0").is_err());
        assert!(leer("a", "8080").is_err());
    }
}
