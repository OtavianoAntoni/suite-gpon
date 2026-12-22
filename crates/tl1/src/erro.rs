//! Tradução dos códigos DENY do NE para o [`TransportError`] — tabela medida em 22/12/2026.

use gpon_transport::TransportError;

/// Mapeia `(código, texto)` de um DENY TL1 para o erro tipado do contrato.
///
/// | código | medido | erro |
/// |---|---|---|
/// | `ICNC` | command code inválido | `NaoSuportado` |
/// | `IDNV` / `ICNV` | AID/parâmetro inválido | `RespostaInvalida` |
/// | `PLNA` | Privilege, Login Not Active | `FalhaDoNe` |
/// | `SARB` | Status, All Resources Busy | `FalhaDoNe` |
/// | `SROF` | Status, Requested Operation Failed | `FalhaDoNe` |
/// | outro / vazio | — | `FalhaDoNe` |
pub fn mapear(codigo: &str, texto: &str, modulo: &str, operacao: &'static str) -> TransportError {
    let mensagem = if texto.is_empty() {
        codigo.to_string()
    } else {
        format!("{codigo}: {texto}")
    };
    match codigo {
        "ICNC" => TransportError::NaoSuportado {
            modulo: modulo.to_string(),
            operacao,
        },
        "IDNV" | "ICNV" => TransportError::RespostaInvalida {
            esperado: "comando TL1 com AID/parâmetro válido",
            recebido: mensagem,
        },
        _ => TransportError::FalhaDoNe { mensagem },
    }
}
