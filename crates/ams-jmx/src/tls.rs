//! Upgrade TLS sobre o socket já usado em claro. O certificado do AMS é autoassinado: não há
//! cadeia a validar, então a proteção é fixar a impressão digital SHA-256 (opcional no marco 1).

use std::net::TcpStream;

use native_tls::{Protocol, TlsConnector, TlsStream};
use sha2::{Digest, Sha256};

use crate::{Erro, Resultado};

fn normalizar(impressao: &str) -> String {
    impressao
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn impressao_digital(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Faz o handshake e devolve o fluxo cifrado e a impressão digital do certificado.
/// Com `fixada`, divergência vira erro antes de qualquer credencial sair.
pub fn subir(
    tcp: TcpStream,
    host: &str,
    fixada: Option<&str>,
) -> Resultado<(TlsStream<TcpStream>, String)> {
    let conector = TlsConnector::builder()
        .min_protocol_version(Some(Protocol::Tlsv12))
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .map_err(|e| Erro::Tls(e.to_string()))?;
    let fluxo = conector
        .connect(host, tcp)
        .map_err(|e| Erro::Tls(e.to_string()))?;
    let certificado = fluxo
        .peer_certificate()
        .map_err(|e| Erro::Tls(e.to_string()))?
        .ok_or_else(|| Erro::Tls("servidor sem certificado".into()))?;
    let der = certificado.to_der().map_err(|e| Erro::Tls(e.to_string()))?;
    let impressao = impressao_digital(&der);
    if let Some(esperada) = fixada {
        if normalizar(esperada) != impressao {
            return Err(Erro::Tls(format!(
                "certificado diferente do fixado (recebido {impressao})"
            )));
        }
    }
    Ok((fluxo, impressao))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn impressao_e_normalizacao() {
        let i = impressao_digital(b"abc");
        assert!(i.starts_with("ba7816bf"));
        assert_eq!(i.len(), 64);
        assert_eq!(normalizar("BA:78:16:BF"), "ba7816bf");
    }
}
