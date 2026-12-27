//! El lado que envía.

use crate::{
    Marcador, anotar_corte,
    carpetas::{Recorrido, abrir_para_leer, falla_de, recorrer},
    invalido, leer, mandar,
    receptor::huella,
};
use nucleo::archivos::{Envio, Falla, Ficha, Recibo, TROZO};
use std::{
    io::{self, SeekFrom},
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};
use tokio::{
    fs::File,
    io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc,
};

/// Fichas que se mandan sin esperar respuesta: así muchos archivos pequeños no
/// pagan un viaje de ida y vuelta cada uno.
const VENTANA: usize = 64;
const NINGUNO: u32 = u32::MAX;

/// Envía lo elegido. Lo que falla se anota en el marcador y se sigue.
/// `permitido` se consulta a cada trozo.
pub async fn emitir(
    salida: &mut (impl AsyncWrite + Unpin),
    llega: &mut (impl AsyncRead + Unpin),
    origenes: Vec<PathBuf>,
    marcador: &Marcador,
    permitido: impl Fn() -> bool,
) -> io::Result<()> {
    let todo = tokio::task::spawn_blocking(move || recorrer(&origenes, u32::MAX as usize)).await?;
    marcador.total(todo.archivos(), todo.bytes());
    let total = Envio::Total {
        archivos: todo.archivos(),
        bytes: todo.bytes(),
    };
    mandar(salida, &total).await?;
    for (ruta, falla) in &todo.omitidos {
        marcador.falla(ruta, *falla);
        let omitido = Envio::Omitido {
            ruta: ruta.clone(),
            falla: *falla,
        };
        mandar(salida, &omitido).await?;
    }
    // El archivo que el receptor ya no puede guardar: no vale la pena seguir.
    let rendido = AtomicU32::new(NINGUNO);
    let (avisar, avisos) = mpsc::unbounded_channel();
    let escuchar = escuchar(llega, &todo, marcador, &rendido, avisar);
    let enviar = enviar(salida, &todo, marcador, &rendido, avisos, permitido);
    let fin = tokio::try_join!(escuchar, enviar).map(|_| ());
    anotar_corte(fin, marcador)
}

fn ficha(todo: &Recorrido, n: u32) -> io::Result<&(PathBuf, Ficha)> {
    todo.fichas.get(n as usize).ok_or_else(invalido)
}

/// Lee las respuestas. Pasa a quien envía solo la primera de cada ficha.
async fn escuchar(
    llega: &mut (impl AsyncRead + Unpin),
    todo: &Recorrido,
    marcador: &Marcador,
    rendido: &AtomicU32,
    avisar: mpsc::UnboundedSender<Recibo>,
) -> io::Result<()> {
    // Por ficha: 0 sin respuesta, 1 pidió el contenido, 2 terminada.
    let mut pasos = vec![0u8; todo.fichas.len()];
    loop {
        let recibo = leer::<Recibo>(llega).await?;
        let (n, de, a) = match recibo {
            Recibo::Fin => return Ok(()),
            Recibo::Igual { n } => (n, 0, 2),
            Recibo::Falta { n, .. } => (n, 0, 1),
            Recibo::Listo { n } => (n, 1, 2),
            Recibo::Fallo { n, .. } => (n, u8::MAX, 2),
        };
        let (_, suya) = ficha(todo, n)?;
        let paso = &mut pasos[n as usize];
        if *paso == 2 || (de != u8::MAX && *paso != de) {
            return Err(invalido());
        }
        let primera = std::mem::replace(paso, a) == 0;
        match recibo {
            Recibo::Igual { .. } if !suya.carpeta => {
                marcador.hechos.fetch_add(1, Relaxed);
                marcador.iguales.fetch_add(1, Relaxed);
                marcador.llevados.fetch_add(suya.tamano, Relaxed);
            }
            Recibo::Listo { .. } => {
                marcador.hechos.fetch_add(1, Relaxed);
            }
            Recibo::Fallo { falla, .. } => {
                marcador.falla(&suya.ruta, falla);
                if !primera {
                    rendido.store(n, Relaxed);
                }
            }
            _ => {}
        }
        if primera {
            let _ = avisar.send(recibo);
        }
    }
}

async fn enviar(
    salida: &mut (impl AsyncWrite + Unpin),
    todo: &Recorrido,
    marcador: &Marcador,
    rendido: &AtomicU32,
    mut avisos: mpsc::UnboundedReceiver<Recibo>,
    permitido: impl Fn() -> bool,
) -> io::Result<()> {
    let (mut siguiente, mut esperan) = (0, 0);
    let mut trozo = vec![0; TROZO];
    loop {
        let aviso = if siguiente < todo.fichas.len() && esperan < VENTANA {
            let Ok(aviso) = avisos.try_recv() else {
                let (_, ficha) = &todo.fichas[siguiente];
                mandar(salida, &Envio::Ficha(ficha.clone())).await?;
                (siguiente, esperan) = (siguiente + 1, esperan + 1);
                continue;
            };
            aviso
        } else if esperan == 0 {
            break;
        } else {
            salida.flush().await?;
            avisos.recv().await.ok_or(io::ErrorKind::UnexpectedEof)?
        };
        esperan -= 1;
        if let Recibo::Falta { n, desde, huella } = aviso {
            let pedido = (n, desde, huella);
            contenido(
                salida, todo, pedido, marcador, rendido, &mut trozo, &permitido,
            )
            .await?;
        }
    }
    mandar(salida, &Envio::Fin).await?;
    salida.flush().await
}

async fn contenido(
    salida: &mut (impl AsyncWrite + Unpin),
    todo: &Recorrido,
    (n, pedido, esperada): (u32, u64, [u8; 32]),
    marcador: &Marcador,
    rendido: &AtomicU32,
    trozo: &mut [u8],
    permitido: &impl Fn() -> bool,
) -> io::Result<()> {
    let (lugar, ficha) = ficha(todo, n)?;
    marcador.empieza(&ficha.ruta);
    let (lugar, suya) = (lugar.clone(), ficha.clone());
    let abierto = tokio::task::spawn_blocking(move || {
        let archivo = abrir_para_leer(&lugar, &suya)?;
        // Solo se sigue si lo que ya tiene el otro es de verdad el principio.
        let sirve = pedido > 0
            && pedido <= suya.tamano
            && huella(&lugar, pedido).is_ok_and(|h| h == esperada);
        Ok((archivo, if sirve { pedido } else { 0 }))
    })
    .await?;
    let (archivo, desde) = match abierto {
        Ok(abierto) => abierto,
        Err(falla) => {
            mandar(salida, &Envio::Empieza { n, desde: 0 }).await?;
            let falla = Some(falla);
            return mandar(salida, &Envio::Acaba { n, falla }).await;
        }
    };
    mandar(salida, &Envio::Empieza { n, desde }).await?;
    marcador.llevados.fetch_add(desde, Relaxed);
    let mut archivo = File::from_std(archivo);
    let mut falta = ficha.tamano - desde;
    let mut falla = None;
    let mut contados = desde;
    if let Err(error) = archivo.seek(SeekFrom::Start(desde)).await {
        falla = Some(falla_de(&error));
    }
    while falta > 0 && falla.is_none() {
        if !permitido() {
            falla = Some(Falla::Desactivado);
            break;
        }
        if rendido.load(Relaxed) == n {
            falla = Some(Falla::Otro);
            break;
        }
        let cabe = trozo.len().min(usize::try_from(falta).unwrap_or(TROZO));
        match archivo.read(&mut trozo[..cabe]).await {
            Ok(0) => falla = Some(Falla::Cambio),
            Ok(leidos) => {
                let largo = leidos as u32;
                mandar(salida, &Envio::Datos { largo }).await?;
                salida.write_all(&trozo[..leidos]).await?;
                falta -= leidos as u64;
                contados += leidos as u64;
                marcador.llevados.fetch_add(leidos as u64, Relaxed);
                marcador.viajados.fetch_add(leidos as u64, Relaxed);
            }
            Err(error) => falla = Some(falla_de(&error)),
        }
    }
    if falla.is_some() {
        marcador.llevados.fetch_sub(contados, Relaxed);
    }
    mandar(salida, &Envio::Acaba { n, falla }).await
}
