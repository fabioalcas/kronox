//! El lado que recibe.

use crate::{
    Marcador, anotar_corte,
    carpetas::{falla_de, fecha, hora},
    invalido, leer, mandar,
};
use nucleo::archivos::{Envio, Falla, Ficha, Recibo, TROZO, ruta_valida};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Margen al comparar fechas: algunos discos solo guardan segundos pares.
const MARGEN: u64 = 2000;
/// Fichas a la espera de su contenido. El emisor manda menos.
const ESPERAN: usize = 1024;

/// Huella de los primeros `cuantos` bytes de un archivo.
pub(crate) fn huella(lugar: &Path, cuantos: u64) -> io::Result<[u8; 32]> {
    let mut archivo = fs::File::open(lugar)?.take(cuantos);
    let mut cuenta = Sha256::new();
    let mut trozo = vec![0; TROZO];
    let mut leidos = 0;
    loop {
        match archivo.read(&mut trozo)? {
            0 => break,
            n => {
                cuenta.update(&trozo[..n]);
                leidos += n as u64;
            }
        }
    }
    if leidos != cuantos {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(cuenta.finalize().into())
}

/// Dónde va un archivo y qué se tiene ya de él.
struct Hueco {
    ficha: Ficha,
    destino: PathBuf,
    parcial: PathBuf,
    desde: u64,
    huella: [u8; 32],
}

enum Decision {
    Igual,
    Falta(Hueco),
}

/// Mismo archivo a medias, mismo nombre: así una copia cortada se encuentra.
pub(crate) fn nombre_parcial(ficha: &Ficha) -> String {
    let mut cuenta = Sha256::new();
    cuenta.update(ficha.ruta.join("\\"));
    cuenta.update(ficha.tamano.to_le_bytes());
    cuenta.update(ficha.modificado.to_le_bytes());
    let corta: String = cuenta.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("~{corta}.miremoto")
}

/// «informe.txt» → «informe (2).txt».
fn otro_nombre(nombre: &str, vez: u32) -> String {
    match nombre.rsplit_once('.') {
        Some((base, tipo)) if !base.is_empty() => format!("{base} ({vez}).{tipo}"),
        _ => format!("{nombre} ({vez})"),
    }
}

fn decidir(carpeta: &Path, ficha: Ficha, conservar: bool) -> Result<Decision, Falla> {
    let fallo = |e: io::Error| falla_de(&e);
    let (nombre, antes) = ficha.ruta.split_last().ok_or(Falla::NombreInvalido)?;
    let dentro = antes.iter().fold(carpeta.to_owned(), |c, p| c.join(p));
    let mut destino = dentro.join(nombre);
    if ficha.carpeta {
        fs::create_dir_all(&destino).map_err(fallo)?;
        return Ok(Decision::Igual);
    }
    fs::create_dir_all(&dentro).map_err(fallo)?;
    let mut vez = 1;
    loop {
        let datos = match fs::metadata(&destino) {
            Ok(datos) => datos,
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(fallo(e)),
        };
        let igual = datos.is_file()
            && datos.len() == ficha.tamano
            && fecha(&datos).abs_diff(ficha.modificado) <= MARGEN;
        if igual {
            return Ok(Decision::Igual);
        }
        if !conservar && datos.is_file() {
            break;
        }
        vez += 1;
        if vez > 1000 || (!conservar && datos.is_dir()) {
            return Err(Falla::Otro);
        }
        destino = dentro.join(otro_nombre(nombre, vez));
    }
    let parcial = dentro.join(nombre_parcial(&ficha));
    let (mut desde, mut suya) = (0, [0; 32]);
    if let Ok(datos) = fs::metadata(&parcial)
        && (1..=ficha.tamano).contains(&datos.len())
        && let Ok(hallada) = huella(&parcial, datos.len())
    {
        (desde, suya) = (datos.len(), hallada);
    }
    Ok(Decision::Falta(Hueco {
        ficha,
        destino,
        parcial,
        desde,
        huella: suya,
    }))
}

fn abrir_parcial(lugar: &Path, desde: u64) -> io::Result<fs::File> {
    let mut opciones = OpenOptions::new();
    opciones.write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Dos copias a la vez no escriben en el mismo. Borrarlo sí se puede.
        opciones.share_mode(4);
    }
    let mut archivo = opciones.open(lugar)?;
    archivo.set_len(desde)?;
    io::Seek::seek(&mut archivo, io::SeekFrom::Start(desde))?;
    Ok(archivo)
}

/// La marca de Windows «viene de internet»: al abrir un programa recibido sale
/// su aviso. Los discos que no son NTFS, como muchas memorias USB, no la
/// admiten: ahí el archivo se queda sin ella, igual que con un navegador.
#[cfg(windows)]
fn marcar(parcial: &Path) {
    let mut marca = parcial.as_os_str().to_owned();
    marca.push(":Zone.Identifier");
    let _ = fs::write(marca, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

/// Marca el archivo, le pone la fecha del original y le da su nombre.
fn terminar(archivo: fs::File, hueco: &Hueco, conservar: bool) -> Result<(), Falla> {
    // Antes que la fecha, porque la cambia.
    #[cfg(windows)]
    marcar(&hueco.parcial);
    if let Some(hora) = hora(hueco.ficha.modificado) {
        let _ = archivo.set_modified(hora);
    }
    drop(archivo);
    // Pudo aparecer otro mientras se copiaba.
    let mut destino = hueco.destino.clone();
    let mut vez = 1;
    while conservar && destino.exists() && vez < 1000 {
        vez += 1;
        let nombre = destino_nombre(&hueco.destino);
        destino = hueco.destino.with_file_name(otro_nombre(&nombre, vez));
    }
    // Recién escrito, el antivirus puede tenerlo un instante.
    let mut intento = 0;
    loop {
        match fs::rename(&hueco.parcial, &destino) {
            Ok(()) => return Ok(()),
            Err(_) if intento < 4 => intento += 1,
            Err(error) => return Err(falla_de(&error)),
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn destino_nombre(destino: &Path) -> String {
    let nombre = destino.file_name().unwrap_or_default();
    nombre.to_string_lossy().into_owned()
}

/// Borra lo que quedó a medias si la copia se canceló. Si se cortó, lo deja
/// para seguir después.
struct Medias<'a>(&'a Path, &'a Marcador);

impl Drop for Medias<'_> {
    fn drop(&mut self) {
        if self.1.cancelado.load(Relaxed) {
            let _ = fs::remove_file(self.0);
        }
    }
}

/// Recibe en `carpeta` lo que envíe el otro lado. Lo que falla se anota en el
/// marcador y se sigue. `permitido` se consulta a cada trozo.
pub async fn recibir(
    salida: &mut (impl AsyncWrite + Unpin),
    llega: &mut (impl AsyncRead + Unpin),
    carpeta: PathBuf,
    conservar: bool,
    marcador: &Marcador,
    permitido: impl Fn() -> bool,
) -> io::Result<()> {
    let fin = atender(salida, llega, carpeta, conservar, marcador, &permitido).await;
    anotar_corte(fin, marcador)
}

async fn atender(
    salida: &mut (impl AsyncWrite + Unpin),
    llega: &mut (impl AsyncRead + Unpin),
    carpeta: PathBuf,
    conservar: bool,
    marcador: &Marcador,
    permitido: &impl Fn() -> bool,
) -> io::Result<()> {
    if !carpeta.is_absolute() {
        return Err(invalido());
    }
    let mut huecos: HashMap<u32, Hueco> = HashMap::new();
    loop {
        match leer::<Envio>(llega).await? {
            Envio::Total { archivos, bytes } => marcador.total(archivos, bytes),
            Envio::Omitido { ruta, falla } => marcador.falla(&ruta, falla),
            Envio::Ficha(ficha) => {
                let (n, ruta) = (ficha.n, ficha.ruta.clone());
                let (tamano, es_carpeta) = (ficha.tamano, ficha.carpeta);
                let decision = if !permitido() {
                    Err(Falla::Desactivado)
                } else if !ruta_valida(&ruta) {
                    Err(Falla::NombreInvalido)
                } else if huecos.len() >= ESPERAN || huecos.contains_key(&n) {
                    return Err(invalido());
                } else {
                    let carpeta = carpeta.clone();
                    tokio::task::spawn_blocking(move || decidir(&carpeta, ficha, conservar)).await?
                };
                let recibo = match decision {
                    Ok(Decision::Igual) => {
                        if !es_carpeta {
                            marcador.hechos.fetch_add(1, Relaxed);
                            marcador.iguales.fetch_add(1, Relaxed);
                            marcador.llevados.fetch_add(tamano, Relaxed);
                        }
                        Recibo::Igual { n }
                    }
                    Ok(Decision::Falta(hueco)) => {
                        let (desde, huella) = (hueco.desde, hueco.huella);
                        huecos.insert(n, hueco);
                        Recibo::Falta { n, desde, huella }
                    }
                    Err(falla) => {
                        marcador.falla(&ruta, falla);
                        Recibo::Fallo { n, falla }
                    }
                };
                mandar(salida, &recibo).await?;
                salida.flush().await?;
            }
            Envio::Empieza { n, desde } => {
                let hueco = huecos.remove(&n).ok_or_else(invalido)?;
                if desde != 0 && desde != hueco.desde {
                    return Err(invalido());
                }
                marcador.empieza(&hueco.ficha.ruta);
                let guardado =
                    guardar(salida, llega, &hueco, desde, conservar, marcador, permitido).await?;
                let recibo = match guardado {
                    Ok(()) => {
                        marcador.hechos.fetch_add(1, Relaxed);
                        Recibo::Listo { n }
                    }
                    Err((falla, dicho)) => {
                        marcador.falla(&hueco.ficha.ruta, falla);
                        if dicho {
                            continue;
                        }
                        Recibo::Fallo { n, falla }
                    }
                };
                mandar(salida, &recibo).await?;
                salida.flush().await?;
            }
            Envio::Fin => {
                mandar(salida, &Recibo::Fin).await?;
                return salida.flush().await;
            }
            Envio::Datos { .. } | Envio::Acaba { .. } => return Err(invalido()),
        }
    }
}

/// Lee un archivo entero del canal, aunque aquí no se pueda guardar. Al fallar
/// dice si el emisor ya lo sabe.
async fn guardar(
    salida: &mut (impl AsyncWrite + Unpin),
    llega: &mut (impl AsyncRead + Unpin),
    hueco: &Hueco,
    desde: u64,
    conservar: bool,
    marcador: &Marcador,
    permitido: &impl Fn() -> bool,
) -> io::Result<Result<(), (Falla, bool)>> {
    // Se suelta después que el archivo: así ya se puede borrar.
    let _medias = Medias(&hueco.parcial, marcador);
    let parcial = hueco.parcial.clone();
    let abierto = tokio::task::spawn_blocking(move || abrir_parcial(&parcial, desde)).await?;
    let (mut archivo, mut falla) = match abierto {
        Ok(archivo) => (Some(tokio::fs::File::from_std(archivo)), None),
        Err(error) => (None, Some(falla_de(&error))),
    };
    let (mut llevados, mut dicho) = (desde, false);
    marcador.llevados.fetch_add(desde, Relaxed);
    let mut trozo = vec![0; TROZO];
    let ajena = loop {
        // Cuanto antes: el emisor deja de mandar lo que no se puede guardar.
        if let (Some(falla), false) = (falla, dicho) {
            let n = hueco.ficha.n;
            mandar(salida, &Recibo::Fallo { n, falla }).await?;
            salida.flush().await?;
            dicho = true;
        }
        match leer::<Envio>(llega).await {
            Ok(Envio::Datos { largo }) => {
                let largo = largo as usize;
                if largo > TROZO || llevados + largo as u64 > hueco.ficha.tamano {
                    return Err(invalido());
                }
                let leido = llega.read_exact(&mut trozo[..largo]).await;
                // Antes de soltar lo que hay a medias, que se borra si se canceló.
                anotar_corte(leido.map(|_| ()), marcador)?;
                llevados += largo as u64;
                marcador.llevados.fetch_add(largo as u64, Relaxed);
                marcador.viajados.fetch_add(largo as u64, Relaxed);
                if !permitido() {
                    falla = falla.or(Some(Falla::Desactivado));
                }
                if falla.is_none()
                    && let Some(archivo) = &mut archivo
                    && let Err(error) = archivo.write_all(&trozo[..largo]).await
                {
                    falla = Some(falla_de(&error));
                }
            }
            Ok(Envio::Acaba { n, falla }) if n == hueco.ficha.n => break falla,
            Ok(_) => return Err(invalido()),
            Err(error) => {
                anotar_corte(Err(error), marcador)?;
                return Err(invalido());
            }
        }
    };
    let falla = falla.or(ajena);
    if let Some(mut archivo) = archivo {
        // Lo último que se escribió puede fallar aquí.
        let vaciado = archivo.flush().await;
        let archivo = archivo.into_std().await;
        let falla = falla.or(vaciado.err().map(|e| falla_de(&e)));
        if falla.is_none() && llevados == hueco.ficha.tamano {
            let hecho = tokio::task::block_in_place(|| terminar(archivo, hueco, conservar));
            if hecho.is_ok() {
                return Ok(Ok(()));
            }
            marcador.llevados.fetch_sub(llevados, Relaxed);
            return Ok(hecho.map_err(|falla| (falla, dicho)));
        }
        drop(archivo);
        // Sin sitio, dejarlo a medias solo estorba. Si cambió, no sirve.
        if matches!(falla, Some(Falla::SinEspacio | Falla::Cambio)) {
            let _ = fs::remove_file(&hueco.parcial);
        }
        marcador.llevados.fetch_sub(llevados, Relaxed);
        return Ok(Err((falla.unwrap_or(Falla::Cambio), dicho)));
    }
    marcador.llevados.fetch_sub(llevados, Relaxed);
    Ok(Err((falla.unwrap_or(Falla::Otro), dicho)))
}
