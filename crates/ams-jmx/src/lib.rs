//! Cliente mínimo do protocolo da porta 9999 do Nokia 5520 AMS.
//!
//! Camadas, na ordem: quadro `u32 BE` → JBoss Remoting 5.0.20 (saudação, capacidades, STARTTLS,
//! SASL PLAIN, canal) → remoting-jmx 3.0.4 (protocolo v2) → jboss-marshalling "river".
//! Medições do servidor: `docs/AMS-REMOTING-9999.md`.

pub mod alias;
pub mod argumentos;
pub mod busca;
pub mod cliente;
pub mod consulta;
pub mod decodificar;
pub mod grafo;
pub mod jmx;
pub mod lista;
pub mod modelo;
pub mod moid;
pub mod ne;
pub mod remoting;
pub mod river;
pub mod sessao;
pub mod sma;
pub mod tls;
pub mod wire;

use std::fmt;

#[derive(Debug)]
pub enum Erro {
    Io(std::io::Error),
    Tls(String),
    Protocolo(String),
    /// Credencial recusada. Quem recebe isto NÃO deve repetir: o AMS bloqueia a conta.
    Recusado(String),
    /// O servidor respondeu com exceção a uma chamada; a sessão continua aberta.
    Servidor(String),
}

pub type Resultado<T> = Result<T, Erro>;

impl Erro {
    /// O texto que veio do servidor fala de limite de sessões (e não de senha)? Só dá `true` quando
    /// o AMS manda o texto: um `AUTH_REJECTED` sem mensagem é indistinguível de senha errada.
    pub fn limite_de_sessoes(&self) -> bool {
        let (Erro::Recusado(m) | Erro::Servidor(m) | Erro::Protocolo(m)) = self else {
            return false;
        };
        let m = m.to_ascii_lowercase();
        ["sessions", "session limit"].iter().any(|t| m.contains(t))
    }
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Erro::Io(e) => write!(f, "E/S: {e}"),
            Erro::Tls(m) => write!(f, "TLS: {m}"),
            Erro::Protocolo(m) => write!(f, "protocolo: {m}"),
            Erro::Recusado(m) => write!(f, "recusado: {m}"),
            Erro::Servidor(m) => write!(f, "o AMS devolveu erro: {m}"),
        }
    }
}

impl std::error::Error for Erro {}

impl From<std::io::Error> for Erro {
    fn from(e: std::io::Error) -> Self {
        Erro::Io(e)
    }
}

/// Atalho para erro de protocolo.
pub(crate) fn protocolo(m: impl Into<String>) -> Erro {
    Erro::Protocolo(m.into())
}

/// Despejo `deslocamento  hex  |ascii|` dos primeiros `limite` bytes.
pub fn hexdump(dados: &[u8], limite: usize) -> String {
    let mut saida = String::new();
    for (i, linha) in dados[..dados.len().min(limite)].chunks(16).enumerate() {
        let hex: Vec<String> = linha.iter().map(|b| format!("{b:02x}")).collect();
        let ascii: String = linha
            .iter()
            .map(|&b| {
                if (0x20..0x7f).contains(&b) {
                    b as char
                } else {
                    '.'
                }
            })
            .collect();
        saida.push_str(&format!(
            "{:04x}  {:<47}  |{ascii}|\n",
            i * 16,
            hex.join(" ")
        ));
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn hexdump_respeita_o_limite() {
        let d = hexdump(b"JMX\x00resto que nao aparece", 4);
        assert!(d.starts_with("0000  4a 4d 58 00"));
        assert!(d.contains("|JMX.|"));
        assert_eq!(d.lines().count(), 1);
    }
}
