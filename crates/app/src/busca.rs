//! A busca da barra do topo — o **único** campo de busca do app.
//!
//! - **SN:** o servidor AMS escolhido (servidor inteiro) e, só se ele não achar, as fontes NE em
//!   sequência. Achou, parou: ONT que o AMS devolveu não gasta comando em NE.
//! - **ALIAS:** vem do AMS e **exige OLT** — o trecho só foi medido com `neIds=[n]`; percorrer as
//!   OLTs do servidor seria varredura de custo não medido em produção (R1).
//! - Sem servidor AMS escolhido, ALIAS/VLAN continuam na fonte de laboratório selecionada.
//!
//! Quem não respondeu entra em `nao_consultadas` com o motivo: não é "não achou".

use gpon_transport::Module;
use serde::Serialize;

use crate::ams::{caminho_do_moid, BuscaAmsDto, OntAmsDto};
use crate::ne::{self, Aplicacao, FonteBuscaDto, OnuDto};

const AMS: &str = "AMS";
const NE: &str = "NE";

const ALIAS_EXIGE_OLT: &str = "ALIAS vem do AMS e exige uma OLT: escolha o servidor NM no topo e a \
     OLT na árvore dele, depois busque de novo (no servidor inteiro não há consulta medida)";

/// O que o operador tem escolhido na tela na hora de buscar.
#[derive(Debug, Default, Clone, Copy)]
pub struct ContextoBusca<'a> {
    /// Servidor AMS do seletor "servidor NM".
    pub servidor: Option<&'a str>,
    /// OLT escolhida na árvore desse servidor.
    pub ne_id: Option<i64>,
    /// Fonte NE selecionada na árvore.
    pub fonte: Option<&'a str>,
}

/// Um lugar onde se procurou (ou se deveria ter procurado).
#[derive(Serialize, Debug, Clone)]
pub struct LocalBuscaDto {
    /// `"AMS"` (servidor) ou `"NE"` (fonte direta).
    pub canal: &'static str,
    pub id: String,
    pub rotulo: String,
    pub host: String,
}

#[derive(Serialize, Debug)]
pub struct NaoConsultadoDto {
    pub local: LocalBuscaDto,
    pub motivo: String,
}

/// Uma linha da tabela da barra do topo.
#[derive(Serialize, Debug)]
pub struct ResultadoBuscaDto {
    pub local: LocalBuscaDto,
    /// OLT de origem: o nome dela no AMS, ou o rótulo da fonte NE.
    pub olt: String,
    pub sn: Option<String>,
    pub alias: Option<String>,
    pub posicao: Option<String>,
    /// O AMS não dá estado operacional.
    pub estado: Option<String>,
    /// Resultado do AMS: o que o painel do servidor precisa para abrir a ONT.
    pub ont: Option<OntAmsDto>,
    /// Resultado do NE: o que a ficha da ONU precisa.
    pub onu: Option<OnuDto>,
}

#[derive(Serialize, Debug)]
pub struct BuscaGeralDto {
    pub criterio: String,
    pub valor: String,
    pub modulo: String,
    pub itens: Vec<ResultadoBuscaDto>,
    pub aviso: Option<String>,
    /// Quem respondeu, na ordem da consulta.
    pub consultadas: Vec<LocalBuscaDto>,
    pub nao_consultadas: Vec<NaoConsultadoDto>,
}

pub fn busca_geral_de(
    app: &Aplicacao,
    criterio: &str,
    valor: &str,
    contexto: ContextoBusca,
) -> Result<BuscaGeralDto, String> {
    let valor = valor.trim();
    if valor.is_empty() {
        return Err("informe o valor da busca".into());
    }
    let vazia = BuscaGeralDto {
        criterio: criterio.into(),
        valor: valor.into(),
        modulo: Module::A.tag().to_string(),
        itens: Vec::new(),
        aviso: None,
        consultadas: Vec::new(),
        nao_consultadas: Vec::new(),
    };
    match criterio {
        "sn" => por_sn(app, vazia, contexto.servidor),
        "alias" | "vlan" => {
            // Laboratório: sem servidor escolhido, a fonte selecionada responde como sempre.
            if contexto.servidor.is_none() {
                let lab = ne::fontes_de(app)
                    .into_iter()
                    .find(|f| Some(f.id.as_str()) == contexto.fonte && !f.ao_vivo);
                if let Some(f) = lab {
                    let local = LocalBuscaDto {
                        canal: NE,
                        id: f.id,
                        rotulo: f.rotulo,
                        host: f.host,
                    };
                    return na_fonte_de_lab(app, vazia, local);
                }
            }
            match (criterio, contexto.servidor, contexto.ne_id) {
                ("vlan", ..) => Err("busca por VLAN indisponível nesta fase (depende do serviço \
                                     da ONU — Fase 2)"
                    .into()),
                (_, Some(servidor), Some(ne_id)) => por_alias(app, vazia, servidor, ne_id),
                _ => Err(ALIAS_EXIGE_OLT.into()),
            }
        }
        outro => Err(format!("critério desconhecido: {outro}")),
    }
}

fn por_sn(
    app: &Aplicacao,
    mut r: BuscaGeralDto,
    servidor: Option<&str>,
) -> Result<BuscaGeralDto, String> {
    let servidores = app.fontes_ams_de();
    // Sem escolha no seletor "servidor NM": percorre os servidores AMS cadastrados, um a um, e
    // para no primeiro que devolver a ONT. O operador não precisa saber em qual servidor está.
    let alvos: Vec<String> = match servidor {
        Some(id) => vec![id.to_string()],
        None => servidores.iter().map(|s| s.id.clone()).collect(),
    };
    for id in &alvos {
        let local = local_ams(app, id);
        match app.buscar_ont_ams(id, None, "serial", &serial_para_o_ams(&r.valor)) {
            Ok(busca) => {
                r.consultadas.push(local.clone());
                if !busca.itens.is_empty() {
                    juntar_ams(&mut r, local, busca);
                    return Ok(r);
                }
            }
            Err(motivo) => r.nao_consultadas.push(NaoConsultadoDto { local, motivo }),
        }
    }

    // Dado de laboratório não responde no lugar de instalação real (AMS cadastrado ou OLT ao vivo).
    let so_ao_vivo = !servidores.is_empty() || ne::fontes_de(app).iter().any(|f| f.ao_vivo);
    let nes = ne::busca_nas_fontes(app, "sn", &r.valor, so_ao_vivo)?;
    r.consultadas
        .extend(nes.consultadas.into_iter().map(local_ne));
    r.nao_consultadas
        .extend(nes.nao_consultadas.into_iter().map(|n| NaoConsultadoDto {
            local: local_ne(n.fonte),
            motivo: n.motivo,
        }));
    if let Some(onde) = nes.achada_em {
        let local = local_ne(onde);
        r.modulo = nes.modulo;
        r.aviso = nes.aviso;
        r.itens = nes
            .itens
            .into_iter()
            .map(|o| resultado_ne(local.clone(), o))
            .collect();
        return Ok(r);
    }

    let onde: Vec<String> = r
        .consultadas
        .iter()
        .map(|l| match l.canal {
            AMS => format!("AMS · {} (servidor inteiro)", l.rotulo),
            _ => format!("NE · {}", l.rotulo),
        })
        .collect();
    r.aviso = Some(if onde.is_empty() {
        "nada pôde ser consultado: não dá para dizer se o SN existe".to_string()
    } else {
        format!("SN não encontrado em: {}", onde.join(", "))
    });
    Ok(r)
}

fn por_alias(
    app: &Aplicacao,
    mut r: BuscaGeralDto,
    servidor: &str,
    ne_id: i64,
) -> Result<BuscaGeralDto, String> {
    // Entrada ruim é erro do operador, não "servidor não consultado".
    ams_jmx::cliente::normalizar_alias(&r.valor).map_err(|e| e.to_string())?;
    let local = local_ams(app, servidor);
    match app.buscar_ont_ams(servidor, Some(ne_id), "alias", &r.valor) {
        Ok(busca) => {
            r.consultadas.push(local.clone());
            let olt = busca.olt.clone().unwrap_or_else(|| format!("neId {ne_id}"));
            juntar_ams(&mut r, local, busca);
            let n = r.itens.len();
            let no_teto = r.aviso.take().map(|a| format!("; {a}")).unwrap_or_default();
            r.aviso = Some(format!(
                "{n} ONT(s) de {olt} contêm o trecho (só esta OLT foi consultada){no_teto}"
            ));
        }
        Err(motivo) => {
            r.nao_consultadas.push(NaoConsultadoDto { local, motivo });
            r.aviso = Some("o AMS não pôde ser consultado".into());
        }
    }
    Ok(r)
}

fn na_fonte_de_lab(
    app: &Aplicacao,
    mut r: BuscaGeralDto,
    local: LocalBuscaDto,
) -> Result<BuscaGeralDto, String> {
    let achado = ne::busca_de(app, &local.id, &r.criterio, &r.valor)?;
    r.modulo = achado.modulo;
    r.aviso = achado.aviso;
    r.itens = achado
        .itens
        .into_iter()
        .map(|o| resultado_ne(local.clone(), o))
        .collect();
    r.consultadas.push(local);
    Ok(r)
}

/// A regra do NE vale no AMS: serial só com os 8 hexadecimais é `ALCL`.
fn serial_para_o_ams(valor: &str) -> String {
    if valor.len() == 8 && valor.bytes().all(|b| b.is_ascii_hexdigit()) {
        format!("ALCL{valor}")
    } else {
        valor.to_string()
    }
}

fn local_ams(app: &Aplicacao, id: &str) -> LocalBuscaDto {
    let cadastro = app.fontes_ams_de().into_iter().find(|f| f.id == id);
    let (rotulo, host) = match cadastro {
        Some(f) => (f.rotulo, f.host),
        None => (id.to_string(), String::new()),
    };
    LocalBuscaDto {
        canal: AMS,
        id: id.to_string(),
        rotulo,
        host,
    }
}

fn local_ne(f: FonteBuscaDto) -> LocalBuscaDto {
    LocalBuscaDto {
        canal: NE,
        id: f.id,
        rotulo: f.rotulo,
        host: f.host,
    }
}

fn juntar_ams(r: &mut BuscaGeralDto, local: LocalBuscaDto, busca: BuscaAmsDto) {
    if busca.no_teto {
        r.aviso = Some("o AMS bateu no teto de resultados: pode haver mais".into());
    }
    for mut ont in busca.itens {
        ont.ne_id = ont.ne_id.or(busca.ne_id);
        let olt = ont
            .olt
            .clone()
            .or_else(|| busca.olt.clone())
            .or_else(|| {
                let nome = ont.nome_amigavel.as_deref()?;
                nome.split(':').next().map(str::to_string)
            })
            .or_else(|| {
                let (_, agente) = ont.outros.iter().find(|(n, _)| n == "elementNr")?;
                Some(format!("NE interno {agente} (nome a mapear)"))
            })
            .or_else(|| ont.ne_id.map(|n| format!("neId {n}")))
            .unwrap_or_else(|| "—".to_string());
        r.itens.push(ResultadoBuscaDto {
            local: local.clone(),
            olt,
            sn: ont.serial.clone(),
            alias: ont.alias1.clone().or_else(|| ont.alias2.clone()),
            posicao: ont
                .caminho
                .clone()
                .or_else(|| ont.moid.as_deref().and_then(caminho_do_moid)),
            estado: None,
            ont: Some(ont),
            onu: None,
        });
    }
}

fn resultado_ne(local: LocalBuscaDto, o: OnuDto) -> ResultadoBuscaDto {
    let alias = [&o.nome, &o.descricao]
        .into_iter()
        .find(|t| !t.is_empty())
        .cloned();
    ResultadoBuscaDto {
        olt: local.rotulo.clone(),
        local,
        sn: Some(o.sn.clone()),
        alias,
        posicao: Some(format!("{}/{}/{}/{}", o.rack, o.subrack, o.slot, o.porta)),
        estado: Some(o.estado.clone()),
        ont: None,
        onu: Some(o),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ams::testes::{app, chamadas, entrada, sem_sessao, Compartilhado, Pasta, SENHA_A};
    use crate::ne::testes::{
        enviados, fonte_a, fonte_sem_sessao, CMD_INDICE, CMD_PON, SN_BUSCADO,
    };
    use crate::ne::Ne;
    use gpon_transport::OrdemOnu;
    use std::sync::Arc;

    fn trocar_fontes(app: &Aplicacao, fontes: Vec<Arc<Ne>>) {
        *app.nes.write().unwrap() = fontes;
    }

    /// App com o AMS de mentira cadastrado como `a` (sessão aberta, roteiro limpo).
    fn com_ams(nome: &str) -> (Pasta, Aplicacao, Compartilhado) {
        let pasta = Pasta::nova(nome);
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        r.lock().unwrap().chamadas.clear();
        (pasta, app, r)
    }

    const NO_AMS: ContextoBusca<'static> = ContextoBusca {
        servidor: Some("a"),
        ne_id: None,
        fonte: None,
    };

    fn locais(l: &[LocalBuscaDto]) -> Vec<(&str, &str)> {
        l.iter().map(|l| (l.canal, l.id.as_str())).collect()
    }

    fn fora(r: &BuscaGeralDto) -> Vec<(&str, &str)> {
        r.nao_consultadas
            .iter()
            .map(|n| (n.local.canal, n.local.id.as_str()))
            .collect()
    }

    #[test]
    fn sn_achado_no_ams_nao_gasta_comando_em_ne() {
        let (_pasta, app, r) = com_ams("geral-ams-acha");
        let (ne, pedidos) = fonte_a("n1", true);
        trocar_fontes(&app, vec![ne]);

        let b = busca_geral_de(&app, "sn", SN_BUSCADO, NO_AMS).unwrap();

        assert_eq!(locais(&b.consultadas), [("AMS", "a")]);
        assert!(b.nao_consultadas.is_empty() && b.aviso.is_none());
        assert!(enviados(&pedidos).is_empty(), "o AMS já achou");
        assert_eq!(chamadas(&r), ["servidor ALCL0000AAAA"]);
        let item = &b.itens[0];
        assert_eq!((item.local.canal, item.olt.as_str()), ("AMS", "OLT-TESTE"));
        assert_eq!(item.sn.as_deref(), Some("TESTE0000001"));
        assert_eq!(item.alias.as_deref(), Some("cliente teste"));
        assert_eq!(
            item.posicao.as_deref(),
            Some("LT4 · PON 1 · ONT 7 (1/1/4/1/7)")
        );
        assert!(item.estado.is_none() && item.onu.is_none());
        assert_eq!(item.ont.as_ref().unwrap().ne_id, Some(9));
    }

    #[test]
    fn sn_fora_do_ams_segue_para_os_nes_em_ordem_e_para_no_primeiro() {
        let (_pasta, app, r) = com_ams("geral-ne-acha");
        r.lock().unwrap().vazio = true;
        let (n1, p1) = fonte_a("n1", false);
        let (n2, p2) = fonte_a("n2", true);
        let (n3, p3) = fonte_a("n3", true);
        trocar_fontes(&app, vec![n1, n2, n3]);

        let b = busca_geral_de(&app, "sn", SN_BUSCADO, NO_AMS).unwrap();

        assert_eq!(
            locais(&b.consultadas),
            [("AMS", "a"), ("NE", "n1"), ("NE", "n2")]
        );
        assert_eq!(chamadas(&r), ["servidor ALCL0000AAAA"]);
        assert_eq!(enviados(&p1), [CMD_INDICE]);
        assert_eq!(enviados(&p2), [CMD_INDICE, CMD_PON]);
        assert!(enviados(&p3).is_empty());
        let item = &b.itens[0];
        assert_eq!((item.local.canal, item.olt.as_str()), ("NE", "OLT n2"));
        assert_eq!(item.posicao.as_deref(), Some("1/1/1/1"));
        assert_eq!(item.onu.as_ref().unwrap().id, "ont-1-1-1-1-9");
        assert!(item.estado.is_some() && item.ont.is_none());
    }

    #[test]
    fn sn_com_ams_sem_sessao_conta_como_nao_consultado_e_os_nes_respondem() {
        let pasta = Pasta::nova("geral-sem-sessao");
        let (app, r) = app(&pasta, &SENHA_A);
        sem_sessao(&app, "a");
        r.lock().unwrap().sem_rede = true;
        let (n1, _) = fonte_a("n1", true);
        trocar_fontes(&app, vec![fonte_sem_sessao("x"), n1]);

        let b = busca_geral_de(&app, "sn", SN_BUSCADO, NO_AMS).unwrap();

        assert_eq!(fora(&b), [("AMS", "a"), ("NE", "x")]);
        assert!(
            b.nao_consultadas[0].motivo.contains("AMS sem sessão"),
            "{}",
            b.nao_consultadas[0].motivo
        );
        assert_eq!(locais(&b.consultadas), [("NE", "n1")]);
        assert_eq!(b.itens[0].olt, "OLT n1");
    }

    #[test]
    fn sn_nao_achado_diz_onde_procurou_e_as_fixtures_ficam_de_fora() {
        let (_pasta, app, r) = com_ams("geral-nada");
        r.lock().unwrap().vazio = true;

        // AMS cadastrado, nenhuma OLT ao vivo: os labs embutidos não entram na conta.
        let b = busca_geral_de(&app, "sn", SN_BUSCADO, NO_AMS).unwrap();
        assert!(b.itens.is_empty() && b.nao_consultadas.is_empty());
        assert_eq!(locais(&b.consultadas), [("AMS", "a")]);
        assert_eq!(
            b.aviso.as_deref(),
            Some("SN não encontrado em: AMS · AMS lab (servidor inteiro)")
        );

        // Sem servidor escolhido: o AMS cadastrado é consultado do mesmo jeito.
        r.lock().unwrap().chamadas.clear();
        let b = busca_geral_de(&app, "sn", SN_BUSCADO, ContextoBusca::default()).unwrap();
        assert_eq!(locais(&b.consultadas), [("AMS", "a")]);
        assert!(b.nao_consultadas.is_empty());
        assert_eq!(chamadas(&r), ["servidor ALCL0000AAAA"]);
        assert_eq!(
            b.aviso.as_deref(),
            Some("SN não encontrado em: AMS · AMS lab (servidor inteiro)")
        );
    }

    #[test]
    fn sn_sem_servidor_escolhido_percorre_os_ams_cadastrados_na_ordem() {
        let pasta = Pasta::nova("geral-ams-todos");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams-a.lab")).unwrap();
        app.adicionar_fonte_ams(entrada("b", "ams-b.lab")).unwrap();
        r.lock().unwrap().chamadas.clear();

        // O primeiro cadastrado acha: o segundo nem é consultado.
        let b = busca_geral_de(&app, "sn", SN_BUSCADO, ContextoBusca::default()).unwrap();
        assert_eq!(locais(&b.consultadas), [("AMS", "a")]);
        assert_eq!(chamadas(&r), ["servidor ALCL0000AAAA"]);

        // Nenhum acha: os dois são consultados, na ordem do cadastro.
        r.lock().unwrap().vazio = true;
        r.lock().unwrap().chamadas.clear();
        let b = busca_geral_de(&app, "sn", SN_BUSCADO, ContextoBusca::default()).unwrap();
        assert_eq!(locais(&b.consultadas), [("AMS", "a"), ("AMS", "b")]);
        assert_eq!(
            chamadas(&r),
            ["servidor ALCL0000AAAA", "servidor ALCL0000AAAA"]
        );
    }

    #[test]
    fn sn_so_com_os_oito_hexadecimais_ganha_alcl_no_ams() {
        let (_pasta, app, r) = com_ams("geral-8hex");
        busca_geral_de(&app, "sn", " 0000AAAA ", NO_AMS).unwrap();
        assert_eq!(chamadas(&r)[0], "servidor ALCL0000AAAA");
    }

    #[test]
    fn alias_exige_olt_do_ams_e_so_consulta_ela() {
        let (_pasta, app, r) = com_ams("geral-alias");
        let (ne, pedidos) = fonte_a("n1", true);
        trocar_fontes(&app, vec![ne]);

        let e = busca_geral_de(&app, "alias", "cliente", NO_AMS).unwrap_err();
        assert!(e.contains("AMS") && e.contains("OLT"), "{e}");
        let na_olt = ContextoBusca {
            ne_id: Some(9),
            ..NO_AMS
        };
        assert!(busca_geral_de(&app, "alias", "%%%", na_olt).is_err());
        assert!(busca_geral_de(&app, "vlan", "100", na_olt).is_err());
        assert!(chamadas(&r).is_empty());

        let b = busca_geral_de(&app, "alias", "cliente", na_olt).unwrap();
        assert_eq!(chamadas(&r), ["nes", "alias 9 cliente"]);
        assert_eq!(locais(&b.consultadas), [("AMS", "a")]);
        assert_eq!(
            b.aviso.as_deref(),
            Some("0 ONT(s) de OLT-TESTE contêm o trecho (só esta OLT foi consultada)")
        );
        assert!(enviados(&pedidos).is_empty());
    }

    #[test]
    fn sem_ams_o_laboratorio_busca_por_sn_e_alias_como_antes() {
        let pasta = Pasta::nova("geral-lab");
        let (app, _) = app(&pasta, &[]);
        let fonte = ne::fontes_de(&app)[0].id.clone();
        let olt = ne::olts_de(&app, &fonte).unwrap()[0].id.clone();
        let onu = ne::onus_da_pon(&app, &fonte, &olt, None, None, OrdemOnu::Sn)
            .unwrap()
            .itens
            .into_iter()
            .find(|o| !o.nome.is_empty())
            .unwrap();
        let na_fonte = ContextoBusca {
            fonte: Some(&fonte),
            ..Default::default()
        };

        let b = busca_geral_de(&app, "sn", &onu.sn, ContextoBusca::default()).unwrap();
        assert_eq!(b.itens[0].sn.as_deref(), Some(onu.sn.as_str()));

        let b = busca_geral_de(&app, "alias", &onu.nome, na_fonte).unwrap();
        assert_eq!(locais(&b.consultadas), [("NE", fonte.as_str())]);
        assert!(b.itens.iter().any(|i| i.sn.as_deref() == Some(onu.sn.as_str())));
    }
}
