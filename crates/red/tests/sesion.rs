//! Dos equipos simulados en este PC hablan entre sí por la red de verdad.

use nucleo::{
    NumeroEquipo,
    acceso::Verificador,
    mensajes::{Control, Cuadro, CualClave, MAXIMO_CONTROL, MAXIMO_VIDEO, Motivo},
};
use red::{
    AjustesRed, Credencial, Decision, Destino, Entrada, ErrorRed, Portero, Quien, Red, Rele,
    SesionAnfitrion, Suceso, Visitante, enviar, recibir,
};
use std::sync::{Arc, Mutex};

const TEMPORAL: &str = "vpPQFix2Xv";
const PERMANENTE: &str = "una clave larga de verdad";
const LLAVE: &str = "llave de emparejado";

struct Prueba {
    claves: [Verificador; 2],
    /// Único visitante emparejado.
    emparejado: Mutex<Option<red::Llave>>,
    decision: Decision,
    decididas: Mutex<Vec<(String, Entrada)>>,
    sucesos: Mutex<Vec<Suceso>>,
    cambios: Mutex<u32>,
}

impl Portero for Prueba {
    fn verificadores(&self, visitante: &Visitante) -> [Verificador; 3] {
        let [temporal, permanente] = self.claves.clone();
        let suyo = *self.emparejado.lock().unwrap() == Some(visitante.llave);
        let emparejada = if suyo {
            Verificador::nuevo(LLAVE)
        } else {
            Verificador::imposible()
        };
        [temporal, permanente, emparejada.unwrap()]
    }
    fn emparejado(&self, visitante: &Visitante) -> bool {
        *self.emparejado.lock().unwrap() == Some(visitante.llave)
    }
    fn cambiar_clave(&self) {
        *self.cambios.lock().unwrap() += 1;
    }
    fn registrar(&self, _: &Visitante, suceso: Suceso) {
        self.sucesos.lock().unwrap().push(suceso);
    }
    async fn decidir(&self, visitante: &Visitante, entrada: Entrada) -> Decision {
        assert!(matches!(visitante.origen, red::Origen::Directo(ip) if red::permitida(ip)));
        self.decididas
            .lock()
            .unwrap()
            .push((visitante.equipo.clone(), entrada));
        self.decision
    }
    async fn sesion(&self, mut sesion: SesionAnfitrion) -> Motivo {
        let cuadro = Cuadro {
            numero: 7,
            completo: true,
            ancho: 1920,
            alto: 1080,
            datos: vec![5; 300_000],
        };
        let mut video = sesion.conexion.open_uni().await.unwrap();
        enviar(&mut video, &cuadro, MAXIMO_VIDEO).await.unwrap();
        // Devuelve lo que llegue, como un eco.
        while let Ok(control) = recibir::<Control>(&mut sesion.control_llega, MAXIMO_CONTROL).await
        {
            if let Control::Adios(motivo) = control {
                return motivo;
            }
            enviar(&mut sesion.control, &control, MAXIMO_CONTROL)
                .await
                .unwrap();
        }
        Motivo::Normal
    }
}

fn portero(decision: Decision) -> Arc<Prueba> {
    Arc::new(Prueba {
        claves: [TEMPORAL, PERMANENTE].map(|c| Verificador::nuevo(c).unwrap()),
        emparejado: Mutex::default(),
        decision,
        decididas: Mutex::default(),
        sucesos: Mutex::default(),
        cambios: Mutex::default(),
    })
}

async fn equipo(semilla: u8) -> Arc<Red> {
    Arc::new(
        Red::iniciar(AjustesRed {
            llave: [semilla; 32],
            numero: NumeroEquipo::try_from(200_000_000 + u32::from(semilla)).unwrap(),
            red_local: Some(0),
            rele: Rele::Ninguno,
            nombre: "Equipo de prueba".into(),
        })
        .await
        .unwrap(),
    )
}

async fn anfitrion(semilla: u8, portero: Arc<Prueba>) -> Arc<Red> {
    let red = equipo(semilla).await;
    let copia = red.clone();
    tokio::spawn(async move { copia.atender(portero).await });
    red
}

fn quien() -> Quien {
    Quien {
        equipo: "PC\nde prueba".into(),
        usuario: "fabio".into(),
        para: Default::default(),
    }
}

const ACEPTAR: Decision = Decision::Aceptar {
    ancho: 1920,
    alto: 1080,
};

#[tokio::test(flavor = "multi_thread")]
async fn sesion_completa_con_las_dos_claves() {
    let portero = portero(ACEPTAR);
    let red_a = anfitrion(1, portero.clone()).await;
    let red_v = equipo(2).await;
    for clave in [TEMPORAL, PERMANENTE] {
        let mut sesion = red_v
            .conectar_a_puerto(
                "127.0.0.1",
                red_a.puerto(),
                Credencial::Clave(clave),
                &quien(),
                || {},
            )
            .await
            .unwrap();
        assert_eq!((sesion.ancho, sesion.alto), (1920, 1080));
        let mut video = sesion.conexion.accept_uni().await.unwrap();
        let cuadro: Cuadro = recibir(&mut video, MAXIMO_VIDEO).await.unwrap();
        assert_eq!(cuadro.datos.len(), 300_000);
        let tecla = Control::Tecla {
            codigo: 30,
            extendida: false,
            pulsada: true,
        };
        enviar(&mut sesion.control, &tecla, MAXIMO_CONTROL)
            .await
            .unwrap();
        let eco: Control = recibir(&mut sesion.control_llega, MAXIMO_CONTROL)
            .await
            .unwrap();
        assert_eq!(eco, tecla);
        enviar(
            &mut sesion.control,
            &Control::Adios(Motivo::Normal),
            MAXIMO_CONTROL,
        )
        .await
        .unwrap();
        sesion.conexion.closed().await;
        // Espera a que el anfitrión libere el turno.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        *portero.decididas.lock().unwrap(),
        [
            (
                "PCde prueba".to_owned(),
                Entrada::Clave(CualClave::Temporal)
            ),
            (
                "PCde prueba".to_owned(),
                Entrada::Clave(CualClave::Permanente)
            )
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn clave_mala_nunca_pregunta_y_frena() {
    let portero = portero(ACEPTAR);
    let red_a = anfitrion(3, portero.clone()).await;
    let red_v = equipo(4).await;
    let probar = async |clave| {
        red_v
            .conectar_a_puerto(
                "127.0.0.1",
                red_a.puerto(),
                Credencial::Clave(clave),
                &quien(),
                || panic!("no debe llegar a la aprobación"),
            )
            .await
            .err()
    };
    for _ in 0..5 {
        assert_eq!(
            probar("mala").await,
            Some(ErrorRed::Rechazo(Motivo::ClaveIncorrecta))
        );
    }
    // Ni con la clave buena se entra durante la espera.
    assert!(matches!(
        probar(TEMPORAL).await,
        Some(ErrorRed::Rechazo(Motivo::HayQueEsperar { segundos: 1..=6 }))
    ));
    assert!(portero.decididas.lock().unwrap().is_empty());
    assert_eq!(portero.sucesos.lock().unwrap().len(), 5);
    assert_eq!(*portero.cambios.lock().unwrap(), 0);

    // Los fallos de un desconocido no dejan fuera a un emparejado.
    *portero.emparejado.lock().unwrap() = Some(red_v.llave());
    let sesion = red_v
        .conectar_a_puerto(
            "127.0.0.1",
            red_a.puerto(),
            Credencial::Clave(LLAVE),
            &quien(),
            || {},
        )
        .await
        .unwrap();
    assert_eq!(sesion.cual, Some(CualClave::Emparejada));
}

#[tokio::test(flavor = "multi_thread")]
async fn la_persona_puede_rechazar() {
    let portero = portero(Decision::Rechazar(Motivo::Rechazada));
    let red_a = anfitrion(5, portero.clone()).await;
    let red_v = equipo(6).await;
    let error = red_v
        .conectar_a_puerto(
            "127.0.0.1",
            red_a.puerto(),
            Credencial::Clave(TEMPORAL),
            &quien(),
            || {},
        )
        .await
        .err();
    assert_eq!(error, Some(ErrorRed::Rechazo(Motivo::Rechazada)));
    assert_eq!(
        *portero.sucesos.lock().unwrap(),
        [Suceso::Rechazada(Motivo::Rechazada)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn se_encuentran_por_numero() {
    let _red_a = anfitrion(7, portero(ACEPTAR)).await;
    let red_v = equipo(8).await;
    let destino = Destino::leer("200 000 007").unwrap();
    red_v
        .conectar(&destino, None, Credencial::Clave(TEMPORAL), &quien(), || {})
        .await
        .map(|_| ())
        .unwrap();
    let nadie = Destino::leer("200 000 099").unwrap();
    assert_eq!(
        red_v
            .conectar(&nadie, None, Credencial::Clave(TEMPORAL), &quien(), || {})
            .await
            .err(),
        Some(ErrorRed::NoEncontrado)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sin_clave_solo_entra_si_la_persona_acepta() {
    let si = portero(ACEPTAR);
    let red_a = anfitrion(9, si.clone()).await;
    let red_v = equipo(10).await;
    let sesion = red_v
        .conectar_a_puerto(
            "127.0.0.1",
            red_a.puerto(),
            Credencial::Permiso,
            &quien(),
            || {},
        )
        .await
        .unwrap();
    assert_eq!(sesion.cual, None);
    assert_eq!(
        *si.decididas.lock().unwrap(),
        [("PCde prueba".to_owned(), Entrada::Permiso)]
    );

    // Quien insiste tras cinco rechazos tiene que esperar.
    let no = portero(Decision::Rechazar(Motivo::Rechazada));
    let red_b = anfitrion(11, no.clone()).await;
    let mut respuestas = vec![];
    for _ in 0..6 {
        respuestas.push(
            red_v
                .conectar_a_puerto(
                    "127.0.0.1",
                    red_b.puerto(),
                    Credencial::Permiso,
                    &quien(),
                    || {},
                )
                .await
                .err(),
        );
    }
    let rechazo = Some(ErrorRed::Rechazo(Motivo::Rechazada));
    assert_eq!(respuestas[..5], vec![rechazo; 5]);
    assert!(matches!(
        respuestas[5],
        Some(ErrorRed::Rechazo(Motivo::HayQueEsperar { .. }))
    ));
    assert_eq!(no.decididas.lock().unwrap().len(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn la_llave_de_emparejado_solo_sirve_a_su_duenno() {
    let portero = portero(ACEPTAR);
    let red_a = anfitrion(12, portero.clone()).await;
    let (suyo, otro) = (equipo(13).await, equipo(14).await);
    *portero.emparejado.lock().unwrap() = Some(suyo.llave());
    let entrar = async |red: &Red| {
        red.conectar_a_puerto(
            "127.0.0.1",
            red_a.puerto(),
            Credencial::Clave(LLAVE),
            &quien(),
            || {},
        )
        .await
        .map(|s| s.cual)
    };
    let mal = Err(ErrorRed::Rechazo(Motivo::ClaveIncorrecta));
    assert_eq!(entrar(&suyo).await, Ok(Some(CualClave::Emparejada)));
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(entrar(&otro).await, mal, "copiada a otro equipo no sirve");
    // Al quitarlo de la lista deja de entrar.
    *portero.emparejado.lock().unwrap() = None;
    assert_eq!(entrar(&suyo).await, mal);
}
