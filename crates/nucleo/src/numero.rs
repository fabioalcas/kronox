use std::{fmt, str::FromStr};

const MINIMO: u32 = 100_000_000;
const MAXIMO: u32 = 999_999_999;

/// Número que identifica a un equipo: 9 cifras y nunca empieza en 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NumeroEquipo(u32);

/// Por qué un texto no es un número de equipo válido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorNumero {
    CaracterInvalido,
    CantidadDeCifras,
    EmpiezaEnCero,
}

impl fmt::Display for ErrorNumero {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::CaracterInvalido => "El número solo lleva cifras.",
            Self::CantidadDeCifras => "El número debe tener 9 cifras.",
            Self::EmpiezaEnCero => "El número no puede empezar en 0.",
        })
    }
}

impl std::error::Error for ErrorNumero {}

impl NumeroEquipo {
    /// Crea un número al azar. Todos los números válidos son igual de probables.
    pub fn aleatorio() -> Result<Self, getrandom::Error> {
        const CANTIDAD: u32 = MAXIMO - MINIMO + 1;
        // Por encima de este límite unos números saldrían más que otros: se descarta.
        const LIMITE: u32 = u32::MAX - u32::MAX % CANTIDAD;
        loop {
            let azar = getrandom::u32()?;
            if azar < LIMITE {
                return Ok(Self(MINIMO + azar % CANTIDAD));
            }
        }
    }

    pub fn valor(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for NumeroEquipo {
    type Error = ErrorNumero;

    fn try_from(valor: u32) -> Result<Self, Self::Error> {
        if (MINIMO..=MAXIMO).contains(&valor) {
            Ok(Self(valor))
        } else {
            Err(ErrorNumero::CantidadDeCifras)
        }
    }
}

impl FromStr for NumeroEquipo {
    type Err = ErrorNumero;

    /// Acepta espacios y guiones entre las cifras: «123 456 789».
    fn from_str(texto: &str) -> Result<Self, Self::Err> {
        let cifras = texto
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_digit(10).ok_or(ErrorNumero::CaracterInvalido))
            .collect::<Result<Vec<_>, _>>()?;
        if cifras.first() == Some(&0) {
            return Err(ErrorNumero::EmpiezaEnCero);
        }
        if cifras.len() != 9 {
            return Err(ErrorNumero::CantidadDeCifras);
        }
        Self::try_from(cifras.iter().fold(0, |total, cifra| total * 10 + cifra))
    }
}

impl fmt::Display for NumeroEquipo {
    /// Se muestra en grupos de tres: «123 456 789».
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.0;
        write!(
            f,
            "{} {:03} {:03}",
            n / 1_000_000,
            n / 1_000 % 1_000,
            n % 1_000
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acepta_numeros_validos() {
        for texto in ["123456789", "123 456 789", " 123-456-789 "] {
            assert_eq!(texto.parse::<NumeroEquipo>().unwrap().valor(), 123_456_789);
        }
        assert!("100000000".parse::<NumeroEquipo>().is_ok());
        assert!("999999999".parse::<NumeroEquipo>().is_ok());
    }

    #[test]
    fn rechaza_numeros_invalidos() {
        let casos = [
            ("", ErrorNumero::CantidadDeCifras),
            ("12345678", ErrorNumero::CantidadDeCifras),
            ("1234567890", ErrorNumero::CantidadDeCifras),
            ("99999999999999999999", ErrorNumero::CantidadDeCifras),
            ("012345678", ErrorNumero::EmpiezaEnCero),
            ("12345678a", ErrorNumero::CaracterInvalido),
            ("+12345678", ErrorNumero::CaracterInvalido),
        ];
        for (texto, error) in casos {
            assert_eq!(texto.parse::<NumeroEquipo>(), Err(error), "{texto:?}");
        }
        assert!(NumeroEquipo::try_from(99_999_999).is_err());
        assert!(NumeroEquipo::try_from(1_000_000_000).is_err());
    }

    #[test]
    fn se_muestra_en_grupos_y_se_vuelve_a_leer() {
        let numero = NumeroEquipo::try_from(100_020_003).unwrap();
        assert_eq!(numero.to_string(), "100 020 003");
        assert_eq!(numero.to_string().parse(), Ok(numero));
    }

    #[test]
    fn los_aleatorios_son_validos() {
        for _ in 0..10_000 {
            let numero = NumeroEquipo::aleatorio().unwrap();
            assert_eq!(NumeroEquipo::try_from(numero.valor()), Ok(numero));
        }
    }
}
