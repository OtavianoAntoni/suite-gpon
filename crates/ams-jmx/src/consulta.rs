//! `queryData(BidmQueryArgument) -> BidmQueryResult`: busca de ONT por atributo do modelo (a
//! descrição, `desc1`/`desc2` no equipamento). E `queryByMObjectId`, que lê **uma** ONT já
//! localizada ([`mensagem_por_id`]), sem molde.
//!
//! # Resposta (medida numa resposta real)
//!
//! `BidmDataVO` traz `attributes` (lista de `AttributeDataVO{name, type, value}`), `friendlyName`
//! (`<NE>:R1.S1.LT4.PON1.ONT122`), `id` (o `MObjectId` do objeto; `m_parentId` e `m_inParentId`
//! são outros ids) e `m_neId` (o `neId` do inventário).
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
//! **Medido ao vivo:** o plugin de SMA responde a `queryData` por `bponOntSerialNumber`, e
//! `m_neIds` é o `neId` (não o `elementNr`). **Não medido:** o nome de `desc1`/`desc2`, o que volta
//! com `m_attributeNames` vazio ou nulo, e o `basicIdmQueryService`.

use std::collections::HashSet;

use crate::argumentos::{self, TipoMo, CLASSE_MOID, CLASSE_TIPO};
use crate::busca::Operador;
use crate::decodificar::decodificar;
use crate::grafo::{Classe, Grafo, Objeto, Primitivo, Valor};
use crate::moid::{self, Moid};
use crate::river::{ID_CC_ARRAY_LIST, ID_SINGLETON_MAP};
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
/// O atributo de busca provado ao vivo; a sonda o usa quando `--atributo` não vem.
pub const ATRIBUTO_SERIAL: &str = "bponOntSerialNumber";
pub const OPERACAO_POR_ID: &str = "queryByMObjectId";
/// Nomes **supostos** para `desc1`/`desc2`, para pedir de uma vez numa ONT conhecida. Nenhum está
/// confirmado. Os dois primeiros são atributos SMA deste AMS, no mesmo grupo do serial.
pub const CANDIDATOS_ALIAS: [&str; 15] = [
    "bponOntSubscriberId1",
    "bponOntSubscriberId2",
    "bponOntSubscriberLocId",
    "asamIfExtCustomerId",
    "bponOntDesc1",
    "bponOntDesc2",
    "bponOntDescription1",
    "bponOntDescription2",
    "ontDesc1",
    "ontDesc2",
    "desc1",
    "desc2",
    "description1",
    "description2",
    "description",
];

/// O que vai em `m_attributeNames` (os atributos que o servidor deve devolver).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pedir {
    /// O atributo da condição mais os de `ver`.
    #[default]
    Nomeados,
    /// Lista vazia.
    Vazio,
    /// `null`.
    Nulo,
}

#[derive(Clone, Copy, Debug)]
pub struct Consulta<'a> {
    /// Nome do atributo da condição.
    pub atributo: &'a str,
    pub valor: &'a str,
    pub operador: Operador,
    /// Outros atributos a devolver junto (só com [`Pedir::Nomeados`]).
    pub ver: &'a [&'a str],
    pub pedir: Pedir,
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
    // `%` e `*` só no LIKE: qual deles o servidor entende não foi medido.
    let like = c.operador == Operador::Like;
    let proibido = c
        .valor
        .chars()
        .any(|x| x == '?' || x.is_control() || (!like && matches!(x, '*' | '%')));
    if letras < 3 || c.valor.chars().count() > 64 || proibido {
        return Err(protocolo(
            "valor inválido: até 64 caracteres, ao menos 3 letras/dígitos, curinga (% *) só em like",
        ));
    }
    if !(1..=MAX_RESULTADOS).contains(&c.maximo) {
        return Err(protocolo(format!("máximo fora de 1..={MAX_RESULTADOS}")));
    }
    Ok(())
}

/// Põe `novos` na lista do campo `campo` do argumento.
pub(crate) fn trocar_lista(g: &mut Grafo, argumento: Valor, campo: &str, novos: Vec<Valor>) -> Resultado<()> {
    if let Some(Valor::Ref(i)) = g.campo(argumento, campo) {
        if let Some(Objeto::Colecao { itens, .. }) = g.objetos.get_mut(i) {
            *itens = novos;
            return Ok(());
        }
    }
    Err(protocolo(format!("o molde não tem a lista {campo}")))
}

/// Constante de `QueryConditionOperator`, que não usa os nomes do `CustomerOperator`. Só `EQUALS`
/// foi medida; o enum é desserializado por nome, então uma constante que não exista volta como
/// exceção do servidor, nunca como resultado errado.
fn constante_do_operador(operador: Operador) -> &'static str {
    match operador {
        Operador::Igual => "EQUALS",
        Operador::Like => "LIKE",
        Operador::ComecaCom => "BEGIN_WITH",
        Operador::Contem => "CONTAINS",
    }
}

/// Molde + consulta → o argumento pronto, no grafo.
pub fn preencher(molde: &[u8], c: &Consulta<'_>) -> Resultado<(Grafo, Valor)> {
    validar(c)?;
    let (mut g, raiz) = decodificar(molde)?;
    if g.nome_da_classe(raiz) != Some(CLASSE_ARGUMENTO) {
        return Err(protocolo("o molde não é um BidmQueryArgument"));
    }
    let operador = constante_do_operador(c.operador);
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

    match c.pedir {
        Pedir::Nomeados => {
            // O primeiro nome é o mesmo objeto do operando, como no molde (referência repetida).
            let mut nomes = vec![atributo];
            for nome in c.ver.iter().filter(|n| **n != c.atributo) {
                nomes.push(g.texto(nome));
            }
            trocar_lista(&mut g, raiz, "m_attributeNames", nomes)?;
        }
        Pedir::Vazio => trocar_lista(&mut g, raiz, "m_attributeNames", Vec::new())?,
        Pedir::Nulo => {
            *g.campo_mut(raiz, "m_attributeNames")
                .ok_or_else(|| protocolo("o molde não tem m_attributeNames"))? = Valor::Nulo;
        }
    }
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

/// Como [`preencher`], mas em **Rust puro**, sem molde ([`argumentos::argumento_consulta`]). É o
/// caminho do app.
pub fn montar(c: &Consulta<'_>) -> Resultado<(Grafo, Valor)> {
    validar(c)?;
    let mut g = Grafo::default();
    let atributo = g.texto(c.atributo);
    let nomes = match c.pedir {
        Pedir::Nomeados => {
            let mut nomes = vec![atributo];
            for nome in c.ver.iter().filter(|n| **n != c.atributo) {
                nomes.push(g.texto(nome));
            }
            Some(nomes)
        }
        Pedir::Vazio => Some(Vec::new()),
        Pedir::Nulo => None,
    };
    let ne_ids: Vec<i64> = c.ne_id.into_iter().collect();
    let argumento = argumentos::argumento_consulta(
        &mut g,
        argumentos::ArgumentoConsulta {
            tipo: TipoMo::ONT,
            atributo,
            operador: constante_do_operador(c.operador),
            valor: c.valor,
            nomes,
            ne_ids: &ne_ids,
            maximo: c.maximo as i32,
        },
    );
    Ok((g, argumento))
}

/// Mensagem `invoke` completa, sem molde.
pub fn mensagem_pura(consulta: &Consulta<'_>, objeto: &str, correlacao: u32) -> Resultado<Vec<u8>> {
    let (g, argumento) = montar(consulta)?;
    invocar(g, argumento, objeto, correlacao)
}

/// Mensagem `invoke` completa, a partir do molde.
pub fn mensagem(
    molde: &[u8],
    consulta: &Consulta<'_>,
    objeto: &str,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    let (g, argumento) = preencher(molde, consulta)?;
    invocar(g, argumento, objeto, correlacao)
}

/// `invoke` de `queryByMObjectId(tipo, id, false, false[, atributos])`: **uma** ONT pelo id
/// canônico completo (`…/ontNr=N`). Sem `atributos`, usa a forma de 4 parâmetros e o servidor
/// escolhe o que devolver.
pub fn mensagem_por_id(
    objeto: &str,
    tipo: TipoMo,
    moid: &str,
    atributos: &[&str],
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    let campos = moid::campos(moid)
        .filter(|c| c.last().is_some_and(|(nome, _)| *nome == "ontNr"))
        .ok_or_else(|| protocolo("moid incompleto: use /elementNr=…/…/ontNr=N"))?;
    if !atributos.iter().all(|n| nome_valido(n)) {
        return Err(protocolo("nome de atributo inválido"));
    }
    let mut g = Grafo::default();
    let falso = Valor::Caixa(Primitivo::Bool(false));
    let mut parametros = vec![
        argumentos::tipo_mo(&mut g, tipo),
        argumentos::mobject_id(&mut g, &campos),
        falso,
        falso,
    ];
    let mut assinatura = vec![CLASSE_TIPO, CLASSE_MOID, "boolean", "boolean"];
    if !atributos.is_empty() {
        let itens = atributos.iter().map(|n| g.texto(n)).collect();
        parametros.push(g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens,
        }));
        assinatura.push("java.util.Collection");
    }
    jmx::invocar_com_argumentos(
        correlacao,
        &mut g,
        objeto,
        OPERACAO_POR_ID,
        &parametros,
        &assinatura,
    )
}

/// Um `BidmDataVO`.
#[derive(Debug)]
pub struct Achado {
    pub moid: Option<Moid>,
    /// Caminho amigável, ex.: `<NE>:R1.S1.LT4.PON1.ONT122`.
    pub nome_amigavel: Option<String>,
    /// `neId` do inventário (não é o `elementNr` do moid).
    pub ne_id: Option<String>,
    /// `(atributo, valor)`.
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

/// Os atributos de um item: a lista `attributes` do `BidmDataVO`. Em outro formato, procura mapas
/// e objetos `m_name`/`m_value`, deixando de fora o `MObjectId` (que também é um mapa).
fn pares(g: &Grafo, item: Valor) -> Vec<(String, String)> {
    if let Some(lista) = g.campo(item, "attributes") {
        let mut saida = Vec::new();
        for a in g.elementos(lista) {
            if let (Some(nome), Some(valor)) = (g.campo(a, "name"), g.campo(a, "value")) {
                acrescentar(g, nome, valor, &mut saida);
            }
        }
        return saida;
    }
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
            // O item tem três ids (o próprio e os dos pais): o dele é o campo `id`.
            let id = g.campo(item, "id").unwrap_or(item);
            let achado = Achado {
                moid: moid::ler(&g, id),
                nome_amigavel: g
                    .campo(item, "friendlyName")
                    .and_then(|v| g.como_texto(v))
                    .map(str::to_owned),
                ne_id: g.campo(item, "m_neId").and_then(|v| moid::escalar(&g, v)),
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
            pedir: Pedir::Nomeados,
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
            pedir: Pedir::Nomeados,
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
        for valor in ["", "ab", "abc*", "ab%c", "abc?"] {
            assert!(preencher(&molde, &Consulta { valor, ..boa }).is_err(), "{valor}");
        }
        let like = consulta(Operador::Like, None);
        for valor in ["abc*", "%abc%"] {
            assert!(preencher(&molde, &Consulta { valor, ..like }).is_ok(), "{valor}");
        }
        for valor in ["%%%", "ab%", "abc?"] {
            assert!(preencher(&molde, &Consulta { valor, ..like }).is_err(), "{valor}");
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
    fn contains_e_nomes_vazios_ou_nulos() {
        let molde = molde_sintetico("EQUALS");
        let (g, raiz) = preencher(&molde, &consulta(Operador::Contem, Some(9))).unwrap();
        assert!(contem(&invocar(g, raiz, OBJETO_IDM, 2).unwrap(), b"CONTAINS"));

        let base = consulta(Operador::Igual, Some(9));
        let vazio = Consulta {
            pedir: Pedir::Vazio,
            ..base
        };
        let (g, raiz) = preencher(&molde, &vazio).unwrap();
        let nomes = g.campo(raiz, "m_attributeNames").unwrap();
        assert!(g.itens(nomes).unwrap().is_empty());
        // O nome do atributo continua na condição.
        assert!(g.textos_alcancaveis(raiz).contains(&"atributoTeste"));

        let nulo = Consulta {
            pedir: Pedir::Nulo,
            ..base
        };
        let (g, raiz) = preencher(&molde, &nulo).unwrap();
        assert_eq!(g.campo(raiz, "m_attributeNames"), Some(Valor::Nulo));
        let m = invocar(g, raiz, OBJETO_SMA, 2).unwrap();
        assert!(contem(&m, &texto_curto("atributoTeste")));
    }

    #[test]
    fn sem_molde_leva_ne_operador_e_valor() {
        let c = consulta(Operador::Like, Some(9));
        let (g, raiz) = montar(&c).unwrap();
        assert_eq!(g.nome_da_classe(raiz), Some(CLASSE_ARGUMENTO));
        let nes = g.itens(g.campo(raiz, "m_neIds").unwrap()).unwrap();
        assert_eq!(nes, [Valor::Caixa(Primitivo::Long(9))]);
        let nomes = g.itens(g.campo(raiz, "m_attributeNames").unwrap()).unwrap();
        let condicoes = g.itens(g.campo(raiz, "m_queryConditions").unwrap()).unwrap();
        let operando = g.campo(condicoes[0], "m_firstOperand").unwrap();
        // A mesma instância de texto no operando e na lista de nomes.
        assert_eq!(g.campo(operando, "m_attributeName"), Some(nomes[0]));
        let m = mensagem_pura(&c, OBJETO_SMA, 7).unwrap();
        assert!(contem(&m, b"LIKE") && contem(&m, &texto_curto("cliente teste")));
        assert_eq!(&m[..5], &[0x0C, 0, 0, 0, 7]);
    }

    #[test]
    fn invoke_por_id_exige_a_ont_completa() {
        let id = "/elementNr=9/rackNr=1/subrackNr=1/slotNr=6/portNr=1/ontNr=4";
        let sem = mensagem_por_id(OBJETO_IDM, TipoMo::ONT, id, &[], 2).unwrap();
        assert!(contem(&sem, OPERACAO_POR_ID.as_bytes()));
        assert!(sem.ends_with(b"boolean"));
        let com = mensagem_por_id(OBJETO_IDM, TipoMo::ONT, id, &["atributoTeste"], 2).unwrap();
        assert!(com.ends_with(b"java.util.Collection"));
        assert!(contem(&com, &texto_curto("atributoTeste")));
        for ruim in ["", "/elementNr=9", "/elementNr=9/rackNr=1/ontNr=*"] {
            assert!(mensagem_por_id(OBJETO_IDM, TipoMo::ONT, ruim, &[], 2).is_err());
        }
    }

    #[test]
    fn le_o_resultado_sem_misturar_o_id_com_os_atributos() {
        let mut g = Grafo::default();
        let id = argumentos::mobject_id(&mut g, &[("elementNr", "9"), ("ontNr", "4")]);
        let pai = argumentos::mobject_id(&mut g, &[("elementNr", "9"), ("portNr", "1")]);
        let nome = g.texto("atributoTeste");
        let valor = g.texto("cliente teste");
        let atributo = instancia(&mut g, "teste.Atributo", &[("name", nome), ("value", valor)]);
        let atributos = lista(&mut g, vec![atributo]);
        let amigavel = g.texto("NE:R1.S1.LT4.PON1.ONT4");
        let item = instancia(
            &mut g,
            "teste.BidmDataVO",
            &[
                ("attributes", atributos),
                ("friendlyName", amigavel),
                ("id", id),
                ("m_neId", Valor::Caixa(Primitivo::Long(81))),
                ("m_parentId", pai),
            ],
        );
        let raiz = resultado(&mut g, vec![item]);

        let lidos = achados(&codificar(&g, raiz)).unwrap();
        assert_eq!(lidos.itens.len(), 1);
        let primeiro = &lidos.itens[0];
        assert_eq!(primeiro.moid.as_ref().unwrap().texto, "/elementNr=9/ontNr=4");
        assert_eq!(
            primeiro.nome_amigavel.as_deref(),
            Some("NE:R1.S1.LT4.PON1.ONT4")
        );
        assert_eq!(primeiro.ne_id.as_deref(), Some("81"));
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

    /// Resposta real de uma busca por serial. O serial não é comparado (fica fora do repositório).
    #[test]
    fn golden_do_query_data() {
        let Some(corpo) = evidencia("queryData-ont.bin") else {
            eprintln!("golden do queryData ausente: teste não verificou nada");
            return;
        };
        let lidos = achados(&corpo).unwrap();
        assert_eq!(lidos.itens.len(), 1);
        let ont = &lidos.itens[0];
        assert_eq!(
            ont.moid.as_ref().unwrap().texto,
            "/elementNr=149/rackNr=1/subrackNr=1/slotNr=6/portNr=1/ontNr=122"
        );
        assert_eq!(ont.ne_id.as_deref(), Some("81"));
        let amigavel = ont.nome_amigavel.as_deref().unwrap();
        assert!(amigavel.ends_with(":R1.S1.LT4.PON1.ONT122"));
        assert_eq!(ont.atributos.len(), 1);
        assert_eq!(ont.atributos[0].0, ATRIBUTO_SERIAL);
        assert!(lidos.arvore.is_none());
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
        // Sem molde: o argumento montado em Rust e os dois `invoke` têm de sair byte a byte.
        let (g, raiz) = montar(&a_do_molde()).unwrap();
        assert_eq!(codificar(&g, raiz), molde, "argumento em Rust puro");
        assert_eq!(&mensagem_pura(&a_do_molde(), OBJETO_SMA, 2).unwrap()[6..], &invoke[..]);
        if let Some(idm) = evidencia("queryData-idm-invoke.bin") {
            assert_eq!(&mensagem_pura(&a_do_molde(), OBJETO_IDM, 2).unwrap()[6..], &idm[..]);
        }
        let (g, raiz) = decodificar(&molde).unwrap();
        assert_eq!(codificar(&g, raiz), molde, "ida e volta do molde");
        assert_eq!(&invocar(g, raiz, OBJETO_SMA, 2).unwrap()[6..], &invoke[..]);
        let preenchido = mensagem(&molde, &a_do_molde(), OBJETO_SMA, 2).unwrap();
        assert_eq!(&preenchido[6..], &invoke[..]);
        if let Some(idm) = evidencia("queryData-idm-invoke.bin") {
            let preenchido = mensagem(&molde, &a_do_molde(), OBJETO_IDM, 2).unwrap();
            assert_eq!(&preenchido[6..], &idm[..]);
        }
    }

    /// Só verifica algo depois que o `OraculoQueryData` gerar o arquivo (mesmo id dele).
    #[test]
    fn oraculo_do_query_por_id() {
        let Some(invoke) = evidencia("queryByMObjectId-invoke.bin") else {
            eprintln!("oráculo do queryByMObjectId ausente: teste não verificou nada");
            return;
        };
        let id = "/elementNr=1/rackNr=1/subrackNr=1/slotNr=1/portNr=1/ontNr=1";
        let m = mensagem_por_id(OBJETO_IDM, TipoMo::ONT, id, &[], 2).unwrap();
        assert_eq!(&m[6..], &invoke[..]);
    }
}
