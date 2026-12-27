//! Qué equipos hay cerca: dirección propia y lista de Tailscale.

use std::{
    net::{IpAddr, UdpSocket},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
};

/// Dirección de este equipo en su red. No envía nada: solo pregunta a Windows
/// por dónde saldría (192.0.2.1 está reservada para ejemplos).
pub fn direccion() -> Option<IpAddr> {
    let zocalo = UdpSocket::bind("0.0.0.0:0").ok()?;
    zocalo.connect("192.0.2.1:9").ok()?;
    let ip = zocalo.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

/// Equipos con Windows que Tailscale dice que están en línea. Vacío si no está.
pub fn tailscale() -> Vec<(String, IpAddr)> {
    const SIN_VENTANA: u32 = 0x0800_0000;
    let Some(programas) = std::env::var_os("ProgramFiles") else {
        return vec![];
    };
    let programa = PathBuf::from(programas).join(r"Tailscale\tailscale.exe");
    if !programa.exists() {
        return vec![];
    }
    let salida = Command::new(programa)
        .args(["status", "--json"])
        .creation_flags(SIN_VENTANA)
        .output();
    salida.map_or_else(|_| vec![], |s| leer(&s.stdout))
}

fn leer(json: &[u8]) -> Vec<(String, IpAddr)> {
    let datos: serde_json::Value = serde_json::from_slice(json).unwrap_or_default();
    let Some(equipos) = datos["Peer"].as_object() else {
        return vec![];
    };
    equipos
        .values()
        .filter(|e| e["Online"] == true && e["OS"] == "windows")
        .filter_map(|e| {
            let ip = e["TailscaleIPs"][0].as_str()?.parse().ok()?;
            Some((e["HostName"].as_str()?.to_owned(), ip))
        })
        .filter(|(_, ip)| red::permitida(*ip))
        .take(64)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_windows_en_linea() {
        let json = br#"{"Peer":{
            "a":{"HostName":"uno","OS":"windows","Online":true,"TailscaleIPs":["100.64.0.1"]},
            "b":{"HostName":"dos","OS":"windows","Online":false,"TailscaleIPs":["100.64.0.2"]},
            "c":{"HostName":"tres","OS":"android","Online":true,"TailscaleIPs":["100.64.0.3"]},
            "d":{"HostName":"cuatro","OS":"windows","Online":true,"TailscaleIPs":["8.8.8.8"]}}}"#;
        assert_eq!(
            leer(json),
            [("uno".to_owned(), "100.64.0.1".parse().unwrap())]
        );
        assert!(leer(b"no es json").is_empty());
        assert!(leer(br#"{"Peer":null}"#).is_empty());
    }
}
