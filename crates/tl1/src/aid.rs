//! AIDs TL1 da Nokia ISAM, com o formato **medido** em 22/12/2026 na OLT 7360 (R6.2.04sm).
//!
//! O AID do NE tem até 7 níveis separados por hífen (GR-833 diz até 6 campos de 20 chars; a
//! Nokia usa `<objeto>-<rack>-<shelf>-<slot>-<pon>[-<ont>[-<card>|-<slot-ont>-<porta>]]`).
//! Exemplos reais: `ONT-1-1-5-16-5`, `PON-1-1-5-16`, `ONTCARD-1-1-5-16-5-1`,
//! `ONTL2UNIQ-1-1-5-16-5-1-1-0`.
//!
//! `*` e `ALL` **não** são AID válido aqui: a varredura total está proibida (regra R1 do projeto).

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroAid {
    Vazio,
    ObjetoDesconhecido(String),
    NiveisDeMenos { objeto: &'static str, esperado: usize, veio: usize },
    NaoNumerico(String),
    VarreduraProibida(String),
}

impl fmt::Display for ErroAid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vazio => write!(f, "AID vazio"),
            Self::ObjetoDesconhecido(o) => write!(f, "objeto de AID desconhecido: {o}"),
            Self::NiveisDeMenos { objeto, esperado, veio } => write!(
                f,
                "AID de {objeto} precisa de {esperado} níveis e veio com {veio}"
            ),
            Self::NaoNumerico(v) => write!(f, "nível de AID não numérico: {v}"),
            Self::VarreduraProibida(v) => write!(
                f,
                "AID de varredura proibido (regra R1): {v} — use um alvo completo"
            ),
        }
    }
}

impl std::error::Error for ErroAid {}

/// AID tipado, só com os objetos que têm evidência de leitura (22/12/2026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Aid {
    /// `ONT-<rack>-<shelf>-<slot>-<pon>-<ont>` (5 níveis).
    Ont { rack: u8, shelf: u8, slot: u8, pon: u8, ont: u16 },
    /// `PON-<rack>-<shelf>-<slot>-<pon>` (4 níveis).
    Pon { rack: u8, shelf: u8, slot: u8, pon: u8 },
    /// `ONTCARD-<rack>-<shelf>-<slot>-<pon>-<ont>-<card>` (6 níveis).
    OntCard { rack: u8, shelf: u8, slot: u8, pon: u8, ont: u16, card: u8 },
    /// `ONTL2UNI-<rack>-<shelf>-<slot>-<pon>-<ont>-<slot-ont>-<porta>` (7 níveis).
    OntL2Uni {
        rack: u8,
        shelf: u8,
        slot: u8,
        pon: u8,
        ont: u16,
        slot_ont: u8,
        porta: u8,
    },
}

impl Aid {
    pub fn objeto(&self) -> &'static str {
        match self {
            Self::Ont { .. } => "ONT",
            Self::Pon { .. } => "PON",
            Self::OntCard { .. } => "ONTCARD",
            Self::OntL2Uni { .. } => "ONTL2UNI",
        }
    }

    /// Caminho físico `rack/shelf/slot/pon` de qualquer AID Nokia.
    pub fn pon_tupla(&self) -> (u8, u8, u8, u8) {
        match *self {
            Self::Ont { rack, shelf, slot, pon, .. }
            | Self::Pon { rack, shelf, slot, pon }
            | Self::OntCard { rack, shelf, slot, pon, .. }
            | Self::OntL2Uni { rack, shelf, slot, pon, .. } => (rack, shelf, slot, pon),
        }
    }

    pub fn parse(texto: &str) -> Result<Aid, ErroAid> {
        let t = texto.trim();
        if t.is_empty() {
            return Err(ErroAid::Vazio);
        }
        if t.contains('*') || t.eq_ignore_ascii_case("ALL") {
            return Err(ErroAid::VarreduraProibida(t.to_string()));
        }
        let partes: Vec<&str> = t.split('-').collect();
        let objeto = partes[0];
        let nums: Vec<u8> = partes[1..]
            .iter()
            .map(|p| p.parse::<u8>().map_err(|_| ErroAid::NaoNumerico(p.to_string())))
            .collect::<Result<_, _>>()?;

        let faltam = |esperado: usize| ErroAid::NiveisDeMenos {
            objeto: match objeto {
                "ONT" => "ONT",
                "PON" => "PON",
                "ONTCARD" => "ONTCARD",
                "ONTL2UNI" => "ONTL2UNI",
                _ => "?",
            },
            esperado,
            veio: nums.len(),
        };

        match objeto {
            "ONT" => {
                if nums.len() != 5 {
                    return Err(faltam(5));
                }
                Ok(Aid::Ont {
                    rack: nums[0],
                    shelf: nums[1],
                    slot: nums[2],
                    pon: nums[3],
                    ont: nums[4] as u16,
                })
            }
            "PON" => {
                if nums.len() != 4 {
                    return Err(faltam(4));
                }
                Ok(Aid::Pon {
                    rack: nums[0],
                    shelf: nums[1],
                    slot: nums[2],
                    pon: nums[3],
                })
            }
            "ONTCARD" => {
                if nums.len() != 6 {
                    return Err(faltam(6));
                }
                Ok(Aid::OntCard {
                    rack: nums[0],
                    shelf: nums[1],
                    slot: nums[2],
                    pon: nums[3],
                    ont: nums[4] as u16,
                    card: nums[5],
                })
            }
            "ONTL2UNI" => {
                if nums.len() != 7 {
                    return Err(faltam(7));
                }
                Ok(Aid::OntL2Uni {
                    rack: nums[0],
                    shelf: nums[1],
                    slot: nums[2],
                    pon: nums[3],
                    ont: nums[4] as u16,
                    slot_ont: nums[5],
                    porta: nums[6],
                })
            }
            outro => Err(ErroAid::ObjetoDesconhecido(outro.to_string())),
        }
    }
}

impl fmt::Display for Aid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Ont { rack, shelf, slot, pon, ont } => {
                write!(f, "ONT-{rack}-{shelf}-{slot}-{pon}-{ont}")
            }
            Self::Pon { rack, shelf, slot, pon } => write!(f, "PON-{rack}-{shelf}-{slot}-{pon}"),
            Self::OntCard { rack, shelf, slot, pon, ont, card } => {
                write!(f, "ONTCARD-{rack}-{shelf}-{slot}-{pon}-{ont}-{card}")
            }
            Self::OntL2Uni { rack, shelf, slot, pon, ont, slot_ont, porta } => write!(
                f,
                "ONTL2UNI-{rack}-{shelf}-{slot}-{pon}-{ont}-{slot_ont}-{porta}"
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aid_ont_ida_e_volta() {
        let a = Aid::parse("ONT-1-1-5-16-5").unwrap();
        assert!(matches!(a, Aid::Ont { rack: 1, shelf: 1, slot: 5, pon: 16, ont: 5 }));
        assert_eq!(a.to_string(), "ONT-1-1-5-16-5");
        assert_eq!(a.pon_tupla(), (1, 1, 5, 16));
    }

    #[test]
    fn aid_ont_com_menos_niveis_falha() {
        assert!(matches!(
            Aid::parse("ONT-1-1-5-16"),
            Err(ErroAid::NiveisDeMenos { objeto: "ONT", esperado: 5, veio: 4 })
        ));
    }

    #[test]
    fn aid_proibe_varredura() {
        assert!(matches!(Aid::parse("ONT-1-1-5-16-*"), Err(ErroAid::VarreduraProibida(_))));
        assert!(matches!(Aid::parse("ALL"), Err(ErroAid::VarreduraProibida(_))));
    }

    #[test]
    fn outros_objetos_comprovados() {
        assert_eq!(Aid::parse("PON-1-1-5-16").unwrap().to_string(), "PON-1-1-5-16");
        assert_eq!(
            Aid::parse("ONTCARD-1-1-5-16-5-1").unwrap().to_string(),
            "ONTCARD-1-1-5-16-5-1"
        );
        assert_eq!(
            Aid::parse("ONTL2UNIQ-1-1-5-16-5-1-1-0").unwrap_err(),
            ErroAid::ObjetoDesconhecido("ONTL2UNIQ".to_string())
        );
    }
}
