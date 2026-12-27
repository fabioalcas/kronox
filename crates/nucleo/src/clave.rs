use std::fmt;

const LARGO: usize = 10;

/// Letras y cifras que no se confunden al leerlas: sin 0, O, o, 1, l ni I.
const ALFABETO: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz";

/// Clave de un solo rato para dejar entrar a otra persona.
#[derive(Clone, PartialEq, Eq)]
pub struct ClaveTemporal(String);

impl ClaveTemporal {
    /// Crea una clave con el azar seguro del sistema.
    pub fn generar() -> Result<Self, getrandom::Error> {
        // Los bytes por encima del límite se descartan para que todas las
        // letras sean igual de probables.
        let limite = 256 - 256 % ALFABETO.len();
        let mut clave = String::with_capacity(LARGO);
        while clave.len() < LARGO {
            let mut azar = [0u8; 16];
            getrandom::fill(&mut azar)?;
            let faltan = LARGO - clave.len();
            clave.extend(
                azar.iter()
                    .map(|b| usize::from(*b))
                    .filter(|b| *b < limite)
                    .take(faltan)
                    .map(|b| char::from(ALFABETO[b % ALFABETO.len()])),
            );
        }
        Ok(Self(clave))
    }

    /// Recupera una guardada, si tiene la forma correcta.
    pub fn de_texto(texto: &str) -> Option<Self> {
        let bien = texto.len() == LARGO && texto.bytes().all(|b| ALFABETO.contains(&b));
        bien.then(|| Self(texto.to_owned()))
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// No muestra la clave, para que nunca termine en un registro por descuido.
impl fmt::Debug for ClaveTemporal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClaveTemporal(oculta)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tiene_diez_caracteres_faciles_de_leer() {
        for _ in 0..5_000 {
            let clave = ClaveTemporal::generar().unwrap();
            assert_eq!(clave.como_texto().chars().count(), 10);
            assert!(clave.como_texto().bytes().all(|b| ALFABETO.contains(&b)));
            assert!(!clave.como_texto().contains(['0', 'O', 'o', '1', 'l', 'I']));
        }
    }

    #[test]
    fn el_alfabeto_no_repite_y_se_usa_completo() {
        let unicos: HashSet<u8> = ALFABETO.iter().copied().collect();
        assert_eq!(unicos.len(), ALFABETO.len());
        let vistos: HashSet<u8> = (0..5_000)
            .flat_map(|_| {
                let clave = ClaveTemporal::generar().unwrap();
                clave.como_texto().bytes().collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(vistos, unicos);
    }

    #[test]
    fn no_se_repiten() {
        let claves: HashSet<String> = (0..1_000)
            .map(|_| ClaveTemporal::generar().unwrap().como_texto().to_owned())
            .collect();
        assert_eq!(claves.len(), 1_000);
    }

    #[test]
    fn debug_no_revela_la_clave() {
        let clave = ClaveTemporal::generar().unwrap();
        assert!(!format!("{clave:?}").contains(clave.como_texto()));
    }
}
