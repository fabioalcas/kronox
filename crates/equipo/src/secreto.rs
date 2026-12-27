//! Guardar datos de forma que solo este usuario de Windows los pueda leer (DPAPI).

use crate::Resultado;
use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};

fn entrada(datos: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: datos.len() as u32,
        // Windows solo lee la entrada, aunque el tipo diga `mut`.
        pbData: datos.as_ptr().cast_mut(),
    }
}

fn recoger(salida: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: Windows acaba de entregar `cbData` bytes en `pbData`. Se copian,
    // se borran y se liberan una sola vez, como pide su documentación.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(salida.pbData, salida.cbData as usize);
        let copia = bytes.to_vec();
        bytes.fill(0);
        LocalFree(Some(HLOCAL(salida.pbData.cast())));
        copia
    }
}

pub fn proteger(datos: &[u8]) -> Resultado<Vec<u8>> {
    let mut salida = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `datos` y `salida` viven durante toda la llamada.
    unsafe {
        CryptProtectData(
            &entrada(datos),
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut salida,
        )?;
    }
    Ok(recoger(salida))
}

pub fn desproteger(datos: &[u8]) -> Resultado<Vec<u8>> {
    let mut salida = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `datos` y `salida` viven durante toda la llamada.
    unsafe {
        CryptUnprotectData(
            &entrada(datos),
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut salida,
        )?;
    }
    Ok(recoger(salida))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta_y_detecta_cambios() {
        let secreto = b"llave de prueba";
        let mut guardado = proteger(secreto).unwrap();
        assert!(!guardado.windows(secreto.len()).any(|v| v == secreto));
        assert_eq!(desproteger(&guardado).unwrap(), secreto);
        let medio = guardado.len() / 2;
        guardado[medio] ^= 1;
        assert!(desproteger(&guardado).is_err());
    }
}
