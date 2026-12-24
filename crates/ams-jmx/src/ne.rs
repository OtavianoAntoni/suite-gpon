//! Lista de NEs do AMS: `neId` → nome.
//!
//! `neNameQueryService.getNeNamesCache()` (sem argumentos) devolve o nome de todos os NEs numa só
//! resposta. Layout medido ao vivo em 23/12/2026:
//!
//! ```text
//! com.alcatel.axs.app.queries.NeNameCache
//!   m_cache: java.util.TreeMap<Long papId,
//!              java.util.LinkedHashMap<Long neId, String neName>>
//! ```
//!
//! A chave interna é o `neId` do inventário, que **não** é o `elementNr` do `MObjectId`.
//!
//! O `elementNr` é o id do **agente** (no cliente, `Agent.getMObjectId()` monta `/elementNr=<id>` e
//! `Ne.getMObjectId()` monta `/neNr=<id>`). `neListService.findAgentParent(Long)` devolve o NE do
//! agente — medido ao vivo em 24/12/2026.

use std::collections::BTreeSet;

use crate::decodificar::decodificar;
use crate::grafo::{Grafo, Primitivo, Valor};
use crate::modelo::Lista;
use crate::{jmx, moid, Resultado};

pub const OBJETO: &str = "application.queries:service=neNameQueryService";
pub const OPERACAO: &str = "getNeNamesCache";
pub const OBJETO_LISTA: &str = "application.nemgr:service=neListService";
pub const OPERACAO_PAI: &str = "findAgentParent";

/// `invoke` de `findAgentParent` para **um** `elementNr`.
pub fn mensagem_pai(element_nr: u32, correlacao: u32) -> Resultado<Vec<u8>> {
    let agente = Valor::Caixa(Primitivo::Long(i64::from(element_nr)));
    jmx::invocar_com_argumentos(
        correlacao,
        &mut Grafo::default(),
        OBJETO_LISTA,
        OPERACAO_PAI,
        &[agente],
        &["java.lang.Long"],
    )
}

/// `neId` na resposta de [`OPERACAO_PAI`]. `None`: o pai não é um NE (ou não há).
pub fn ne_do_pai(corpo: &[u8]) -> Resultado<Option<i64>> {
    let (g, raiz) = decodificar(corpo)?;
    Ok(moid::ne_nr(&g, raiz))
}
pub const CLASSE_CACHE: &str = "com.alcatel.axs.app.queries.NeNameCache";
const CAMPO_CACHE: &str = "m_cache";

fn numero(v: Valor) -> Option<i64> {
    match v {
        Valor::Caixa(Primitivo::Long(n)) => Some(n),
        Valor::Caixa(Primitivo::Int(n)) => Some(i64::from(n)),
        _ => None,
    }
}

/// Nome do NE cujo `neId` é igual a `element_nr`. `None`: ausente ou ambíguo.
///
/// Só vale quando os dois números coincidem, o que não é garantido (ver o topo do módulo).
pub fn ne_do_element_nr(corpo: &[u8], element_nr: u32) -> Resultado<Option<String>> {
    let mut achados = nomes(corpo)?
        .itens
        .into_iter()
        .filter(|(id, _)| *id == i64::from(element_nr))
        .map(|(_, nome)| nome);
    let primeiro = achados.next();
    Ok(match achados.next() {
        None => primeiro,
        Some(_) => None,
    })
}

/// Todos os pares `(neId, nome)` da resposta de [`OPERACAO`], de todos os PAPs, por `neId`.
///
/// Resposta de outro formato dá lista vazia e a árvore do que veio.
pub fn nomes(corpo: &[u8]) -> Resultado<Lista<(i64, String)>> {
    let (g, raiz) = decodificar(corpo)?;
    let mut pares = BTreeSet::new();
    let cache = (g.nome_da_classe(raiz) == Some(CLASSE_CACHE))
        .then(|| g.campo(raiz, CAMPO_CACHE))
        .flatten();
    if let Some(cache) = cache {
        // Em mapa, `elementos` devolve chave e valor alternados.
        for pap in g.elementos(cache).chunks_exact(2) {
            for ne in g.elementos(pap[1]).chunks_exact(2) {
                if let (Some(id), Some(nome)) = (numero(ne[0]), g.como_texto(ne[1])) {
                    pares.insert((id, nome.to_owned()));
                }
            }
        }
    }
    let itens: Vec<_> = pares.into_iter().collect();
    let arvore = itens.is_empty().then(|| g.descrever(raiz));
    Ok(Lista { itens, arvore })
}

/// `(neId, nome, papId)` da mesma resposta, por `neId`. A chave de fora do cache é o PAP (o
/// agrupamento do AMS); só o número é conhecido. Um `neId` em dois PAPs fica com o primeiro.
pub fn nomes_com_pap(corpo: &[u8]) -> Resultado<Vec<(i64, String, i64)>> {
    let (g, raiz) = decodificar(corpo)?;
    let mut por_ne = std::collections::BTreeMap::new();
    if g.nome_da_classe(raiz) == Some(CLASSE_CACHE) {
        if let Some(cache) = g.campo(raiz, CAMPO_CACHE) {
            for pap in g.elementos(cache).chunks_exact(2) {
                let Some(pap_id) = numero(pap[0]) else { continue };
                for ne in g.elementos(pap[1]).chunks_exact(2) {
                    if let (Some(id), Some(nome)) = (numero(ne[0]), g.como_texto(ne[1])) {
                        por_ne.entry(id).or_insert_with(|| (nome.to_owned(), pap_id));
                    }
                }
            }
        }
    }
    Ok(por_ne.into_iter().map(|(id, (nome, pap))| (id, nome, pap)).collect())
}

/// Filtro do `--nes`: sem filtro tudo casa; número é o `neId` exato; texto é trecho do nome, sem
/// diferenciar maiúsculas.
pub fn casa(filtro: Option<&str>, id: i64, nome: &str) -> bool {
    let Some(filtro) = filtro else { return true };
    match filtro.parse::<i64>() {
        Ok(n) => id == n,
        Err(_) => nome.to_lowercase().contains(&filtro.to_lowercase()),
    }
}

#[cfg(test)]
mod testes {
    use std::rc::Rc;

    use super::*;
    use crate::grafo::{Campo, Classe, DescritorClasse, Grafo, Item, Objeto, Parte};
    use crate::river::{Codificador, VERSAO};

    /// Classe sintética: o SUID não importa para a leitura.
    fn classe(
        nome: &str,
        tem_write_object: bool,
        campos: &[&str],
        superclasse: Rc<Classe>,
    ) -> Rc<Classe> {
        let campos = campos
            .iter()
            .map(|c| Campo {
                nome: (*c).into(),
                tipo: Rc::new(Classe::Basica(0x16)),
                nao_compartilhado: false,
            })
            .collect();
        Rc::new(Classe::Serializavel(DescritorClasse {
            nome: nome.into(),
            suid: 1,
            tem_write_object,
            campos,
            superclasse,
        }))
    }

    fn objeto_base() -> Rc<Classe> {
        Rc::new(Classe::Basica(0x16))
    }

    /// O que o `writeObject` de um mapa grava: um bloco com o tamanho e os pares.
    fn entradas(pares: Vec<(i64, Valor)>) -> Vec<Item> {
        let mut itens = vec![Item::Bloco((pares.len() as u32).to_be_bytes().to_vec())];
        for (chave, valor) in pares {
            itens.push(Item::Objeto(Valor::Caixa(Primitivo::Long(chave))));
            itens.push(Item::Objeto(valor));
        }
        itens
    }

    fn mapa_de_nes(g: &mut Grafo, nes: &[(i64, &str)]) -> Valor {
        let pares = nes.iter().map(|&(id, n)| (id, g.texto(n))).collect();
        let hash = classe("java.util.HashMap", true, &[], objeto_base());
        g.inserir(Objeto::Instancia {
            classe: classe("java.util.LinkedHashMap", false, &[], hash),
            partes: vec![
                Parte {
                    campos: Vec::new(),
                    proprios: entradas(pares),
                },
                Parte {
                    campos: Vec::new(),
                    proprios: Vec::new(),
                },
            ],
        })
    }

    fn codificar(g: &Grafo, raiz: Valor) -> Vec<u8> {
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(g, raiz).unwrap();
        c.saida
    }

    /// `NeNameCache` no layout medido, com um mapa interno por PAP.
    fn cache(paps: &[(i64, &[(i64, &str)])]) -> Vec<u8> {
        let mut g = Grafo::default();
        let por_pap = paps
            .iter()
            .map(|&(pap, nes)| (pap, mapa_de_nes(&mut g, nes)))
            .collect();
        let arvore = g.inserir(Objeto::Instancia {
            classe: classe("java.util.TreeMap", true, &["comparator"], objeto_base()),
            partes: vec![Parte {
                campos: vec![Valor::Nulo],
                proprios: entradas(por_pap),
            }],
        });
        let raiz = g.inserir(Objeto::Instancia {
            classe: classe(CLASSE_CACHE, false, &[CAMPO_CACHE], objeto_base()),
            partes: vec![Parte {
                campos: vec![arvore],
                proprios: Vec::new(),
            }],
        });
        codificar(&g, raiz)
    }

    fn pai(campos: &[(&str, &str)]) -> Vec<u8> {
        let mut g = Grafo::default();
        let id = crate::argumentos::mobject_id(&mut g, campos);
        codificar(&g, id)
    }

    #[test]
    fn pai_do_agente_so_vale_se_for_um_ne() {
        assert_eq!(ne_do_pai(&pai(&[("neNr", "9")])).unwrap(), Some(9));
        for outro in [
            &[("elementNr", "9")][..],
            &[("nodeGroupNr", "9")][..],
            &[("neNr", "9"), ("rackNr", "1")][..],
        ] {
            assert_eq!(ne_do_pai(&pai(outro)).unwrap(), None, "{outro:?}");
        }
        let nulo = codificar(&Grafo::default(), Valor::Nulo);
        assert_eq!(ne_do_pai(&nulo).unwrap(), None);
    }

    #[test]
    fn pedido_do_pai_leva_um_long_e_a_assinatura() {
        let m = mensagem_pai(9, 2).unwrap();
        for trecho in [OBJETO_LISTA, OPERACAO_PAI, "java.lang.Long"] {
            assert!(
                m.windows(trecho.len()).any(|j| j == trecho.as_bytes()),
                "{trecho}"
            );
        }
    }

    /// Resposta real do `findAgentParent` (serializada pelo river do cliente), fora do repositório.
    #[test]
    fn resposta_medida_do_find_agent_parent() {
        let arquivo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../suite-gpon-evidence/ams-enelement-20261224/resposta-4.bin");
        let Ok(corpo) = std::fs::read(arquivo) else {
            eprintln!("golden do findAgentParent ausente: teste não verificou nada");
            return;
        };
        assert_eq!(ne_do_pai(&corpo).unwrap(), Some(81));
    }

    #[test]
    fn junta_os_nes_de_todos_os_paps_por_id() {
        let corpo = cache(&[
            (6, &[(30, "OLT-C"), (2, "OLT-B")]),
            (14, &[(10, "OLT-A")]),
        ]);
        let lista = nomes(&corpo).unwrap();
        let esperado = [(2, "OLT-B"), (10, "OLT-A"), (30, "OLT-C")];
        assert_eq!(
            lista.itens,
            esperado.map(|(id, n)| (id, n.to_string())).to_vec()
        );
        assert!(lista.arvore.is_none());
    }

    #[test]
    fn leva_o_pap_junto() {
        let corpo = cache(&[(6, &[(30, "OLT-C")]), (14, &[(10, "OLT-A")])]);
        assert_eq!(
            nomes_com_pap(&corpo).unwrap(),
            [(10, "OLT-A".to_string(), 14), (30, "OLT-C".to_string(), 6)]
        );
    }

    #[test]
    fn id_de_pap_nao_vira_ne() {
        let corpo = cache(&[(6, &[])]);
        let lista = nomes(&corpo).unwrap();
        assert!(lista.itens.is_empty());
        assert!(lista.arvore.is_some());
    }

    #[test]
    fn outro_formato_nao_e_adivinhado() {
        let mut g = Grafo::default();
        let mapa = mapa_de_nes(&mut g, &[(1, "OLT-A")]);
        let lista = nomes(&codificar(&g, mapa)).unwrap();
        assert!(lista.itens.is_empty());
        assert!(lista.arvore.unwrap().contains("java.util.LinkedHashMap"));
    }

    #[test]
    fn acha_o_nome_pela_chave() {
        let corpo = cache(&[(6, &[(1, "OLT-A"), (2, "OLT-B")])]);
        assert_eq!(ne_do_element_nr(&corpo, 2).unwrap().as_deref(), Some("OLT-B"));
        assert_eq!(ne_do_element_nr(&corpo, 3).unwrap(), None);
        let ambiguo = cache(&[(6, &[(1, "OLT-A")]), (14, &[(1, "OLT-B")])]);
        assert_eq!(ne_do_element_nr(&ambiguo, 1).unwrap(), None);
    }

    #[test]
    fn filtro_por_numero_exato_ou_trecho_do_nome() {
        assert!(casa(None, 1, "OLT-A"));
        assert!(casa(Some("1"), 1, "OLT-A"));
        assert!(!casa(Some("1"), 10, "OLT-1"));
        assert!(casa(Some("olt-a"), 1, "OLT-A"));
        assert!(!casa(Some("olt-b"), 1, "OLT-A"));
    }
}
