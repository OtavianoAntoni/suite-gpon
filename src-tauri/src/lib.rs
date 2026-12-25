//! Casca desktop (Tauri 2) — ponte entre o WebView e o núcleo de aplicação.
//!
//! Duas regras que este arquivo respeita (SPEC §6/§9):
//! - **Nenhum dado canônico nasce aqui**: os comandos só *traduzem* o que `gpon-domain` declara e
//!   o que `gpon-app` executa. Se um número aparecer em dois lugares, ele vai divergir.
//! - **Nenhum runtime legado**: não há `Command::new`, nem ponte para os clientes antigos. A casca
//!   fala com o NE pelo trait `Transport` — fixtures embutidas (mock) ou telnet no NE ao vivo.

mod cofre_sistema;
mod comandos;

use gpon_app::ne::Aplicacao;
use gpon_domain::ops::Module;
use gpon_domain::phase1::{self, PHASE1_MODULE};
use gpon_domain::{entities, ops};
use serde::Serialize;
use std::collections::BTreeMap;

/// Um módulo A/B/C/D, como a barra superior da UI mostra.
#[derive(Serialize)]
pub struct ModuloInfo {
    tag: String,
    rotulo: String,
}

/// Uma operação canônica no formato que a UI consome (`ui/src/lib/ipc.ts`).
#[derive(Serialize)]
pub struct OperacaoDto {
    n: u8,
    id: String,
    assinatura: String,
    precondicoes: String,
    destrutiva: bool,
    /// Glifo de evidência por módulo: `{"A": "E", "B": "E", "C": "E", "D": "P"}`.
    evidencias: BTreeMap<String, String>,
}

/// Escopo da Fase 1 (SPEC §7.1/§7.2).
#[derive(Serialize)]
pub struct EscopoFase1Dto {
    modulo: String,
    leitura: Vec<String>,
    escrita: Vec<String>,
    /// (operação, nível esperado no módulo piloto A) — o que a medição do REA sustenta.
    esperado_no_piloto: Vec<(String, String)>,
}

#[tauri::command]
fn modulos() -> Vec<ModuloInfo> {
    Module::ALL
        .iter()
        .map(|m| ModuloInfo { tag: m.tag().to_string(), rotulo: m.label().to_string() })
        .collect()
}

#[tauri::command]
fn operacoes_canonicas() -> Vec<OperacaoDto> {
    ops::OPS
        .iter()
        .map(|op| OperacaoDto {
            n: op.n,
            id: op.id.to_string(),
            assinatura: op.signature.to_string(),
            precondicoes: op.preconditions.to_string(),
            destrutiva: op.destructive,
            evidencias: Module::ALL
                .iter()
                .map(|m| (m.tag().to_string(), op.evidence.of(*m).glyph().to_string()))
                .collect(),
        })
        .collect()
}

#[tauri::command]
fn escopo_fase1() -> EscopoFase1Dto {
    EscopoFase1Dto {
        modulo: PHASE1_MODULE.tag().to_string(),
        leitura: phase1::PHASE1_READS.iter().map(|s| s.to_string()).collect(),
        escrita: phase1::PHASE1_WRITES.iter().map(|s| s.to_string()).collect(),
        esperado_no_piloto: phase1::phase1_expected_evidence_in_a()
            .iter()
            .map(|(id, e)| (id.to_string(), e.glyph().to_string()))
            .collect(),
    }
}

/// Uma operação no manifesto de capacidades do módulo (§3.1) — nível + evidência declarados.
#[derive(Serialize)]
pub struct ManifestoOpDto {
    id: String,
    nivel: String,
    evidencia: String,
}

/// Manifesto de capacidades do módulo piloto (`crates/domain/capabilities.toml`, SPEC §3.1).
///
/// A UI **não** guarda cópia do manifesto: lê daqui. Sem isso o nível `experimental` e o texto da
/// evidência viveriam em dois lugares e divergiriam calados.
#[derive(Serialize)]
pub struct ManifestoDto {
    modulo: String,
    vendor: String,
    family: String,
    level: String,
    evidence: String,
    operacoes: Vec<ManifestoOpDto>,
}

#[tauri::command]
fn manifesto_capacidades() -> ManifestoDto {
    let m = gpon_domain::Manifesto::embutido();
    ManifestoDto {
        modulo: m.modulo.id.clone(),
        vendor: m.modulo.vendor.clone(),
        family: m.modulo.family.clone(),
        level: m.modulo.level.as_str().to_string(),
        evidence: m.modulo.evidence.clone(),
        operacoes: m
            .operacoes_ordenadas()
            .iter()
            .map(|(id, d)| ManifestoOpDto {
                id: id.to_string(),
                nivel: d.level.as_str().to_string(),
                evidencia: d.evidence.clone(),
            })
            .collect(),
    }
}

/// Entidades canônicas (§1.1) — usado pelo onboarding/painel F1.
#[tauri::command]
fn entidades_canonicas() -> Vec<(String, String)> {
    entities::ENTITIES.iter().map(|e| (e.name.to_string(), e.fields.to_string())).collect()
}

pub fn run() {
    // As fixtures dos três perfis são carregadas aqui, uma vez; as fontes ao vivo salvas entram
    // depois, no `setup`, quando já existe o diretório de dados do app.
    let aplicacao = Aplicacao::carregar(Box::new(cofre_sistema::CofreDoSistema::default()));

    tauri::Builder::default()
        .manage(aplicacao)
        .plugin(tauri_plugin_log::Builder::new().build())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            modulos,
            operacoes_canonicas,
            escopo_fase1,
            manifesto_capacidades,
            entidades_canonicas,
            comandos::fontes,
            comandos::listar_olts,
            comandos::listar_pons,
            comandos::detalhe_olt,
            comandos::detalhe_onu,
            comandos::listar_onus,
            comandos::buscar_onu,
            comandos::buscar_onu_em_todas,
            comandos::massiva,
            comandos::listar_alarmes,
            comandos::testar_conexao,
            comandos::listar_perfis,
            comandos::perfil,
            comandos::modo_auth_onu,
            comandos::optica_onu,
            comandos::operacional_onu,
            comandos::desempenho_onu,
            comandos::exportar_inventario,
            comandos::previa_escrita,
            comandos::confirmar_escrita,
            comandos::auditoria_recente,
            comandos::cofre_estado,
            comandos::cofre_gravar,
            comandos::adicionar_fonte_ao_vivo,
            comandos::reconectar_fonte_ao_vivo,
            comandos::config_fonte_ao_vivo,
            comandos::remover_fonte_ao_vivo,
            comandos::remover_fonte_ams,
            comandos::avisos_fontes,
            comandos::fontes_ams,
            comandos::adicionar_fonte_ams,
            comandos::reconectar_fonte_ams,
            comandos::listar_olts_ams,
            comandos::buscar_ont_ams,
            comandos::listar_onts_ams,
            comandos::detalhar_ont_ams
        ])
        .setup(|app| {
            // Auditoria em arquivo, ao lado dos dados do app. Falha aqui não derruba a janela:
            // a suíte continua auditando em memória e avisa quando não conseguir gravar.
            use tauri::Manager;
            if let Ok(dir) = app.path().app_data_dir() {
                let estado = app.state::<Aplicacao>();
                estado.auditoria.definir_caminho(dir.join("auditoria.jsonl"));
                estado.definir_dir_dados(dir);
                // Tenta abrir as sessões das fontes ao vivo salvas. Login que falha não apaga o
                // cadastro: a fonte entra sem sessão, com o motivo, e a tela oferece reconectar.
                estado.carregar_fontes_ao_vivo();
                estado.carregar_fontes_ams();
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("falha ao iniciar a suíte")
        .run(|app, evento| {
            // Libera a sessão no AMS ao sair (o limite de sessões por conta é curto).
            if let tauri::RunEvent::Exit = evento {
                use tauri::Manager;
                app.state::<Aplicacao>().ams.encerrar();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpon_app::ne;
    use gpon_cofre::CofreEmMemoria;

    fn app_teste() -> Aplicacao {
        Aplicacao::carregar(Box::new(CofreEmMemoria::novo()))
    }

    /// O contrato com a UI é um dado, não uma promessa: se alguém mudar o núcleo e isso
    /// vazar para a tela, estes números quebram aqui primeiro.
    #[test]
    fn contrato_com_a_ui() {
        assert_eq!(modulos().len(), 4);
        assert_eq!(operacoes_canonicas().len(), 33);
        let escopo = escopo_fase1();
        assert_eq!(escopo.leitura.len(), 12);
        assert_eq!(escopo.escrita.len(), 4);
        assert_eq!(escopo.esperado_no_piloto.len(), 16);
        assert_eq!(escopo.modulo, "A", "piloto é A — Nokia 5520 AMS (DECISOES 30/10)");
        assert_eq!(entidades_canonicas().len(), 18);
    }

    #[test]
    fn cada_operacao_traz_os_4_modulos() {
        for op in operacoes_canonicas() {
            assert_eq!(op.evidencias.len(), 4, "operação {} sem os 4 módulos", op.id);
            assert!(op.evidencias.contains_key("C"), "operação {} sem coluna C", op.id);
        }
    }

    /// O app carrega os perfis das fixtures **embutidas** — é isso que garante que o `.exe`
    /// empacotado funcione sem a pasta `fixtures/` do lado. O primeiro é o piloto A (Nokia).
    #[test]
    fn aplicacao_carrega_os_perfis_do_binario() {
        let app = app_teste();
        let fontes = ne::fontes_de(&app);
        assert_eq!(fontes.len(), 3, "nokia-7360 + ma5800 + ma5600t");
        assert_eq!(fontes[0].perfil, "nokia-7360", "piloto A vem primeiro");
        assert_eq!(fontes[0].modulo, "A", "a fonte do piloto é servida pelo módulo A");
        assert_eq!(fontes[0].modelo, "7360 ISAM FX-8");
        assert!(!fontes[0].ao_vivo, "fixture embutida não é NE ao vivo");
        assert!(fontes[1..].iter().all(|f| f.modelo.starts_with("MA5") && f.modulo == "C"),
            "{:?}", fontes[1..].iter().map(|f| (&f.modelo, &f.modulo)).collect::<Vec<_>>());
    }

    /// O caso de uso âncora, de ponta a ponta: lista da PON → clusters de queda.
    ///
    /// As fixtures que trazem `queda=` (MA5800/MA5600T) agrupam; a do piloto A (`nokia-7360`) veio
    /// da coleta real de 23/12, onde o NE não informa hora de queda — nela `com_hora == 0`. A
    /// mesma prova, com o detalhe por perfil, roda em `cargo test -p gpon-app`.
    #[test]
    fn massiva_agrupa_as_quedas_da_pon_do_perfil() {
        let app = app_teste();
        for f in ne::fontes_de(&app) {
            let olt = ne::olts_de(&app, &f.id).unwrap()[0].id.clone();
            let pon = ne::pons_de(&app, &f.id, &olt).unwrap()[0].clone();
            let r = ne::massiva_de(&app, &f.id, &olt, pon.rack, pon.subrack, pon.slot, pon.porta, Some(5)).unwrap();
            assert_eq!(r.janela_min, 5);
            assert_eq!(r.com_hora + r.sem_hora, pon.onus as usize, "toda ONU da PON entra na conta");
            if f.perfil != "nokia-7360" {
                assert!(r.maior_cluster >= 1, "{}: esperava queda agrupada", f.perfil);
            }
        }
    }

    fn app_com_onu() -> (Aplicacao, String, String, String, String, u8, u8, u8, u8) {
        let app = app_teste();
        let fonte = ne::fontes_de(&app)[0].id.clone();
        let olt = ne::olts_de(&app, &fonte).unwrap()[0].id.clone();
        let pon = ne::pons_de(&app, &fonte, &olt).unwrap()[0].clone();
        let onu = ne::onus_da_pon(&app, &fonte, &olt, Some((pon.rack, pon.subrack, pon.slot, pon.porta)), None, gpon_transport::OrdemOnu::Sn)
            .unwrap()
            .itens[0]
            .clone();
        (app, fonte, olt, onu.id, onu.sn, pon.rack, pon.subrack, pon.slot, pon.porta)
    }

    /// O caminho completo de uma escrita: prévia → confirmação → ack → auditoria.
    #[test]
    fn escrita_exige_previa_e_vai_para_a_auditoria() {
        let (app, _fonte, olt, onu, sn, rack, subrack, slot, porta) = app_com_onu();
        let previa = ne::previa_escrita_de(
            &app,
            ne::PedidoEntrada {
                tipo: "reset".into(),
                olt: olt.clone(),
                rack,
                subrack,
                slot,
                porta,
                onu: onu.clone(),
                sn: sn.clone(),
                nome: "cliente".into(),
                atual: String::new(),
                novo: String::new(),
                modo: None,
                perfil: None,
            },
        )
        .unwrap();

        assert!(previa.resumo.contains("reiniciar a ONU"), "{}", previa.resumo);
        assert_eq!(previa.operacao, "reset_onu");
        assert_eq!(app.auditoria.total(), 0, "prévia não audita: nada aconteceu ainda");

        let r = ne::confirmar_escrita_de(&app, &previa.token).unwrap();
        assert!(r.ok);
        assert!(r.mensagem.contains("reset"));
        assert_eq!(app.auditoria.total(), 1);
        assert_eq!(ne::auditoria_recente_de(&app, 5)[0].resultado, "ok");
    }

    /// Token de uso único: a segunda confirmação falha **e fica auditada como falha**.
    #[test]
    fn confirmar_duas_vezes_falha_e_registra_a_tentativa() {
        let (app, _f, olt, onu, sn, rack, subrack, slot, porta) = app_com_onu();
        let previa = ne::previa_escrita_de(
            &app,
            ne::PedidoEntrada {
                tipo: "reset".into(), olt, rack, subrack, slot, porta, onu, sn,
                nome: String::new(), atual: String::new(), novo: String::new(),
                modo: None, perfil: None,
            },
        )
        .unwrap();

        assert!(ne::confirmar_escrita_de(&app, &previa.token).is_ok());
        let erro = ne::confirmar_escrita_de(&app, &previa.token).expect_err("segunda vez falha");
        assert!(erro.contains("token"), "{erro}");
        assert_eq!(app.auditoria.total(), 2);
        let recente = ne::auditoria_recente_de(&app, 1);
        assert_eq!(recente[0].resultado, "falha");
    }

    /// Prévia de alvo fantasma não emite token.
    #[test]
    fn previa_recusa_onu_que_nao_existe() {
        let (app, _f, olt, _onu, sn, rack, subrack, slot, porta) = app_com_onu();
        let e = ne::previa_escrita_de(
            &app,
            ne::PedidoEntrada {
                tipo: "reset".into(), olt, rack, subrack, slot, porta, onu: "onu-fantasma".into(), sn,
                nome: String::new(), atual: String::new(), novo: String::new(),
                modo: None, perfil: None,
            },
        )
        .expect_err("ONU inexistente");
        assert!(e.contains("inexistente"), "{e}");
        assert_eq!(app.guarda.pendentes(), 0, "nenhum token emitido");
    }

    /// Descrição igual à atual não vira escrita (evita tocar o NE à toa).
    #[test]
    fn descricao_igual_nao_gera_escrita() {
        let (app, fonte, olt, onu, sn, rack, subrack, slot, porta) = app_com_onu();
        let atual = ne::onus_da_pon(&app, &fonte, &olt, Some((rack, subrack, slot, porta)), None, gpon_transport::OrdemOnu::Sn)
            .unwrap()
            .itens
            .iter()
            .find(|o| o.id == onu)
            .unwrap()
            .descricao
            .clone();
        let e = ne::previa_escrita_de(
            &app,
            ne::PedidoEntrada {
                tipo: "descricao".into(), olt, rack, subrack, slot, porta, onu, sn,
                nome: String::new(), atual: atual.clone(), novo: atual,
                modo: None, perfil: None,
            },
        )
        .expect_err("nada a alterar");
        assert!(e.contains("igual ao atual"), "{e}");
    }

    #[test]
    fn operacao_destrutiva_esta_marcada_para_a_ui() {
        let destrutivas: Vec<_> = operacoes_canonicas().into_iter().filter(|o| o.destrutiva).collect();
        assert_eq!(destrutivas.len(), 6, "a UI precisa marcar as 6 destrutivas com ⚠");
    }
}
