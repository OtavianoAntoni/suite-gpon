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
//! O molde pergunta só por `nemodel.iSAM.6.2:service=ont`. O AMS também tem o atributo em
//! `service=ng2Ont`; ONT desse tipo não é achada por este molde.
//!
//! # Molde
//!
//! Os argumentos saem de um **molde**: os bytes que o river do próprio cliente AMS produz para a
//! lista de critérios com [`MARCADOR_SERIAL`] no lugar do serial (`oraculo/OraculoRiver.java`).
//! Aqui o molde é decodificado, o marcador (e a constante do operador) são trocados e tudo é
//! reescrito dentro do `invoke`. Assim nenhum SUID ou nome de campo das classes da Nokia é
//! adivinhado.
//!
//! Quadro classe → SUID:
//!
//! | classe | SUID | origem |
//! |---|---|---|
//! | `javax.management.ObjectName` | 1081892073854801359 | fonte do JDK; provado ao vivo |
//! | `com.alcatel.axs.app.sma.SmaGroupVO` | 1 | resposta do servidor (só leitura) |
//! | `com.alcatel.axs.app.sma.SmaAttributeVO` | 1 | resposta do servidor (só leitura) |
//! | `CustomerCriteria`, `CustomerCriteriaAttribute`, `MObjectType` | 1 | oráculo |
//! | `CustomerOperator` | não se aplica | enum: o river manda só nome e constante |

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
/// Atributo que o molde pesquisa.
pub const ATRIBUTO_SERIAL: &str = "bponOntSerialNumber";
const ASSINATURA: &str = "java.util.List";
const ASSINATURA_IDS: &str = "java.util.Collection";
const CLASSE_CRITERIO: &str = "com.alcatel.axs.api.bidm.CustomerCriteria";
const CLASSE_OPERADOR: &str = "com.alcatel.axs.api.bidm.CustomerOperator";
const CLASSE_MOID: &str = "com.alcatel.axs.management.naming.MObjectId";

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
        /// Molde `ArrayList<MObjectId>` do oráculo (restringe a busca); `None` manda lista vazia.
        ids: Option<&'a [u8]>,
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
fn colecao_de_ids(g: &mut Grafo, ids: Option<&[u8]>) -> Resultado<Valor> {
    let Some(molde) = ids else {
        return Ok(g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens: Vec::new(),
        }));
    };
    let (outro, raiz) = decodificar(molde)?;
    match outro.itens(raiz) {
        Some(itens @ [_, ..])
            if itens
                .iter()
                .all(|&v| outro.nome_da_classe(v) == Some(CLASSE_MOID)) => {}
        _ => return Err(protocolo("o molde de ids não é uma lista de MObjectId")),
    }
    Ok(g.anexar(outro, raiz))
}

/// Mensagem `invoke` completa para `findCustomers`.
pub fn mensagem(
    molde: &[u8],
    serial: &str,
    operador: Operador,
    alvo: Alvo<'_>,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    let (mut g, criterios) = preencher(molde, serial, operador)?;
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

/// [`mensagem`] no caminho provado: `SmaService`, `EQUAL`.
pub fn mensagem_find(molde: &[u8], serial: &str, correlacao: u32) -> Resultado<Vec<u8>> {
    mensagem(molde, serial, Operador::Igual, Alvo::Sma, correlacao)
}

/// `classe → SUID` de tudo que o fluxo descreve, para registrar no quadro acima.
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

    #[test]
    fn invoke_com_o_serial_no_lugar_do_marcador() {
        let molde = molde_sintetico("EQUAL", MARCADOR_SERIAL);
        let m = mensagem_find(&molde, "teste0000001", 2).unwrap();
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
        let molde = molde_sintetico("EQUAL", MARCADOR_SERIAL);
        for nome in ["like", "CONTAINS", "Begin_With"] {
            let op = Operador::de_nome(nome).unwrap();
            assert!(op.custo_desconhecido());
            let m = mensagem(&molde, "TESTE0000001", op, Alvo::Sma, 2).unwrap();
            assert!(contem(&m, &utf(op.constante())), "{nome}");
            assert!(!contem(&m, &utf("EQUAL")), "{nome}");
        }
        assert_eq!(Operador::de_nome("equal"), Some(Operador::default()));
        assert_eq!(Operador::de_nome("NOT_EQUAL"), None);
    }

    #[test]
    fn gui_sem_ids_manda_lista_vazia() {
        let molde = molde_sintetico("EQUAL", MARCADOR_SERIAL);
        let alvo = Alvo::Gui { ids: None };
        let m = mensagem(&molde, "TESTE0000001", Operador::Igual, alvo, 2).unwrap();
        assert!(contem(&m, OBJETO_GUI.as_bytes()));
        let mut fim = texto_curto("TESTE0000001");
        fim.extend_from_slice(&[0x52, 0x5A, 0x09, 0, 0, 0, 2]);
        fim.extend_from_slice(&utf("java.util.List"));
        fim.extend_from_slice(&utf("java.util.Collection"));
        assert!(m.ends_with(&fim));
    }

    #[test]
    fn gui_com_ids_exige_lista_de_mobjectid() {
        let ids = |classe: &str| {
            let mut g = Grafo::default();
            let texto = g.texto("/elementNr=9");
            let id = instancia(&mut g, classe, &[("m_texto", texto)]);
            let raiz = lista(&mut g, vec![id]);
            codificar(&g, raiz)
        };
        let molde = molde_sintetico("EQUAL", MARCADOR_SERIAL);
        let bom = ids(CLASSE_MOID);
        let alvo = Alvo::Gui { ids: Some(&bom) };
        let m = mensagem(&molde, "TESTE0000001", Operador::Igual, alvo, 2).unwrap();
        let mut meio = vec![0x53, 1, 0x5A, 0x04, 0x09];
        meio.extend_from_slice(&utf(CLASSE_MOID));
        assert!(contem(&m, &meio));
        assert!(contem(&m, &texto_curto("/elementNr=9")));

        for ruim in [ids("teste.Outra"), molde_sintetico("EQUAL", "x")] {
            let alvo = Alvo::Gui { ids: Some(&ruim) };
            assert!(mensagem(&molde, "TESTE0000001", Operador::Igual, alvo, 2).is_err());
        }
    }

    #[test]
    fn recusa_curinga_molde_com_outro_operador_e_molde_sem_marcador() {
        let bom = molde_sintetico("EQUAL", MARCADOR_SERIAL);
        for serial in ["", "ABC", "TESTE000*", "TESTE%000001", "TEST:0000001"] {
            assert!(mensagem_find(&bom, serial, 2).is_err(), "{serial}");
        }
        let like = molde_sintetico("LIKE", MARCADOR_SERIAL);
        assert!(mensagem_find(&like, "TESTE0000001", 2).is_err());
        let fixo = molde_sintetico("EQUAL", "outro");
        assert!(mensagem_find(&fixo, "TESTE0000001", 2).is_err());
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

        // Com o próprio marcador como serial, o caminho de produção tem de reproduzir o fluxo
        // do cliente. O oráculo grava só o fluxo; a nossa mensagem tem 6 bytes antes dele.
        let nosso = mensagem_find(&molde, MARCADOR_SERIAL, 2).unwrap();
        assert_eq!(&nosso[6..], &invoke[..]);
        println!("quadro SUID: {:?}", quadro_suid(&molde).unwrap());
    }

    /// Idem para o caminho da GUI: lista vazia e, se gerado, restrito a `MObjectId`.
    #[test]
    fn oraculo_do_caminho_da_gui() {
        let Some(molde) = evidencia("findCustomers-molde.bin") else {
            eprintln!("oráculo ausente: teste não verificou nada");
            return;
        };
        let nosso = |ids: Option<&[u8]>| {
            let alvo = Alvo::Gui { ids };
            mensagem(&molde, MARCADOR_SERIAL, Operador::Igual, alvo, 2).unwrap()
        };
        match evidencia("queryFindCustomers-invoke.bin") {
            Some(invoke) => assert_eq!(&nosso(None)[6..], &invoke[..]),
            None => eprintln!("invoke da GUI ausente: não verificado"),
        }
        match (
            evidencia("moid-lista.bin"),
            evidencia("queryFindCustomers-ids-invoke.bin"),
        ) {
            (Some(ids), Some(invoke)) => assert_eq!(&nosso(Some(&ids))[6..], &invoke[..]),
            _ => eprintln!("invoke com ids ausente: não verificado"),
        }
    }
}
