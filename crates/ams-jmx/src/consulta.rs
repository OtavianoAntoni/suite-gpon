//! `queryData(BidmQueryArgument) -> BidmQueryResult`: busca de ONT por atributo do modelo (a
//! descrição, `desc1`/`desc2` no equipamento).
//!
//! # O argumento vem de um molde
//!
//! Nem todos os SUID de `com.alcatel.axs.management.query` foram medidos, e SUID não se adivinha.
//! O `oraculo/OraculoQueryData.java` monta um `BidmQueryArgument` com o river do cliente, com uma
//! `QueryCondition` (`m_firstOperand.m_attributeName` = [`MARCA_ATRIBUTO`], `m_condition` =
//! `EQUALS`, `m_value` = [`MARCA_VALOR`]); [`preencher`] troca os marcadores e o operador e
//! reescreve, pelo nome, `m_attributeNames`, `m_neIds` e `m_maxRetrievalResults`. SUID, campos e
//! ordem saem do molde.
//!
//! **Não medido:** como a GUI monta a condição (`m_expectedType`, `m_query` e os outros campos do
//! operando ficam nulos).
//!
//! # Custo (R1)
//!
//! **Não medido.** Busca por trecho, ou sem NE, só com autorização do dono (a sonda exige
//! `AMS_AUTORIZA_AMPLO=1`).
//!
//! **Não medido ao vivo:** qual dos dois MBeans responde por atributo do modelo, se `m_neIds` usa o
//! `neId` ou o `elementNr`, e o formato de `BidmDataVO` (por isso a leitura é genérica).

use std::collections::HashSet;

use crate::argumentos::CLASSE_MOID;
use crate::busca::Operador;
use crate::decodificar::decodificar;
use crate::grafo::{Classe, Grafo, Objeto, Primitivo, Valor};
use crate::moid::{self, Moid};
use crate::river::ID_SINGLETON_MAP;
use crate::{jmx, modelo, protocolo, Resultado};

/// Plugin de consulta de SMA.
pub const OBJETO_SMA: &str = "application.sma:service=smaCustomGroupQueryPlugin";
/// Consulta geral de inventário; tem a mesma operação.
pub const OBJETO_IDM: &str = "application.bidm:service=basicIdmQueryService,type=vaddapp";
pub const OPERACAO: &str = "queryData";
pub const CLASSE_ARGUMENTO: &str = "com.alcatel.axs.api.bidm.BidmQueryArgument";
const CLASSE_OPERADOR_CONSULTA: &str = "com.alcatel.axs.management.query.QueryConditionOperator";
/// Precisam ser iguais às constantes do `OraculoQueryData.java`.
pub const MARCA_ATRIBUTO: &str = "AMSJMXMOLDEATRIBUTO";
pub const MARCA_VALOR: &str = "AMSJMXMOLDEVALOR";
/// Teto de `m_maxRetrievalResults`.
pub const MAX_RESULTADOS: u32 = 100;

#[derive(Clone, Copy, Debug)]
pub struct Consulta<'a> {
    /// Nome do atributo no modelo (sai de `getAttributesByObjectType`).
    pub atributo: &'a str,
    pub valor: &'a str,
    pub operador: Operador,
    /// Outros atributos a devolver junto.
    pub ver: &'a [&'a str],
    /// `None` manda a lista de NEs vazia.
    pub ne_id: Option<i64>,
    pub maximo: u32,
}

fn nome_valido(nome: &str) -> bool {
    (2..=64).contains(&nome.len())
        && nome
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

fn validar(c: &Consulta<'_>) -> Resultado<()> {
    if !nome_valido(c.atributo) || !c.ver.iter().all(|n| nome_valido(n)) {
        return Err(protocolo("nome de atributo inválido"));
    }
    let letras = c.valor.chars().filter(|x| x.is_alphanumeric()).count();
    let curinga = c
        .valor
        .chars()
        .any(|x| matches!(x, '*' | '%' | '?') || x.is_control());
    if letras < 3 || c.valor.chars().count() > 64 || curinga {
        return Err(protocolo(
            "valor inválido: até 64 caracteres, ao menos 3 letras/dígitos, sem curinga",
        ));
    }
    if !(1..=MAX_RESULTADOS).contains(&c.maximo) {
        return Err(protocolo(format!("máximo fora de 1..={MAX_RESULTADOS}")));
    }
    Ok(())
}

/// Põe `novos` na lista do campo `campo` do argumento.
fn trocar_lista(g: &mut Grafo, argumento: Valor, campo: &str, novos: Vec<Valor>) -> Resultado<()> {
    if let Some(Valor::Ref(i)) = g.campo(argumento, campo) {
        if let Some(Objeto::Colecao { itens, .. }) = g.objetos.get_mut(i) {
            *itens = novos;
            return Ok(());
        }
    }
    Err(protocolo(format!("o molde não tem a lista {campo}")))
}

/// Constante de `QueryConditionOperator`, que não usa os nomes do `CustomerOperator`.
fn constante_do_operador(operador: Operador) -> Resultado<&'static str> {
    match operador {
        Operador::Igual => Ok("EQUALS"),
        Operador::Like => Ok("LIKE"),
        Operador::ComecaCom => Ok("BEGIN_WITH"),
        Operador::Contem => Err(protocolo(
            "CONTAINS não confirmado no QueryConditionOperator: use like ou begin_with",
        )),
    }
}

/// Molde + consulta → o argumento pronto, no grafo.
pub fn preencher(molde: &[u8], c: &Consulta<'_>) -> Resultado<(Grafo, Valor)> {
    validar(c)?;
    let (mut g, raiz) = decodificar(molde)?;
    if g.nome_da_classe(raiz) != Some(CLASSE_ARGUMENTO) {
        return Err(protocolo("o molde não é um BidmQueryArgument"));
    }
    let operador = constante_do_operador(c.operador)?;
    let (mut atributo, mut valores, mut operadores) = (None, 0, 0);
    for (i, objeto) in g.objetos.iter_mut().enumerate() {
        match objeto {
            Objeto::Texto(t) if t.as_str() == MARCA_ATRIBUTO => {
                c.atributo.clone_into(t);
                atributo = Some(Valor::Ref(i));
            }
            Objeto::Texto(t) if t.as_str() == MARCA_VALOR => {
                c.valor.clone_into(t);
                valores += 1;
            }
            Objeto::Enumeracao { classe, constante }
                if matches!(&**classe, Classe::Enumeracao(n) if n == CLASSE_OPERADOR_CONSULTA)
                    && constante.as_str() == "EQUALS" =>
            {
                operador.clone_into(constante);
                operadores += 1;
            }
            _ => {}
        }
    }
    let Some(atributo) = atributo.filter(|_| valores == 1 && operadores == 1) else {
        return Err(protocolo(format!(
            "molde inesperado: {} de atributo, {valores} de valor, {operadores} EQUALS",
            usize::from(atributo.is_some())
        )));
    };

    // O primeiro nome é o mesmo objeto do operando, como no molde (river: referência repetida).
    let mut nomes = vec![atributo];
    for nome in c.ver.iter().filter(|n| **n != c.atributo) {
        nomes.push(g.texto(nome));
    }
    trocar_lista(&mut g, raiz, "m_attributeNames", nomes)?;
    let ids = c
        .ne_id
        .map(|n| Valor::Caixa(Primitivo::Long(n)))
        .into_iter()
        .collect();
    trocar_lista(&mut g, raiz, "m_neIds", ids)?;

    let maximo = Primitivo::Int(c.maximo as i32);
    let campo = g
        .campo_mut(raiz, "m_maxRetrievalResults")
        .ok_or_else(|| protocolo("o molde não tem m_maxRetrievalResults"))?;
    *campo = match *campo {
        Valor::Prim(_) => Valor::Prim(maximo),
        _ => Valor::Caixa(maximo),
    };
    Ok((g, raiz))
}

/// O `invoke` de `queryData` no MBean `objeto`.
pub fn invocar(
    mut g: Grafo,
    argumento: Valor,
    objeto: &str,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    jmx::invocar_com_argumentos(
        correlacao,
        &mut g,
        objeto,
        OPERACAO,
        &[argumento],
        &[CLASSE_ARGUMENTO],
    )
}

/// Mensagem `invoke` completa.
pub fn mensagem(
    molde: &[u8],
    consulta: &Consulta<'_>,
    objeto: &str,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    let (g, argumento) = preencher(molde, consulta)?;
    invocar(g, argumento, objeto, correlacao)
}

/// Um `BidmDataVO`.
#[derive(Debug)]
pub struct Achado {
    pub moid: Option<Moid>,
    /// `(atributo, valor)` achados em mapas e em objetos `m_name`/`m_value`.
    pub atributos: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct Achados {
    pub itens: Vec<Achado>,
    /// Árvore do primeiro item sem id ou sem atributo; sem itens, a da resposta.
    pub arvore: Option<String>,
}

fn acrescentar(g: &Grafo, chave: Valor, valor: Valor, saida: &mut Vec<(String, String)>) {
    if let Some(nome) = g.como_texto(chave) {
        let par = (nome.to_owned(), modelo::rotulo(g, valor));
        if !saida.contains(&par) {
            saida.push(par);
        }
    }
}

/// Os atributos de um item. O que pertence ao `MObjectId` (que também é um mapa) fica de fora.
fn pares(g: &Grafo, item: Valor) -> Vec<(String, String)> {
    let todos = g.alcancaveis(item);
    let do_id: HashSet<usize> = todos
        .iter()
        .filter(|&&i| g.nome_da_classe(Valor::Ref(i)) == Some(CLASSE_MOID))
        .flat_map(|&i| g.alcancaveis(Valor::Ref(i)))
        .collect();
    let mut saida = Vec::new();
    for i in todos.into_iter().filter(|i| !do_id.contains(i)) {
        let v = Valor::Ref(i);
        if let (Some(nome), Some(valor)) = (g.campo(v, "m_name"), g.campo(v, "m_value")) {
            acrescentar(g, nome, valor, &mut saida);
        }
        let mapa = g.nome_da_classe(v).is_some_and(|n| n.ends_with("Map"))
            || matches!(
                g.obter(v),
                Some(Objeto::Involucro {
                    id: ID_SINGLETON_MAP,
                    ..
                })
            );
        if mapa {
            for par in g.elementos(v).chunks_exact(2) {
                acrescentar(g, par[0], par[1], &mut saida);
            }
        }
    }
    saida
}

/// Interpreta a resposta de sucesso (`BidmQueryResult extends ArrayList<BidmDataVO>`).
pub fn achados(corpo: &[u8]) -> Resultado<Achados> {
    let (g, raiz) = decodificar(corpo)?;
    let lista = g.elementos(raiz);
    let mut arvore = lista.is_empty().then(|| g.descrever(raiz));
    let itens = lista
        .iter()
        .map(|&item| {
            let achado = Achado {
                moid: moid::ler(&g, item),
                atributos: pares(&g, item),
            };
            if arvore.is_none() && (achado.moid.is_none() || achado.atributos.is_empty()) {
                arvore = Some(g.descrever(item));
            }
            achado
        })
        .collect();
    Ok(Achados { itens, arvore })
}

#[cfg(test)]
mod testes {
    use std::path::PathBuf;
    use std::rc::Rc;

    use super::*;
    use crate::argumentos;
    use crate::grafo::{Campo, Classe, DescritorClasse, Item, Parte};
    use crate::moid::testes::{instancia, lista};
    use crate::river::{Codificador, ID_OBJECT_CLASS, ID_PRIM_INT, VERSAO};

    fn codificar(g: &Grafo, raiz: Valor) -> Vec<u8> {
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(g, raiz).unwrap();
        c.saida
    }

    fn contem(palheiro: &[u8], agulha: &[u8]) -> bool {
        palheiro.windows(agulha.len()).any(|j| j == agulha)
    }

    fn texto_curto(t: &str) -> Vec<u8> {
        let mut v = vec![0x3E, t.len() as u8];
        v.extend_from_slice(t.as_bytes());
        v
    }

    /// Molde **sintético**: nomes de classe e de campo são os medidos; os SUID são de mentira. O
    /// formato verdadeiro vem do `OraculoQueryData`.
    fn molde_sintetico(operador: &str) -> Vec<u8> {
        let mut g = Grafo::default();
        let atributo = g.texto(MARCA_ATRIBUTO);
        let valor = g.texto(MARCA_VALOR);
        let operador = g.inserir(Objeto::Enumeracao {
            classe: Rc::new(Classe::Enumeracao(CLASSE_OPERADOR_CONSULTA.into())),
            constante: operador.into(),
        });
        let operando = instancia(
            &mut g,
            "com.alcatel.axs.management.query.QueryOperand",
            &[
                ("m_attributeKey", Valor::Nulo),
                ("m_attributeName", atributo),
                ("m_objName", Valor::Nulo),
                ("m_prefix", Valor::Nulo),
            ],
        );
        let condicao = instancia(
            &mut g,
            "com.alcatel.axs.management.query.QueryCondition",
            &[
                ("m_condition", operador),
                ("m_expectedType", Valor::Nulo),
                ("m_firstOperand", operando),
                ("m_query", Valor::Nulo),
                ("m_secondOperand", Valor::Nulo),
                ("m_value", valor),
            ],
        );
        let condicoes = lista(&mut g, vec![condicao]);
        let nomes = lista(&mut g, vec![atributo]);
        let marca_ne = Valor::Caixa(Primitivo::Long(1));
        let nes = lista(&mut g, vec![marca_ne]);
        let campo = |nome: &str, tipo| Campo {
            nome: nome.into(),
            tipo: Rc::new(Classe::Basica(tipo)),
            nao_compartilhado: false,
        };
        let classe = Rc::new(Classe::Serializavel(DescritorClasse {
            nome: CLASSE_ARGUMENTO.into(),
            suid: 42,
            tem_write_object: false,
            campos: vec![
                campo("m_attributeNames", ID_OBJECT_CLASS),
                campo("m_maxRetrievalResults", ID_PRIM_INT),
                campo("m_neIds", ID_OBJECT_CLASS),
                campo("m_queryConditions", ID_OBJECT_CLASS),
            ],
            superclasse: Rc::new(Classe::Basica(ID_OBJECT_CLASS)),
        }));
        let raiz = g.inserir(Objeto::Instancia {
            classe,
            partes: vec![Parte {
                campos: vec![nomes, Valor::Prim(Primitivo::Int(20)), nes, condicoes],
                proprios: Vec::new(),
            }],
        });
        codificar(&g, raiz)
    }

    fn consulta<'a>(operador: Operador, ne_id: Option<i64>) -> Consulta<'a> {
        Consulta {
            atributo: "atributoTeste",
            valor: "cliente teste",
            operador,
            ver: &["outroAtributo"],
            ne_id,
            maximo: 5,
        }
    }

    /// Os mesmos valores que o oráculo põe no molde.
    fn a_do_molde() -> Consulta<'static> {
        Consulta {
            atributo: MARCA_ATRIBUTO,
            valor: MARCA_VALOR,
            operador: Operador::Igual,
            ver: &[],
            ne_id: Some(1),
            maximo: 20,
        }
    }

    #[test]
    fn com_os_valores_do_molde_sai_o_mesmo_invoke() {
        let molde = molde_sintetico("EQUALS");
        let (g, raiz) = decodificar(&molde).unwrap();
        let direto = invocar(g, raiz, OBJETO_SMA, 2).unwrap();
        let preenchido = mensagem(&molde, &a_do_molde(), OBJETO_SMA, 2).unwrap();
        assert_eq!(preenchido, direto);
    }

    #[test]
    fn preenche_o_molde() {
        let molde = molde_sintetico("EQUALS");
        let (g, raiz) = preencher(&molde, &consulta(Operador::Like, Some(9))).unwrap();
        let textos = g.textos_alcancaveis(raiz);
        assert!(!textos.contains(&MARCA_ATRIBUTO) && !textos.contains(&MARCA_VALOR));
        let nomes = g.itens(g.campo(raiz, "m_attributeNames").unwrap()).unwrap();
        let condicoes = g.itens(g.campo(raiz, "m_queryConditions").unwrap()).unwrap();
        let operando = g.campo(condicoes[0], "m_firstOperand").unwrap();
        assert_eq!(g.campo(operando, "m_attributeName"), Some(nomes[0]));
        let nomes: Vec<_> = nomes.iter().map(|&n| g.como_texto(n).unwrap()).collect();
        assert_eq!(nomes, ["atributoTeste", "outroAtributo"]);
        let nes = g.itens(g.campo(raiz, "m_neIds").unwrap()).unwrap();
        assert_eq!(nes, [Valor::Caixa(Primitivo::Long(9))]);
        assert_eq!(
            g.campo(raiz, "m_maxRetrievalResults"),
            Some(Valor::Prim(Primitivo::Int(5)))
        );

        let m = invocar(g, raiz, OBJETO_SMA, 2).unwrap();
        assert!(contem(&m, OBJETO_SMA.as_bytes()));
        assert!(contem(&m, &texto_curto("cliente teste")));
        assert!(contem(&m, b"LIKE") && !contem(&m, b"EQUALS"));
        assert!(m.ends_with(CLASSE_ARGUMENTO.as_bytes()));
    }

    #[test]
    fn sem_ne_manda_lista_vazia() {
        let molde = molde_sintetico("EQUALS");
        let (g, raiz) = preencher(&molde, &consulta(Operador::Igual, None)).unwrap();
        let nes = g.itens(g.campo(raiz, "m_neIds").unwrap()).unwrap();
        assert!(nes.is_empty());
    }

    #[test]
    fn recusa_entrada_ruim_e_molde_sem_marca() {
        let molde = molde_sintetico("EQUALS");
        let boa = consulta(Operador::Igual, None);
        assert!(preencher(&molde_sintetico("EQUAL"), &boa).is_err());
        assert!(preencher(&molde, &consulta(Operador::Contem, None)).is_err());
        for valor in ["", "ab", "abc*", "ab%c"] {
            assert!(preencher(&molde, &Consulta { valor, ..boa }).is_err(), "{valor}");
        }
        for atributo in ["", "a b", "x*"] {
            assert!(preencher(&molde, &Consulta { atributo, ..boa }).is_err());
        }
        for maximo in [0, MAX_RESULTADOS + 1] {
            assert!(preencher(&molde, &Consulta { maximo, ..boa }).is_err());
        }
        let mut g = Grafo::default();
        let outro = g.texto("x");
        assert!(preencher(&codificar(&g, outro), &boa).is_err());
    }

    /// Subclasse de `ArrayList`, como o `BidmQueryResult` viaja.
    fn resultado(g: &mut Grafo, itens: Vec<Valor>) -> Valor {
        let base = Rc::new(Classe::Serializavel(DescritorClasse {
            nome: "java.util.ArrayList".into(),
            suid: 7,
            tem_write_object: true,
            campos: Vec::new(),
            superclasse: Rc::new(Classe::Basica(ID_OBJECT_CLASS)),
        }));
        let classe = Rc::new(Classe::Serializavel(DescritorClasse {
            nome: "com.alcatel.axs.api.bidm.BidmQueryResult".into(),
            suid: 7,
            tem_write_object: false,
            campos: Vec::new(),
            superclasse: base,
        }));
        let mut proprios = vec![Item::Bloco(vec![0, 0, 0, 1])];
        proprios.extend(itens.into_iter().map(Item::Objeto));
        g.inserir(Objeto::Instancia {
            classe,
            partes: vec![
                Parte {
                    campos: Vec::new(),
                    proprios,
                },
                Parte {
                    campos: Vec::new(),
                    proprios: Vec::new(),
                },
            ],
        })
    }

    #[test]
    fn le_o_resultado_sem_misturar_o_id_com_os_atributos() {
        let mut g = Grafo::default();
        let id = argumentos::mobject_id(&mut g, &[("elementNr", "9"), ("ontNr", "4")]);
        let nome = g.texto("atributoTeste");
        let valor = g.texto("cliente teste");
        let atributo = instancia(&mut g, "teste.Atributo", &[("m_name", nome), ("m_value", valor)]);
        let atributos = lista(&mut g, vec![atributo]);
        let item = instancia(
            &mut g,
            "teste.BidmDataVO",
            &[("m_attributes", atributos), ("m_id", id)],
        );
        let raiz = resultado(&mut g, vec![item]);

        let lidos = achados(&codificar(&g, raiz)).unwrap();
        assert_eq!(lidos.itens.len(), 1);
        let primeiro = &lidos.itens[0];
        assert_eq!(primeiro.moid.as_ref().unwrap().texto, "/elementNr=9/ontNr=4");
        assert_eq!(
            primeiro.atributos,
            [("atributoTeste".to_owned(), "cliente teste".to_owned())]
        );
        assert!(lidos.arvore.is_none());
    }

    #[test]
    fn resultado_vazio_leva_a_arvore() {
        let mut g = Grafo::default();
        let raiz = resultado(&mut g, Vec::new());
        let lidos = achados(&codificar(&g, raiz)).unwrap();
        assert!(lidos.itens.is_empty());
        assert!(lidos.arvore.unwrap().contains("BidmQueryResult"));
    }

    fn evidencia(arquivo: &str) -> Option<Vec<u8>> {
        let pasta = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../suite-gpon-evidence/ams-jmx-m2-golden");
        std::fs::read(pasta.join(arquivo)).ok()
    }

    /// Byte a byte contra o river do cliente. Só roda depois que o `OraculoQueryData` gerar os
    /// arquivos.
    #[test]
    fn oraculo_do_query_data() {
        let (Some(molde), Some(invoke)) = (
            evidencia("queryData-molde.bin"),
            evidencia("queryData-invoke.bin"),
        ) else {
            eprintln!("oráculo do queryData ausente: teste não verificou nada");
            return;
        };
        let (g, raiz) = decodificar(&molde).unwrap();
        assert_eq!(codificar(&g, raiz), molde, "ida e volta do molde");
        assert_eq!(&invocar(g, raiz, OBJETO_SMA, 2).unwrap()[6..], &invoke[..]);
        let preenchido = mensagem(&molde, &a_do_molde(), OBJETO_SMA, 2).unwrap();
        assert_eq!(&preenchido[6..], &invoke[..]);
    }
}
