//! `AdaptadorA` de ponta a ponta sem fio: CLI pelo [`ReplaySessao`], TL1 pela sessão roteirizada.
//!
//! O `gpon_tl1::replay::ReplayTransport` é um `Transport`, e o `AdaptadorA` só aceita um
//! `Tl1Transport`; aqui ele serve de referência para conferir o que sai pelo adaptador.

use gpon_domain::ops::Module;
use gpon_nokia_cli::adaptador::AdaptadorA;
use gpon_nokia_cli::replay::{ReplaySessao, FIXTURES_7360};
use gpon_nokia_cli::sessao::{limpar, SessaoCli};
use gpon_nokia_cli::transport::{CliConfig, CliTransport};
use gpon_tl1::replay::ReplayTransport;
use gpon_tl1::sessao::SessaoTl1Roteirizada;
use gpon_tl1::transport::{Tl1Config, Tl1Transport};
use gpon_transport::cmd::{
    AuthMode, CanonicalCmd, CriterioBusca, OltId, OnuId, PonRef, ProfileKind, SourceId,
};
use gpon_transport::error::TransportError;
use gpon_transport::result::{CanonicalResult, OnuEstado};
use gpon_transport::testing::bloquear;
use gpon_transport::{OrdemOnu, Page, SegmentoOnu, Transport};
use std::sync::{Arc, Mutex};

const RTRV_ONT: &str = include_str!("../../tl1/tests/fixtures/rtrv_ont.txt");
const RTRV_ALM: &str = include_str!("../../tl1/tests/fixtures/rtrv_alm_all.txt");
/// Só leitura de texto: o crate não depende do `gpon-app`.
const APP_NE: &str = include_str!("../../app/src/ne.rs");

struct Bancada {
    a: AdaptadorA,
    cli: Arc<Mutex<Vec<String>>>,
}

impl Bancada {
    fn nova(com_tl1: bool) -> Self {
        let sessao = ReplaySessao::nokia_7360();
        let cli = sessao.pedidos();
        let transporte = CliTransport::novo(
            CliConfig::padrao("olt-7360-1", "lab-nokia-1", "10.0.0.11"),
            Box::new(sessao),
        );
        let tl1 = com_tl1.then(|| {
            Tl1Transport::novo(
                Tl1Config::novo("lab-nokia-1", "olt-7360-1", "10.0.0.11"),
                Box::new(SessaoTl1Roteirizada::nova(&[
                    ("RTRV-ONT::ONT-1-1-5-16-5::;", RTRV_ONT),
                    ("RTRV-ALM-ALL", RTRV_ALM),
                ])),
            )
        });
        Self { a: AdaptadorA::novo(transporte, tl1), cli }
    }

    fn exec(&self, cmd: CanonicalCmd) -> Result<CanonicalResult, TransportError> {
        bloquear(self.a.exec(cmd))
    }

    /// Comandos CLI enviados desde a última chamada.
    fn enviados(&self) -> Vec<String> {
        std::mem::take(&mut *self.cli.lock().unwrap())
    }
}

fn fonte() -> SourceId {
    SourceId::novo("lab-nokia-1")
}

fn olt() -> OltId {
    OltId::novo("olt-7360-1")
}

fn listar(pon: Option<PonRef>) -> CanonicalCmd {
    CanonicalCmd::ListOnus {
        olt: olt(),
        pon,
        filtro: None,
        segmento: SegmentoOnu::Todas,
        page: Page::primeira(100),
        ordenar_por: OrdemOnu::Sn,
    }
}

fn buscar(criterio: CriterioBusca, valor: &str) -> CanonicalCmd {
    CanonicalCmd::BuscarOnu { source: fonte(), criterio, valor: valor.into() }
}

#[test]
fn o_replay_devolve_o_texto_da_fixture_e_so_para_o_comando_exato() {
    let mut s = ReplaySessao::nokia_7360();
    for (comando, fixture) in FIXTURES_7360 {
        assert_eq!(s.executar(comando).unwrap(), limpar(fixture.as_bytes()), "{comando}");
    }
    for comando in [
        "show equipment slot xml",
        "show equipment ont status pon 1/1/1/11 xml",
        "show equipment ont optics 1/1/5/16/5 xml",
    ] {
        let e = s.executar(comando).unwrap_err();
        assert!(e.0.contains("sem evidência"), "{e}");
    }
}

#[test]
fn o_replay_aplica_o_mesmo_gate_r1_da_sessao_real() {
    let mut s = ReplaySessao::nokia_7360();
    let pedidos = s.pedidos();
    let e = s.executar("show equipment ont status pon 1/1/1/* xml").unwrap_err();
    assert!(e.0.contains("R1"), "{e}");
    assert!(pedidos.lock().unwrap().is_empty(), "recusado não conta como enviado");
}

#[test]
fn fontes_e_olts_saem_do_cadastro_sem_comando() {
    let b = Bancada::nova(true);
    let CanonicalResult::Sources(f) = b.exec(CanonicalCmd::ListSources).unwrap() else {
        panic!("sources")
    };
    assert_eq!((f.len(), f[0].id.as_str()), (1, "lab-nokia-1"));
    let CanonicalResult::Olts(o) = b.exec(CanonicalCmd::ListOlts { source: fonte() }).unwrap()
    else {
        panic!("olts")
    };
    assert_eq!((o.len(), o[0].id.as_str()), (1, "olt-7360-1"));
    assert!(o[0].serial.is_empty() && o[0].temperatura_c.is_none(), "o NE não informou");
    assert!(b.enviados().is_empty());
}

#[test]
fn olt_info_e_portas_pon_saem_da_tabela_de_slots() {
    let b = Bancada::nova(false);
    let CanonicalResult::Olt(o) = b.exec(CanonicalCmd::GetOltInfo { olt: olt() }).unwrap() else {
        panic!("olt")
    };
    assert_eq!(o.slots, 13);
    assert_eq!(b.enviados(), ["show equipment slot"]);

    let CanonicalResult::PonPorts(p) = b.exec(CanonicalCmd::ListPonPorts { olt: olt() }).unwrap()
    else {
        panic!("pon ports")
    };
    assert_eq!(p.len(), 8 * 16);
    assert!(p.iter().all(|x| x.onus == 0 && x.split_ratio == 0), "o NE não informou");
    assert_eq!(b.enviados(), ["show equipment slot"]);
}

#[test]
fn listagem_de_onus_da_pon_gravada() {
    let b = Bancada::nova(false);
    let r = b.exec(listar(Some(PonRef::new(1, 1, 1, 1)))).unwrap();
    let CanonicalResult::Onus { itens, total } = r else { panic!("onus") };
    assert_eq!((total, itens.len()), (11, 11));
    let cinco = itens.iter().find(|o| o.id.as_str() == "ont-1-1-1-1-5").expect("ONT 5");
    assert_eq!((cinco.sn.as_str(), cinco.nome.as_str()), ("ALCL:00000005", "cliente-0005"));
    assert!(itens.iter().all(|o| o.modelo_hw.is_empty() && o.ultima_queda.is_none()));
    assert_eq!(b.enviados(), ["show equipment ont status pon 1/1/1/1 xml"]);
}

#[test]
fn pon_sem_fixture_e_erro_e_nao_reaproveita_a_outra() {
    let b = Bancada::nova(false);
    let e = b.exec(listar(Some(PonRef::new(1, 1, 5, 16)))).unwrap_err();
    assert!(matches!(e, TransportError::Rede { .. }), "{e:?}");
    assert!(e.to_string().contains("sem evidência"), "{e}");
}

#[test]
fn optica_e_dados_operacionais_de_uma_onu() {
    let b = Bancada::nova(false);
    let r = b.exec(CanonicalCmd::GetOnuOptical { onu: OnuId::novo("ont-1-1-1-1-5") }).unwrap();
    let CanonicalResult::Optical(o) = r else { panic!("optical") };
    assert_eq!((o.ont_idx.as_str(), o.rx_dbm), ("1/1/1/1/5", Some(-24.56)));
    assert_eq!(b.enviados(), ["show equipment ont optics 1/1/1/1/5 xml"]);

    let cmd = CanonicalCmd::GetOnuOperationalData { onu: OnuId::novo("ont-1-1-1-1-9") };
    let CanonicalResult::Operational(d) = b.exec(cmd).unwrap() else { panic!("operacional") };
    assert_eq!(d.down_reason.as_deref(), Some("dying-gasp"));
    assert_eq!((d.ficha.equip_id.as_deref(), d.aviso_ficha), (Some("MODELO-HGU-0000"), None));
    assert_eq!(
        b.enviados(),
        [
            "show equipment ont operational-data 1/1/1/1/9",
            "show equipment ont interface 1/1/1/1/9 detail",
            "info configure equipment ont interface 1/1/1/1/9 flat",
        ]
    );
}

#[test]
fn perfis_e_get_profile() {
    let b = Bancada::nova(false);
    for (kind, quantos, nome, comando) in [
        (ProfileKind::Bandwidth, 21, "HSI_1G_UP", "info configure qos profiles bandwidth flat"),
        (ProfileKind::Line, 11, "HSI_1G_DOWN", "info configure qos profiles shaper flat"),
    ] {
        let r = b.exec(CanonicalCmd::ListProfiles { source: fonte(), kind }).unwrap();
        let CanonicalResult::Profiles(p) = r else { panic!("profiles") };
        assert_eq!(p.len(), quantos);

        let cmd = CanonicalCmd::GetProfile { source: fonte(), kind, nome: nome.into() };
        let CanonicalResult::Profile(p) = b.exec(cmd).unwrap() else { panic!("profile") };
        assert_eq!((p.nome.as_str(), p.versao.as_str()), (nome, "1024000"));
        assert_eq!(b.enviados(), [comando, comando]);
    }
}

/// As duas fixtures não são da mesma coleta: o índice aponta 1/1/1/1/9 para `ALCL:0000AAAA`, mas a
/// ONT 9 da listagem tem `ALCL:00000009`. O adaptador hoje não confere o serial no 2º passo e
/// devolve o da listagem. Se passar a conferir, este teste muda.
#[test]
fn busca_por_serial_faz_indice_e_depois_a_pon_do_aid() {
    let b = Bancada::nova(false);
    let r = b.exec(buscar(CriterioBusca::Sn, "ALCL:0000AAAA")).unwrap();
    let CanonicalResult::Onu(o) = r else { panic!("onu") };
    assert_eq!(o.id.as_str(), "ont-1-1-1-1-9");
    assert_eq!((o.sn.as_str(), o.estado), ("ALCL:00000009", OnuEstado::Online));
    assert_eq!(
        b.enviados(),
        [
            "show equipment ont index sn:ALCL:0000AAAA",
            "show equipment ont status pon 1/1/1/1 xml"
        ]
    );
}

#[test]
fn detalhe_e_alarmes_vao_pelo_tl1_e_batem_com_o_replay_do_tl1() {
    let b = Bancada::nova(true);
    let referencia = |texto: &str, cmd: CanonicalCmd| {
        bloquear(ReplayTransport::novo(Module::A, texto).exec(cmd)).unwrap()
    };

    let cmd = CanonicalCmd::GetOnu { onu: OnuId::novo("ont-1-1-5-16-5") };
    let CanonicalResult::Onu(o) = b.exec(cmd).unwrap() else { panic!("onu") };
    let cmd = CanonicalCmd::GetOnu { onu: OnuId::novo("ONT-1-1-5-16-5") };
    let CanonicalResult::Onu(r) = referencia(RTRV_ONT, cmd) else { panic!("onu") };
    assert_eq!((&o.sn, &o.nome, &o.modelo_hw, o.estado), (&r.sn, &r.nome, &r.modelo_hw, r.estado));
    assert_eq!((o.sn.as_str(), o.estado), ("ALCL00000000", OnuEstado::Online));
    assert_eq!(o.distancia_m, None, "o RTRV-ONT não traz distância");

    let cmd = CanonicalCmd::ListAlarms { source: fonte(), filtro: None };
    let CanonicalResult::Alarms(a) = b.exec(cmd.clone()).unwrap() else { panic!("alarms") };
    let CanonicalResult::Alarms(r) = referencia(RTRV_ALM, cmd) else { panic!("alarms") };
    assert!(!a.is_empty());
    let chave = |v: &[gpon_transport::result::Alarm]| {
        v.iter().map(|x| (x.objeto.clone(), x.tipo.clone())).collect::<Vec<_>>()
    };
    assert_eq!(chave(&a), chave(&r));
    assert!(b.enviados().is_empty(), "nada disso usa a CLI");
}

/// `operacao` tem braço em `app::ne::motivo_nao_suportado` (conferência textual do fonte).
fn tem_motivo(operacao: &str) -> bool {
    let (_, corpo) = APP_NE.split_once("pub fn motivo_nao_suportado").expect("função no app");
    let (bracos, _) = corpo.split_once("_ => return None").expect("braço padrão");
    bracos.contains(&format!("\"{operacao}\""))
}

/// Recusadas sem texto no app. Lacuna conhecida: o app está fora do escopo desta frente.
const SEM_MOTIVO: &[&str] = &["export_inventory"];

fn recusada(b: &Bancada, cmd: CanonicalCmd) {
    let id = cmd.id();
    match b.exec(cmd) {
        Err(TransportError::NaoSuportado { modulo, operacao }) => {
            assert_eq!((modulo.as_str(), operacao), (Module::A.tag(), id));
        }
        outro => panic!("{id}: esperava NaoSuportado, veio {outro:?}"),
    }
    assert!(tem_motivo(id) || SEM_MOTIVO.contains(&id), "{id}: recusa sem motivo na tela");
    assert!(b.enviados().is_empty(), "{id}: recusa não envia comando");
}

#[test]
fn o_que_o_modulo_a_nao_atende_e_nao_suportado_com_motivo() {
    let b = Bancada::nova(true);
    let onu = OnuId::novo("ont-1-1-1-1-5");
    let kind = ProfileKind::Dba;
    for cmd in [
        CanonicalCmd::TestConnectivity { source: fonte() },
        CanonicalCmd::GetOnuAuthMode { onu: onu.clone() },
        CanonicalCmd::ExportInventory { filtro: None },
        CanonicalCmd::AuthorizeOnu {
            olt: olt(),
            pon: PonRef::new(1, 1, 1, 1),
            sn: "ALCL:0000AAAA".into(),
            modo: AuthMode::Sn,
            perfil: None,
        },
        CanonicalCmd::DeauthorizeOnu { onu: onu.clone() },
        CanonicalCmd::ResetOnu { onu: onu.clone() },
        CanonicalCmd::SetOnuDescription { onu, texto: "x".into() },
        listar(None),
        buscar(CriterioBusca::Alias, "cliente-0005"),
        buscar(CriterioBusca::Vlan, "100"),
        CanonicalCmd::ListProfiles { source: fonte(), kind },
        CanonicalCmd::GetProfile { source: fonte(), kind, nome: "x".into() },
    ] {
        recusada(&b, cmd);
    }
}

#[test]
fn sem_tl1_detalhe_e_alarmes_sao_recusados_com_motivo() {
    let b = Bancada::nova(false);
    recusada(&b, CanonicalCmd::GetOnu { onu: OnuId::novo("ont-1-1-5-16-5") });
    recusada(&b, CanonicalCmd::ListAlarms { source: fonte(), filtro: None });
}
