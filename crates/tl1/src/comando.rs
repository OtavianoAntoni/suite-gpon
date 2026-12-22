//! Construção das linhas TL1 — só os verbos com **evidência de resposta COMPLD** (22/12/2026).
//!
//! Nada aqui foi adivinhado: cada comando abaixo foi executado numa OLT 7360 e respondeu
//! `COMPLD`. O que não tem evidência não existe neste módulo.
//!
//! Regra R1 do projeto: **varredura total é proibida**. `recusar_varredura` existe para que
//! nenhum chamador construa `RTRV-ONT::ALL::;` / `::ALL::` por engano.

use crate::aid::{Aid, ErroAid};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroComando {
    ObjetoErrado { esperado: &'static str, veio: String },
    ParametroInvalido(String),
    VarreduraProibida(String),
}

impl fmt::Display for ErroComando {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ObjetoErrado { esperado, veio } => {
                write!(f, "comando espera AID de {esperado} e recebeu {veio}")
            }
            Self::ParametroInvalido(p) => write!(f, "parâmetro inválido para TL1: {p}"),
            Self::VarreduraProibida(l) => {
                write!(f, "comando de varredura proibido (regra R1): {l}")
            }
        }
    }
}

impl std::error::Error for ErroComando {}

impl From<ErroAid> for ErroComando {
    fn from(e: ErroAid) -> Self {
        Self::ParametroInvalido(e.to_string())
    }
}

/// Único `ALL` permitido: leitura de alarmes (exceção medida — resposta curta e leve).
pub const RTRV_ALM_ALL: &str = "RTRV-ALM-ALL::ALL:::MN,,NSA;";

pub fn rtrv_hdr() -> String {
    "RTRV-HDR;".to_string()
}

fn exigir<'a>(aid: &'a Aid, esperado: &'static str) -> Result<&'a Aid, ErroComando> {
    if aid.objeto() == esperado {
        Ok(aid)
    } else {
        Err(ErroComando::ObjetoErrado { esperado, veio: aid.to_string() })
    }
}

/// `RTRV-ONT::ONT-1-1-5-16-5::;`
pub fn rtrv_ont(aid: &Aid) -> Result<String, ErroComando> {
    let a = exigir(aid, "ONT")?;
    Ok(format!("RTRV-ONT::{a}::;"))
}

/// `RTRV-PON::PON-1-1-5-16::;`
pub fn rtrv_pon(aid: &Aid) -> Result<String, ErroComando> {
    let a = exigir(aid, "PON")?;
    Ok(format!("RTRV-PON::{a}::;"))
}

/// `RTRV-ONTCARD::ONTCARD-1-1-5-16-5-1::;`
pub fn rtrv_ontcard(aid: &Aid) -> Result<String, ErroComando> {
    let a = exigir(aid, "ONTCARD")?;
    Ok(format!("RTRV-ONTCARD::{a}::;"))
}

/// `ACT-USER::UID:CTAG::SENHA;` — o `ctag` é numérico e a senha nunca sai em log (quem chama
/// guarda a linha com cuidado; este módulo não registra nada).
pub fn act_user(uid: &str, ctag: u16, senha: &str) -> Result<String, ErroComando> {
    let uid = uid.trim();
    if uid.is_empty() || uid.contains([';', ':', '\n', '\r']) {
        return Err(ErroComando::ParametroInvalido("uid".into()));
    }
    if senha.is_empty() || senha.contains([';', '\n', '\r']) {
        return Err(ErroComando::ParametroInvalido("senha".into()));
    }
    Ok(format!("ACT-USER::{uid}:{ctag}::{senha};"))
}

/// Regra R1 em forma de código: recusa `::ALL::` em qualquer objeto que não seja `RTRV-ALM-ALL`.
pub fn recusar_varredura(linha: &str) -> Result<(), ErroComando> {
    let l = linha.trim();
    if l.contains("::ALL::") && !l.starts_with("RTRV-ALM-ALL") {
        return Err(ErroComando::VarreduraProibida(l.to_string()));
    }
    if l.contains('*') {
        return Err(ErroComando::VarreduraProibida(l.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constroi_comandos_com_evidencia() {
        let ont = Aid::parse("ONT-1-1-5-16-5").unwrap();
        assert_eq!(rtrv_ont(&ont).unwrap(), "RTRV-ONT::ONT-1-1-5-16-5::;");
        let pon = Aid::parse("PON-1-1-5-16").unwrap();
        assert_eq!(rtrv_pon(&pon).unwrap(), "RTRV-PON::PON-1-1-5-16::;");
        let card = Aid::parse("ONTCARD-1-1-5-16-5-1").unwrap();
        assert_eq!(rtrv_ontcard(&card).unwrap(), "RTRV-ONTCARD::ONTCARD-1-1-5-16-5-1::;");
        assert_eq!(rtrv_hdr(), "RTRV-HDR;");
        assert_eq!(RTRV_ALM_ALL, "RTRV-ALM-ALL::ALL:::MN,,NSA;");
    }

    #[test]
    fn objeto_errado_e_recusado() {
        let pon = Aid::parse("PON-1-1-5-16").unwrap();
        assert!(matches!(rtrv_ont(&pon), Err(ErroComando::ObjetoErrado { esperado: "ONT", .. })));
    }

    #[test]
    fn act_user_monta_e_valida() {
        assert_eq!(act_user("SUPERUSER", 1, "segredo").unwrap(), "ACT-USER::SUPERUSER:1::segredo;");
        assert!(act_user("SUPER;USER", 1, "x").is_err());
        assert!(act_user("U", 1, "se;nha").is_err());
    }

    #[test]
    fn r1_recusa_varredura_e_permite_alarme() {
        assert!(recusar_varredura("RTRV-ONT::ALL::;").is_err());
        assert!(recusar_varredura("RTRV-COND-PON::ALL:::NEWONT;").is_err());
        assert!(recusar_varredura("RTRV-ONT::ONT-1-1-5-16-*::;").is_err());
        assert!(recusar_varredura(RTRV_ALM_ALL).is_ok());
        assert!(recusar_varredura("RTRV-ONT::ONT-1-1-5-16-5::;").is_ok());
    }
}
