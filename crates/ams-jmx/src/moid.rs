//! `MObjectId` → string canônica `/elementNr=…/rackNr=…/…/ontNr=…`.
//!
//! O formato serializado de `MObjectId` **não foi medido campo a campo** (não há `javap` nem golden
//! da resposta de `findCustomers`). São aceitas só duas formas; qualquer outra devolve `None`, e a
//! sonda imprime a árvore em vez de um id possivelmente errado:
//!
//! 1. um texto que já é o id canônico;
//! 2. uma lista/matriz em que cada item é um objeto com um campo `…name` e um campo `…value`,
//!    começando por `elementNr`. A ordem é a do fio; nada é reordenado.
//!
//! O `OraculoRiver`, chamado com um id, grava `moid-lista.bin` e imprime os campos da classe:
//! é o que confirma (ou desmente) a forma 2 sem tocar no AMS.

use crate::grafo::{hierarquia, Grafo, Objeto, Primitivo, Valor};

const PREFIXO: &str = "/elementNr=";
const PRIMEIRO: &str = "elementNr";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moid {
    /// Ex.: `/elementNr=1/rackNr=1/subrackNr=1/slotNr=6/portNr=1/ontNr=122`.
    pub texto: String,
    /// Id interno do NE no AMS (não é o `neId` do inventário NBI).
    pub element_nr: u32,
}

fn de_texto(texto: &str) -> Option<Moid> {
    let numero = texto.strip_prefix(PREFIXO)?.split('/').next()?;
    Some(Moid {
        element_nr: numero.parse().ok()?,
        texto: texto.to_owned(),
    })
}

/// Os campos `(nome, valor)` de um id canônico, para montar o `MObjectId`. `None` se o texto não
/// começa por `/elementNr=` ou se algum par foge de `letras=letras/dígitos`.
pub fn campos(texto: &str) -> Option<Vec<(&str, &str)>> {
    if !texto.starts_with(PREFIXO) {
        return None;
    }
    fn simples(t: &str) -> bool {
        !t.is_empty() && t.bytes().all(|b| b.is_ascii_alphanumeric())
    }
    texto
        .strip_prefix('/')?
        .split('/')
        .map(|par| {
            par.split_once('=')
                .filter(|(nome, valor)| simples(nome) && simples(valor))
        })
        .collect()
}

/// Texto ou número inteiro (primitivo ou em caixa), como texto.
pub(crate) fn escalar(g: &Grafo, v: Valor) -> Option<String> {
    match v {
        Valor::Prim(p) | Valor::Caixa(p) => match p {
            Primitivo::Byte(n) => Some(n.to_string()),
            Primitivo::Short(n) => Some(n.to_string()),
            Primitivo::Int(n) => Some(n.to_string()),
            Primitivo::Long(n) => Some(n.to_string()),
            _ => None,
        },
        _ => g.como_texto(v).map(str::to_owned),
    }
}

/// `(nome, valor)` de um objeto: os campos cujo nome termina em `name` e em `value`.
fn par(g: &Grafo, item: Valor) -> Option<(String, String)> {
    let Some(Objeto::Instancia { classe, partes }) = g.obter(item) else {
        return None;
    };
    let mut nome = None;
    let mut valor = None;
    for (d, parte) in hierarquia(classe).into_iter().zip(partes) {
        for (campo, &v) in d.campos.iter().zip(&parte.campos) {
            let rotulo = campo.nome.to_ascii_lowercase();
            if rotulo.ends_with("name") {
                nome = escalar(g, v);
            } else if rotulo.ends_with("value") {
                valor = escalar(g, v);
            }
        }
    }
    Some((nome?, valor?))
}

/// Itens de um recipiente: lista/matriz/`Involucro` **ou** os itens próprios de uma instância
/// (é assim que `LinkedHashMap` chega: campos `loadFactor`/`threshold` + pares no custom data).
fn itens_do_recipiente(g: &Grafo, recipiente: Valor) -> Vec<Valor> {
    if let Some(itens) = g.itens(recipiente) {
        return itens.to_vec();
    }
    match g.obter(recipiente) {
        Some(Objeto::Instancia { partes, .. }) => partes
            .iter()
            .flat_map(|parte| {
                parte.proprios.iter().filter_map(|item| match item {
                    crate::grafo::Item::Objeto(v) => Some(*v),
                    crate::grafo::Item::Bloco(_) => None,
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Todos os itens têm de ser pares (ou a chave em texto, quando o recipiente é um mapa
/// `chave → MObjectIdField`).
fn pares_de(g: &Grafo, recipiente: Valor) -> Option<Vec<(String, String)>> {
    let mut pares = Vec::new();
    for item in itens_do_recipiente(g, recipiente) {
        if let Some(p) = par(g, item) {
            pares.push(p);
        } else if g.como_texto(item).is_none() {
            // objeto que não é par: o recipiente não é um mapa de campos do MObjectId
            return None;
        }
    }
    Some(pares)
}

/// Id de ONT e afins: o primeiro par tem de ser o `elementNr`.
fn de_pares(g: &Grafo, recipiente: Valor) -> Option<Moid> {
    let pares = pares_de(g, recipiente)?;
    if pares.first()?.0 != PRIMEIRO {
        return None;
    }
    let mut texto = String::new();
    for (nome, valor) in &pares {
        texto.push('/');
        texto.push_str(nome);
        texto.push('=');
        texto.push_str(valor);
    }
    de_texto(&texto)
}

/// O candidato, se todos concordam. Dois ids diferentes é ambiguidade, não escolha.
fn unico(mut candidatos: impl Iterator<Item = Moid>) -> Option<Moid> {
    let primeiro = candidatos.next()?;
    candidatos.all(|m| m == primeiro).then_some(primeiro)
}

/// `neId` de um `MObjectId` de NE: **exatamente** um campo, `neNr` (`/neNr=81`, medido em
/// 24/12/2026). Outra forma (grupo, agente, ONT) ou `null` dá `None`.
pub fn ne_nr(g: &Grafo, id: Valor) -> Option<i64> {
    let mut achados = g
        .alcancaveis(id)
        .into_iter()
        .filter_map(|i| match pares_de(g, Valor::Ref(i))?.as_slice() {
            [(nome, valor)] if nome == "neNr" => valor.parse::<i64>().ok(),
            _ => None,
        });
    let primeiro = achados.next()?;
    achados.all(|n| n == primeiro).then_some(primeiro)
}

/// Id canônico a partir do objeto `MObjectId`.
pub fn ler(g: &Grafo, id: Valor) -> Option<Moid> {
    unico(g.textos_alcancaveis(id).into_iter().filter_map(de_texto)).or_else(|| {
        unico(
            g.alcancaveis(id)
                .into_iter()
                .filter_map(|i| de_pares(g, Valor::Ref(i))),
        )
    })
}

#[cfg(test)]
pub(crate) mod testes {
    use std::path::PathBuf;
    use std::rc::Rc;

    use super::*;
    use crate::decodificar::decodificar;
    use crate::grafo::{Campo, Classe, DescritorClasse, Parte};
    use crate::river::ID_CC_ARRAY_LIST;

    /// Instância **sintética** com campos de objeto (SUID de mentira).
    pub(crate) fn instancia(g: &mut Grafo, classe: &str, campos: &[(&str, Valor)]) -> Valor {
        let descritor = DescritorClasse {
            nome: classe.into(),
            suid: 7,
            tem_write_object: false,
            campos: campos
                .iter()
                .map(|(nome, _)| Campo {
                    nome: (*nome).into(),
                    tipo: Rc::new(Classe::Basica(0x16)),
                    nao_compartilhado: false,
                })
                .collect(),
            superclasse: Rc::new(Classe::Basica(0x16)),
        };
        g.inserir(Objeto::Instancia {
            classe: Rc::new(Classe::Serializavel(descritor)),
            partes: vec![Parte {
                campos: campos.iter().map(|&(_, v)| v).collect(),
                proprios: Vec::new(),
            }],
        })
    }

    pub(crate) fn lista(g: &mut Grafo, itens: Vec<Valor>) -> Valor {
        g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens,
        })
    }

    /// `MObjectId` na forma 2, com nomes de classe e campos **supostos**.
    pub(crate) fn moid_sintetico(g: &mut Grafo, pares: &[(&str, i32)]) -> Valor {
        let itens = pares
            .iter()
            .map(|&(nome, valor)| {
                let nome = g.texto(nome);
                instancia(
                    g,
                    "teste.Campo",
                    &[
                        ("m_name", nome),
                        ("m_value", Valor::Caixa(Primitivo::Int(valor))),
                    ],
                )
            })
            .collect();
        let campos = lista(g, itens);
        instancia(g, "teste.MObjectId", &[("m_fields", campos)])
    }

    #[test]
    fn monta_o_id_na_ordem_do_fio() {
        let mut g = Grafo::default();
        let id = moid_sintetico(
            &mut g,
            &[
                ("elementNr", 149),
                ("rackNr", 1),
                ("subrackNr", 1),
                ("slotNr", 6),
                ("portNr", 1),
                ("ontNr", 122),
            ],
        );
        let m = ler(&g, id).unwrap();
        assert_eq!(
            m.texto,
            "/elementNr=149/rackNr=1/subrackNr=1/slotNr=6/portNr=1/ontNr=122"
        );
        assert_eq!(m.element_nr, 149);
    }

    #[test]
    fn aceita_o_texto_pronto() {
        let mut g = Grafo::default();
        let texto = g.texto("/elementNr=3/rackNr=1");
        let id = instancia(&mut g, "teste.MObjectId", &[("m_cache", texto)]);
        assert_eq!(ler(&g, id).unwrap().element_nr, 3);
    }

    #[test]
    fn forma_desconhecida_ou_ambigua_nao_vira_id() {
        let mut g = Grafo::default();
        let sem_element_nr = moid_sintetico(&mut g, &[("rackNr", 1), ("slotNr", 2)]);
        assert_eq!(ler(&g, sem_element_nr), None);

        let a = g.texto("/elementNr=1");
        let b = g.texto("/elementNr=2");
        let dois = lista(&mut g, vec![a, b]);
        assert_eq!(ler(&g, dois), None);

        assert_eq!(ler(&g, Valor::Nulo), None);
    }

    /// Só verifica algo depois de `OraculoRiver <pasta> <id>...` (arquivos fora do repositório).
    #[test]
    fn oraculo_do_moid() {
        let pasta = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../suite-gpon-evidence/ams-jmx-m2-golden");
        let (Ok(bytes), Ok(esperados)) = (
            std::fs::read(pasta.join("moid-lista.bin")),
            std::fs::read_to_string(pasta.join("moid-lista.txt")),
        ) else {
            eprintln!("oráculo do MObjectId ausente: teste não verificou nada");
            return;
        };
        let (g, raiz) = decodificar(&bytes).unwrap();
        let lidos: Vec<String> = g
            .itens(raiz)
            .unwrap()
            .iter()
            .map(|&v| ler(&g, v).map_or_else(|| g.descrever(v), |m| m.texto))
            .collect();
        assert_eq!(lidos, esperados.lines().collect::<Vec<_>>());
    }
}
