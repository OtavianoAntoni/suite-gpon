//! Leituras de **um NE inteiro** no inventário do AMS: as ONTs (para a árvore PON > ONU) e o FDB.
//!
//! Cada uma é **um** `queryData` no `smaCustomGroupQueryPlugin`, com `m_neIds=[neId]`, **sem
//! condição** e teto de [`MAX_LINHAS_NE`] linhas. Lê o banco do AMS, não o NE. Sem laço e sem
//! paginação (R1).
//!
//! # Medido e não medido (24/12/2026, neId 81)
//!
//! Com a condição `<atributo> LIKE %` as duas leituras voltaram **0 linhas** (382 bytes, ~75 ms):
//! o `%` não vale como curinga. **Sem condição**, as ONTs vieram: 4096 linhas (o teto), 1,28 MB,
//! ~2 s, `m_pagingInfo` = `QueryPagingInfo: /149/1/1/9/2/20` (parece cursor do último item; o NE
//! tem mais). A ordem parece textual (na LT7 vieram os PON 1, 10…16 e 2, sem 3…9). **Não há
//! paginação**: com `no_teto` a lista é parcial e PONs inteiros podem faltar. O FDB sem condição
//! **não foi medido**.
//!
//! O PON sai do `friendlyName` (`…:R1.S1.LT4.PON1.ONT122`): o `slotNr` do `moid` **não** é o
//! número da LT. Só o tipo `service=ont` é consultado (`ng2Ont` fica de fora).

use std::collections::BTreeMap;

use crate::argumentos::{self, ArgumentoConsulta, TipoMo};
use crate::cliente::{ATRIBUTO_ALIAS1, ATRIBUTO_ALIAS2, ATRIBUTO_LOC_ID, ATRIBUTO_SERIAL};
use crate::consulta::{self, Achado};
use crate::grafo::Grafo;
use crate::{protocolo, Resultado};

/// Teto de linhas de uma leitura de NE. O de bytes é o da sessão (8 MiB por mensagem).
///
/// Medido ao vivo em 24/12/2026 (neId 81, `IGGR-01`): com 4096 bateu no teto (1.277.092 bytes,
/// 1,95 s, `m_pagingInfo` dizendo que havia mais); com **16384** a OLT inteira veio numa consulta
/// — **4328 ONTs, 1,35 MB, 1,66 s, `no_teto: false`** (112 PONs), e o FDB veio com 6559 linhas em
/// 3,9 s (3,4 MB). O `m_pagingInfo` traz `m_limit` e um cursor (`m_pageInfo`), não um "há mais".
pub const MAX_LINHAS_NE: u32 = 16384;
/// MAC aprendido na porta do usuário.
pub const ATRIBUTO_FDB_MAC: &str = "extendUserPortFdbUserAddress";

/// O `invoke` de `queryData` que pede todas as linhas de `tipo` no NE `ne_id`.
pub fn mensagem(
    tipo: TipoMo,
    atributo: &str,
    ver: &[&str],
    ne_id: i64,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    if ne_id <= 0 {
        return Err(protocolo("neId inválido: a leitura é presa a um NE"));
    }
    let mut g = Grafo::default();
    let condicao = g.texto(atributo);
    let mut nomes = vec![condicao];
    for nome in ver.iter().filter(|n| **n != atributo) {
        nomes.push(g.texto(nome));
    }
    let argumento = argumentos::argumento_consulta(
        &mut g,
        ArgumentoConsulta {
            tipo,
            atributo: condicao,
            // A condição montada aqui é descartada logo abaixo.
            operador: "EQUALS",
            valor: "",
            nomes: Some(nomes),
            ne_ids: &[ne_id],
            maximo: MAX_LINHAS_NE as i32,
        },
    );
    consulta::trocar_lista(&mut g, argumento, "m_queryConditions", Vec::new())?;
    consulta::invocar(g, argumento, consulta::OBJETO_SMA, correlacao)
}

/// O que uma leitura de NE devolveu, com o que se mede dela.
#[derive(Debug)]
pub struct LeituraNe<T> {
    pub itens: Vec<T>,
    /// Tamanho do corpo da resposta.
    pub bytes: usize,
    /// Bateu em [`MAX_LINHAS_NE`]: pode haver mais.
    pub no_teto: bool,
    /// Campos do próprio `BidmQueryResult` (é onde apareceria paginação).
    pub cabecalho: Vec<(String, String)>,
}

/// Posição lida do `friendlyName`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Posicao {
    pub rack: u32,
    pub subrack: u32,
    pub lt: u32,
    pub pon: u32,
    pub ont: u32,
}

impl Posicao {
    /// `<NE>:R1.S1.LT4.PON1.ONT122`. Qualquer outro formato é `None`.
    pub fn do_nome(nome_amigavel: &str) -> Option<Posicao> {
        let mut partes = nome_amigavel.rsplit(':').next()?.split('.');
        let mut numero = |prefixo: &str| -> Option<u32> {
            partes.next()?.strip_prefix(prefixo)?.parse().ok()
        };
        let posicao = Posicao {
            rack: numero("R")?,
            subrack: numero("S")?,
            lt: numero("LT")?,
            pon: numero("PON")?,
            ont: numero("ONT")?,
        };
        partes.next().is_none().then_some(posicao)
    }

    pub fn porta(&self) -> PonDoNe {
        PonDoNe {
            rack: self.rack,
            subrack: self.subrack,
            lt: self.lt,
            pon: self.pon,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PonDoNe {
    pub rack: u32,
    pub subrack: u32,
    pub lt: u32,
    pub pon: u32,
}

/// Uma ONT do NE. O que o AMS não mandou (ou mandou vazio/`null`) é `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OntDoNe {
    pub moid: Option<String>,
    pub nome_amigavel: Option<String>,
    /// Do `friendlyName`.
    pub posicao: Option<Posicao>,
    /// Os três do `moid`.
    pub slot_nr: Option<u32>,
    pub port_nr: Option<u32>,
    pub ont_nr: Option<u32>,
    pub serial: Option<String>,
    pub alias1: Option<String>,
    pub alias2: Option<String>,
    pub loc_id: Option<String>,
}

/// Uma linha do FDB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacDoNe {
    pub moid: Option<String>,
    pub nome_amigavel: Option<String>,
    pub mac: Option<String>,
}

impl MacDoNe {
    /// O `moid` da ONT dona da linha, se o da linha passar por uma (`…/ontNr=N`).
    pub fn ont_moid(&self) -> Option<&str> {
        let moid = self.moid.as_deref()?;
        let inicio = moid.find("/ontNr=")? + 1;
        let fim = moid[inicio..].find('/').map_or(moid.len(), |f| inicio + f);
        Some(&moid[..fim])
    }
}

/// ONTs agrupadas por PON, em ordem. Sem posição legível ficam juntas em `None` (não somem).
pub fn por_pon(onts: &[OntDoNe]) -> BTreeMap<Option<PonDoNe>, Vec<&OntDoNe>> {
    let mut grupos: BTreeMap<_, Vec<&OntDoNe>> = BTreeMap::new();
    for ont in onts {
        let porta = ont.posicao.map(|p| p.porta());
        grupos.entry(porta).or_default().push(ont);
    }
    grupos
}

fn atributo(a: &Achado, nome: &str) -> Option<String> {
    a.atributos
        .iter()
        .find(|(n, v)| n == nome && !v.is_empty() && v != "null")
        .map(|(_, v)| v.clone())
}

fn do_moid(moid: &str, nome: &str) -> Option<u32> {
    crate::moid::campos(moid)?
        .into_iter()
        .find(|(n, _)| *n == nome)
        .and_then(|(_, v)| v.parse().ok())
}

/// Os campos do objeto da resposta, da superclasse para a classe.
fn cabecalho(corpo: &[u8]) -> Resultado<Vec<(String, String)>> {
    let (g, raiz) = crate::decodificar::decodificar(corpo)?;
    let mut saida = vec![(
        "classe".to_owned(),
        g.nome_da_classe(raiz).unwrap_or("?").to_owned(),
    )];
    for (nome, v) in campos_do_objeto(&g, raiz) {
        saida.push((nome.clone(), crate::modelo::rotulo(&g, v)));
        // Campo a campo: é o que diz se a paginação está marcando "há mais".
        if nome == "m_pagingInfo" {
            for (sub, v) in campos_do_objeto(&g, v) {
                saida.push((format!("{nome}.{sub}"), crate::modelo::rotulo(&g, v)));
            }
        }
    }
    Ok(saida)
}

/// `(nome, valor)` dos campos de uma instância, da superclasse para a classe.
fn campos_do_objeto(g: &Grafo, v: crate::grafo::Valor) -> Vec<(String, crate::grafo::Valor)> {
    let Some(crate::grafo::Objeto::Instancia { classe, partes }) = g.obter(v) else {
        return Vec::new();
    };
    crate::grafo::hierarquia(classe)
        .into_iter()
        .zip(partes)
        .flat_map(|(d, parte)| d.campos.iter().zip(&parte.campos))
        .map(|(campo, &v)| (campo.nome.to_string(), v))
        .collect()
}

/// Decodifica e confere o que vale para as duas leituras. Zero linhas é **erro**: não prova que o
/// NE não tem nada.
fn ler(corpo: &[u8], ne_id: i64, o_que: &str) -> Resultado<(Vec<Achado>, Vec<(String, String)>)> {
    let itens = consulta::achados(corpo)?.itens;
    let cabecalho = cabecalho(corpo)?;
    if itens.is_empty() {
        return Err(protocolo(format!(
            "o AMS não devolveu nenhuma linha de {o_que} do neId {ne_id} ({} bytes, {cabecalho:?}); \
             isso não prova que a OLT não tem",
            corpo.len()
        )));
    }
    let pedido = ne_id.to_string();
    if let Some(outro) = itens
        .iter()
        .filter_map(|a| a.ne_id.as_deref())
        .find(|n| *n != pedido)
    {
        return Err(protocolo(format!(
            "o AMS devolveu linha do neId {outro} numa leitura do neId {ne_id}: filtro ignorado"
        )));
    }
    if itens.iter().all(|a| a.moid.is_none()) {
        return Err(protocolo(format!(
            "{} linha(s) de {o_que} sem MObjectId reconhecido: formato não mapeado",
            itens.len()
        )));
    }
    Ok((itens, cabecalho))
}

/// Encheu o teto pedido ou o `m_limit` que o AMS devolveu (caso ele corte abaixo do pedido). O
/// cursor `m_pageInfo` não serve de sinal: não se sabe se vem vazio numa lista completa.
fn encheu(linhas: usize, cabecalho: &[(String, String)]) -> bool {
    let limite = cabecalho
        .iter()
        .find(|(n, _)| n == "m_pagingInfo.m_limit")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .filter(|&l| l > 0)
        .unwrap_or(usize::MAX);
    linhas >= limite.min(MAX_LINHAS_NE as usize)
}

/// Resposta → ONTs, ordenadas por posição (as sem posição no fim).
pub fn onts(corpo: &[u8], ne_id: i64) -> Resultado<LeituraNe<OntDoNe>> {
    let (achados, cabecalho) = ler(corpo, ne_id, "ONT")?;
    let no_teto = encheu(achados.len(), &cabecalho);
    let mut itens: Vec<OntDoNe> = achados
        .into_iter()
        .map(|a| {
            let moid = a.moid.as_ref().map(|m| m.texto.clone());
            let numero = |nome| moid.as_deref().and_then(|m| do_moid(m, nome));
            OntDoNe {
                slot_nr: numero("slotNr"),
                port_nr: numero("portNr"),
                ont_nr: numero("ontNr"),
                posicao: a.nome_amigavel.as_deref().and_then(Posicao::do_nome),
                serial: atributo(&a, ATRIBUTO_SERIAL),
                alias1: atributo(&a, ATRIBUTO_ALIAS1),
                alias2: atributo(&a, ATRIBUTO_ALIAS2),
                loc_id: atributo(&a, ATRIBUTO_LOC_ID),
                nome_amigavel: a.nome_amigavel,
                moid,
            }
        })
        .collect();
    itens.sort_by_key(|o| (o.posicao.is_none(), o.posicao));
    Ok(LeituraNe {
        itens,
        bytes: corpo.len(),
        no_teto,
        cabecalho,
    })
}

/// Resposta → linhas do FDB, na ordem do AMS.
pub fn macs(corpo: &[u8], ne_id: i64) -> Resultado<LeituraNe<MacDoNe>> {
    let (achados, cabecalho) = ler(corpo, ne_id, "FDB")?;
    let no_teto = encheu(achados.len(), &cabecalho);
    let itens = achados
        .into_iter()
        .map(|a| MacDoNe {
            mac: atributo(&a, ATRIBUTO_FDB_MAC),
            moid: a.moid.map(|m| m.texto),
            nome_amigavel: a.nome_amigavel,
        })
        .collect();
    Ok(LeituraNe {
        itens,
        bytes: corpo.len(),
        no_teto,
        cabecalho,
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::grafo::Valor;
    use crate::moid::testes::{instancia, lista};
    use crate::river::{Codificador, VERSAO};

    /// Resposta sintética: `(campos do moid, friendlyName, atributos)`.
    type Linha<'a> = (&'a [(&'a str, &'a str)], &'a str, &'a [(&'a str, &'a str)]);

    fn resposta(linhas: &[Linha<'_>], ne_id: i64) -> Vec<u8> {
        let mut g = Grafo::default();
        let itens = linhas
            .iter()
            .map(|&(id, nome, atributos)| {
                let id = argumentos::mobject_id(&mut g, id);
                let atributos = atributos
                    .iter()
                    .map(|&(n, v)| {
                        let n = g.texto(n);
                        let v = g.texto(v);
                        instancia(&mut g, "teste.Atributo", &[("name", n), ("value", v)])
                    })
                    .collect();
                let atributos = lista(&mut g, atributos);
                let nome = g.texto(nome);
                instancia(
                    &mut g,
                    "teste.BidmDataVO",
                    &[
                        ("attributes", atributos),
                        ("friendlyName", nome),
                        ("id", id),
                        ("m_neId", Valor::Caixa(crate::grafo::Primitivo::Long(ne_id))),
                    ],
                )
            })
            .collect();
        let raiz = lista(&mut g, itens);
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(&g, raiz).unwrap();
        c.saida
    }

    const ID_A: &[(&str, &str)] = &[
        ("elementNr", "149"),
        ("slotNr", "6"),
        ("portNr", "2"),
        ("ontNr", "10"),
    ];
    const ID_B: &[(&str, &str)] = &[
        ("elementNr", "149"),
        ("slotNr", "6"),
        ("portNr", "1"),
        ("ontNr", "3"),
    ];
    const ID_C: &[(&str, &str)] = &[
        ("elementNr", "149"),
        ("slotNr", "6"),
        ("portNr", "1"),
        ("ontNr", "2"),
    ];

    #[test]
    fn teto_vale_o_pedido_ou_o_limite_menor_que_o_ams_devolver() {
        let limite = |l: &str| vec![("m_pagingInfo.m_limit".to_owned(), l.to_owned())];
        let max = MAX_LINHAS_NE as usize;
        assert!(!encheu(max - 1, &[]) && encheu(max, &[]));
        assert!(encheu(4096, &limite("4096")), "o AMS cortou abaixo do pedido");
        assert!(!encheu(4095, &limite("4096")));
        assert!(!encheu(9000, &limite(&max.to_string())));
    }

    #[test]
    fn lista_de_onts_com_posicao_moid_e_atributo_faltando() {
        let completos: &[(&str, &str)] = &[
            (ATRIBUTO_SERIAL, "TESTE0000001"),
            (ATRIBUTO_ALIAS1, "cliente teste"),
            (ATRIBUTO_ALIAS2, "outro"),
        ];
        let faltando: &[(&str, &str)] = &[(ATRIBUTO_ALIAS1, "null"), (ATRIBUTO_ALIAS2, "")];
        let corpo = resposta(
            &[
                (ID_A, "OLT:R1.S1.LT4.PON2.ONT10", completos),
                (ID_B, "nome fora do padrao", faltando),
                (ID_C, "OLT:R1.S1.LT4.PON1.ONT2", faltando),
            ],
            81,
        );
        let lidas = onts(&corpo, 81).unwrap();
        assert_eq!((lidas.itens.len(), lidas.bytes, lidas.no_teto), (3, corpo.len(), false));
        let ordem: Vec<_> = lidas.itens.iter().map(|o| o.ont_nr.unwrap()).collect();
        assert_eq!(ordem, [2, 10, 3], "por posição; sem posição no fim");
        let a = &lidas.itens[1];
        assert_eq!(
            a.moid.as_deref(),
            Some("/elementNr=149/slotNr=6/portNr=2/ontNr=10")
        );
        assert_eq!((a.slot_nr, a.port_nr), (Some(6), Some(2)));
        assert_eq!(a.posicao.map(|p| (p.lt, p.pon, p.ont)), Some((4, 2, 10)));
        assert_eq!(a.alias1.as_deref(), Some("cliente teste"));
        assert_eq!(a.alias2.as_deref(), Some("outro"));
        assert_eq!(a.loc_id, None);
        let sem = &lidas.itens[2];
        assert_eq!((&sem.serial, &sem.alias1, &sem.alias2), (&None, &None, &None));
        assert_eq!(sem.posicao, None);
    }

    #[test]
    fn agrupa_por_pon_sem_perder_quem_nao_tem_posicao() {
        let serial: &[(&str, &str)] = &[(ATRIBUTO_SERIAL, "TESTE0000001")];
        let corpo = resposta(
            &[
                (ID_A, "OLT:R1.S1.LT4.PON2.ONT10", serial),
                (ID_B, "?", serial),
                (ID_C, "OLT:R1.S1.LT4.PON1.ONT2", serial),
                (ID_B, "OLT:R1.S1.LT4.PON1.ONT3", serial),
            ],
            81,
        );
        let lidas = onts(&corpo, 81).unwrap();
        let grupos: Vec<_> = por_pon(&lidas.itens)
            .into_iter()
            .map(|(p, v)| (p.map(|p| (p.lt, p.pon)), v.len()))
            .collect();
        assert_eq!(grupos, [(None, 1), (Some((4, 1)), 2), (Some((4, 2)), 1)]);
    }

    #[test]
    fn resposta_vazia_outro_ne_ou_excesso_de_formato_e_erro() {
        let vazia = resposta(&[], 81);
        let e = onts(&vazia, 81).unwrap_err().to_string();
        assert!(e.contains("nenhuma linha") && e.contains("81"), "{e}");
        assert!(macs(&vazia, 81).is_err());

        let outro = resposta(&[(ID_A, "OLT:R1.S1.LT4.PON2.ONT10", &[])], 7);
        let e = onts(&outro, 81).unwrap_err().to_string();
        assert!(e.contains("filtro ignorado"), "{e}");
    }

    #[test]
    fn linha_do_fdb_amarra_a_ont_pelo_moid() {
        let uni: &[(&str, &str)] = &[
            ("elementNr", "149"),
            ("portNr", "1"),
            ("ontNr", "3"),
            ("uniPortNr", "1"),
        ];
        let porta: &[(&str, &str)] = &[("elementNr", "149"), ("portNr", "1")];
        let mac: &[(&str, &str)] = &[(ATRIBUTO_FDB_MAC, "00:00:5E:00:53:01")];
        let corpo = resposta(&[(uni, "x", mac), (porta, "y", &[])], 81);
        let lidas = macs(&corpo, 81).unwrap();
        assert_eq!(
            lidas.itens[0].ont_moid(),
            Some("/elementNr=149/portNr=1/ontNr=3")
        );
        assert_eq!(lidas.itens[0].mac.as_deref(), Some("00:00:5E:00:53:01"));
        assert_eq!((lidas.itens[1].ont_moid(), &lidas.itens[1].mac), (None, &None));
    }

    #[test]
    fn o_pedido_e_preso_a_um_ne_sem_condicao_e_com_teto() {
        let m = mensagem(TipoMo::ONT, ATRIBUTO_SERIAL, &[ATRIBUTO_ALIAS1], 81, 2).unwrap();
        let contem = |a: &[u8]| m.windows(a.len()).any(|j| j == a);
        assert!(contem(b"queryData"));
        assert!(!contem(b"QueryCondition"), "nenhuma condição vai no pedido");
        assert!(contem(&MAX_LINHAS_NE.to_be_bytes()));
        assert!(contem(ATRIBUTO_ALIAS1.as_bytes()));
        for ne in [0, -1] {
            assert!(mensagem(TipoMo::ONT, ATRIBUTO_SERIAL, &[], ne, 2).is_err());
        }
    }
}
