//! `Tl1Transport` — `get_onu` e `list_alarms` sobre a **sessão TL1 viva** (telnet 1023).
//!
//! Só os dois comandos com evidência de `COMPLD` numa OLT 7360 aparecem aqui:
//! `RTRV-ONT::ONT-…::;` (exige `ACT-USER`) e `RTRV-ALM-ALL::ALL:::MN,,NSA;` (exceção medida da R1).
//! Qualquer outra operação devolve `NaoSuportado` — não se inventa comando.

use crate::aid::Aid;
use crate::codec::{parse_lote, Corpo, Status};
use crate::comando;
use crate::erro;
use crate::replay::{parse_alarmes, parse_onu};
use crate::sessao::{resposta_para, SessaoTl1};
use gpon_domain::ops::Module;
use gpon_transport::cmd::{CanonicalCmd, OltId, OnuId};
use gpon_transport::error::TransportError;
use gpon_transport::result::CanonicalResult;
use gpon_transport::{BoxFuture, SourceId, Transport};
use std::sync::Mutex;

/// Identidade da OLT atrás da sessão TL1 (cadastro do analista, não vem do NE).
#[derive(Debug, Clone)]
pub struct Tl1Config {
    pub fonte: SourceId,
    pub olt: OltId,
    pub host: String,
}

impl Tl1Config {
    pub fn novo(fonte: &str, olt: &str, host: &str) -> Self {
        Self {
            fonte: SourceId::novo(fonte),
            olt: OltId::novo(olt),
            host: host.to_string(),
        }
    }
}

pub struct Tl1Transport {
    cfg: Tl1Config,
    /// `Mutex` porque o contrato é `&self` e a sessão TL1 é serial.
    sessao: Mutex<Box<dyn SessaoTl1>>,
}

impl Tl1Transport {
    pub fn novo(cfg: Tl1Config, sessao: Box<dyn SessaoTl1>) -> Self {
        Self { cfg, sessao: Mutex::new(sessao) }
    }

    pub fn host(&self) -> &str {
        &self.cfg.host
    }

    /// Encerra a sessão TL1 (`LOGOFF;`) — chamar antes de descartar o transporte.
    pub fn encerrar(&self) {
        if let Ok(mut s) = self.sessao.lock() {
            s.encerrar();
        }
    }

    fn sessao(&self) -> Result<std::sync::MutexGuard<'_, Box<dyn SessaoTl1>>, TransportError> {
        self.sessao.lock().map_err(|_| TransportError::RespostaInvalida {
            esperado: "sessão TL1 livre",
            recebido: "mutex envenenado".into(),
        })
    }

    /// Envia a linha e devolve as mensagens da resposta cujo eco começa com `prefixo`.
    fn conversar(
        &self,
        linha: &str,
        prefixo: &str,
        operacao: &'static str,
    ) -> Result<(Vec<String>, String), TransportError> {
        // 1 nova tentativa só quando a resposta não é reconhecível: o terminal TL1 às vezes
        // descarta a linha se um alarme autônomo chega no mesmo instante (medido 23/12).
        let mut bruto = String::new();
        for tentativa in 0..2 {
            bruto = {
                let mut s = self.sessao()?;
                s.executar(linha).map_err(|e| TransportError::Rede { mensagem: e.to_string() })?
            };
            if resposta_para(&parse_lote(&bruto), prefixo).is_some() {
                break;
            }
            if tentativa == 0 {
                eprintln!("[tl1] resposta não reconhecível para '{linha}'; repetindo a leitura uma vez");
            }
        }
        if std::env::var("NOKIA_TL1_DEBUG").is_ok() {
            let n = bruto.chars().count();
            let ini: String = bruto.chars().take(160).collect();
            let fim: String = bruto.chars().skip(n.saturating_sub(240)).collect();
            eprintln!("[debug tl1] inicio={ini:?}");
            eprintln!("[debug tl1] fim={fim:?}");
        }
        let ms = parse_lote(&bruto);
        let m = resposta_para(&ms, prefixo).ok_or_else(|| TransportError::RespostaInvalida {
            esperado: "resposta TL1 (M <ctag> COMPLD/DENY) com eco do comando",
            recebido: bruto.chars().take(200).collect(),
        })?;
        match m.status() {
            Some(Status::Complido) => {
                Ok((m.registros().to_vec(), m.cabecalho.sid.clone()))
            }
            Some(Status::Negado) => {
                let (codigo, texto) = match &m.corpo {
                    Corpo::Resposta { erro, .. } => erro
                        .as_ref()
                        .map(|e| (e.codigo.clone(), e.texto.clone()))
                        .unwrap_or_default(),
                    _ => Default::default(),
                };
                Err(erro::mapear(&codigo, &texto, "A", operacao))
            }
            None => Err(TransportError::RespostaInvalida {
                esperado: "status TL1",
                recebido: "mensagem sem COMPLD/DENY".into(),
            }),
        }
    }

    pub fn executar(&self, cmd: &CanonicalCmd) -> Result<CanonicalResult, TransportError> {
        match cmd {
            CanonicalCmd::GetOnu { onu } => {
                let aid = aid_de_id(onu.as_str())?;
                let linha = comando::rtrv_ont(&aid).map_err(|e| TransportError::RespostaInvalida {
                    esperado: "RTRV-ONT com AID de ONT",
                    recebido: e.to_string(),
                })?;
                let (registros, sid) = self.conversar(&linha, "RTRV-ONT", cmd.id())?;
                let reg = registros.first().ok_or_else(|| TransportError::RespostaInvalida {
                    esperado: "registro da ONT",
                    recebido: linha.clone(),
                })?;
                let mut o = parse_onu(reg, &sid)?;
                o.id = OnuId::novo(id_de_onu(&aid));
                o.olt = self.cfg.olt.clone();
                Ok(CanonicalResult::Onu(o))
            }

            CanonicalCmd::ListAlarms { .. } => {
                let (registros, sid) = self.conversar(comando::RTRV_ALM_ALL, "RTRV-ALM-ALL", cmd.id())?;
                Ok(CanonicalResult::Alarms(parse_alarmes(&registros, &sid)))
            }

            outro => Err(TransportError::NaoSuportado {
                modulo: self.module().tag().to_string(),
                operacao: outro.id(),
            }),
        }
    }
}

impl Transport for Tl1Transport {
    fn module(&self) -> Module {
        Module::A
    }

    fn exec(&self, cmd: CanonicalCmd) -> BoxFuture<'_, Result<CanonicalResult, TransportError>> {
        let r = self.executar(&cmd);
        Box::pin(async move { r })
    }
}

/// Id canônico da ONU no adaptador A ao vivo: `ont-<rack>-<shelf>-<slot>-<pon>-<ont>`.
///
/// É o mesmo id que o `CliTransport` gera ao listar a PON — sem isso a tela abriria a ONU
/// pelo CLI e o `get_onu` (TL1) receberia um id de outro formato.
pub fn id_de_onu(aid: &Aid) -> String {
    match *aid {
        Aid::Ont { rack, shelf, slot, pon, ont } => {
            format!("ont-{rack}-{shelf}-{slot}-{pon}-{ont}")
        }
        outro => outro.to_string().to_ascii_lowercase(),
    }
}

/// Aceita o id canônico (`ont-1-1-5-16-5`) ou o AID (`ONT-1-1-5-16-5`) e devolve o AID tipado.
fn aid_de_id(id: &str) -> Result<Aid, TransportError> {
    let t = id.trim();
    let cand = match t.get(..4) {
        Some(p) if p.eq_ignore_ascii_case("ont-") => format!("ONT-{}", &t[4..]),
        _ => t.to_string(),
    };
    let aid = Aid::parse(&cand).map_err(|e| TransportError::RespostaInvalida {
        esperado: "id de ONT (ont-r-s-slot-pon-ont) ou AID TL1 (ONT-r-s-slot-pon-ont)",
        recebido: e.to_string(),
    })?;
    match aid {
        Aid::Ont { .. } => Ok(aid),
        outro => Err(TransportError::RespostaInvalida {
            esperado: "AID de ONT",
            recebido: format!("objeto {} não é ONT", outro.objeto()),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessao::SessaoTl1Roteirizada;
    use gpon_transport::testing::bloquear;

    const RTRV_ONT: &str = include_str!("../tests/fixtures/rtrv_ont.txt");
    const RTRV_ALM: &str = include_str!("../tests/fixtures/rtrv_alm_all.txt");

    fn transporte() -> Tl1Transport {
        let s = SessaoTl1Roteirizada::nova(&[
            ("RTRV-ONT::ONT-1-1-5-16-5::;", RTRV_ONT),
            ("RTRV-ALM-ALL", RTRV_ALM),
        ]);
        Tl1Transport::novo(Tl1Config::novo("lab-nokia-1", "olt-7360-1", "10.0.0.11"), Box::new(s))
    }

    #[test]
    fn get_onu_por_id_canonico_vem_do_tl1() {
        let t = transporte();
        let r = bloquear(t.exec(CanonicalCmd::GetOnu { onu: OnuId::novo("ont-1-1-5-16-5") })).unwrap();
        let CanonicalResult::Onu(o) = r else { panic!("esperava Onu") };
        assert_eq!(o.id.as_str(), "ont-1-1-5-16-5");
        assert_eq!(o.olt.as_str(), "olt-7360-1", "a OLT vem do cadastro da fonte, não do SID");
        assert_eq!(o.pon.to_string(), "1/1/5/16");
        assert_eq!(o.sn, "ALCL00000000");
        assert_eq!(o.nome, "CLIENTE EXEMPLO");
    }

    #[test]
    fn get_onu_aceita_aid_em_maiuscula() {
        let t = transporte();
        let r = bloquear(t.exec(CanonicalCmd::GetOnu { onu: OnuId::novo("ONT-1-1-5-16-5") })).unwrap();
        let CanonicalResult::Onu(o) = r else { panic!("esperava Onu") };
        assert_eq!(o.id.as_str(), "ont-1-1-5-16-5");
    }

    #[test]
    fn list_alarms_vem_do_tl1() {
        let t = transporte();
        let r = bloquear(t.exec(CanonicalCmd::ListAlarms {
            source: SourceId::novo("lab-nokia-1"),
            filtro: None,
        }))
        .unwrap();
        let CanonicalResult::Alarms(a) = r else { panic!("esperava Alarms") };
        assert_eq!(a.len(), 3);
        assert_eq!(a[0].tipo, "NEWONT");
    }

    #[test]
    fn id_invalido_e_recusado_antes_de_falar_com_o_ne() {
        let t = transporte();
        let e = bloquear(t.exec(CanonicalCmd::GetOnu { onu: OnuId::novo("PON-1-1-5-16") })).unwrap_err();
        assert!(matches!(e, TransportError::RespostaInvalida { .. }), "{e:?}");
    }

    #[test]
    fn list_onus_nao_e_do_tl1() {
        let t = transporte();
        let e = bloquear(t.exec(CanonicalCmd::ListOnus {
            olt: OltId::novo("olt-7360-1"),
            pon: None,
            filtro: None,
            segmento: gpon_transport::SegmentoOnu::Todas,
            page: gpon_transport::Page::primeira(10),
            ordenar_por: gpon_transport::OrdemOnu::Sn,
        }))
        .unwrap_err();
        assert!(matches!(e, TransportError::NaoSuportado { .. }), "{e:?}");
    }
}
