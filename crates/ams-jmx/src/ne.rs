//! `elementNr` do `MObjectId` → nome do NE, **hipótese ainda não provada**.
//!
//! `neNameQueryService.getNeNamesCache()` existe no `MBeanInfo` medido (sem argumentos, devolve
//! `NeNameCache`; o mesmo serviço tem `updateNameCacheNeCreated(papId, neId, neName)`). Não foi
//! medido: (a) se esse `neId` é o `elementNr`; (b) o formato de `NeNameCache`; (c) o tamanho da
//! resposta, que traz o nome de todos os NEs.
//!
//! Por isso a leitura é genérica: procura um par `número → texto` entre os dados próprios de
//! qualquer mapa serializado e só responde se houver um único nome.

use std::collections::BTreeSet;

use crate::decodificar::decodificar;
use crate::grafo::{Item, Objeto, Primitivo, Valor};
use crate::modelo::Lista;
use crate::Resultado;

pub const OBJETO: &str = "application.queries:service=neNameQueryService";
pub const OPERACAO: &str = "getNeNamesCache";

fn numero(v: Valor) -> Option<i64> {
    match v {
        Valor::Caixa(Primitivo::Long(n)) => Some(n),
        Valor::Caixa(Primitivo::Int(n)) => Some(i64::from(n)),
        _ => None,
    }
}

/// Nome do NE de id `element_nr` na resposta de [`OPERACAO`]. `None`: ausente ou ambíguo.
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

/// Todos os pares `(número, nome)` da resposta de [`OPERACAO`], por número.
pub fn nomes(corpo: &[u8]) -> Resultado<Lista<(i64, String)>> {
    let (g, raiz) = decodificar(corpo)?;
    let mut pares = BTreeSet::new();
    for i in g.alcancaveis(raiz) {
        let Objeto::Instancia { partes, .. } = &g.objetos[i] else {
            continue;
        };
        for parte in partes {
            // `HashMap`, `TreeMap` e afins gravam chave e valor alternados depois dos campos.
            let objetos: Vec<Valor> = parte
                .proprios
                .iter()
                .filter_map(|item| match item {
                    Item::Objeto(v) => Some(*v),
                    Item::Bloco(_) => None,
                })
                .collect();
            for par in objetos.chunks_exact(2) {
                if let (Some(id), Some(nome)) = (numero(par[0]), g.como_texto(par[1])) {
                    pares.insert((id, nome.to_owned()));
                }
            }
        }
    }
    let itens: Vec<_> = pares.into_iter().collect();
    let arvore = itens.is_empty().then(|| g.descrever(raiz));
    Ok(Lista { itens, arvore })
}

#[cfg(test)]
mod testes {
    use std::rc::Rc;

    use super::*;
    use crate::grafo::{Classe, DescritorClasse, Grafo, Parte};
    use crate::river::{Codificador, VERSAO};

    /// `java.util.HashMap<Long, String>` no layout do `writeObject` do JDK (sem os campos).
    fn mapa(pares: &[(i64, &str)]) -> Vec<u8> {
        let mut g = Grafo::default();
        let mut proprios = vec![Item::Bloco(vec![0, 0, 0, 16, 0, 0, 0, pares.len() as u8])];
        for &(id, nome) in pares {
            proprios.push(Item::Objeto(Valor::Caixa(Primitivo::Long(id))));
            proprios.push(Item::Objeto(g.texto(nome)));
        }
        let classe = Rc::new(Classe::Serializavel(DescritorClasse {
            nome: "java.util.HashMap".into(),
            suid: 362_498_820_763_181_265,
            tem_write_object: true,
            campos: Vec::new(),
            superclasse: Rc::new(Classe::Basica(0x16)),
        }));
        let raiz = g.inserir(Objeto::Instancia {
            classe,
            partes: vec![Parte {
                campos: Vec::new(),
                proprios,
            }],
        });
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(&g, raiz).unwrap();
        c.saida
    }

    #[test]
    fn acha_o_nome_pela_chave() {
        let corpo = mapa(&[(1, "OLT-A"), (2, "OLT-B")]);
        assert_eq!(ne_do_element_nr(&corpo, 2).unwrap().as_deref(), Some("OLT-B"));
        assert_eq!(ne_do_element_nr(&corpo, 3).unwrap(), None);
        let ambiguo = mapa(&[(1, "OLT-A"), (1, "OLT-B")]);
        assert_eq!(ne_do_element_nr(&ambiguo, 1).unwrap(), None);
    }
}
