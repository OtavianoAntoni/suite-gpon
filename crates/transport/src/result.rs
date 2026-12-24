//! Resultados canônicos — as formas que a UI consome.
//!
//! Cada struct é a projeção do que a §1.1 declara como entidade essencial. Campo que não tem
//! evidência de disco em nenhum módulo **não entra** aqui: é melhor a UI não mostrar do que mostrar
//! um campo inventado.

use crate::cmd::{AuthMode, OltId, OnuId, PonRef, ProfileKind, SourceId};
use std::fmt;

/// Fonte/alvo de gestão. `credencial_ref` é **referência ao cofre**, nunca o segredo (§9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: SourceId,
    pub rotulo: String,
    pub host: String,
    pub protocolo: String,
    pub credencial_ref: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tecnologia {
    Gpon,
    Epon,
    XgsPon,
    Desconhecida,
}

impl Tecnologia {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gpon => "GPON",
            Self::Epon => "EPON",
            Self::XgsPon => "XGS-PON",
            Self::Desconhecida => "?",
        }
    }
}

/// OLT / NE (SPEC §1.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Olt {
    pub id: OltId,
    pub fonte: SourceId,
    pub vendor: String,
    pub modelo: String,
    pub serial: String,
    pub ip: String,
    pub sw_version: String,
    pub uptime_s: u64,
    pub slots: u16,
    pub temperatura_c: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PonPort {
    pub olt: OltId,
    pub pon: PonRef,
    pub tecnologia: Tecnologia,
    pub admin_up: bool,
    pub split_ratio: u8,
    pub onus: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnuEstado {
    Online,
    Offline,
    Los,
    Desconhecido,
}

impl OnuEstado {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Offline => "offline",
            Self::Los => "LOS",
            Self::Desconhecido => "?",
        }
    }
}

/// ONU / ONT (SPEC §1.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Onu {
    pub id: OnuId,
    pub olt: OltId,
    pub pon: PonRef,
    pub sn: String,
    pub mac: Option<String>,
    pub modelo_hw: String,
    pub modelo_sw: String,
    pub vendor: String,
    pub nome: String,
    pub descricao: String,
    pub estado: OnuEstado,
    pub distancia_m: Option<u32>,
    /// Hora da **queda** — "last down time" no NE. `None` = o NE não informa.
    ///
    /// Separado de `ultimo_up` porque são fatos diferentes: agrupar massiva pela hora de retorno
    /// dá cluster errado (quem volta junto não necessariamente caiu junto).
    pub ultima_queda: Option<String>,
    /// Hora do **retorno** — "last up time" no NE. `None` = não informa ou nunca voltou.
    pub ultimo_up: Option<String>,
    /// **Motivo** da última queda, no vocabulário do NE ("LOS", "DyingGasp"). `None` = não informa.
    ///
    /// Texto cru, sem enum nosso: inventar um catálogo de causas seria afirmar o que o
    /// equipamento não nos disse. A tela mostra o que veio; tradução, quando houver, é camada de UI.
    pub motivo_queda: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub nome: String,
    pub kind: ProfileKind,
    pub versao: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severidade {
    Critica,
    Maior,
    Menor,
    Aviso,
    Info,
}

impl Severidade {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Critica => "critical",
            Self::Maior => "major",
            Self::Menor => "minor",
            Self::Aviso => "warning",
            Self::Info => "info",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alarm {
    pub id: String,
    pub severidade: Severidade,
    pub ne: OltId,
    pub objeto: String,
    pub tipo: String,
    pub primeira: String,
    pub ultima: String,
    pub ack: bool,
}

/// Resultado do teste de conexão.
///
/// Em A isto mede a **conexão com o servidor AMS**; o passo "servidor → NE" é opcional e pertence
/// à Fase 2 (§1.3, P3). O campo `alcancou_ne` existe para não deixar a diferença invisível.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectivityReport {
    pub alcancou_servidor: bool,
    pub alcancou_ne: Option<bool>,
    pub latencia_ms: Option<u64>,
    pub mensagem: String,
}

/// Confirmação de uma operação de escrita.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteAck {
    pub ok: bool,
    pub mensagem: String,
    /// Id do job/tarefa no NE, quando a operação é assíncrona (upgrade, batch).
    pub id_operacao: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryExport {
    pub caminho: String,
    pub linhas: usize,
    pub sha256: String,
}

/// Óptica de uma ONU — só os campos medidos no `show equipment ont optics … xml` (23/12/2026).
/// `None` = o NE não informou (não é zero!). Sem `Eq`: há `f32`.
#[derive(Debug, Clone, PartialEq)]
pub struct OpticaOnu {
    pub ont_idx: String,
    pub rx_dbm: Option<f32>,
    pub tx_dbm: Option<f32>,
    pub temperatura_c: Option<f32>,
    pub tensao_v: Option<f32>,
    pub laser_bias: Option<f32>,
    pub olt_rx_dbm: Option<f32>,
}

/// Dados operacionais de uma ONT — as colunas medidas no
/// `show equipment ont operational-data <AID>` (7360, 24/12/2026). O NE não informa **quando**
/// a ONT caiu: não há data aqui. `None` = o NE deixou a coluna vazia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationalData {
    pub loss_of_signal: bool,
    pub loss_of_ack: bool,
    pub loss_of_gem: bool,
    pub ont_disabled: bool,
    pub ont_inactive: bool,
    pub dying_gasp: bool,
    /// Coluna `ont-olt distance`, texto cru do NE (ex.: `1.8`). **A unidade não foi provada**
    /// (o status por PON mostra metros, 1500–2900): não converter nem rotular.
    pub distance: Option<String>,
    pub tod_sync: bool,
    /// Texto cru do NE (ex.: `unspecified-other`).
    pub last_restart_reason: Option<String>,
    /// Texto cru do NE (ex.: `dying-gasp`).
    pub down_reason: Option<String>,
    /// Inventário e configuração do mesmo AID (`interface … detail` e `info configure … flat`).
    pub ficha: FichaOnu,
    /// Por que a ficha veio incompleta (comando falhou). `None` = os comandos responderam.
    pub aviso_ficha: Option<String>,
}

/// Inventário e configuração de **uma** ONT, em texto cru do NE (7360, 24/12/2026).
/// `None` = a saída não trouxe o campo (nunca zero nem vazio inventado).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FichaOnu {
    // show equipment ont interface <aid> detail
    pub vendor_id: Option<String>,
    pub equip_id: Option<String>,
    pub eqpt_ver_num: Option<String>,
    pub sw_ver_act: Option<String>,
    pub sw_ver_psv: Option<String>,
    pub num_tconts: Option<String>,
    pub num_trf_sched: Option<String>,
    pub num_prio_queues: Option<String>,
    pub act_ont_type: Option<String>,
    pub actual_us_rate: Option<String>,
    pub template_name: Option<String>,
    pub cfgfile1_ver_act: Option<String>,
    pub cfgfile1_ver_psv: Option<String>,
    pub cfgfile2_ver_act: Option<String>,
    pub cfgfile2_ver_psv: Option<String>,
    pub oper_spec_ver: Option<String>,
    pub sn_bundle_status: Option<String>,
    pub act_txpower_ctrl: Option<String>,
    pub auto_prov_status: Option<String>,
    // info configure equipment ont interface <aid> flat (só traz o que foge do padrão)
    pub admin_state: Option<String>,
    pub planned_us_rate: Option<String>,
    pub subsloc_id: Option<String>,
    pub fec_up: Option<String>,
    pub sw_ver_pland: Option<String>,
    pub sw_dnload_version: Option<String>,
    pub plnd_var: Option<String>,
    pub voip_allowed: Option<String>,
}

/// Contadores TC de **uma** ONT — as colunas medidas no
/// `show equipment ont tc-layer ont-side current-interval <AID>` (7360, 24/12/2026). São contagens
/// como o NE imprime: ele **não informa** duração, início nem hora do intervalo, então não há taxa
/// nem percentual. `None` = o NE deixou a coluna vazia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerformanceOnu {
    pub ont_idx: String,
    /// Sempre `current-interval`: é o único intervalo com comando medido.
    pub intervalo: &'static str,
    pub lost_frags_down: Option<u64>,
    pub lost_frags_up: Option<u64>,
    pub receive_frags: Option<u64>,
    pub transmit_frags: Option<u64>,
    pub receive_blocks: Option<u64>,
    pub transmit_blocks: Option<u64>,
    pub bad_headers: Option<u64>,
}

/// Resultado de um `exec` — sempre tipado, nunca um blob de texto.
#[derive(Debug, Clone, PartialEq)]
pub enum CanonicalResult {
    Sources(Vec<Source>),
    Connectivity(ConnectivityReport),
    Olts(Vec<Olt>),
    Olt(Olt),
    PonPorts(Vec<PonPort>),
    Onus { itens: Vec<Onu>, total: usize },
    Onu(Onu),
    /// ONU achada, mas com dados incompletos; `aviso` diz o que faltou (nada é inventado).
    OnuParcial { onu: Onu, aviso: String },
    Operational(OperationalData),
    Performance(PerformanceOnu),
    AuthMode(AuthMode),
    Profiles(Vec<Profile>),
    Profile(Profile),
    Optical(OpticaOnu),
    Alarms(Vec<Alarm>),
    Export(InventoryExport),
    Ack(WriteAck),
}

impl CanonicalResult {
    /// Rótulo curto para log/auditoria e para o teste de contrato.
    pub fn tipo(&self) -> &'static str {
        match self {
            Self::Sources(_) => "sources",
            Self::Connectivity(_) => "connectivity",
            Self::Olts(_) => "olts",
            Self::Olt(_) => "olt",
            Self::PonPorts(_) => "pon_ports",
            Self::Onus { .. } => "onus",
            Self::Onu(_) => "onu",
            Self::OnuParcial { .. } => "onu_parcial",
            Self::Operational(_) => "operational",
            Self::Performance(_) => "performance",
            Self::AuthMode(_) => "auth_mode",
            Self::Profiles(_) => "profiles",
            Self::Profile(_) => "profile",
            Self::Optical(_) => "optical",
            Self::Alarms(_) => "alarms",
            Self::Export(_) => "export",
            Self::Ack(_) => "ack",
        }
    }
}

impl fmt::Display for CanonicalResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{}>", self.tipo())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onus_carrega_total_para_paginacao() {
        // A UI precisa saber que há mais páginas: `total` é o total do NE, `itens` é a janela.
        let r = CanonicalResult::Onus { itens: vec![], total: 512 };
        assert_eq!(r.tipo(), "onus");
        match r {
            CanonicalResult::Onus { itens, total } => {
                assert!(itens.is_empty());
                assert_eq!(total, 512);
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn contrato_da_optica_preserva_o_que_o_ne_nao_informou() {
        let r = CanonicalResult::Optical(OpticaOnu {
            ont_idx: "1/1/5/16/5".into(),
            rx_dbm: Some(-24.5),
            tx_dbm: None,
            temperatura_c: None,
            tensao_v: None,
            laser_bias: None,
            olt_rx_dbm: None,
        });
        assert_eq!(r.tipo(), "optical");
        let CanonicalResult::Optical(o) = r else { panic!("optical") };
        assert_eq!((o.rx_dbm, o.tx_dbm), (Some(-24.5), None));
    }

    #[test]
    fn contrato_dos_dados_operacionais() {
        let r = CanonicalResult::Operational(OperationalData {
            loss_of_signal: false,
            loss_of_ack: false,
            loss_of_gem: false,
            ont_disabled: false,
            ont_inactive: false,
            dying_gasp: false,
            distance: Some("1.8".into()),
            tod_sync: false,
            last_restart_reason: None,
            down_reason: Some("dying-gasp".into()),
            ficha: FichaOnu::default(),
            aviso_ficha: None,
        });
        assert_eq!(r.tipo(), "operational");
        let CanonicalResult::Operational(d) = r else { panic!("operational") };
        assert_eq!(d.distance.as_deref(), Some("1.8"), "valor cru, sem conversão de unidade");
        assert_eq!(d.last_restart_reason, None);
    }

    #[test]
    fn contrato_do_perfil_pontual() {
        let p = Profile { nome: "p".into(), kind: ProfileKind::Line, versao: String::new() };
        assert_eq!(CanonicalResult::Profile(p).tipo(), "profile");
    }

    #[test]
    fn rotulos_de_tecnologia_e_estado_sao_estaveis() {
        assert_eq!(Tecnologia::XgsPon.as_str(), "XGS-PON");
        assert_eq!(OnuEstado::Los.as_str(), "LOS");
        assert_eq!(Severidade::Critica.as_str(), "critical");
    }
}
