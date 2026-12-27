//! Un túnel de verdad entre dos equipos simulados, hacia un servicio de eco.

use nucleo::{
    NumeroEquipo,
    acceso::Verificador,
    mensajes::{AbrirTunel, FalloTunel, Motivo, Proposito},
};
use red::{
    AjustesRed, Credencial, Decision, Entrada, ErrorRed, Portero, Quien, Red, Rele,
    SesionAnfitrion, SesionVisor, Suceso, Visitante, escuchar, llevar, probar, servir_tuneles,
};
use std::sync::{Arc, Mutex};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const CLAVE: &str = "vpPQFix2Xv";

struct Prueba {
    clave: Verificador,
    prohibido: u16,
    destinos: Arc<Mutex<Vec<String>>>,
}

impl Portero for Prueba {
    fn verificadores(&self) -> [Verificador; 2] {
        [self.clave.clone(), Verificador::imposible().unwrap()]
    }
    fn cambiar_clave(&self) {}
    fn registrar(&self, _: &Visitante, _: Suceso) {}
    async fn decidir(&self, _: &Visitante, _: Entrada) -> Decision {
        Decision::Aceptar { ancho: 1, alto: 1 }
    }
    async fn sesion(&self, sesion: SesionAnfitrion) -> Motivo {
        if sesion.visitante.para == Proposito::Tunel {
            let (destinos, prohibido) = (self.destinos.clone(), self.prohibido);
            servir_tuneles(&sesion.conexion, move |t| {
                destinos.lock().unwrap().push(t.destino.clone());
                t.puerto != prohibido
            })
            .await;
        } else {
            sesion.conexion.closed().await;
        }
        Motivo::Normal
    }
}

async fn equipo(semilla: u8) -> Arc<Red> {
    let ajustes = AjustesRed {
        llave: [semilla; 32],
        numero: NumeroEquipo::try_from(200_000_000 + u32::from(semilla)).unwrap(),
        red_local: Some(0),
        rele: Rele::Ninguno,
        nombre: "Prueba".into(),
    };
    Arc::new(Red::iniciar(ajustes).await.unwrap())
}

async fn entrar(red: &Red, puerto: u16, para: Proposito) -> Result<SesionVisor, ErrorRed> {
    let quien = Quien {
        equipo: "PC".into(),
        usuario: "fabio".into(),
        para,
    };
    red.conectar_a_puerto("127.0.0.1", puerto, Credencial::Clave(CLAVE), &quien, || {})
        .await
}

/// Devuelve lo que recibe. Responde el puerto en que escucha.
async fn eco() -> u16 {
    let oyente = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let puerto = oyente.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut cliente, _)) = oyente.accept().await {
            tokio::spawn(async move {
                let (mut lee, mut escribe) = cliente.split();
                let _ = tokio::io::copy(&mut lee, &mut escribe).await;
            });
        }
    });
    puerto
}

fn hacia(puerto: u16) -> AbrirTunel {
    AbrirTunel {
        destino: "127.0.0.1".into(),
        puerto,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lleva_bytes_en_los_dos_sentidos() {
    // Un puerto en el que seguro que no hay nadie.
    let vacio = escuchar(0).await.unwrap().local_addr().unwrap().port();
    let (servicio, prohibido) = (eco().await, eco().await);
    let destinos = Arc::default();
    let portero = Arc::new(Prueba {
        clave: Verificador::nuevo(CLAVE).unwrap(),
        prohibido,
        destinos: Arc::clone(&destinos),
    });
    let (red_a, red_v) = (equipo(71).await, equipo(72).await);
    let copia = red_a.clone();
    tokio::spawn(async move { copia.atender(portero).await });

    // Ver y túnel caben a la vez; dos túneles, no.
    let ver = entrar(&red_v, red_a.puerto(), Proposito::Ver)
        .await
        .unwrap();
    let sesion = entrar(&red_v, red_a.puerto(), Proposito::Tunel)
        .await
        .unwrap();
    assert_eq!(
        entrar(&red_v, red_a.puerto(), Proposito::Tunel).await.err(),
        Some(ErrorRed::Rechazo(Motivo::Ocupado))
    );

    let conexion = &sesion.conexion;
    probar(conexion, &hacia(servicio)).await.unwrap();
    assert_eq!(
        probar(conexion, &hacia(vacio)).await,
        Err(FalloTunel::NoResponde)
    );
    assert_eq!(
        probar(conexion, &hacia(prohibido)).await,
        Err(FalloTunel::SinRegistro)
    );
    let malo = AbrirTunel {
        destino: "a b\n".into(),
        puerto: 80,
    };
    assert_eq!(probar(conexion, &malo).await, Err(FalloTunel::Invalido));

    let oyente = escuchar(0).await.unwrap();
    let puerta = oyente.local_addr().unwrap();
    assert!(puerta.ip().is_loopback());
    let tarea = tokio::spawn(llevar(conexion.clone(), oyente, hacia(servicio)));
    let mut programas = tokio::task::JoinSet::new();
    for n in 0..20u8 {
        programas.spawn(async move {
            let datos = vec![n; 300_000];
            let mut cliente = TcpStream::connect(puerta).await.unwrap();
            let (mut lee, mut escribe) = cliente.split();
            let mandar = async {
                escribe.write_all(&datos).await.unwrap();
                escribe.shutdown().await.unwrap();
            };
            let mut vuelta = vec![];
            let (_, leido) = tokio::join!(mandar, lee.read_to_end(&mut vuelta));
            leido.unwrap();
            assert!(vuelta == datos);
        });
    }
    programas.join_all().await;
    assert!(destinos.lock().unwrap().iter().all(|d| d == "127.0.0.1"));

    // Al cerrar la sesión se cortan las conexiones que quedaban.
    let mut cliente = TcpStream::connect(puerta).await.unwrap();
    cliente.write_all(b"hola").await.unwrap();
    let mut hola = [0; 4];
    cliente.read_exact(&mut hola).await.unwrap();
    conexion.close(0u32.into(), b"");
    assert!(matches!(cliente.read(&mut hola).await, Ok(0) | Err(_)));
    tarea.abort();
    // En una sesión de ver nadie atiende túneles.
    let destino = hacia(servicio);
    let intento = probar(&ver.conexion, &destino);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(2), intento)
            .await
            .is_err()
    );
}
