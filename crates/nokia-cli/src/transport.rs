//! `CliTransport` — o adaptador A (Nokia 7360) sobre a CLI (telnet 23), servindo o contrato canônico.
//!
//! Cada operação usa **o comando medido** em 23/12/2026 e nada mais:
//! - `ListOnus { pon }` → `show equipment ont status pon 1/1/<slot>/<pon> xml`
//! - `GetOltInfo` → `show equipment slot`
//! - `ListProfiles { kind: Bandwidth | Line }` → `info configure qos profiles bandwidth|shaper flat`
//! - `GetProfile` → o mesmo comando de `ListProfiles`, filtrado pelo nome exato
//! - `GetOnuOptical { onu }` → `show equipment ont optics <rack>/<shelf>/<slot>/<pon>/<ont> xml`
//! - `GetOnuOperationalData { onu }` → `show equipment ont operational-data <aid>` e, do mesmo AID,
//!   `show equipment ont interface <aid> detail` + `info configure equipment ont interface <aid> flat`
//!   (a ficha; 24/12/2026). Três comandos, um por vez.
//! - `BuscarOnu` por **SN** → `show equipment ont index sn:<FABR:serial>` + a PON do AID achado
//!
//! O resto devolve `NaoSuportado` (não se inventa comando). Sem `pon` no `ListOnus` também: listar
//! o OLT inteiro exigiria varrer PONs, o que a R1 recusa.

use crate::parse::{self, OntXml};
use crate::sessao::{ErroCli, SessaoCli};
use gpon_domain::ops::Module;
use gpon_transport::cmd::{CanonicalCmd, CriterioBusca, OrdemOnu, PonRef, SegmentoOnu};
use gpon_transport::error::TransportError;
use gpon_transport::cmd::ProfileKind;
use gpon_transport::result::{
    CanonicalResult, FichaOnu, Olt, Onu, OnuEstado, OpticaOnu, PonPort, Profile, Source, Tecnologia,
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
                let onts = self.onts_da_pon(sessao, *pon)?;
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

            CanonicalCmd::GetOnuOperationalData { onu } => {
                let [rack, shelf, slot, pon, ont] = indices_da_onu(onu)?;
                let aid = format!("{rack}/{shelf}/{slot}/{pon}/{ont}");
                let comando = format!("show equipment ont operational-data {aid}");
                let texto = sessao.executar(&comando).map_err(|e| self.de_cli(e))?;
                let mut dados = parse::parse_operational_data(&texto, &aid)
                    .map_err(|e| TransportError::RespostaInvalida {
                        esperado: "tabela do show equipment ont operational-data",
                        recebido: e.to_string(),
                    })?
                    .ok_or_else(|| TransportError::FalhaDoNe {
                        mensagem: format!("o NE não devolveu dados operacionais para {onu}"),
                    })?;
                (dados.ficha, dados.aviso_ficha) = ficha_da_onu(sessao, &aid);
                Ok(CanonicalResult::Operational(dados))
            }

            CanonicalCmd::GetPerformance { onu } => {
                let [rack, shelf, slot, pon, ont] = indices_da_onu(onu)?;
                let aid = format!("{rack}/{shelf}/{slot}/{pon}/{ont}");
                let comando =
                    format!("show equipment ont tc-layer ont-side current-interval {aid}");
                let texto = sessao.executar(&comando).map_err(|e| self.de_cli(e))?;
                parse::parse_tc_current_interval(&texto, &aid)
                    .map_err(|e| TransportError::RespostaInvalida {
                        esperado: "tabela do show equipment ont tc-layer",
                        recebido: e.to_string(),
                    })?
                    .map(CanonicalResult::Performance)
                    .ok_or_else(|| TransportError::FalhaDoNe {
                        mensagem: format!("o NE não devolveu contadores TC para {onu}"),
                    })
            }

            // Só SN: alias/descrição não tem comando medido no NE (vive no AMS).
            CanonicalCmd::BuscarOnu { criterio: CriterioBusca::Sn, valor, .. } => {
                self.buscar_por_sn(sessao, valor)
            }

            CanonicalCmd::ExportInventory { .. } => {
                // Export não tem comando único: exige PON. Até lá o contrato devolve o que o NE dá.
                Err(self.erro("export_inventory"))
            }
            // O id canônico vai no erro: é o que permite à tela dizer o motivo da recusa.
            _ => Err(self.erro(cmd.id())),
        }
    }

    /// ONTs de **uma** PON (serve `list_onus` e a busca por serial).
    fn onts_da_pon(
        &self,
        sessao: &mut dyn SessaoCli,
        pon: PonRef,
    ) -> Result<Vec<OntXml>, TransportError> {
        let comando = format!(
            "show equipment ont status pon {}/{}/{}/{} xml",
            pon.rack, pon.subrack, pon.slot, pon.porta
        );
        let texto = sessao.executar(&comando).map_err(|e| self.de_cli(e))?;
        parse::parse_onts_xml(&texto).map_err(|e| TransportError::RespostaInvalida {
            esperado: "xml do show equipment ont status pon",
            recebido: e.to_string(),
        })
    }

    /// `find_onu_by_sn`: dois comandos, o índice do serial e a PON do AID achado (R1).
    fn buscar_por_sn(
        &self,
        sessao: &mut dyn SessaoCli,
        valor: &str,
    ) -> Result<CanonicalResult, TransportError> {
        let serial = serial_para_busca(valor)?;
        let texto = sessao
            .executar(&format!("show equipment ont index sn:{serial}"))
            .map_err(|e| self.de_cli(e))?;
        let invalida = |recebido: String| TransportError::RespostaInvalida {
            esperado: "tabela do show equipment ont index",
            recebido,
        };
        let achados =
            parse::parse_ont_index(&texto, &serial).map_err(|e| invalida(e.to_string()))?;
        let aid = match achados.as_slice() {
            [] => {
                return Err(TransportError::NaoEncontrado {
                    o_que: "ONU com SN".into(),
                    chave: serial,
                })
            }
            [aid] => aid,
            varios => {
                return Err(TransportError::FalhaDoNe {
                    mensagem: format!(
                        "o serial {serial} aparece em {} posições: {}",
                        varios.len(),
                        varios.join(", ")
                    ),
                })
            }
        };
        let id = OnuId::novo(format!("ont-{}", aid.replace('/', "-")));
        let [rack, shelf, slot, porta, ont] =
            indices_da_onu(&id).map_err(|_| invalida(format!("ont-idx {aid:?}")))?;
        let pon = PonRef::new(rack, shelf, slot, porta);
        let onts = self.onts_da_pon(sessao, pon)?;
        if let Some(o) = onts.iter().find(|o| o.ont == ont) {
            return Ok(CanonicalResult::Onu(self.onu(pon, o)));
        }
        Ok(CanonicalResult::OnuParcial {
            onu: Onu {
                id,
                olt: self.cfg.olt.clone(),
                pon,
                vendor: serial.split(':').next().unwrap_or("").to_string(),
                sn: serial,
                mac: None,
                modelo_hw: String::new(),
                modelo_sw: String::new(),
                nome: String::new(),
                descricao: String::new(),
                estado: OnuEstado::Desconhecido,
                distancia_m: None,
                ultima_queda: None,
                ultimo_up: None,
                motivo_queda: None,
            },
            aviso: format!(
                "o índice do NE aponta {aid}, mas a listagem da PON não trouxe essa ONT: \
                 estado, nome e distância não informados"
            ),
        })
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

/// Ficha de **um** AID. Melhor esforço: o que falhar vira aviso, sem derrubar os dados operacionais.
/// Falha de sessão encerra ali — não se manda outro comando a um NE que não respondeu (R1).
fn ficha_da_onu(sessao: &mut dyn SessaoCli, aid: &str) -> (FichaOnu, Option<String>) {
    type Parser = fn(&str, &str, &mut FichaOnu) -> Result<(), parse::ErroParse>;
    let comandos: [(String, Parser); 2] = [
        (format!("show equipment ont interface {aid} detail"), parse::parse_interface_detail),
        (format!("info configure equipment ont interface {aid} flat"), parse::parse_info_flat),
    ];
    let mut ficha = FichaOnu::default();
    let mut falhas = Vec::new();
    for (comando, ler) in comandos {
        match sessao.executar(&comando) {
            Ok(texto) => {
                if let Err(e) = ler(&texto, aid, &mut ficha) {
                    falhas.push(format!("`{comando}`: {e}"));
                }
            }
            Err(e) => {
                falhas.push(format!("`{comando}`: {e}"));
                break;
            }
        }
    }
    (ficha, (!falhas.is_empty()).then(|| falhas.join("; ")))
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

/// Serial no formato que o NE aceitou (medido): `sn:ALCL:<8 hex>`. Sem `:`, o prefixo `ALCL:` é
/// posto **uma** vez. Só o serial completo passa (R1): vazio, parcial, wildcard, espaço ou quebra
/// de linha não chegam ao socket.
fn serial_para_busca(valor: &str) -> Result<String, TransportError> {
    let v = valor.trim().to_ascii_uppercase();
    let (fabricante, serie) = v.split_once(':').unwrap_or(("ALCL", v.as_str()));
    let ok = fabricante.len() == 4
        && fabricante.bytes().all(|b| b.is_ascii_alphanumeric())
        && serie.len() == 8
        && serie.bytes().all(|b| b.is_ascii_hexdigit());
    if !ok {
        return Err(TransportError::RespostaInvalida {
            esperado: "serial completo FABR:XXXXXXXX (8 hex); nada foi enviado ao NE",
            recebido: format!("{valor:?}"),
        });
    }
    Ok(format!("{fabricante}:{serie}"))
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

    const INDICE: &str = include_str!("../fixtures/ont_index_sn.txt");
    const OPERACIONAL: &str = include_str!("../fixtures/ont_operational_data.txt");

    /// Sessão roteirizada que deixa ver os comandos enviados.
    struct Roteiro(SessaoRoteirizada, std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl SessaoCli for Roteiro {
        fn executar(&mut self, comando: &str) -> Result<String, ErroCli> {
            let r = self.0.executar(comando);
            *self.1.lock().unwrap() = self.0.pedidos.clone();
            r
        }
    }

    fn rodar(
        respostas: &[(&str, &str)],
        cmd: CanonicalCmd,
    ) -> (Result<CanonicalResult, TransportError>, Vec<String>) {
        let pedidos = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let s = Roteiro(SessaoRoteirizada::nova(respostas), pedidos.clone());
        let t = CliTransport::novo(
            CliConfig::padrao("olt-7360-1", "lab-nokia-1", "10.0.0.11"),
            Box::new(s),
        );
        let r = bloquear(t.exec(cmd));
        let enviados = pedidos.lock().unwrap().clone();
        (r, enviados)
    }

    fn busca(criterio: CriterioBusca, valor: &str) -> CanonicalCmd {
        CanonicalCmd::BuscarOnu {
            source: SourceId::novo("lab-nokia-1"),
            criterio,
            valor: valor.into(),
        }
    }

    /// PON com a ONT 9 (XML sintético no formato do `status pon … xml`).
    const PON_COM_A_9: &str = "<runtime-data><instance>\
        <res-id name=\"pon\">1/1/1/1</res-id><res-id name=\"ont\">1/1/1/1/9</res-id>\
        <info name=\"sernum\">ALCL:0000AAAA</info><info name=\"admin-status\">up</info>\
        <info name=\"oper-status\">up</info><info name=\"ont-olt-distance(km)\">1.8</info>\
        </instance></runtime-data>";

    #[test]
    fn busca_por_sn_manda_dois_comandos_e_devolve_a_onu_do_ne() {
        // com e sem prefixo, e em minúsculas: o comando é o mesmo, com um `ALCL:` só
        for valor in ["ALCL:0000AAAA", "0000AAAA", " alcl:0000aaaa "] {
            let (r, enviados) = rodar(
                &[
                    ("show equipment ont index", INDICE),
                    ("show equipment ont status pon", PON_COM_A_9),
                ],
                busca(CriterioBusca::Sn, valor),
            );
            assert_eq!(
                enviados,
                [
                    "show equipment ont index sn:ALCL:0000AAAA",
                    "show equipment ont status pon 1/1/1/1 xml"
                ]
            );
            let CanonicalResult::Onu(o) = r.expect(valor) else { panic!("onu") };
            assert_eq!(o.id.as_str(), "ont-1-1-1-1-9");
            assert_eq!((o.sn.as_str(), o.estado), ("ALCL:0000AAAA", OnuEstado::Online));
        }
    }

    #[test]
    fn busca_por_sn_com_pon_sem_o_aid_devolve_parcial_com_aviso() {
        let (r, _) = rodar(
            &[
                ("show equipment ont index", INDICE),
                ("show equipment ont status pon", "<runtime-data></runtime-data>"),
            ],
            busca(CriterioBusca::Sn, "ALCL:0000AAAA"),
        );
        let CanonicalResult::OnuParcial { onu, aviso } = r.unwrap() else { panic!("parcial") };
        assert_eq!((onu.id.as_str(), onu.estado), ("ont-1-1-1-1-9", OnuEstado::Desconhecido));
        assert_eq!(onu.distancia_m, None);
        assert!(aviso.contains("1/1/1/1/9"), "{aviso}");
    }

    #[test]
    fn busca_por_sn_sem_resultado_e_nao_encontrado_com_um_comando() {
        let (r, enviados) = rodar(
            &[("show equipment ont index", "index table\nindex count : 0\n")],
            busca(CriterioBusca::Sn, "ALCL:0000AAAA"),
        );
        assert!(matches!(r.unwrap_err(), TransportError::NaoEncontrado { .. }));
        assert_eq!(enviados.len(), 1);
    }

    #[test]
    fn serial_vazio_parcial_ou_injetado_nao_chega_ao_socket() {
        for valor in [
            "",
            "   ",
            "ALCL:",
            "ALCL:00",
            "ALCL:0000AAA*",
            "ALCL:0000AAAA ?",
            "ALCL:0000AAAA\nshow equipment slot",
            "sn:ALCL:0000AAAA",
            "ALCL:ALCL:0000AAAA",
        ] {
            let (r, enviados) = rodar(&[], busca(CriterioBusca::Sn, valor));
            let e = r.expect_err(valor);
            assert!(matches!(e, TransportError::RespostaInvalida { .. }), "{valor:?}: {e:?}");
            assert!(enviados.is_empty(), "{valor:?}: enviou {enviados:?}");
        }
    }

    #[test]
    fn busca_por_alias_ou_vlan_continua_nao_suportada() {
        for criterio in [CriterioBusca::Alias, CriterioBusca::Vlan] {
            let (r, enviados) = rodar(&[], busca(criterio, "cliente-0001"));
            assert!(
                matches!(
                    r.unwrap_err(),
                    TransportError::NaoSuportado { operacao: "find_onu_by_sn", .. }
                ),
                "{criterio:?}"
            );
            assert!(enviados.is_empty());
        }
    }

    #[test]
    fn contadores_tc_mandam_um_comando_com_o_aid_completo_e_malformado_nenhum() {
        let pedir = |id: &str, texto: &str| {
            rodar(
                &[("show equipment ont tc-layer", texto)],
                CanonicalCmd::GetPerformance { onu: OnuId::novo(id) },
            )
        };
        let tc = include_str!("../fixtures/tc_current_interval.txt");
        let (r, enviados) = pedir("ont-1-1-1-1-9", tc);
        assert_eq!(enviados, ["show equipment ont tc-layer ont-side current-interval 1/1/1/1/9"]);
        let CanonicalResult::Performance(p) = r.expect("contadores") else { panic!("tipo") };
        assert_eq!((p.receive_blocks, p.transmit_blocks), (Some(126662), Some(10876)));

        let (r, _) = pedir("ont-1-1-1-1-9", "current-interval count : 0\n");
        assert!(matches!(r.unwrap_err(), TransportError::FalhaDoNe { .. }));

        for id in ["1/1/1/1/9", "ont-1-1-1-1", "ont-1-1-1-1-*"] {
            let (r, enviados) = pedir(id, tc);
            assert!(matches!(r.unwrap_err(), TransportError::RespostaInvalida { .. }), "{id}");
            assert!(enviados.is_empty(), "{id}");
        }
    }

    #[test]
    fn dados_operacionais_mandam_tres_comandos_do_mesmo_aid_e_malformado_nenhum() {
        let pedir = |id: &str| {
            rodar(
                &[
                    ("show equipment ont operational-data", OPERACIONAL),
                    ("show equipment ont interface", include_str!("../fixtures/ont_interface_detail.txt")),
                    ("info configure equipment ont interface", include_str!("../fixtures/ont_info_flat.txt")),
                ],
                CanonicalCmd::GetOnuOperationalData { onu: OnuId::novo(id) },
            )
        };
        let (r, enviados) = pedir("ont-1-1-1-1-9");
        assert_eq!(
            enviados,
            [
                "show equipment ont operational-data 1/1/1/1/9",
                "show equipment ont interface 1/1/1/1/9 detail",
                "info configure equipment ont interface 1/1/1/1/9 flat",
            ]
        );
        let CanonicalResult::Operational(d) = r.expect("operacional") else { panic!("tipo") };
        assert_eq!(d.down_reason.as_deref(), Some("dying-gasp"));
        assert_eq!((d.ficha.equip_id.as_deref(), d.ficha.admin_state.as_deref()), (Some("MODELO-HGU-0000"), Some("up")));
        assert_eq!(d.aviso_ficha, None);

        // falha de sessão no 2º comando: o 3º não vai ao NE e o operacional continua valendo
        let (r, enviados) = rodar(
            &[("show equipment ont operational-data", OPERACIONAL)],
            CanonicalCmd::GetOnuOperationalData { onu: OnuId::novo("ont-1-1-1-1-9") },
        );
        let CanonicalResult::Operational(d) = r.expect("operacional") else { panic!("tipo") };
        assert_eq!(enviados.len(), 2);
        assert_eq!(d.ficha, FichaOnu::default());
        assert!(d.aviso_ficha.unwrap().contains("interface 1/1/1/1/9 detail"));

        for id in ["1/1/1/1/9", "ont-1-1-1-1", "ont-1-1-1-1-*"] {
            let (r, enviados) = pedir(id);
            assert!(matches!(r.unwrap_err(), TransportError::RespostaInvalida { .. }), "{id}");
            assert!(enviados.is_empty(), "{id}");
        }
    }
}
