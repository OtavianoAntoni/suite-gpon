//! `ReplayTransport` — o "NE" de A (Nokia) sem rede: responde a partir de uma transcrição real.
//!
//! É o mesmo contrato [`gpon_transport::Transport`] que a UI já consome: trocar o replay por um
//! telnet 1023 de verdade é trocar a implementação, não o chamador.
//!
//! Só existe resposta para o que tem **evidência**: `GetOnu` (RTRV-ONT) e `ListAlarms`
//! (RTRV-ALM-ALL). O resto devolve `NaoSuportado` — não se inventa comando.

use crate::aid::Aid;
use crate::codec::{Corpo, Mensagem, Status};
use crate::comando;
use crate::erro;
use gpon_domain::ops::Module;
use gpon_transport::cmd::{CanonicalCmd, OltId, OnuId, PonRef};
use gpon_transport::error::TransportError;
use gpon_transport::result::{Alarm, CanonicalResult, Onu, OnuEstado, Severidade};
use gpon_transport::{BoxFuture, Transport};

pub struct ReplayTransport {
    modulo: Module,
    mensagens: Vec<Mensagem>,
}

impl ReplayTransport {
    pub fn novo(modulo: Module, transcricao: &str) -> Self {
        Self { modulo, mensagens: crate::codec::parse_lote(transcricao) }
    }

    pub fn mensagens(&self) -> &[Mensagem] {
        &self.mensagens
    }

    fn achar(&self, linha: &str) -> Result<&Mensagem, TransportError> {
        let alvo = normalizar(linha);
        self.mensagens
            .iter()
            .find(|m| m.eco().map(normalizar) == Some(alvo))
            .ok_or_else(|| TransportError::NaoEncontrado {
                o_que: "resposta no replay".to_string(),
                chave: linha.to_string(),
            })
    }

    fn exigir_complido(&self, m: &Mensagem, operacao: &'static str) -> Result<(), TransportError> {
        match m.status() {
            Some(Status::Complido) => Ok(()),
            Some(Status::Negado) => {
                let (codigo, texto) = match &m.corpo {
                    Corpo::Resposta { erro, .. } => {
                        erro.as_ref().map(|e| (e.codigo.clone(), e.texto.clone())).unwrap_or_default()
                    }
                    _ => Default::default(),
                };
                Err(erro::mapear(&codigo, &texto, self.modulo.tag(), operacao))
            }
            None => Err(TransportError::RespostaInvalida {
                esperado: "resposta COMPLD/DENY",
                recebido: "mensagem autônoma".to_string(),
            }),
        }
    }

    fn executar(&self, cmd: &CanonicalCmd) -> Result<CanonicalResult, TransportError> {
        match cmd {
            CanonicalCmd::GetOnu { onu } => {
                let aid = Aid::parse(onu.as_str()).map_err(|e| TransportError::RespostaInvalida {
                    esperado: "AID TL1 de ONT (ONT-rack-shelf-slot-pon-ont)",
                    recebido: e.to_string(),
                })?;
                let linha = comando::rtrv_ont(&aid).map_err(|e| TransportError::RespostaInvalida {
                    esperado: "RTRV-ONT com AID de ONT",
                    recebido: e.to_string(),
                })?;
                let m = self.achar(&linha)?;
                self.exigir_complido(m, cmd.id())?;
                let reg = m.registros().first().ok_or_else(|| TransportError::RespostaInvalida {
                    esperado: "registro da ONT",
                    recebido: linha.clone(),
                })?;
                Ok(CanonicalResult::Onu(parse_onu(reg, &m.cabecalho.sid)?))
            }
            CanonicalCmd::ListAlarms { .. } => {
                let m = self.achar(comando::RTRV_ALM_ALL)?;
                self.exigir_complido(m, cmd.id())?;
                Ok(CanonicalResult::Alarms(parse_alarmes(m.registros(), &m.cabecalho.sid)))
            }
            outro => Err(TransportError::NaoSuportado {
                modulo: self.modulo.tag().to_string(),
                operacao: outro.id(),
            }),
        }
    }
}

impl Transport for ReplayTransport {
    fn module(&self) -> Module {
        self.modulo
    }

    fn exec(&self, cmd: CanonicalCmd) -> BoxFuture<'_, Result<CanonicalResult, TransportError>> {
        let r = self.executar(&cmd);
        Box::pin(async move { r })
    }
}

fn normalizar(s: &str) -> &str {
    s.trim().trim_end_matches(';').trim()
}

/// Divide por `sep` respeitando aspas; resolve `\"`/`\\` dentro de aspas.
fn dividir_por(texto: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut aspas, mut esc) = (false, false);
    for c in texto.chars() {
        if esc {
            cur.push(c);
            esc = false;
            continue;
        }
        match c {
            '\\' => esc = true,
            '"' => {
                aspas = !aspas;
                cur.push(c);
            }
            x if x == sep && !aspas => {
                out.push(cur.clone());
                cur.clear();
            }
            x => cur.push(x),
        }
    }
    out.push(cur);
    out
}

fn pares(corpo: &str) -> Vec<(String, String)> {
    dividir_por(corpo, ',')
        .into_iter()
        .filter_map(|tok| {
            let (k, v) = tok.split_once('=')?;
            Some((k.trim().to_string(), v.trim().trim_matches('"').to_string()))
        })
        .collect()
}

/// Separa o corpo do estado final (`:IS-NR`) pelo último `:` fora de aspas.
fn dividir_estado(resto: &str) -> (&str, &str) {
    let (mut aspas, mut esc, mut idx) = (false, false, None);
    for (i, c) in resto.char_indices() {
        if esc {
            esc = false;
            continue;
        }
        match c {
            '\\' => esc = true,
            '"' => aspas = !aspas,
            ':' if !aspas => idx = Some(i),
            _ => {}
        }
    }
    match idx {
        Some(i) => (&resto[..i], resto[i + 1..].trim()),
        None => (resto, ""),
    }
}

pub(crate) fn parse_onu(reg: &str, sid: &str) -> Result<Onu, TransportError> {
    let invalida = |o: String| TransportError::RespostaInvalida {
        esperado: "registro de ONT (ONT-…::k=v,…:ESTADO)",
        recebido: o,
    };
    let (aid_txt, resto) = reg.split_once("::").ok_or_else(|| invalida(reg.to_string()))?;
    let aid = Aid::parse(aid_txt).map_err(|e| invalida(e.to_string()))?;
    let (corpo, estado_txt) = dividir_estado(resto);
    let campos = pares(corpo);
    let pegar = |k: &str| {
        campos.iter().find(|(c, _)| c == k).map(|(_, v)| v.clone()).unwrap_or_default()
    };

    let (rack, shelf, slot, pon) = aid.pon_tupla();
    Ok(Onu {
        id: OnuId::novo(aid.to_string()),
        olt: OltId::novo(sid),
        pon: PonRef::new(rack, shelf, slot, pon),
        sn: pegar("SERNUM"),
        mac: None,
        modelo_hw: pegar("EQUIPID"),
        modelo_sw: pegar("SWVERACT"),
        vendor: pegar("VENDORID"),
        nome: pegar("DESC1"),
        descricao: pegar("DESC2"),
        estado: match estado_txt {
            "IS-NR" => OnuEstado::Online,
            "OOS-NR" | "OOS-ANR" | "IS-ANR" => OnuEstado::Offline,
            _ => OnuEstado::Desconhecido,
        },
        distancia_m: None,
        ultima_queda: None,
        ultimo_up: None,
        motivo_queda: None,
    })
}

pub(crate) fn parse_alarmes(registros: &[String], sid: &str) -> Vec<Alarm> {
    registros
        .iter()
        .filter_map(|r| {
            let (antes, depois) = r.split_once(':')?;
            let mut cab = antes.splitn(2, ',');
            let aid = cab.next()?.trim().to_string();
            let campos = dividir_por(depois, ',');
            let sev = campos.first()?.trim().to_string();
            let cond = campos.get(1)?.trim().to_string();
            let data = campos.get(3).map(|s| s.trim().to_string()).unwrap_or_default();
            let hora = campos.get(4).map(|s| s.trim().to_string()).unwrap_or_default();
            let carimbo = format!("{data} {hora}").trim().to_string();
            let severidade = match sev.as_str() {
                "CR" => Severidade::Critica,
                "MJ" => Severidade::Maior,
                "MN" => Severidade::Menor,
                _ => Severidade::Info,
            };
            Some(Alarm {
                id: format!("{aid}:{cond}:{data}-{hora}"),
                severidade,
                ne: OltId::novo(sid),
                objeto: aid,
                tipo: cond,
                primeira: carimbo.clone(),
                ultima: carimbo,
                ack: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizar_ignora_ponto_e_virgula_do_eco() {
        assert_eq!(normalizar("RTRV-ONT::ONT-1-1-5-16-5::;"), "RTRV-ONT::ONT-1-1-5-16-5::");
    }
}
