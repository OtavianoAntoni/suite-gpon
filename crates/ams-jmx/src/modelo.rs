//! Metadados do modelo: que tipos de objeto um NE tem e que atributos cada tipo tem.
//!
//! Assinaturas medidas no `MBeanInfo` dos plugins de consulta:
//! `getObjectTypesByNeModel(String neType, String neVersion) -> Set` e
//! `getAttributesByObjectType(String neType, String neVersion, MObjectType) -> Map`.
//!
//! **Não medido ao vivo:** o formato dos valores do `Map` e se o plugin de SMA conhece atributos do
//! modelo (como a descrição da ONT) ou só os de SMA. Por isso a leitura é genérica e a árvore da
//! resposta vai junto quando nada é reconhecido.

use crate::argumentos::{self, TipoMo, CLASSE_TIPO};
use crate::decodificar::decodificar;
use crate::grafo::{Grafo, Objeto, Valor};
use crate::{jmx, moid, Resultado};

/// Modelo consultado: o mesmo dos `MObjectType` (`nemodel.iSAM.6.2`).
pub const TIPO_NE: &str = "iSAM";
pub const VERSAO_NE: &str = "6.2";
pub const OPERACAO_TIPOS: &str = "getObjectTypesByNeModel";
pub const OPERACAO_ATRIBUTOS: &str = "getAttributesByObjectType";
/// Quantos textos de um valor complexo entram no rótulo.
const MAX_TEXTOS: usize = 6;

/// Resposta lida: os itens e, quando não há nenhum, a árvore para mapear o formato.
#[derive(Debug)]
pub struct Lista<T> {
    pub itens: Vec<T>,
    pub arvore: Option<String>,
}

pub fn mensagem_tipos(objeto: &str, correlacao: u32) -> Resultado<Vec<u8>> {
    let mut g = Grafo::default();
    let tipo_ne = g.texto(TIPO_NE);
    let versao = g.texto(VERSAO_NE);
    jmx::invocar_com_argumentos(
        correlacao,
        &mut g,
        objeto,
        OPERACAO_TIPOS,
        &[tipo_ne, versao],
        &["java.lang.String", "java.lang.String"],
    )
}

pub fn mensagem_atributos(objeto: &str, tipo: TipoMo, correlacao: u32) -> Resultado<Vec<u8>> {
    let mut g = Grafo::default();
    let tipo_ne = g.texto(TIPO_NE);
    let versao = g.texto(VERSAO_NE);
    let tipo = argumentos::tipo_mo(&mut g, tipo);
    jmx::invocar_com_argumentos(
        correlacao,
        &mut g,
        objeto,
        OPERACAO_ATRIBUTOS,
        &[tipo_ne, versao, tipo],
        &["java.lang.String", "java.lang.String", CLASSE_TIPO],
    )
}

/// Texto curto de um valor qualquer de uma resposta.
pub(crate) fn rotulo(g: &Grafo, v: Valor) -> String {
    if let Some(texto) = moid::escalar(g, v) {
        return texto;
    }
    match g.obter(v) {
        None => match v {
            Valor::Nulo => "null".to_owned(),
            Valor::Prim(p) | Valor::Caixa(p) => format!("{p:?}"),
            Valor::Ref(_) => "?".to_owned(),
        },
        Some(Objeto::Enumeracao { constante, .. }) => constante.clone(),
        Some(_) => {
            if g.nome_da_classe(v) == Some(CLASSE_TIPO) {
                let parte = |nome| g.campo(v, nome).and_then(|c| g.como_texto(c));
                if let (Some(d), Some(s)) = (parte("m_domain"), parte("m_service")) {
                    return format!("{d}:{s}");
                }
            }
            let classe = g
                .nome_da_classe(v)
                .and_then(|n| n.rsplit('.').next())
                .unwrap_or("lista");
            let mut textos = g.textos_alcancaveis(v);
            textos.truncate(MAX_TEXTOS);
            format!("{classe}: {}", textos.join(" | "))
        }
    }
}

/// Resposta de [`OPERACAO_TIPOS`], em ordem alfabética.
pub fn tipos(corpo: &[u8]) -> Resultado<Lista<String>> {
    let (g, raiz) = decodificar(corpo)?;
    let mut itens: Vec<String> = g.elementos(raiz).iter().map(|&t| rotulo(&g, t)).collect();
    itens.sort();
    let arvore = itens.is_empty().then(|| g.descrever(raiz));
    Ok(Lista { itens, arvore })
}

/// Resposta de [`OPERACAO_ATRIBUTOS`]: `(chave, resumo do valor)`, em ordem alfabética.
pub fn atributos(corpo: &[u8]) -> Resultado<Lista<(String, String)>> {
    let (g, raiz) = decodificar(corpo)?;
    let mut itens: Vec<(String, String)> = g
        .elementos(raiz)
        .chunks_exact(2)
        .map(|par| (rotulo(&g, par[0]), rotulo(&g, par[1])))
        .collect();
    itens.sort();
    let arvore = itens.is_empty().then(|| g.descrever(raiz));
    Ok(Lista { itens, arvore })
}

#[cfg(test)]
mod testes {
    use std::rc::Rc;

    use super::*;
    use crate::grafo::{Classe, DescritorClasse, Item, Parte};
    use crate::river::{Codificador, ID_OBJECT_CLASS, VERSAO};

    /// Conjunto ou mapa: classe com `writeObject` cujos objetos próprios são `itens`.
    fn recipiente(g: &mut Grafo, classe: &str, itens: Vec<Valor>) -> Valor {
        let classe = Rc::new(Classe::Serializavel(DescritorClasse {
            nome: classe.into(),
            suid: 7,
            tem_write_object: true,
            campos: Vec::new(),
            superclasse: Rc::new(Classe::Basica(ID_OBJECT_CLASS)),
        }));
        let mut proprios = vec![Item::Bloco(vec![0, 0, 0, 16])];
        proprios.extend(itens.into_iter().map(Item::Objeto));
        g.inserir(Objeto::Instancia {
            classe,
            partes: vec![Parte {
                campos: Vec::new(),
                proprios,
            }],
        })
    }

    fn codificar(g: &Grafo, raiz: Valor) -> Vec<u8> {
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(g, raiz).unwrap();
        c.saida
    }

    fn utf(t: &str) -> Vec<u8> {
        let mut v = (t.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(t.as_bytes());
        v
    }

    #[test]
    fn invoke_dos_atributos() {
        let m = mensagem_atributos("d:k=v", TipoMo::ONT, 2).unwrap();
        let mut fim = Vec::new();
        fim.extend_from_slice(&[0x09, 0, 0, 0, 3]);
        for tipo in ["java.lang.String", "java.lang.String", CLASSE_TIPO] {
            fim.extend_from_slice(&utf(tipo));
        }
        assert!(m.ends_with(&fim));
        assert!(m
            .windows(utf(OPERACAO_ATRIBUTOS).len())
            .any(|j| j == utf(OPERACAO_ATRIBUTOS)));
    }

    #[test]
    fn le_conjunto_de_tipos() {
        let mut g = Grafo::default();
        let ont = argumentos::tipo_mo(&mut g, TipoMo::ONT);
        let ng2 = argumentos::tipo_mo(&mut g, TipoMo::NG2_ONT);
        let raiz = recipiente(&mut g, "java.util.HashSet", vec![ont, ng2]);
        let lidos = tipos(&codificar(&g, raiz)).unwrap();
        assert_eq!(
            lidos.itens,
            ["nemodel.iSAM.6.2:ng2Ont", "nemodel.iSAM.6.2:ont"]
        );
        assert!(lidos.arvore.is_none());
    }

    #[test]
    fn le_mapa_de_atributos() {
        let mut g = Grafo::default();
        let b = g.texto("beta");
        let vb = g.texto("dois");
        let a = g.texto("alfa");
        let va = g.texto("um");
        let raiz = recipiente(&mut g, "java.util.HashMap", vec![b, vb, a, va]);
        let lidos = atributos(&codificar(&g, raiz)).unwrap();
        let esperado = [("alfa", "um"), ("beta", "dois")];
        let esperado: Vec<(String, String)> = esperado
            .iter()
            .map(|&(n, v)| (n.to_owned(), v.to_owned()))
            .collect();
        assert_eq!(lidos.itens, esperado);
    }

    #[test]
    fn resposta_sem_itens_leva_a_arvore() {
        let mut g = Grafo::default();
        let raiz = recipiente(&mut g, "java.util.HashMap", Vec::new());
        let lidos = atributos(&codificar(&g, raiz)).unwrap();
        assert!(lidos.itens.is_empty());
        assert!(lidos.arvore.unwrap().contains("java.util.HashMap"));
    }
}
