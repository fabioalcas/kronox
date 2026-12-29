//! Pruebas que salen a internet: se lanzan a mano.
//! 1. En `directorio/`: `node pruebas/local.ts 8787`
//! 2. `cargo test -p red --test internet -- --ignored --nocapture`
//!
//! Con `MIREMOTO_DIRECTORIO=https://…` usa ese directorio en vez del local.
//! Con `MIREMOTO_RELE=http://127.0.0.1:3340` usa ese relé (`iroh-relay --dev`).

use nucleo::{NumeroEquipo, acceso::Verificador, mensajes::Motivo};
use red::{
    AjustesRed, Credencial, Decision, Destino, Entrada, ErrorDirectorio, ErrorRed, Novedad, Origen,
    Portero, Presencia, Quien, Red, Rele, SesionAnfitrion, Suceso, Visitante, camino, leer_url,
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;

const CLAVE: &str = "vpPQFix2Xv";

struct Prueba(Verificador, Mutex<Vec<Origen>>);

impl Portero for Prueba {
    fn verificadores(&self, _: &Visitante) -> [Verificador; 3] {
        let nadie = Verificador::imposible().unwrap();
        [self.0.clone(), nadie.clone(), nadie]
    }
    fn emparejado(&self, _: &Visitante) -> bool {
        false
    }
    fn cambiar_clave(&self) {}
    fn registrar(&self, _: &Visitante, _: Suceso) {}
    async fn decidir(&self, visitante: &Visitante, _: Entrada) -> Decision {
        self.1.lock().unwrap().push(visitante.origen.clone());
        Decision::Aceptar { ancho: 1, alto: 1 }
    }
    async fn sesion(&self, sesion: SesionAnfitrion) -> Motivo {
        sesion.conexion.closed().await;
        Motivo::Normal
    }
}

/// Como la versión sin instalar: puertos libres y sin red local.
async fn equipo(numero: NumeroEquipo) -> Arc<Red> {
    let mut llave = [0; 32];
    for parte in llave.chunks_mut(4) {
        let azar = NumeroEquipo::aleatorio().unwrap().valor();
        parte.copy_from_slice(&azar.to_le_bytes());
    }
    let red = Red::iniciar(AjustesRed {
        llave,
        numero,
        nombre: "Equipo de prueba".into(),
        red_local: None,
        rele: std::env::var("MIREMOTO_RELE")
            .map_or(Rele::Publicos, |url| Rele::Propio(leer_url(&url).unwrap())),
    })
    .await
    .unwrap();
    let url = std::env::var("MIREMOTO_DIRECTORIO");
    let url = url.as_deref().unwrap_or("http://127.0.0.1:8787");
    red.poner_directorio(Some(leer_url(url).unwrap())).unwrap();
    Arc::new(red)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita internet y el directorio de prueba"]
async fn por_numero_y_por_rele() {
    let numero = NumeroEquipo::aleatorio().unwrap();
    let portero = Arc::new(Prueba(Verificador::nuevo(CLAVE).unwrap(), Mutex::default()));
    let red_a = equipo(numero).await;
    let (copia, p) = (red_a.clone(), portero.clone());
    tokio::spawn(async move { copia.atender(p).await });
    let inicio = Instant::now();
    red_a.en_internet().await;
    println!("con relé a los {:?}", inicio.elapsed());

    let red_v = equipo(NumeroEquipo::aleatorio().unwrap()).await;
    let quien = Quien {
        equipo: "prueba".into(),
        usuario: "prueba".into(),
        para: Default::default(),
    };
    let destino = Destino::Numero(numero);
    let entrar = async |llave| {
        red_v
            .conectar(&destino, llave, Credencial::Clave(CLAVE), &quien, || {})
            .await
    };
    assert_eq!(entrar(None).await.err(), Some(ErrorRed::NoEncontrado));

    let directorio = red_a.directorio().unwrap();
    directorio.registrar(numero).await.unwrap();
    directorio.latido(numero).await.unwrap();
    // Otra llave no puede quedarse el número, ni refrescarlo, ni borrarlo.
    let ladron = red_v.directorio().unwrap();
    assert_eq!(
        ladron.registrar(numero).await,
        Err(ErrorDirectorio::Ocupado)
    );
    assert_eq!(ladron.latido(numero).await, Err(ErrorDirectorio::Ocupado));
    assert_eq!(ladron.borrar(numero).await, Err(ErrorDirectorio::Ocupado));

    let inicio = Instant::now();
    let sesion = entrar(None).await.unwrap();
    println!(
        "entra a los {:?}: {:?}",
        inicio.elapsed(),
        camino(&sesion.conexion)
    );
    assert!(matches!(portero.1.lock().unwrap()[0], Origen::Rele(_)));
    tokio::time::sleep(Duration::from_secs(4)).await;
    println!("tras 4 s: {:?}", camino(&sesion.conexion));
    let llave = sesion.conexion.remote_id();
    sesion.conexion.close(0u32.into(), b"");
    drop(sesion);
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Con la llave guardada no hace falta el directorio.
    directorio.borrar(numero).await.unwrap();
    red_v.poner_directorio(None).unwrap();
    entrar(Some(llave)).await.unwrap();
}

/// La línea abierta contra el directorio publicado. Borra lo que registra.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita internet y MIREMOTO_DIRECTORIO=https://…"]
async fn la_linea_abierta_avisa_sola() {
    let (yo, otro) = (
        NumeroEquipo::aleatorio().unwrap(),
        NumeroEquipo::aleatorio().unwrap(),
    );
    let (red_a, red_b) = (equipo(yo).await, equipo(otro).await);
    let (a, b) = (red_a.directorio().unwrap(), red_b.directorio().unwrap());
    let (mut linea_a, mut linea_b) = (Presencia::default(), Presencia::default());
    let inicio = Instant::now();
    assert_eq!(linea_b.siguiente(&b, otro).await, Novedad::Lista);
    println!("entra a los {:?}", inicio.elapsed());
    assert_eq!(linea_a.siguiente(&a, yo).await, Novedad::Lista);
    assert!(linea_a.abierta() && linea_b.abierta(), "usó la reserva");
    linea_a.mirar(vec![otro]);
    assert_eq!(
        linea_a.siguiente(&a, yo).await,
        Novedad::Estados(vec![(otro, true)])
    );
    let inicio = Instant::now();
    drop(linea_b);
    let plazo = std::time::Duration::from_secs(20);
    let novedad = tokio::time::timeout(plazo, linea_a.siguiente(&a, yo)).await;
    println!("se ve el cierre a los {:?}", inicio.elapsed());
    b.borrar(otro).await.unwrap();
    a.borrar(yo).await.unwrap();
    assert_eq!(novedad, Ok(Novedad::Estados(vec![(otro, false)])));
}

/// Quien recibe el archivo: contesta los pings y cuenta lo que llega.
struct Receptor(Verificador, Arc<std::sync::atomic::AtomicU64>);

impl Portero for Receptor {
    fn verificadores(&self, _: &Visitante) -> [Verificador; 3] {
        let nadie = Verificador::imposible().unwrap();
        [self.0.clone(), nadie.clone(), nadie]
    }
    fn emparejado(&self, _: &Visitante) -> bool {
        false
    }
    fn cambiar_clave(&self) {}
    fn registrar(&self, _: &Visitante, _: Suceso) {}
    async fn decidir(&self, _: &Visitante, _: Entrada) -> Decision {
        Decision::Aceptar { ancho: 1, alto: 1 }
    }
    async fn sesion(&self, mut sesion: SesionAnfitrion) -> Motivo {
        red::admitir_pedidos(&sesion.conexion);
        let (conexion, llegado) = (sesion.conexion.clone(), self.1.clone());
        tokio::spawn(async move {
            while let Ok((_, mut llega)) = conexion.accept_bi().await {
                let mut trozo = vec![0; 256 * 1024];
                while let Ok(Some(n)) = llega.read(&mut trozo).await {
                    llegado.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
                }
            }
        });
        let mut marca = [0; 4];
        while sesion.control_llega.read_exact(&mut marca).await.is_ok() {
            let _ = sesion.control.write_all(&marca).await;
        }
        Motivo::Normal
    }
}

/// Cuánto tardan un clic y su respuesta mientras se envía un archivo.
/// Con `MIREMOTO_SOLO_RELE=1` se mide sin camino directo.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita internet y el directorio de prueba"]
async fn latencia_mientras_se_envia() {
    let numero = NumeroEquipo::aleatorio().unwrap();
    let llegado = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let receptor = Receptor(Verificador::nuevo(CLAVE).unwrap(), llegado.clone());
    let red_a = equipo(numero).await;
    let copia = red_a.clone();
    tokio::spawn(async move { copia.atender(Arc::new(receptor)).await });
    red_a.en_internet().await;
    let directorio = red_a.directorio().unwrap();
    directorio.registrar(numero).await.unwrap();
    directorio.latido(numero).await.unwrap();
    let red_v = equipo(NumeroEquipo::aleatorio().unwrap()).await;
    let quien = Quien {
        equipo: "prueba".into(),
        usuario: "prueba".into(),
        para: Default::default(),
    };
    let destino = Destino::Numero(numero);
    let mut sesion = red_v
        .conectar(&destino, None, Credencial::Clave(CLAVE), &quien, || {})
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let conexion = sesion.conexion.clone();
    let mut envio = None;
    for (que, segundos) in [("en reposo", 4), ("enviando", 20)] {
        if que == "enviando" {
            let conexion = conexion.clone();
            envio = Some(tokio::spawn(async move {
                let (mut salida, _llega) = red::pedir(&conexion).await.unwrap();
                let trozo = vec![7; 256 * 1024];
                while salida.write_all(&trozo).await.is_ok() {}
            }));
        }
        let antes = llegado.load(std::sync::atomic::Ordering::Relaxed);
        let (inicio, mut tiempos) = (Instant::now(), vec![]);
        while inicio.elapsed() < Duration::from_secs(segundos) {
            let salio = Instant::now();
            sesion.control.write_all(&[1; 4]).await.unwrap();
            sesion.control_llega.read_exact(&mut [0; 4]).await.unwrap();
            tiempos.push(salio.elapsed().as_millis());
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let bytes = llegado.load(std::sync::atomic::Ordering::Relaxed) - antes;
        tiempos.sort_unstable();
        println!(
            "{que}, {:?}: media {} ms, peor {} ms, {:.2} MB/s",
            camino(&conexion),
            tiempos[tiempos.len() / 2],
            tiempos[tiempos.len() - 1],
            bytes as f64 / 1e6 / inicio.elapsed().as_secs_f64()
        );
    }
    directorio.borrar(numero).await.unwrap();
    conexion.close(0u32.into(), b"");
    drop(envio);
}

/// Para unirse sin relé con otra casa hay que saber la dirección pública.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita internet"]
async fn sabe_su_direccion_publica() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_ansi(false)
        .init();
    let red = equipo(NumeroEquipo::aleatorio().unwrap()).await;
    let publica = |red: &Red| {
        let suyas = red.direcciones();
        suyas.into_iter().any(|d| !red::permitida(d.ip()))
    };
    for segundo in 0..30 {
        if publica(&red) {
            println!("a los {segundo} s: {:?}", red.direcciones());
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("solo sabe las de su red: {:?}", red.direcciones());
}

/// Cuánto tarda en dejar el relé. Con `MIREMOTO_CARGADO=1`, enviando a la vez.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "necesita internet y el directorio de prueba"]
async fn tarda_en_ir_directo() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_ansi(false)
        .try_init();
    let numero = NumeroEquipo::aleatorio().unwrap();
    let receptor = Receptor(Verificador::nuevo(CLAVE).unwrap(), Arc::default());
    let red_a = equipo(numero).await;
    let copia = red_a.clone();
    tokio::spawn(async move { copia.atender(Arc::new(receptor)).await });
    red_a.en_internet().await;
    let directorio = red_a.directorio().unwrap();
    directorio.registrar(numero).await.unwrap();
    directorio.latido(numero).await.unwrap();
    let red_v = equipo(NumeroEquipo::aleatorio().unwrap()).await;
    let quien = Quien {
        equipo: "prueba".into(),
        usuario: "prueba".into(),
        para: Default::default(),
    };
    let destino = Destino::Numero(numero);
    let inicio = Instant::now();
    let sesion = red_v
        .conectar(&destino, None, Credencial::Clave(CLAVE), &quien, || {})
        .await
        .unwrap();
    println!("dentro a los {:?}", inicio.elapsed());
    let conexion = sesion.conexion.clone();
    if std::env::var_os("MIREMOTO_CARGADO").is_some() {
        let conexion = conexion.clone();
        tokio::spawn(async move {
            // Sin freno, como hasta la 0.9.5.
            let (mut salida, _llega) = conexion.open_bi().await.unwrap();
            let trozo = vec![7; 256 * 1024];
            while salida.write_all(&trozo).await.is_ok() {}
        });
    }
    while !matches!(camino(&conexion), Some(Origen::Directo(_)))
        && inicio.elapsed() < Duration::from_secs(40)
    {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    println!("a los {:?}: {:?}", inicio.elapsed(), camino(&conexion));
    directorio.borrar(numero).await.unwrap();
}
