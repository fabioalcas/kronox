use nucleo::NumeroEquipo;
use std::net::{IpAddr, Ipv4Addr};

/// ¿Es una dirección de la red local, de Tailscale o de este mismo equipo?
/// Todo lo demás se ignora: en esta fase no se atiende internet.
pub fn permitida(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || es_tailscale(ip)
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

/// Tailscale usa 100.64.0.0/10.
fn es_tailscale(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

/// A dónde quiere conectarse la persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destino {
    Numero(NumeroEquipo),
    /// Dirección o nombre en la red, por ejemplo el de Tailscale.
    Direccion(String),
}

impl Destino {
    /// Lee lo escrito en «Conectar a». Si no se entiende, dice cómo arreglarlo.
    pub fn leer(texto: &str) -> Result<Self, String> {
        let texto = texto.trim();
        if texto.is_empty() {
            return Err("Escribe el número o la dirección del otro equipo.".into());
        }
        let parece_direccion = texto.contains(['.', ':']) || texto.chars().any(char::is_alphabetic);
        if !parece_direccion {
            return texto
                .parse()
                .map(Self::Numero)
                .map_err(|error: nucleo::ErrorNumero| error.to_string());
        }
        if let Ok(ip) = texto.parse::<IpAddr>() {
            return if permitida(ip) {
                Ok(Self::Direccion(texto.into()))
            } else {
                Err("Esa dirección es de internet. Usa la red local o Tailscale.".into())
            };
        }
        let valido = texto.len() <= 253
            && texto
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
        if valido {
            Ok(Self::Direccion(texto.into()))
        } else {
            Err("Revisa la dirección. Ejemplo: 192.168.1.20".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_red_local_y_tailscale() {
        for si in [
            "192.168.1.5",
            "10.0.0.1",
            "172.16.4.4",
            "100.64.0.1",
            "100.127.255.254",
            "127.0.0.1",
            "::1",
            "fd7a:115c:a1e0::1",
            "::ffff:192.168.1.5",
        ] {
            assert!(permitida(si.parse().unwrap()), "{si}");
        }
        for no in [
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "172.32.0.1",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ] {
            assert!(!permitida(no.parse().unwrap()), "{no}");
        }
    }

    #[test]
    fn entiende_lo_que_se_escribe() {
        assert!(matches!(
            Destino::leer("215 480 937"),
            Ok(Destino::Numero(_))
        ));
        for direccion in ["192.168.1.20", "pc-pruebas", "fd7a::1"] {
            assert_eq!(
                Destino::leer(direccion),
                Ok(Destino::Direccion(direccion.into()))
            );
        }
        for malo in ["", "123", "012345678", "8.8.8.8", "pc pruebas", "http://a"] {
            assert!(Destino::leer(malo).is_err(), "{malo}");
        }
    }
}
