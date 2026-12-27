//! Comparar versiones de la app.

use std::cmp::Ordering;

fn partes(version: &str) -> Option<[u32; 3]> {
    let mut partes = version.trim().split('.').map(|p| p.parse().ok());
    let mut siguiente = || partes.next().unwrap_or(Some(0));
    let leida = [siguiente()?, siguiente()?, siguiente()?];
    // «0.8.0.0» es la misma que «0.8.0»: así las escribe Windows.
    partes.all(|p| p == Some(0)).then_some(leida)
}

/// Cómo es `una` frente a `otra`. `None` si alguna no se entiende.
pub fn comparar(una: &str, otra: &str) -> Option<Ordering> {
    Some(partes(una)?.cmp(&partes(otra)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_por_numeros() {
        assert_eq!(comparar("0.10.0", "0.9.5"), Some(Ordering::Greater));
        assert_eq!(comparar("0.8.0.0", "0.8"), Some(Ordering::Equal));
        assert_eq!(comparar("0.7.0", "0.8.0"), Some(Ordering::Less));
        assert_eq!(comparar("nueva", "0.8.0"), None);
        assert_eq!(comparar("0.8.0.0.1", "0.8.0"), None);
    }
}
