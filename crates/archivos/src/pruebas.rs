use super::*;
use nucleo::archivos::Falla;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tokio::io::{DuplexStream, duplex, split};

/// Carpeta de prueba que se borra sola.
struct Carpeta(PathBuf);

impl Carpeta {
    fn nueva(nombre: &str) -> Self {
        let ruta =
            std::env::temp_dir().join(format!("miremoto-prueba-{}-{nombre}", std::process::id()));
        let _ = fs::remove_dir_all(&ruta);
        for lado in ["origen", "destino"] {
            fs::create_dir_all(ruta.join(lado)).unwrap();
        }
        Self(ruta)
    }
    fn origen(&self, ruta: &str) -> PathBuf {
        self.0.join("origen").join(ruta)
    }
    fn destino(&self, ruta: &str) -> PathBuf {
        self.0.join("destino").join(ruta)
    }
    fn escribir(&self, ruta: &str, datos: &[u8]) -> PathBuf {
        let lugar = self.origen(ruta);
        fs::create_dir_all(lugar.parent().unwrap()).unwrap();
        fs::write(&lugar, datos).unwrap();
        lugar
    }
    fn parciales(&self) -> Vec<PathBuf> {
        let todos = fs::read_dir(self.0.join("destino")).unwrap().flatten();
        let parcial = |p: &PathBuf| p.extension().is_some_and(|e| e == "miremoto");
        todos.map(|e| e.path()).filter(parcial).collect()
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn datos(largo: usize) -> Vec<u8> {
    (0..largo).map(|i| (i * 7 + i / 251) as u8).collect()
}

async fn copiar_por(
    (a, b): (DuplexStream, DuplexStream),
    origenes: Vec<PathBuf>,
    destino: PathBuf,
    conservar: bool,
) -> (io::Result<()>, io::Result<()>, Marcador, Marcador) {
    let (envia, recibe) = (Marcador::default(), Marcador::default());
    let (mut a_llega, mut a_sale) = split(a);
    let (mut b_llega, mut b_sale) = split(b);
    let ida = async {
        let fin = emitir(&mut a_sale, &mut a_llega, origenes, &envia, || true).await;
        drop((a_sale, a_llega));
        fin
    };
    let vuelta = async {
        let si = || true;
        let fin = super::recibir(&mut b_sale, &mut b_llega, destino, conservar, &recibe, si).await;
        drop((b_sale, b_llega));
        fin
    };
    let (ida, vuelta) = tokio::join!(ida, vuelta);
    (ida, vuelta, envia, recibe)
}

async fn copiar(origenes: Vec<PathBuf>, destino: PathBuf, conservar: bool) -> [Marcador; 2] {
    // Un canal estrecho: descubre si los dos lados se quedan esperando.
    let canal = duplex(1000);
    let (ida, vuelta, envia, recibe) = copiar_por(canal, origenes, destino, conservar).await;
    ida.unwrap();
    vuelta.unwrap();
    [envia, recibe]
}

#[tokio::test(flavor = "multi_thread")]
async fn copia_carpetas_enteras_y_no_repite_lo_igual() {
    let c = Carpeta::nueva("enteras");
    c.escribir("Fotos/Año nuevo/a.bin", &datos(700_000));
    c.escribir("Fotos/vacío.txt", b"");
    fs::create_dir_all(c.origen("Fotos/sin nada")).unwrap();
    // Más que las que se mandan sin esperar respuesta.
    for i in 0..200 {
        c.escribir(&format!("Fotos/muchos/{i}.txt"), format!("{i}").as_bytes());
    }
    let todo = vec![c.origen("Fotos")];
    for m in copiar(todo.clone(), c.destino(""), true).await {
        assert_eq!((m.hechos.into_inner(), m.archivos.into_inner()), (202, 202));
        assert_eq!(m.llevados.into_inner(), m.bytes.into_inner());
        assert_eq!(m.fallidos.into_inner(), 0);
    }
    let copia = c.destino("Fotos/Año nuevo/a.bin");
    assert_eq!(fs::read(&copia).unwrap(), datos(700_000));
    assert!(c.destino("Fotos/sin nada").is_dir());
    let fecha = |p: &Path| carpetas::fecha(&fs::metadata(p).unwrap());
    assert_eq!(fecha(&copia), fecha(&c.origen("Fotos/Año nuevo/a.bin")));

    #[cfg(windows)]
    for uno in ["Fotos/Año nuevo/a.bin", "Fotos/vacío.txt"] {
        let marca = |p: PathBuf| fs::read_to_string(format!("{}:Zone.Identifier", p.display()));
        assert!(marca(c.destino(uno)).unwrap().contains("ZoneId=3"));
        assert!(marca(c.origen(uno)).is_err(), "el original no se toca");
    }

    c.escribir("Fotos/nuevo.txt", b"nuevo");
    for m in copiar(todo, c.destino(""), true).await {
        assert_eq!((m.hechos.into_inner(), m.iguales.into_inner()), (203, 202));
        assert_eq!(m.viajados.into_inner(), 5);
    }
    assert!(c.parciales().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn sigue_donde_quedo_solo_si_es_el_mismo() {
    let c = Carpeta::nueva("sigue");
    let bytes = datos(900_000);
    let origen = c.escribir("grande.bin", &bytes);
    // Se corta la conexión, que no es lo mismo que cancelar: queda a medias.
    let ficha = recorrer(std::slice::from_ref(&origen), 10)
        .fichas
        .remove(0)
        .1;
    let parcial = c.destino(&receptor::nombre_parcial(&ficha));
    fs::write(&parcial, &bytes[..600_000]).unwrap();
    for m in copiar(vec![origen.clone()], c.destino(""), true).await {
        assert_eq!(m.viajados.into_inner(), 300_000);
        assert_eq!(m.llevados.into_inner(), 900_000);
    }
    assert_eq!(fs::read(c.destino("grande.bin")).unwrap(), bytes);

    // Lo que hay a medias no es su principio: se empieza de cero.
    fs::remove_file(c.destino("grande.bin")).unwrap();
    fs::write(&parcial, vec![9; 600_000]).unwrap();
    for m in copiar(vec![origen], c.destino(""), true).await {
        assert_eq!(m.viajados.into_inner(), 900_000);
    }
    assert_eq!(fs::read(c.destino("grande.bin")).unwrap(), bytes);
    assert!(c.parciales().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelar_borra_lo_que_quedo_a_medias_y_un_corte_no() {
    for cancela in [true, false] {
        dejar_a_medias(cancela).await;
    }
}

async fn dejar_a_medias(cancela: bool) {
    let c = Carpeta::nueva("cancelar");
    let origen = c.escribir("grande.bin", &datos(5_000_000));
    let (a, b) = duplex(1000);
    let recibe = Marcador::default();
    let (mut b_llega, mut b_sale) = split(b);
    let destino = c.destino("");
    let recibir = super::recibir(&mut b_sale, &mut b_llega, destino, true, &recibe, || true);
    let emitir = async {
        let envia = Marcador::default();
        let (mut llega, mut sale) = split(a);
        let copia = emitir(&mut sale, &mut llega, vec![origen], &envia, || true);
        // El emisor cierra su canal a mitad.
        let mitad = async {
            while envia.viajados.load(Relaxed) < 1_000_000 {
                // Sin reloj: en Windows, esperar «1 ms» puede tardar 15, y a
                // veces le daba tiempo a terminar la copia.
                tokio::task::yield_now().await;
            }
            assert_eq!(c.parciales().len(), 1);
            recibe.cancelado.store(cancela, Relaxed);
        };
        tokio::select! {
            _ = copia => panic!("no debía terminar"),
            () = mitad => {}
        }
    };
    let (fin, ()) = tokio::join!(recibir, emitir);
    assert!(fin.is_err());
    assert_eq!(c.parciales().is_empty(), cancela);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_pisa_otro_archivo_salvo_que_se_pida() {
    let c = Carpeta::nueva("pisa");
    let origen = c.escribir("a.txt", b"nuevo");
    fs::write(c.destino("a.txt"), b"el de antes").unwrap();
    copiar(vec![origen.clone()], c.destino(""), true).await;
    assert_eq!(fs::read(c.destino("a.txt")).unwrap(), b"el de antes");
    assert_eq!(fs::read(c.destino("a (2).txt")).unwrap(), b"nuevo");
    // Otra vez: ya está, no hace un tercero.
    let [m, _] = copiar(vec![origen.clone()], c.destino(""), true).await;
    assert_eq!(m.iguales.into_inner(), 1);
    assert!(!c.destino("a (3).txt").exists());

    copiar(vec![origen], c.destino(""), false).await;
    assert_eq!(fs::read(c.destino("a.txt")).unwrap(), b"nuevo");
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_falla_no_detiene_lo_demas() {
    let c = Carpeta::nueva("falla");
    c.escribir("todo/a.txt", b"a");
    c.escribir("todo/choca/x.txt", b"x");
    c.escribir("todo/z.txt", b"z");
    // En el destino hay un archivo donde tiene que ir una carpeta.
    fs::create_dir_all(c.destino("todo")).unwrap();
    fs::write(c.destino("todo/choca"), b"").unwrap();
    let origenes = vec![c.origen("no existe"), c.origen("todo")];
    for m in copiar(origenes, c.destino(""), false).await {
        assert_eq!(m.hechos.into_inner(), 2);
        // Lo que no existe, la carpeta y el archivo de dentro.
        let fallas = abrir(&m.fallas).clone();
        assert_eq!(fallas.len(), 3, "{fallas:?}");
        assert_eq!(fallas[0], ("no existe".into(), Falla::NoExiste));
    }
    assert!(c.destino("todo/z.txt").exists());
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn dice_que_esta_en_uso() {
    use std::os::windows::fs::OpenOptionsExt;
    let c = Carpeta::nueva("uso");
    let origen = c.escribir("a.txt", b"a");
    let _abierto = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&origen);
    for m in copiar(vec![origen], c.destino(""), true).await {
        assert_eq!(m.fallas(), [("a.txt".into(), Falla::EnUso)]);
    }
    assert!(c.parciales().is_empty() || fs::metadata(&c.parciales()[0]).unwrap().len() == 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn si_quitan_el_permiso_se_corta() {
    let c = Carpeta::nueva("permiso");
    let origen = c.escribir("a.bin", &datos(2_000_000));
    let (a, b) = duplex(1000);
    let (envia, recibe) = (Marcador::default(), Marcador::default());
    let (mut a_llega, mut a_sale) = split(a);
    let (mut b_llega, mut b_sale) = split(b);
    // El dueño lo desactiva a mitad del archivo.
    let deja = || envia.viajados.load(Relaxed) < 500_000;
    let ida = emitir(&mut a_sale, &mut a_llega, vec![origen], &envia, deja);
    let destino = c.destino("");
    let vuelta = super::recibir(&mut b_sale, &mut b_llega, destino, true, &recibe, || true);
    let (ida, vuelta) = tokio::join!(ida, vuelta);
    ida.unwrap();
    vuelta.unwrap();
    assert_eq!(recibe.fallas(), [("a.bin".into(), Falla::Desactivado)]);
    assert!(!c.destino("a.bin").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn un_nombre_tramposo_no_se_sale() {
    let c = Carpeta::nueva("trampa");
    let (a, b) = duplex(10_000);
    let recibe = Marcador::default();
    let (mut b_llega, mut b_sale) = split(b);
    let destino = c.destino("");
    let recibir = super::recibir(&mut b_sale, &mut b_llega, destino, false, &recibe, || true);
    let malo = async {
        let (mut llega, mut sale) = split(a);
        for (n, ruta) in [vec!["..", "malo.txt"], vec!["C:\\malo.txt"], vec![]]
            .into_iter()
            .enumerate()
        {
            let n = n as u32;
            let ficha = nucleo::archivos::Ficha {
                n,
                ruta: ruta.into_iter().map(String::from).collect(),
                carpeta: false,
                tamano: 1,
                modificado: 0,
            };
            mandar(&mut sale, &nucleo::archivos::Envio::Ficha(ficha))
                .await
                .unwrap();
            let recibo = leer::<nucleo::archivos::Recibo>(&mut llega).await.unwrap();
            let falla = Falla::NombreInvalido;
            assert_eq!(recibo, nucleo::archivos::Recibo::Fallo { n, falla });
        }
    };
    let (fin, ()) = tokio::join!(recibir, malo);
    assert!(fin.is_err());
    assert!(!c.0.join("malo.txt").exists());
}

#[test]
fn lista_primero_las_carpetas() {
    let c = Carpeta::nueva("lista");
    c.escribir("b.txt", b"12");
    c.escribir("A.txt", b"1");
    c.escribir("zeta/x", b"");
    let nombres: Vec<_> = listar(&c.origen("")).unwrap();
    let nombres: Vec<_> = nombres
        .iter()
        .map(|e| (e.nombre.as_str(), e.tamano))
        .collect();
    assert_eq!(nombres, [("zeta", 0), ("A.txt", 1), ("b.txt", 2)]);
    assert_eq!(listar(&c.origen("no")), Err(Falla::NoExiste));
    assert_eq!(listar(Path::new("..")), Err(Falla::NoExiste));
}
