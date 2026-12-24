//! `CliTransport` — o adaptador A (Nokia 7360) sobre a CLI (telnet 23), servindo o contrato canônico.
//!
//! Cada operação usa **o comando medido** em 23/12/2026 e nada mais:
//! - `ListOnus { pon }` → `show equipment ont status pon 1/1/<slot>/<pon> xml`
//! - `GetOltInfo` → `show equipment slot`
//! - `ListProfiles { kind: Bandwidth | Line }` → `info configure qos profiles bandwidth|shaper flat`
//! - `GetProfile` → o mesmo comando de `ListProfiles`, filtrado pelo nome exato
//! - `GetOnuOptical { onu }` → `show equipment ont optics <rack>/<shelf>/<slot>/<pon>/<ont> xml`
//!
//! O resto devolve `NaoSuportado` (não se inventa comando). Sem `pon` no `ListOnus` também: listar
//! o OLT inteiro exigiria varrer PONs, o que a R1 recusa.

use crate::parse::{self, OntXml};
use crate::sessao::{ErroCli, SessaoCli};
use gpon_domain::ops::Module;
use gpon_transport::cmd::{CanonicalCmd, OrdemOnu, PonRef, SegmentoOnu};
use gpon_transport::error::TransportError;
use gpon_transport::cmd::ProfileKind;
use gpon_transport::result::{
    CanonicalResult, Olt, Onu, OnuEstado, OpticaOnu, PonPort, Profile, Source, Tecnologia,
};
use gpon_transport::{BoxFuture, OltId, SourceId, Transport};

/// Quantas portas PON cada placa `fglt-b` expõe, por rack/subrack.
///
/// Medido indiretamente, com duas fontes de disco: o LLD do 7360 FX (v15) configura
/// `configure pon interface 1/1/w/[1...16]` e as fixtures de 23/12/2026 têm `PON-1-1-5-16`
/// (slot 5, porta 16). O NE não tem comando medido que liste as portas PON — por isso a
/// lista sai da tabela de slots (`show equipment slot`) + este número, não de um comando novo.
pub const PON_POR_SLOT: u8 = 16;

/// Identidade da OLT que está atrás da sessão (vem do cadastro / do AMS, não do NE).
#[derive(Debug, Clone)]
pub struct CliConfig {
    pub fonte: SourceId,
    pub olt: OltId,
    pub rotulo_fonte: String,
    pub host: String,
    pub vendor: String,
    pub modelo: String,
    pub sw_version: String,
}

impl CliConfig {
    pub fn padrao(olt: &str, fonte: &str, host: &str) -> Self {
        Self {
            fonte: SourceId::novo(fonte),
            olt: OltId::novo(olt),
            rotulo_fonte: format!("NE {olt} ({host})"),
            host: host.to_string(),
            vendor: "Nokia".into(),
            modelo: "7360 ISAM FX".into(),
            sw_version: String::new(),
        }
    }
}

pub struct CliTransport {
    cfg: CliConfig,
    /// `Mutex` porque o contrato é `&self` (a UI pode chamar de várias telas) e a sessão é serial.
    sessao: std::sync::Mutex<Box<dyn SessaoCli>>,
}

impl CliTransport {
    pub fn novo(cfg: CliConfig, sessao: Box<dyn SessaoCli>) -> Self {
        Self { cfg, sessao: std::sync::Mutex::new(sessao) }
    }

    fn erro(&self, operacao: &'static str) -> TransportError {
        TransportError::NaoSuportado { modulo: self.module().tag().to_string(), operacao }
    }

    /// A OLT do cadastro. O NE não expõe identidade completa (serial, uptime, temperatura
    /// ficam vazios e a tela diz "não informado pelo NE" — nada é inventado).
    fn olt(&self) -> Olt {
        Olt {
            id: self.cfg.olt.clone(),
            fonte: self.cfg.fonte.clone(),
            vendor: self.cfg.vendor.clone(),
            modelo: self.cfg.modelo.clone(),
            serial: String::new(),
            ip: self.cfg.host.clone(),
            sw_version: self.cfg.sw_version.clone(),
            uptime_s: 0,
            slots: 0,
            temperatura_c: None,
        }
    }

    /// Portas PON a partir da tabela de slots: cada `lt:<rack>/<subrack>/<slot>` com `fglt-b`
    /// disponível expõe [`PON_POR_SLOT`] portas. `split_ratio`/`onus` ficam `0` = "o NE não
    /// informou agora" — contar ONU por PON exigiria uma consulta por PON (R1).
    fn pons_dos_slots(&self, slots: &[parse::Slot]) -> Vec<PonPort> {
        let mut out = Vec::new();
        for s in slots.iter().filter(|s| s.tipo == "fglt-b" && s.disponivel) {
            let Some((rack, subrack, slot)) = posicao_do_slot(&s.slot) else { continue };
            for porta in 1..=PON_POR_SLOT {
                out.push(PonPort {
                    olt: self.cfg.olt.clone(),
                    pon: PonRef::new(rack, subrack, slot, porta),
                    tecnologia: Tecnologia::Gpon,
                    admin_up: s.habilitado,
                    split_ratio: 0,
                    onus: 0,
                });
            }
        }
        out
    }

    pub fn executar(&self, cmd: &CanonicalCmd) -> Result<CanonicalResult, TransportError> {
        let mut sessao = self.sessao.lock().map_err(|_| TransportError::RespostaInvalida {
            esperado: "sessão de CLI livre",
            recebido: "mutex envenenado".into(),
        })?;
        let sessao = &mut **sessao;
        match cmd {
            CanonicalCmd::ListSources => Ok(CanonicalResult::Sources(vec![Source {
                id: self.cfg.fonte.clone(),
                rotulo: self.cfg.rotulo_fonte.clone(),
                host: self.cfg.host.clone(),
                protocolo: "telnet+cli".into(),
                credencial_ref: "cofre://nokia-cli".into(),
            }])),

            CanonicalCmd::ListOlts { .. } => {
                // O NE não tem listagem de OLT (evidência P em A): a fonte é UM NE cadastrado.
                // Devolver o cadastro é o que o contrato pede — inventar comando seria pior.
                Ok(CanonicalResult::Olts(vec![self.olt()]))
            }

            CanonicalCmd::GetOltInfo { .. } => {
                let texto = sessao.executar("show equipment slot").map_err(|e| self.de_cli(e))?;
                let slots = parse::parse_slots(&texto);
                Ok(CanonicalResult::Olt(Olt { slots: slots.len() as u16, ..self.olt() }))
            }

            CanonicalCmd::ListPonPorts { .. } => {
                let texto = sessao.executar("show equipment slot").map_err(|e| self.de_cli(e))?;
                Ok(CanonicalResult::PonPorts(self.pons_dos_slots(&parse::parse_slots(&texto))))
            }

            CanonicalCmd::ListOnus { pon, filtro, segmento, page, ordenar_por, .. } => {
                let Some(pon) = pon else {
                    return Err(self.erro("list_onus"));
                };
                let comando = format!(
                    "show equipment ont status pon {}/{}/{}/{} xml",
                    pon.rack, pon.subrack, pon.slot, pon.porta
                );
                let texto = sessao.executar(&comando).map_err(|e| self.de_cli(e))?;
                let onts = parse::parse_onts_xml(&texto).map_err(|e| {
                    TransportError::RespostaInvalida {
                        esperado: "xml do show equipment ont status pon",
                        recebido: e.to_string(),
                    }
                })?;
                let mut onus: Vec<Onu> = onts.iter().map(|o| self.onu(*pon, o)).collect();
                if let Some((rk, sr, sl, pt)) = pon_tuple(*pon) {
                    onus.retain(|o| {
                        (o.pon.rack, o.pon.subrack, o.pon.slot, o.pon.porta) == (rk, sr, sl, pt)
                    });
                }
                if let Some(f) = filtro {
                    let f = f.to_ascii_lowercase();
                    onus.retain(|o| {
                        o.sn.to_ascii_lowercase().contains(&f)
                            || o.nome.to_ascii_lowercase().contains(&f)
                            || o.descricao.to_ascii_lowercase().contains(&f)
                    });
                }
                onus.retain(|o| match segmento {
                    SegmentoOnu::Todas => true,
                    SegmentoOnu::Online => o.estado == OnuEstado::Online,
                    SegmentoOnu::Offline => o.estado != OnuEstado::Online,
                    SegmentoOnu::Los => o.estado == OnuEstado::Los,
                });
                match ordenar_por {
                    OrdemOnu::Sn => onus.sort_by(|a, b| a.sn.cmp(&b.sn)),
                    OrdemOnu::UltimaQueda => onus.sort_by(|a, b| b.ultima_queda.cmp(&a.ultima_queda)),
                }
                let total = onus.len();
                let itens: Vec<Onu> = onus
                    .into_iter()
                    .skip(page.offset)
                    .take(page.limit)
                    .collect();
                Ok(CanonicalResult::Onus { itens, total })
            }

            CanonicalCmd::ListProfiles { kind, .. } => {
                Ok(CanonicalResult::Profiles(self.perfis(sessao, *kind, cmd.id())?))
            }

            CanonicalCmd::GetProfile { kind, nome, .. } => self
                .perfis(sessao, *kind, cmd.id())?
                .into_iter()
                .find(|p| p.kind == *kind && p.nome == *nome)
                .map(CanonicalResult::Profile)
                .ok_or_else(|| TransportError::NaoEncontrado {
                    o_que: format!("perfil {}", kind.as_str()),
                    chave: nome.clone(),
                }),

            CanonicalCmd::GetOnuOptical { onu } => {
                // O id é validado ANTES de qualquer envio: o comando só leva números.
                let [rack, shelf, slot, pon, ont] = indices_da_onu(onu)?;
                let comando =
                    format!("show equipment ont optics {rack}/{shelf}/{slot}/{pon}/{ont} xml");
                let texto = sessao.executar(&comando).map_err(|e| self.de_cli(e))?;
                let o = parse::parse_optics_xml(&texto)
                    .map_err(|e| TransportError::RespostaInvalida {
                        esperado: "xml do show equipment ont optics",
                        recebido: e.to_string(),
                    })?
                    .ok_or_else(|| TransportError::FalhaDoNe {
                        mensagem: format!(
                            "o NE não devolveu óptica para {onu} (XML sem instance — típico de ONT offline)"
                        ),
                    })?;
                Ok(CanonicalResult::Optical(OpticaOnu {
                    ont_idx: o.ont_idx,
                    rx_dbm: o.rx_dbm,
                    tx_dbm: o.tx_dbm,
                    temperatura_c: o.temperatura_c,
                    tensao_v: o.tensao_v,
                    laser_bias: o.laser_bias,
                    olt_rx_dbm: o.olt_rx_dbm,
                }))
            }

            CanonicalCmd::ExportInventory { .. } => {
                // Export não tem comando único: exige PON. Até lá o contrato devolve o que o NE dá.
                Err(self.erro("export_inventory"))
            }
            // O id canônico vai no erro: é o que permite à tela dizer o motivo da recusa.
            _ => Err(self.erro(cmd.id())),
        }
    }

    /// Perfis de um tipo, pelo único comando medido (serve `list_profiles` e `get_profile`).
    fn perfis(
        &self,
        sessao: &mut dyn SessaoCli,
        kind: ProfileKind,
        operacao: &'static str,
    ) -> Result<Vec<Profile>, TransportError> {
        let comando = match kind {
            ProfileKind::Bandwidth => "info configure qos profiles bandwidth flat",
            ProfileKind::Line => "info configure qos profiles shaper flat",
            _ => return Err(self.erro(operacao)),
        };
        let texto = sessao.executar(comando).map_err(|e| self.de_cli(e))?;
        Ok(parse::parse_profiles(&texto)
            .into_iter()
            .map(|(nome, kind, taxa)| Profile {
                nome,
                kind,
                versao: taxa.map(|t| t.to_string()).unwrap_or_default(),
            })
            .collect())
    }

    fn de_cli(&self, e: ErroCli) -> TransportError {
        TransportError::Rede { mensagem: e.to_string() }
    }

    fn onu(&self, pon: PonRef, o: &OntXml) -> Onu {
        let estado = if o.oper_up {
            OnuEstado::Online
        } else if !o.admin_up {
            OnuEstado::Offline
        } else {
            OnuEstado::Los
        };
        Onu {
            id: OnuId::novo(format!("ont-{}-{}-{}-{}-{}", pon.rack, pon.subrack, pon.slot, pon.porta, o.ont)),
            olt: self.cfg.olt.clone(),
            pon,
            sn: o.sernum.clone(),
            mac: None,
            modelo_hw: String::new(),
            modelo_sw: String::new(),
            vendor: o.sernum.split(':').next().unwrap_or("").to_string(),
            nome: o.desc1.clone(),
            descricao: o.desc2.clone(),
            estado,
            distancia_m: o.distancia_m,
            ultima_queda: None,
            ultimo_up: None,
            motivo_queda: None,
        }
    }
}

fn pon_tuple(p: PonRef) -> Option<(u8, u8, u8, u8)> {
    Some((p.rack, p.subrack, p.slot, p.porta))
}

/// `ont-<rack>-<shelf>-<slot>-<pon>-<ont>` → os cinco índices. O prefixo aceita `ONT-` (é a
/// forma que o `get_onu` por TL1 devolve). Qualquer outra coisa é erro e nada vai ao NE.
fn indices_da_onu(onu: &OnuId) -> Result<[u8; 5], TransportError> {
    let invalido = || TransportError::RespostaInvalida {
        esperado: "id de ONU ont-<rack>-<shelf>-<slot>-<pon>-<ont>",
        recebido: onu.to_string(),
    };
    let partes: Vec<&str> = onu.as_str().split('-').collect();
    if partes.len() != 6 || !partes[0].eq_ignore_ascii_case("ont") {
        return Err(invalido());
    }
    let mut n = [0u8; 5];
    for (destino, parte) in n.iter_mut().zip(&partes[1..]) {
        *destino = parte.parse().map_err(|_| invalido())?;
    }
    Ok(n)
}

/// `lt:1/1/5` → `(1, 1, 5)`. Placa que não é `lt` (controladora, fant-f, vlt) não tem PON.
fn posicao_do_slot(slot: &str) -> Option<(u8, u8, u8)> {
    let (tipo, pos) = slot.split_once(':')?;
    if tipo != "lt" {
        return None;
    }
    let n: Vec<u8> = pos.split('/').filter_map(|x| x.parse().ok()).collect();
    match n.as_slice() {
        [r, sr, s] => Some((*r, *sr, *s)),
        _ => None,
    }
}

impl Transport for CliTransport {
    fn module(&self) -> Module {
        Module::A
    }

    fn exec(&self, cmd: CanonicalCmd) -> BoxFuture<'_, Result<CanonicalResult, TransportError>> {
        let r = self.executar(&cmd);
        Box::pin(async move { r })
    }
}

/// Import só para o alias de `OnuId` na assinatura do `onu()`.
use gpon_transport::OnuId;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessao::SessaoRoteirizada;
    use gpon_transport::testing::bloquear;

    const ONTS: &str = include_str!("../fixtures/ont_status_pon.xml");
    const SLOTS: &str = include_str!("../fixtures/slots.txt");
    const BW: &str = include_str!("../fixtures/qos_bandwidth.txt");
    const SH: &str = include_str!("../fixtures/qos_shaper.txt");

    fn transporte() -> CliTransport {
        let s = SessaoRoteirizada::nova(&[
            ("show equipment ont status pon", ONTS),
            ("show equipment slot", SLOTS),
            ("info configure qos profiles bandwidth", BW),
            ("info configure qos profiles shaper", SH),
        ]);
        CliTransport::novo(CliConfig::padrao("olt-7360-1", "lab-nokia-1", "10.0.0.11"), Box::new(s))
    }

    #[test]
    fn list_onus_da_pon_traz_as_11_onts() {
        let t = transporte();
        let r = bloquear(t.exec(CanonicalCmd::ListOnus {
            olt: OltId::novo("olt-7360-1"),
            pon: Some(PonRef::new(1, 1, 1, 1)),
            filtro: None,
            segmento: SegmentoOnu::Todas,
            page: gpon_transport::Page::primeira(100),
            ordenar_por: OrdemOnu::Sn,
        }))
        .expect("list_onus");
        match r {
            CanonicalResult::Onus { itens, total } => {
                assert_eq!(total, 11);
                assert_eq!(itens.len(), 11);
                assert!(itens.iter().all(|o| o.estado == OnuEstado::Online));
                assert_eq!(itens[0].distancia_m, Some(2000));
                assert!(itens.iter().any(|o| o.id.as_str() == "ont-1-1-1-1-125"));
            }
            outro => panic!("esperava Onus, veio {}", outro.tipo()),
        }
    }

    #[test]
    fn list_onus_sem_pon_e_recusado() {
        let t = transporte();
        let e = bloquear(t.exec(CanonicalCmd::ListOnus {
            olt: OltId::novo("olt-7360-1"),
            pon: None,
            filtro: None,
            segmento: SegmentoOnu::Todas,
            page: gpon_transport::Page::primeira(100),
            ordenar_por: OrdemOnu::Sn,
        }))
        .expect_err("sem pon o adaptador não varre");
        assert!(matches!(e, TransportError::NaoSuportado { .. }), "{e:?}");
    }

    #[test]
    fn perfis_de_banda_e_shaper() {
        let t = transporte();
        let bw = bloquear(t.exec(CanonicalCmd::ListProfiles {
            source: SourceId::novo("lab-nokia-1"),
            kind: ProfileKind::Bandwidth,
        }))
        .expect("bandwidth");
        let CanonicalResult::Profiles(p) = bw else { panic!("profiles") };
        assert_eq!(p.len(), 21);
        let sh = bloquear(t.exec(CanonicalCmd::ListProfiles {
            source: SourceId::novo("lab-nokia-1"),
            kind: ProfileKind::Line,
        }))
        .expect("shaper");
        let CanonicalResult::Profiles(p) = sh else { panic!("profiles") };
        assert_eq!(p.len(), 11);
        assert!(p.iter().all(|x| x.kind == ProfileKind::Line));
    }

    #[test]
    fn olt_info_conta_os_slots() {
        let t = transporte();
        let r = bloquear(t.exec(CanonicalCmd::GetOltInfo { olt: OltId::novo("olt-7360-1") })).expect("olt");
        let CanonicalResult::Olt(o) = r else { panic!("olt") };
        assert_eq!(o.slots, 13);
    }

    const OPTICS: &str = include_str!("../fixtures/optics.xml");

    /// Sessão que anota o que seria enviado ao socket, com o mesmo gate R1 da sessão real.
    struct Espia {
        resposta: String,
        pedidos: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl SessaoCli for Espia {
        fn executar(&mut self, comando: &str) -> Result<String, ErroCli> {
            crate::sessao::comando_permitido(comando)?;
            self.pedidos.lock().unwrap().push(comando.to_string());
            Ok(self.resposta.clone())
        }
    }

    fn optica(
        resposta: &str,
        id: &str,
    ) -> (Result<CanonicalResult, TransportError>, Vec<String>) {
        let pedidos = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let s = Espia { resposta: resposta.into(), pedidos: pedidos.clone() };
        let t = CliTransport::novo(
            CliConfig::padrao("olt-7360-1", "lab-nokia-1", "10.0.0.11"),
            Box::new(s),
        );
        let r = bloquear(t.exec(CanonicalCmd::GetOnuOptical { onu: OnuId::novo(id) }));
        let enviados = pedidos.lock().unwrap().clone();
        (r, enviados)
    }

    #[test]
    fn optica_manda_um_comando_medido_e_le_a_fixture() {
        for id in ["ont-1-1-5-16-5", "ONT-1-1-5-16-5"] {
            let (r, enviados) = optica(OPTICS, id);
            assert_eq!(enviados, ["show equipment ont optics 1/1/5/16/5 xml"]);
            let CanonicalResult::Optical(o) = r.expect("óptica") else { panic!("optical") };
            assert_eq!(o.ont_idx, "1/1/1/1/5"); // o que o NE (fixture) respondeu
            assert_eq!(o.rx_dbm, Some(-24.56));
            assert_eq!(o.tx_dbm, Some(2.344));
            assert_eq!(o.temperatura_c, Some(63.898));
            assert_eq!(o.tensao_v, Some(3.32));
            assert_eq!(o.laser_bias, Some(13098.0));
            assert_eq!(o.olt_rx_dbm, Some(-29.2));
        }
    }

    #[test]
    fn optica_sem_instance_e_erro_honesto() {
        let (r, _) = optica("<runtime-data></runtime-data>", "ont-1-1-5-16-5");
        let e = r.expect_err("sem instance não vira óptica vazia");
        assert!(matches!(e, TransportError::FalhaDoNe { .. }), "{e:?}");
        assert!(e.to_string().contains("não devolveu óptica"), "{e}");

        let (r, _) = optica("Error : instance does not exist", "ont-1-1-5-16-5");
        let e = r.expect_err("texto que não é xml");
        assert!(matches!(e, TransportError::RespostaInvalida { .. }), "{e:?}");
    }

    #[test]
    fn id_malformado_ou_com_wildcard_nao_chega_ao_socket() {
        for id in [
            "",
            "onu-1",
            "ont-1-1-5-16",
            "ont-1-1-5-16-5-9",
            "pon-1-1-5-16-5",
            "ont-1-1-5-16-*",
            "ont-1-1-5-16-all",
            "ont-1-1-5-16-999",
        ] {
            let (r, enviados) = optica(OPTICS, id);
            let e = r.expect_err(id);
            assert!(matches!(e, TransportError::RespostaInvalida { .. }), "{id}: {e:?}");
            assert!(enviados.is_empty(), "{id}: enviou {enviados:?}");
        }
    }

    #[test]
    fn gate_r1_vale_para_o_comando_de_optica() {
        use crate::sessao::comando_permitido;
        assert!(comando_permitido("show equipment ont optics 1/1/5/16/5 xml").is_ok());
        assert!(comando_permitido("show equipment ont optics 1/1/5/16/* xml").is_err());
    }

    #[test]
    fn get_profile_acha_pelo_nome_exato_ou_diz_que_nao_achou() {
        let t = transporte();
        let pedir = |kind, nome: &str| {
            bloquear(t.exec(CanonicalCmd::GetProfile {
                source: SourceId::novo("lab-nokia-1"),
                kind,
                nome: nome.into(),
            }))
        };
        let r = pedir(ProfileKind::Bandwidth, "HSI_1G_UP").expect("perfil existe");
        let CanonicalResult::Profile(p) = r else { panic!("profile") };
        assert_eq!((p.nome.as_str(), p.versao.as_str()), ("HSI_1G_UP", "1024000"));

        for nome in ["HSI_1G", "hsi_1g_up", "HSI_1G_DOWN"] {
            let e = pedir(ProfileKind::Bandwidth, nome).expect_err(nome);
            assert!(
                matches!(&e, TransportError::NaoEncontrado { chave, .. } if chave == nome),
                "{e:?}"
            );
        }

        let e = pedir(ProfileKind::Dba, "x").expect_err("tipo sem comando medido");
        assert!(
            matches!(e, TransportError::NaoSuportado { operacao: "get_profile", .. }),
            "{e:?}"
        );
    }

    #[test]
    fn operacao_sem_comando_medido_e_recusada() {
        let t = transporte();
        let e = bloquear(t.exec(CanonicalCmd::BuscarOnu {
            source: SourceId::novo("lab-nokia-1"),
            criterio: gpon_transport::CriterioBusca::Sn,
            valor: "ALCL:00000005".into(),
        }))
        .expect_err("find_onu_by_sn não tem comando único");
        assert!(matches!(e, TransportError::NaoSuportado { .. }), "{e:?}");
    }
}
