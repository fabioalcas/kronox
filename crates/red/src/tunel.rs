//! Túnel TCP: un puerto de este PC que lleva a un servicio de la red del otro.
//! Ver docs/protocolo.md, punto 7.2.

use crate::canal::{enviar, recibir};
use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use nucleo::mensajes::{AbrirTunel, FalloTunel, MAXIMO_NEGOCIACION, RespuestaTunel};
use std::{net::Ipv4Addr, sync::Arc, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    task::JoinSet,
    time::timeout,
};

const PLAZO: Duration = Duration::from_secs(10);
/// Conexiones a la vez en una sesión, más el canal de control.
const CANALES: u32 = 129;

/// Lee `equipo:puerto`, como `10.20.10.140:3389` o `servidor:80`.
pub fn leer_destino(texto: &str) -> Result<AbrirTunel, &'static str> {
    const AYUDA: &str = "Escribe el destino así: 10.20.10.140:3389";
    let (destino, puerto) = texto.trim().rsplit_once(':').ok_or(AYUDA)?;
    let puerto = puerto.trim().parse().map_err(|_| AYUDA)?;
    let tunel = AbrirTunel {
        destino: destino.trim().trim_matches(['[', ']']).to_owned(),
        puerto,
    };
    if valido(&tunel) {
        Ok(tunel)
    } else {
        Err(AYUDA)
    }
}

fn valido(tunel: &AbrirTunel) -> bool {
    let destino = &tunel.destino;
    let nombre = !destino.is_empty()
        && destino.len() <= 253
        && destino
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._".contains(c));
    tunel.puerto != 0 && (nombre || destino.parse::<std::net::IpAddr>().is_ok())
}

/// Lado del anfitrión. `permiso` anota el destino; si dice que no, no se abre.
pub async fn servir_tuneles(
    conexion: &Connection,
    permiso: impl Fn(&AbrirTunel) -> bool + Send + Sync + 'static,
) {
    conexion.set_max_concurrent_bi_streams(VarInt::from_u32(CANALES));
    let permiso = Arc::new(permiso);
    // Al salir de aquí se cortan todas.
    let mut abiertos = JoinSet::new();
    while let Ok((manda, llega)) = conexion.accept_bi().await {
        while abiertos.try_join_next().is_some() {}
        abiertos.spawn(atender(manda, llega, permiso.clone()));
    }
}

async fn atender(
    mut manda: SendStream,
    mut llega: RecvStream,
    permiso: Arc<impl Fn(&AbrirTunel) -> bool>,
) {
    let Ok(Ok(tunel)) = timeout(PLAZO, recibir::<AbrirTunel>(&mut llega, MAXIMO_NEGOCIACION)).await
    else {
        return;
    };
    let salida = if !valido(&tunel) {
        Err(FalloTunel::Invalido)
    } else if !permiso(&tunel) {
        Err(FalloTunel::SinRegistro)
    } else {
        match timeout(
            PLAZO,
            TcpStream::connect((tunel.destino.as_str(), tunel.puerto)),
        )
        .await
        {
            Ok(Ok(salida)) => Ok(salida),
            _ => Err(FalloTunel::NoResponde),
        }
    };
    let respuesta = match &salida {
        Ok(_) => RespuestaTunel::Listo,
        Err(fallo) => RespuestaTunel::Fallo(*fallo),
    };
    let enviada = enviar(&mut manda, &respuesta, MAXIMO_NEGOCIACION).await;
    match salida {
        Ok(salida) if enviada.is_ok() => pasar(salida, manda, llega).await,
        _ => {
            let _ = manda.finish();
        }
    }
}

/// Lleva los bytes en los dos sentidos hasta que terminen.
async fn pasar(mut local: TcpStream, manda: SendStream, llega: RecvStream) {
    let _ = local.set_nodelay(true);
    let mut remoto = tokio::io::join(llega, manda);
    let _ = tokio::io::copy_bidirectional(&mut local, &mut remoto).await;
}

/// Abre un puerto que solo se ve dentro de este PC.
pub async fn escuchar(puerto: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, puerto)).await
}

async fn abrir(
    conexion: &Connection,
    tunel: &AbrirTunel,
) -> Result<(SendStream, RecvStream), FalloTunel> {
    let abrir = async {
        let (mut manda, mut llega) = conexion.open_bi().await.ok()?;
        enviar(&mut manda, tunel, MAXIMO_NEGOCIACION).await.ok()?;
        let respuesta = recibir(&mut llega, MAXIMO_NEGOCIACION).await.ok()?;
        Some((respuesta, manda, llega))
    };
    // El doble: el otro lado ya espera diez segundos al destino.
    match timeout(PLAZO * 2, abrir).await {
        Ok(Some((RespuestaTunel::Listo, manda, llega))) => Ok((manda, llega)),
        Ok(Some((RespuestaTunel::Fallo(fallo), ..))) => Err(fallo),
        _ => Err(FalloTunel::NoResponde),
    }
}

/// ¿Contesta alguien en ese destino?
pub async fn probar(conexion: &Connection, tunel: &AbrirTunel) -> Result<(), FalloTunel> {
    abrir(conexion, tunel).await.map(drop)
}

/// Lado del visor: cada programa que se conecte a `oyente` sale por el otro equipo.
pub async fn llevar(conexion: Connection, oyente: TcpListener, tunel: AbrirTunel) {
    let mut abiertos = JoinSet::new();
    loop {
        let Ok((local, _)) = oyente.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        while abiertos.try_join_next().is_some() {}
        let (conexion, tunel) = (conexion.clone(), tunel.clone());
        abiertos.spawn(async move {
            // Si falla, se cierra `local` y el programa lo nota.
            if let Ok((manda, llega)) = abrir(&conexion, &tunel).await {
                pasar(local, manda, llega).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_destinos() {
        let bien = leer_destino(" 10.20.10.140:3389 ").unwrap();
        assert_eq!((bien.destino.as_str(), bien.puerto), ("10.20.10.140", 3389));
        assert_eq!(leer_destino("[fe80::1]:80").unwrap().destino, "fe80::1");
        for mal in [
            "",
            "servidor",
            "servidor:0",
            "ser vidor:80",
            ":80",
            "a:99999",
        ] {
            assert!(leer_destino(mal).is_err(), "{mal}");
        }
    }
}
