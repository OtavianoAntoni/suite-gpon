//! `findCustomers`: busca de ONT por serial no inventário do AMS.
//!
//! Dois caminhos ([`Alvo`]):
//! - `SmaService.findCustomers(List<CustomerCriteria>)` — provado ao vivo;
//! - `QueryService.findCustomers(List<CustomerCriteria>, Collection)` — o da GUI. O `MBeanInfo`
//!   medido chama o 2º parâmetro de `mObjectIds` (coleção de `MObjectId`, não de `neId` numérico).
//!   **Não medido:** o que a GUI passa quando busca na rede toda, e o que o servidor faz com uma
//!   coleção vazia (tudo ou nada).
//!
//! # Operador
//!
//! O padrão **desta biblioteca** é `EQUAL` ([`Operador::Igual`]), o único provado ao vivo. O padrão
//! da GUI Nokia não foi medido. `LIKE`, `CONTAINS` e `BEGIN_WITH` têm **custo desconhecido no
//! servidor (R1): não rodar ao vivo sem autorização do dono**. Curingas continuam recusados. Os
//! `NOT_*` ficam de fora de propósito: negar um serial devolve quase a base inteira.
//!
//! # Formato do serial
//!
//! Maiúsculas e sem `:` (ex.: `ALCL` + 8 hexadecimais). O `:` é recusado e as minúsculas são
//! convertidas antes do envio. Medido no PoC: com `:` voltou 0 resultado e sem `:` voltou 1 (com
//! seriais diferentes, então é indício e não prova).
//!
//! # Cobertura
//!
//! A busca pergunta pelos dois tipos que têm o atributo neste AMS, `service=ont` e
//! `service=ng2Ont` ([`TIPOS_ONT`]). Ao vivo só foi provada a forma com `ont` sozinho.
//!
//! # Argumentos
//!
//! São montados em Rust ([`crate::argumentos`]). O caminho do **molde** ([`mensagem_do_molde`], os
//! bytes que o river do cliente produz com [`MARCADOR_SERIAL`] no lugar do serial) fica só para
//! comparar com o oráculo (`oraculo/OraculoRiver.java`).

use crate::argumentos::{self, TipoMo, CLASSE_CRITERIO, CLASSE_OPERADOR};
use crate::decodificar::decodificar;
use crate::grafo::{Classe, Grafo, Objeto, Valor};
use crate::moid::{self, Moid};
use crate::river::ID_CC_ARRAY_LIST;
use crate::{jmx, protocolo, Resultado};

pub const OBJETO: &str = "application.sma:service=SmaService";
pub const OBJETO_GUI: &str = "application.queries:service=queryService,type=vaddapp";
pub const OPERACAO: &str = "findCustomers";
/// Precisa ser igual à constante do `OraculoRiver.java`.
pub const MARCADOR_SERIAL: &str = "AMSJMXMOLDESERIAL";
/// Atributo pesquisado.
pub const ATRIBUTO_SERIAL: &str = "bponOntSerialNumber";
/// Tipos de ONT com o atributo, na ordem do `put`.
pub const TIPOS_ONT: [TipoMo; 2] = [TipoMo::ONT, TipoMo::NG2_ONT];
const ASSINATURA: &str = "java.util.List";
const ASSINATURA_IDS: &str = "java.util.Collection";

/// Constantes de `CustomerOperator` aceitas. Ver o aviso de custo no topo do módulo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Operador {
    #[default]
    Igual,
    Like,
    Contem,
    ComecaCom,
}

impl Operador {
    const TODOS: [Operador; 4] = [Self::Igual, Self::Like, Self::Contem, Self::ComecaCom];

    /// Nome da constante Java.
    pub fn constante(self) -> &'static str {
        match self {
            Self::Igual => "EQUAL",
            Self::Like => "LIKE",
            Self::Contem => "CONTAINS",
            Self::ComecaCom => "BEGIN_WITH",
        }
    }

    /// Aceita o nome da constante, sem diferenciar maiúsculas.
    pub fn de_nome(nome: &str) -> Option<Self> {
        Self::TODOS
            .into_iter()
            .find(|o| o.constante().eq_ignore_ascii_case(nome))
    }

    /// Busca parcial: custo no servidor não medido.
    pub fn custo_desconhecido(self) -> bool {
        self != Self::Igual
    }
}

/// Qual serviço recebe a busca.
#[derive(Clone, Copy, Debug)]
pub enum Alvo<'a> {
    Sma,
    Gui {
        /// Ids canônicos (ex.: `/elementNr=9`) que restringem a busca; vazio manda lista vazia.
        ids: &'a [&'a str],
    },
}

/// Só letras e dígitos: nada de curinga, que viraria varredura no servidor.
fn validar_serial(serial: &str) -> Resultado<()> {
    if (8..=32).contains(&serial.len()) && serial.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(protocolo("serial inválido: 8 a 32 letras/dígitos, sem separador"))
    }
}

/// Confere o molde, põe o serial no lugar do marcador e ajusta o operador.
fn preencher(molde: &[u8], serial: &str, operador: Operador) -> Resultado<(Grafo, Valor)> {
    validar_serial(serial)?;
    let serial = serial.to_ascii_uppercase();
    let (mut g, raiz) = decodificar(molde)?;
    match g.itens(raiz) {
        Some([c]) if g.nome_da_classe(*c) == Some(CLASSE_CRITERIO) => {}
        _ => return Err(protocolo("o molde não é uma lista com um CustomerCriteria")),
    }
    let mut operadores = Vec::new();
    let mut trocas = 0;
    for objeto in &mut g.objetos {
        match objeto {
            Objeto::Texto(t) => {
                if t == MARCADOR_SERIAL {
                    t.clone_from(&serial);
                    trocas += 1;
                }
            }
            Objeto::Enumeracao { classe, constante } => {
                if matches!(&**classe, Classe::Enumeracao(n) if n == CLASSE_OPERADOR) {
                    operadores.push(constante.clone());
                    operador.constante().clone_into(constante);
                }
            }
            _ => {}
        }
    }
    if operadores != ["EQUAL"] {
        return Err(protocolo(format!(
            "o molde tem de vir com o operador EQUAL; tem {operadores:?}"
        )));
    }
    if trocas != 1 {
        return Err(protocolo(format!("o molde tem {trocas} marcadores de serial")));
    }
    Ok((g, raiz))
}

/// O 2º argumento do caminho da GUI, dentro do mesmo grafo dos critérios.
fn colecao_de_ids(g: &mut Grafo, ids: &[&str]) -> Resultado<Valor> {
    let itens = ids
        .iter()
        .map(|&id| -> Resultado<Valor> {
            let campos = moid::campos(id)
                .ok_or_else(|| protocolo("id de MObjectId inválido (/elementNr=…)"))?;
            Ok(argumentos::mobject_id(g, &campos))
        })
        .collect::<Resultado<Vec<_>>>()?;
    Ok(g.inserir(Objeto::Colecao {
        tipo: ID_CC_ARRAY_LIST,
        itens,
    }))
}

/// Põe os critérios, já no grafo, dentro do `invoke` do alvo.
fn invocacao(
    mut g: Grafo,
    criterios: Valor,
    alvo: Alvo<'_>,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    match alvo {
        Alvo::Sma => jmx::invocar_com_argumentos(
            correlacao,
            &mut g,
            OBJETO,
            OPERACAO,
            &[criterios],
            &[ASSINATURA],
        ),
        Alvo::Gui { ids } => {
            let ids = colecao_de_ids(&mut g, ids)?;
            jmx::invocar_com_argumentos(
                correlacao,
                &mut g,
                OBJETO_GUI,
                OPERACAO,
                &[criterios, ids],
                &[ASSINATURA, ASSINATURA_IDS],
            )
        }
    }
}

/// Mensagem `invoke` completa para `findCustomers`, nos [`TIPOS_ONT`].
pub fn mensagem(
    serial: &str,
    operador: Operador,
    alvo: Alvo<'_>,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    mensagem_com_tipos(&TIPOS_ONT, serial, operador, alvo, correlacao)
}

fn mensagem_com_tipos(
    tipos: &[TipoMo],
    serial: &str,
    operador: Operador,
    alvo: Alvo<'_>,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    validar_serial(serial)?;
    let serial = serial.to_ascii_uppercase();
    let mut g = Grafo::default();
    let criterios = argumentos::criterios(
        &mut g,
        tipos,
        ATRIBUTO_SERIAL,
        operador.constante(),
        &serial,
    );
    invocacao(g, criterios, alvo, correlacao)
}

/// Como [`mensagem`], mas com os critérios tirados de um molde do oráculo (os tipos são os dele).
/// Só para comparação.
pub fn mensagem_do_molde(
    molde: &[u8],
    serial: &str,
    operador: Operador,
    alvo: Alvo<'_>,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    let (g, criterios) = preencher(molde, serial, operador)?;
    invocacao(g, criterios, alvo, correlacao)
}

/// `classe → SUID` de tudo que o fluxo descreve, para conferir com o quadro de
/// [`crate::argumentos`].
pub fn quadro_suid(fluxo: &[u8]) -> Resultado<Vec<(String, i64)>> {
    fn juntar(classe: &Classe, quadro: &mut Vec<(String, i64)>) {
        match classe {
            Classe::Serializavel(d) => {
                if !quadro.iter().any(|(n, _)| *n == d.nome) {
                    quadro.push((d.nome.clone(), d.suid));
                }
                juntar(&d.superclasse, quadro);
            }
            Classe::Matriz(c) => juntar(c, quadro),
            Classe::Basica(_) | Classe::Enumeracao(_) => {}
        }
    }
    let (g, _) = decodificar(fluxo)?;
    let mut quadro = Vec::new();
    for objeto in &g.objetos {
        match objeto {
            Objeto::Instancia { classe, .. } => juntar(classe, &mut quadro),
            Objeto::Matriz { componente, .. } => juntar(componente, &mut quadro),
            _ => {}
        }
    }
    Ok(quadro)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Atributo {
    pub nome: String,
    pub valor: String,
}

/// Um item da resposta (`CustomerDataVO`).
#[derive(Debug)]
pub struct Ocorrencia {
    /// Valor de [`ATRIBUTO_SERIAL`], se veio.
    pub serial: Option<String>,
    /// `None` quando o formato do `MObjectId` não foi reconhecido.
    pub moid: Option<Moid>,
    pub atributos: Vec<Atributo>,
}

#[derive(Debug)]
pub struct Achados {
    pub itens: Vec<Ocorrencia>,
    /// Árvore do primeiro item sem id reconhecido, para mapear o formato.
    pub sem_id: Option<String>,
}

/// `m_attributes`: lista de `AttributeDataVO { m_name, m_value }`.
fn atributos(g: &Grafo, cliente: Valor) -> Vec<Atributo> {
    let lista = g.campo(cliente, "m_attributes");
    lista
        .and_then(|l| g.itens(l))
        .unwrap_or_default()
        .iter()
        .filter_map(|&a| {
            let nome = g.como_texto(g.campo(a, "m_name")?)?.to_owned();
            let v = g.campo(a, "m_value")?;
            let valor = moid::escalar(g, v).unwrap_or_else(|| g.descrever(v).trim_end().to_owned());
            Some(Atributo { nome, valor })
        })
        .collect()
}

/// Interpreta a resposta de sucesso (`List<CustomerDataVO>`).
pub fn achados(corpo: &[u8]) -> Resultado<Achados> {
    let (g, raiz) = decodificar(corpo)?;
    let lista = g
        .itens(raiz)
        .ok_or_else(|| protocolo("a resposta não é uma lista"))?;
    let mut sem_id = None;
    let itens = lista
        .iter()
        .map(|&cliente| {
            let atributos = atributos(&g, cliente);
            let moid = moid::ler(&g, g.campo(cliente, "m_id").unwrap_or(cliente));
            if moid.is_none() && sem_id.is_none() {
                sem_id = Some(g.descrever(cliente));
            }
            Ocorrencia {
                serial: atributos
                    .iter()
                    .find(|a| a.nome == ATRIBUTO_SERIAL)
                    .map(|a| a.valor.clone()),
                moid,
                atributos,
            }
        })
        .collect();
    Ok(Achados { itens, sem_id })
}

/// Classe e mensagem de uma resposta de falha.
pub fn descrever_excecao(corpo: &[u8]) -> Resultado<String> {
    let (g, raiz) = decodificar(corpo)?;
    let classe = g.nome_da_classe(raiz).unwrap_or("?");
    let mensagem = g
        .campo(raiz, "detailMessage")
        .and_then(|v| g.como_texto(v))
        .unwrap_or("(sem mensagem)");
    Ok(format!("{classe}: {mensagem}"))
}

#[cfg(test)]
mod testes {
    use std::path::PathBuf;
    use std::rc::Rc;

    use super::*;
    use crate::argumentos::CLASSE_MOID;
    use crate::grafo::{Campo, DescritorClasse, Parte};
    use crate::moid::testes::{instancia, lista, moid_sintetico};
    use crate::river::{Codificador, VERSAO};

    fn codificar(g: &Grafo, raiz: Valor) -> Vec<u8> {
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(g, raiz).unwrap();
        c.saida
    }

    /// Molde **sintético**: campos e SUID de mentira (só os nomes das classes são os reais).
    /// Serve para testar a troca e a reescrita; o formato verdadeiro vem do `OraculoRiver`.
    fn molde_sintetico(operador: &str, texto: &str) -> Vec<u8> {
        let mut g = Grafo::default();
        let campo = |nome: &str| Campo {
            nome: nome.into(),
            tipo: Rc::new(Classe::Basica(0x16)),
            nao_compartilhado: false,
        };
        let classe = Rc::new(Classe::Serializavel(DescritorClasse {
            nome: CLASSE_CRITERIO.into(),
            suid: 42,
            tem_write_object: false,
            campos: vec![campo("operador"), campo("valor")],
            superclasse: Rc::new(Classe::Basica(0x16)),
        }));
        let operador = g.inserir(Objeto::Enumeracao {
            classe: Rc::new(Classe::Enumeracao(CLASSE_OPERADOR.into())),
            constante: operador.into(),
        });
        let valor = g.texto(texto);
        let criterio = g.inserir(Objeto::Instancia {
            classe,
            partes: vec![Parte {
                campos: vec![operador, valor],
                proprios: Vec::new(),
            }],
        });
        let raiz = lista(&mut g, vec![criterio]);
        codificar(&g, raiz)
    }

    fn contem(palheiro: &[u8], agulha: &[u8]) -> bool {
        palheiro.windows(agulha.len()).any(|j| j == agulha)
    }

    fn texto_curto(t: &str) -> Vec<u8> {
        let mut v = vec![0x3E, t.len() as u8];
        v.extend_from_slice(t.as_bytes());
        v
    }

    fn utf(t: &str) -> Vec<u8> {
        let mut v = (t.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(t.as_bytes());
        v
    }

    fn vezes(palheiro: &[u8], agulha: &[u8]) -> usize {
        palheiro.windows(agulha.len()).filter(|j| *j == agulha).count()
    }

    fn sma(serial: &str, operador: Operador) -> Resultado<Vec<u8>> {
        mensagem(serial, operador, Alvo::Sma, 2)
    }

    fn do_molde(molde: &[u8], serial: &str) -> Resultado<Vec<u8>> {
        mensagem_do_molde(molde, serial, Operador::Igual, Alvo::Sma, 2)
    }

    #[test]
    fn invoke_em_rust_com_os_dois_tipos() {
        let m = sma("teste0000001", Operador::Igual).unwrap();
        assert_eq!(&m[..8], &[0x0C, 0, 0, 0, 2, 0x06, 0x02, 0x04]);
        let mut meio = vec![0x05, 0, 0, 0, 1, 0x53, 1, 0x5A, 0x04, 0x09];
        meio.extend_from_slice(&utf(CLASSE_CRITERIO));
        assert!(contem(&m, &meio));
        // `HashMap`: 16 baldes, 2 entradas.
        assert!(contem(&m, &[0x32, 8, 0, 0, 0, 16, 0, 0, 0, 2]));
        // Cada tipo com o seu domínio; `ont` antes (mesmo balde, ordem do `put`).
        assert_eq!(vezes(&m, &texto_curto("nemodel.iSAM.6.2")), 2);
        let posicao = |a: Vec<u8>| m.windows(a.len()).position(|j| j == a).unwrap();
        assert!(posicao(texto_curto("ont")) < posicao(texto_curto("ng2Ont")));
        assert!(contem(&m, &0x35A3_8A57_u32.to_be_bytes()));
        assert!(contem(&m, &0xF71A_55FE_u32.to_be_bytes()));
        // O nome do atributo é um literal: escrito uma vez, depois só referência.
        assert_eq!(vezes(&m, &texto_curto(ATRIBUTO_SERIAL)), 1);
        // minúsculas viram maiúsculas.
        let mut fim = texto_curto("TESTE0000001");
        fim.extend_from_slice(&[0x09, 0, 0, 0, 1]);
        fim.extend_from_slice(&utf("java.util.List"));
        assert!(m.ends_with(&fim));
    }

    #[test]
    fn invoke_com_o_serial_no_lugar_do_marcador() {
        let molde = molde_sintetico("EQUAL", MARCADOR_SERIAL);
        let m = do_molde(&molde, "teste0000001").unwrap();
        assert_eq!(&m[..8], &[0x0C, 0, 0, 0, 2, 0x06, 0x02, 0x04]);
        let mut meio = vec![0x35, 0x08];
        meio.extend_from_slice(&utf("findCustomers"));
        // um parâmetro, sem marcador de tipo: direto a lista.
        meio.extend_from_slice(&[0x05, 0, 0, 0, 1, 0x53, 1, 0x5A, 0x04, 0x09]);
        assert!(contem(&m, &meio));
        // minúsculas viram maiúsculas.
        let mut fim = texto_curto("TESTE0000001");
        fim.extend_from_slice(&[0x09, 0, 0, 0, 1]);
        fim.extend_from_slice(&utf("java.util.List"));
        assert!(m.ends_with(&fim));
        let quadro = quadro_suid(&molde).unwrap();
        assert_eq!(quadro, [(String::from(CLASSE_CRITERIO), 42_i64)]);
    }

    #[test]
    fn troca_o_operador() {
        for nome in ["like", "CONTAINS", "Begin_With"] {
            let op = Operador::de_nome(nome).unwrap();
            assert!(op.custo_desconhecido());
            let m = sma("TESTE0000001", op).unwrap();
            assert!(contem(&m, &utf(op.constante())), "{nome}");
            assert!(!contem(&m, &utf("EQUAL")), "{nome}");
        }
        assert_eq!(Operador::de_nome("equal"), Some(Operador::default()));
        assert_eq!(Operador::de_nome("NOT_EQUAL"), None);
    }

    #[test]
    fn gui_sem_ids_manda_lista_vazia() {
        let alvo = Alvo::Gui { ids: &[] };
        let m = mensagem("TESTE0000001", Operador::Igual, alvo, 2).unwrap();
        assert!(contem(&m, OBJETO_GUI.as_bytes()));
        let mut fim = texto_curto("TESTE0000001");
        fim.extend_from_slice(&[0x52, 0x5A, 0x09, 0, 0, 0, 2]);
        fim.extend_from_slice(&utf("java.util.List"));
        fim.extend_from_slice(&utf("java.util.Collection"));
        assert!(m.ends_with(&fim));
    }

    #[test]
    fn gui_com_ids_monta_mobjectid() {
        let alvo = Alvo::Gui {
            ids: &["/elementNr=9"],
        };
        let m = mensagem("TESTE0000001", Operador::Igual, alvo, 2).unwrap();
        assert!(contem(&m, &utf(CLASSE_MOID)));
        assert!(contem(&m, &utf("java.util.LinkedHashMap")));
        assert!(contem(&m, &texto_curto("elementNr")));
        assert!(contem(&m, &texto_curto("9")));

        for ruim in ["", "/elementNr=", "/rackNr=1", "/elementNr=9/x", "/elementNr=*"] {
            let ids = [ruim];
            let alvo = Alvo::Gui { ids: &ids };
            let r = mensagem("TESTE0000001", Operador::Igual, alvo, 2);
            assert!(r.is_err(), "{ruim}");
        }
    }

    #[test]
    fn recusa_curinga_molde_com_outro_operador_e_molde_sem_marcador() {
        let bom = molde_sintetico("EQUAL", MARCADOR_SERIAL);
        for serial in ["", "ABC", "TESTE000*", "TESTE%000001", "TEST:0000001"] {
            assert!(do_molde(&bom, serial).is_err(), "{serial}");
            assert!(sma(serial, Operador::Igual).is_err(), "{serial}");
        }
        let like = molde_sintetico("LIKE", MARCADOR_SERIAL);
        assert!(do_molde(&like, "TESTE0000001").is_err());
        let fixo = molde_sintetico("EQUAL", "outro");
        assert!(do_molde(&fixo, "TESTE0000001").is_err());
    }

    #[test]
    fn acha_o_id_em_texto() {
        let mut g = Grafo::default();
        let id = g.texto("/elementNr=1/rackNr=1");
        let outro = g.texto("x");
        let cliente = lista(&mut g, vec![outro, id]);
        let raiz = lista(&mut g, vec![cliente]);
        let a = achados(&codificar(&g, raiz)).unwrap();
        assert_eq!(a.itens.len(), 1);
        assert_eq!(a.itens[0].moid.as_ref().unwrap().element_nr, 1);
        assert_eq!(a.itens[0].serial, None);
        assert!(a.sem_id.is_none());
    }

    /// `CustomerDataVO` sintético com os nomes de campo medidos.
    fn cliente(g: &mut Grafo, atributos: &[(&str, &str)], moid: Valor) -> Valor {
        let itens = atributos
            .iter()
            .map(|&(nome, valor)| {
                let nome = g.texto(nome);
                let valor = g.texto(valor);
                instancia(
                    g,
                    "com.alcatel.axs.app.sma.AttributeDataVO",
                    &[("m_name", nome), ("m_value", valor)],
                )
            })
            .collect();
        let atributos = lista(g, itens);
        instancia(
            g,
            "com.alcatel.axs.app.sma.CustomerDataVO",
            &[("m_attributes", atributos), ("m_id", moid)],
        )
    }

    #[test]
    fn varios_resultados_e_atributos() {
        let mut g = Grafo::default();
        let primeiro_id = moid_sintetico(&mut g, &[("elementNr", 1), ("ontNr", 2)]);
        let segundo_id = moid_sintetico(&mut g, &[("elementNr", 3), ("ontNr", 4)]);
        let a = cliente(
            &mut g,
            &[("outro", "v"), (ATRIBUTO_SERIAL, "TESTE0000001")],
            primeiro_id,
        );
        let b = cliente(
            &mut g,
            &[(ATRIBUTO_SERIAL, "TESTE0000002"), ("outro", "w")],
            segundo_id,
        );
        let desconhecido = g.texto("?");
        let c = cliente(&mut g, &[], desconhecido);
        let raiz = lista(&mut g, vec![a, b, c]);

        let achados = achados(&codificar(&g, raiz)).unwrap();
        let resumo: Vec<_> = achados
            .itens
            .iter()
            .map(|o| {
                (
                    o.serial.as_deref(),
                    o.moid.as_ref().map(|m| m.texto.as_str()),
                    o.atributos.len(),
                )
            })
            .collect();
        assert_eq!(
            resumo,
            [
                (Some("TESTE0000001"), Some("/elementNr=1/ontNr=2"), 2),
                (Some("TESTE0000002"), Some("/elementNr=3/ontNr=4"), 2),
                (None, None, 0),
            ]
        );
        assert!(achados.sem_id.unwrap().contains("CustomerDataVO"));
    }

    fn evidencia(arquivo: &str) -> Option<Vec<u8>> {
        let pasta = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../suite-gpon-evidence/ams-jmx-m2-golden");
        std::fs::read(pasta.join(arquivo)).ok()
    }

    /// Os argumentos montados em Rust, só com `ont`, contra o fluxo do cliente. O oráculo grava só
    /// o fluxo; a nossa mensagem tem 6 bytes antes dele.
    fn nosso_fluxo(tipos: &[TipoMo], alvo: Alvo<'_>) -> Vec<u8> {
        let m = mensagem_com_tipos(tipos, MARCADOR_SERIAL, Operador::Igual, alvo, 2).unwrap();
        m[6..].to_vec()
    }

    /// A prova byte a byte contra o river do cliente. Só roda depois que o `OraculoRiver` gerar
    /// os arquivos (fora do repositório).
    #[test]
    fn oraculo_do_cliente() {
        let (Some(molde), Some(invoke)) = (
            evidencia("findCustomers-molde.bin"),
            evidencia("findCustomers-invoke.bin"),
        ) else {
            eprintln!("oráculo ausente: teste não verificou nada");
            return;
        };
        let (g, raiz) = decodificar(&molde).unwrap();
        assert_eq!(codificar(&g, raiz), molde, "ida e volta do molde");

        assert_eq!(nosso_fluxo(&[TipoMo::ONT], Alvo::Sma), invoke, "Rust puro");
        assert_eq!(&do_molde(&molde, MARCADOR_SERIAL).unwrap()[6..], &invoke[..]);
        println!("quadro SUID: {:?}", quadro_suid(&molde).unwrap());
    }

    /// `ont` + `ng2Ont` no mesmo mapa.
    #[test]
    fn oraculo_dos_dois_tipos() {
        let Some(invoke) = evidencia("findCustomers-2tipos-invoke.bin") else {
            eprintln!("oráculo de dois tipos ausente: teste não verificou nada");
            return;
        };
        assert_eq!(nosso_fluxo(&TIPOS_ONT, Alvo::Sma), invoke);
    }

    /// Idem para o caminho da GUI: lista vazia e, se gerado, restrito a `MObjectId`.
    #[test]
    fn oraculo_do_caminho_da_gui() {
        match evidencia("queryFindCustomers-invoke.bin") {
            Some(invoke) => {
                let alvo = Alvo::Gui { ids: &[] };
                assert_eq!(nosso_fluxo(&[TipoMo::ONT], alvo), invoke);
            }
            None => eprintln!("invoke da GUI ausente: não verificado"),
        }
        let (Some(textos), Some(lista), Some(invoke)) = (
            evidencia("moid-lista.txt"),
            evidencia("moid-lista.bin"),
            evidencia("queryFindCustomers-ids-invoke.bin"),
        ) else {
            eprintln!("invoke com ids ausente: não verificado");
            return;
        };
        let textos = String::from_utf8(textos).unwrap();
        let ids: Vec<&str> = textos.lines().collect();

        let mut g = Grafo::default();
        let raiz = colecao_de_ids(&mut g, &ids).unwrap();
        assert_eq!(codificar(&g, raiz), lista, "MObjectId em Rust puro");

        let alvo = Alvo::Gui { ids: &ids };
        assert_eq!(nosso_fluxo(&[TipoMo::ONT], alvo), invoke);
    }
}
