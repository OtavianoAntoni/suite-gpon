//! `AdaptadorA` — o módulo A completo: **CLI (telnet 23)** para listar e **TL1 (telnet 1023)**
//! para o que só o TL1 responde. É o "um canal por operação" da decisão de 23/12/2026.
//!
//! | Operação | Canal |
//! |---|---|
//! | `list_sources`, `list_olts`, `get_olt_info`, `list_pon_ports`, `list_onus`, `list_profiles`, `get_profile`, `get_onu_optical`, dados operacionais (com a ficha), `get_performance` (TC, intervalo corrente), `find_onu_by_sn` (só SN) | CLI |
//! | `get_onu`, `list_alarms` | TL1 |
//! | o resto | `NaoSuportado` (os dois canais recusam; não se inventa comando) |
//!
//! Se a fonte foi cadastrada sem credencial TL1, `get_onu`/`list_alarms` devolvem `NaoSuportado`
//! — a tela diz que a operação não é atendida, em vez de cair num comando sem evidência.

use crate::transport::CliTransport;
use gpon_domain::ops::Module;
use gpon_tl1::transport::Tl1Transport;
use gpon_transport::cmd::CanonicalCmd;
use gpon_transport::error::TransportError;
use gpon_transport::result::CanonicalResult;
use gpon_transport::{BoxFuture, Transport};

pub struct AdaptadorA {
    cli: CliTransport,
    tl1: Option<Tl1Transport>,
}

impl AdaptadorA {
    pub fn novo(cli: CliTransport, tl1: Option<Tl1Transport>) -> Self {
        Self { cli, tl1 }
    }

    /// O que vai para a sessão TL1 (o resto é CLI).
    fn eh_tl1(cmd: &CanonicalCmd) -> bool {
        matches!(cmd, CanonicalCmd::GetOnu { .. } | CanonicalCmd::ListAlarms { .. })
    }

    pub fn executar(&self, cmd: &CanonicalCmd) -> Result<CanonicalResult, TransportError> {
        if Self::eh_tl1(cmd) {
            return match &self.tl1 {
                Some(t) => t.executar(cmd),
                None => Err(TransportError::NaoSuportado {
                    modulo: self.module().tag().to_string(),
                    operacao: cmd.id(),
                }),
            };
        }
        self.cli.executar(cmd)
    }
}

impl Transport for AdaptadorA {
    fn module(&self) -> Module {
        Module::A
    }

    fn exec(&self, cmd: CanonicalCmd) -> BoxFuture<'_, Result<CanonicalResult, TransportError>> {
        let r = self.executar(&cmd);
        Box::pin(async move { r })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessao::SessaoRoteirizada;
    use crate::transport::CliConfig;
    use gpon_tl1::sessao::SessaoTl1Roteirizada;
    use gpon_tl1::transport::Tl1Config;
    use gpon_transport::cmd::{OltId, OnuId, PonRef, ProfileKind, SourceId};
    use gpon_transport::testing::bloquear;

    const ONTS: &str = include_str!("../fixtures/ont_status_pon.xml");
    const SLOTS: &str = include_str!("../fixtures/slots.txt");
    const RTRV_ONT: &str = include_str!("../../tl1/tests/fixtures/rtrv_ont.txt");
    const RTRV_ALM: &str = include_str!("../../tl1/tests/fixtures/rtrv_alm_all.txt");

    fn adaptador(com_tl1: bool) -> AdaptadorA {
        let cli = CliTransport::novo(
            CliConfig::padrao("olt-7360-1", "lab-nokia-1", "10.0.0.11"),
            Box::new(SessaoRoteirizada::nova(&[
                ("show equipment ont status pon", ONTS),
                ("show equipment slot", SLOTS),
            ])),
        );
        let tl1 = com_tl1.then(|| {
            Tl1Transport::novo(
                Tl1Config::novo("lab-nokia-1", "olt-7360-1", "10.0.0.11"),
                Box::new(SessaoTl1Roteirizada::nova(&[
                    ("RTRV-ONT::ONT-1-1-1-1-1::;", RTRV_ONT),
                    ("RTRV-ALM-ALL", RTRV_ALM),
                ])),
            )
        });
        AdaptadorA::novo(cli, tl1)
    }

    #[test]
    fn listar_onus_e_perfis_vai_pelo_cli() {
        let a = adaptador(true);
        let r = bloquear(a.exec(CanonicalCmd::ListOnus {
            olt: OltId::novo("olt-7360-1"),
            pon: Some(PonRef::new(1, 1, 1, 1)),
            filtro: None,
            segmento: gpon_transport::SegmentoOnu::Todas,
            page: gpon_transport::Page::primeira(100),
            ordenar_por: gpon_transport::OrdemOnu::Sn,
        }))
        .unwrap();
        let CanonicalResult::Onus { total, .. } = r else { panic!("esperava Onus") };
        assert_eq!(total, 11);

        let perfis = bloquear(a.exec(CanonicalCmd::ListProfiles {
            source: SourceId::novo("lab-nokia-1"),
            kind: ProfileKind::Bandwidth,
        }))
        .expect_err("o fixture do adaptador não tem perfis roteirizados");
        assert!(perfis.to_string().contains("sessão"), "{perfis}");
    }

    #[test]
    fn pon_ports_saem_da_tabela_de_slots() {
        let a = adaptador(false);
        let r = bloquear(a.exec(CanonicalCmd::ListPonPorts { olt: OltId::novo("olt-7360-1") })).unwrap();
        let CanonicalResult::PonPorts(p) = r else { panic!("esperava PonPorts") };
        assert_eq!(p.len(), 8 * 16, "8 slots fglt-b × 16 portas (LLD 7360 FX v15)");
        assert!(p.iter().all(|x| x.tecnologia == gpon_transport::Tecnologia::Gpon));
        assert!(p.iter().any(|x| x.pon == PonRef::new(1, 1, 8, 16)));
        assert!(!p.iter().any(|x| x.pon.slot == 0), "controladora não vira PON");
    }

    #[test]
    fn sem_tl1_as_operacoes_do_tl1_degradam_para_nao_suportado() {
        let a = adaptador(false);
        let e = bloquear(a.exec(CanonicalCmd::GetOnu { onu: OnuId::novo("ont-1-1-1-1-1") })).unwrap_err();
        assert!(matches!(e, TransportError::NaoSuportado { .. }), "{e:?}");
    }

    #[test]
    fn listar_olts_devolve_o_ne_cadastrado() {
        let a = adaptador(true);
        let r = bloquear(a.exec(CanonicalCmd::ListOlts { source: SourceId::novo("lab-nokia-1") })).unwrap();
        let CanonicalResult::Olts(v) = r else { panic!("esperava Olts") };
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].id.as_str(), "olt-7360-1");
    }
}
