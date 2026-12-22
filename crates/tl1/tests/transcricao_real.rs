//! Integração do codec + `ReplayTransport` com as transcrições reais de 22/12/2026
//! (anonimizadas: SID, seriais e descrições de cliente trocados; a forma é a do NE).

use gpon_domain::ops::Module;
use gpon_tl1::codec::{parse_lote, Corpo, Status};
use gpon_tl1::{Aid, ReplayTransport};
use gpon_transport::cmd::{CanonicalCmd, OnuId, SourceId};
use gpon_transport::result::{CanonicalResult, OnuEstado, Severidade};
use gpon_transport::Transport;

fn fixture(nome: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{nome}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Executor mínimo para o `BoxFuture` do contrato (std-only).
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = Box::pin(f);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    loop {
        match f.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(v) => return v,
            std::task::Poll::Pending => {}
        }
    }
}

#[test]
fn rtrv_ont_real_vira_onu_canonica() {
    let t = ReplayTransport::novo(Module::A, &fixture("rtrv_ont.txt"));
    let r = block_on(t.exec(CanonicalCmd::GetOnu { onu: OnuId::novo("ONT-1-1-5-16-5") })).unwrap();

    let CanonicalResult::Onu(onu) = r else { panic!("esperava Onu") };
    assert_eq!(onu.id.as_str(), "ONT-1-1-5-16-5");
    assert_eq!(onu.olt.as_str(), "OLT-EXEMPLO");
    assert_eq!(onu.pon.to_string(), "1/1/5/16");
    assert_eq!(onu.sn, "ALCL00000000");
    assert_eq!(onu.nome, "CLIENTE EXEMPLO");
    assert_eq!(onu.descricao, "cliente.exemplo@exemplo");
    assert_eq!(onu.vendor, "ALCL");
    assert_eq!(onu.modelo_hw, "MODELO-HGU-0000");
    assert_eq!(onu.modelo_sw, "3FE00000IJJJ31");
    assert_eq!(onu.estado, OnuEstado::Online); // ":IS-NR"
    // campos sem fonte TL1 hoje: continuam None (não inventamos)
    assert_eq!(onu.ultima_queda, None);
    assert_eq!(onu.distancia_m, None);
}

#[test]
fn rtrv_alm_all_real_vira_alarmes() {
    let t = ReplayTransport::novo(Module::A, &fixture("rtrv_alm_all.txt"));
    let r = block_on(t.exec(CanonicalCmd::ListAlarms {
        source: SourceId::novo("src-1"),
        filtro: None,
    }))
    .unwrap();

    let CanonicalResult::Alarms(alarmes) = r else { panic!("esperava Alarms") };
    assert_eq!(alarmes.len(), 3);
    assert_eq!(alarmes[0].objeto, "PON-1-1-2-6");
    assert_eq!(alarmes[0].tipo, "NEWONT");
    assert_eq!(alarmes[0].severidade, Severidade::Menor); // MN
    assert_eq!(alarmes[0].primeira, "12-21 16-31-28");
    assert_eq!(alarmes[0].ne.as_str(), "OLT-EXEMPLO");
    assert_eq!(alarmes[2].objeto, "ONT-1-1-6-15-26");
    assert_eq!(alarmes[2].tipo, "ONTLOOPDETECTMIS");
}

#[test]
fn deny_plna_mapeia_para_falha_do_ne() {
    let t = ReplayTransport::novo(Module::A, &fixture("sessao_com_ruido.txt"));
    let e = block_on(t.exec(CanonicalCmd::GetOnu { onu: OnuId::novo("ONT-1-1-1-13-10") })).unwrap_err();
    let msg = e.to_string();
    assert!(msg.contains("PLNA"), "esperava o código TL1 na mensagem: {msg}");
    assert!(msg.contains("Privilege, Login Not Active"), "{msg}");
}

#[test]
fn operacao_sem_evidencia_de_comando_e_nao_suportada() {
    let t = ReplayTransport::novo(Module::A, &fixture("rtrv_ont.txt"));
    let e = block_on(t.exec(CanonicalCmd::ListOnus {
        olt: gpon_transport::OltId::novo("OLT-EXEMPLO"),
        pon: None,
        filtro: None,
        segmento: gpon_transport::SegmentoOnu::Todas,
        page: gpon_transport::Page::primeira(50),
        ordenar_por: gpon_transport::OrdemOnu::Sn,
    }))
    .unwrap_err();
    assert_eq!(
        e,
        gpon_transport::TransportError::NaoSuportado { modulo: "A".into(), operacao: "list_onus" }
    );
}

#[test]
fn transcricao_com_ruido_traz_autonomas_e_a_resposta() {
    let ms = parse_lote(&fixture("sessao_com_ruido.txt"));
    assert_eq!(ms.len(), 3, "2 autônomas + 1 DENY; o prompt de telnet não vira mensagem");

    assert!(matches!(ms[0].corpo, Corpo::Autonoma { seq: 22298, .. }));
    assert_eq!(ms[0].cabecalho.sid, "OLT-EXEMPLO");
    match &ms[1].corpo {
        Corpo::Autonoma { seq, tipo, registros, .. } => {
            assert_eq!(*seq, 22299);
            assert_eq!(tipo, "ALM ONT");
            assert!(registros[0].starts_with("ONT-1-1-2-3-48:MJ,INACT,SA"));
        }
        _ => panic!("esperava autônoma"),
    }
    assert_eq!(ms[2].status(), Some(Status::Negado));
    assert_eq!(ms[2].eco(), Some("RTRV-ONT::ONT-1-1-1-13-10::;"));
}

#[test]
fn pon_e_ontcard_das_fixtures_reais_sao_lidos() {
    let m = gpon_tl1::parse(&fixture("rtrv_pon.txt")).unwrap();
    assert_eq!(m.status(), Some(Status::Complido));
    let reg = &m.registros()[0];
    assert!(reg.starts_with("PON-1-1-5-16::LABEL"), "{reg}");
    assert!(reg.ends_with("IS-NR"), "estado da PON no fim do registro: {reg}");
    assert!(reg.contains("MAXRANGINGONTS=128"));

    let m = gpon_tl1::parse(&fixture("rtrv_ontcard.txt")).unwrap();
    assert_eq!(m.status(), Some(Status::Complido));
    let reg = &m.registros()[0];
    assert!(reg.starts_with("ONTCARD-1-1-5-16-5-1:0,0,12,0::"), "{reg}");
    assert!(reg.contains("ACTCARDTYPE=10_100BASET"));
}

#[test]
fn aid_do_comando_vem_do_que_o_operador_digitou() {
    // O AID que a UI guarda é o mesmo texto que o NE aceita (SEM conversão de formato).
    let a = Aid::parse("ONT-1-1-5-16-5").unwrap();
    assert_eq!(gpon_tl1::rtrv_ont(&a).unwrap(), "RTRV-ONT::ONT-1-1-5-16-5::;");
}
