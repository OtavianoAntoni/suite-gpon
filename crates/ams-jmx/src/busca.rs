//! `SmaService.findCustomers(List<CustomerCriteria>)`: busca de ONT por serial, só `EQUAL`.
//!
//! Os argumentos saem de um **molde**: os bytes que o river do próprio cliente AMS produz para a
//! lista de critérios com [`MARCADOR_SERIAL`] no lugar do serial (`oraculo/OraculoRiver.java`).
//! Aqui o molde é decodificado, o marcador é trocado e tudo é reescrito dentro do `invoke`.
//! Assim nenhum SUID ou nome de campo das classes da Nokia é adivinhado.
//!
//! Quadro classe → SUID:
//!
//! | classe | SUID | origem |
//! |---|---|---|
//! | `javax.management.ObjectName` | 1081892073854801359 | fonte do JDK; provado ao vivo |
//! | `com.alcatel.axs.app.sma.SmaGroupVO` | 1 | resposta do servidor (só leitura) |
//! | `com.alcatel.axs.app.sma.SmaAttributeVO` | 1 | resposta do servidor (só leitura) |
//! | `CustomerCriteria`, `CustomerCriteriaAttribute`, `MObjectType` | pendente | molde |
//! | `CustomerOperator` | não se aplica | enum: o river manda só nome e constante |

use crate::decodificar::decodificar;
use crate::grafo::{Classe, Grafo, Objeto, Valor};
use crate::{jmx, protocolo, Resultado};

pub const OBJETO: &str = "application.sma:service=SmaService";
pub const OPERACAO: &str = "findCustomers";
/// Precisa ser igual à constante do `OraculoRiver.java`.
pub const MARCADOR_SERIAL: &str = "AMSJMXMOLDESERIAL";
const ASSINATURA: &str = "java.util.List";
const CLASSE_CRITERIO: &str = "com.alcatel.axs.api.bidm.CustomerCriteria";
const CLASSE_OPERADOR: &str = "com.alcatel.axs.api.bidm.CustomerOperator";
const PREFIXO_ID: &str = "/elementNr=";

/// Só letras e dígitos: nada de curinga, que viraria varredura no servidor.
fn validar_serial(serial: &str) -> Resultado<()> {
    if (8..=32).contains(&serial.len()) && serial.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(protocolo("serial inválido: 8 a 32 letras/dígitos, sem separador"))
    }
}

/// Confere o molde e põe o serial no lugar do marcador.
fn preencher(molde: &[u8], serial: &str) -> Resultado<(Grafo, Valor)> {
    validar_serial(serial)?;
    let (mut g, raiz) = decodificar(molde)?;
    match g.itens(raiz) {
        Some([c]) if g.nome_da_classe(*c) == Some(CLASSE_CRITERIO) => {}
        _ => return Err(protocolo("o molde não é uma lista com um CustomerCriteria")),
    }
    let operadores: Vec<&str> = g
        .objetos
        .iter()
        .filter_map(|o| match o {
            Objeto::Enumeracao { classe, constante }
                if matches!(&**classe, Classe::Enumeracao(n) if n == CLASSE_OPERADOR) =>
            {
                Some(constante.as_str())
            }
            _ => None,
        })
        .collect();
    if operadores != ["EQUAL"] {
        return Err(protocolo(format!(
            "só o operador EQUAL é permitido; o molde tem {operadores:?}"
        )));
    }
    let mut trocas = 0;
    for objeto in &mut g.objetos {
        if let Objeto::Texto(t) = objeto {
            if t == MARCADOR_SERIAL {
                serial.clone_into(t);
                trocas += 1;
            }
        }
    }
    if trocas != 1 {
        return Err(protocolo(format!("o molde tem {trocas} marcadores de serial")));
    }
    Ok((g, raiz))
}

/// Mensagem `invoke` completa para `findCustomers`.
pub fn mensagem_find(molde: &[u8], serial: &str, correlacao: u32) -> Resultado<Vec<u8>> {
    let (mut g, criterios) = preencher(molde, serial)?;
    jmx::invocar_com_argumentos(
        correlacao,
        &mut g,
        OBJETO,
        OPERACAO,
        &[criterios],
        &[ASSINATURA],
    )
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

#[derive(Debug)]
pub struct Achados {
    /// Um por cliente devolvido: os `MObjectId` alcançáveis a partir dele.
    pub ids: Vec<Vec<String>>,
    /// Árvore do primeiro item, para mapear o formato se nenhum id for reconhecido.
    pub primeiro: String,
}

/// Interpreta a resposta de sucesso (`List<CustomerDataVO>`). Os nomes dos campos da classe
/// ainda não foram medidos, então o id é procurado pelo formato `/elementNr=…`.
pub fn achados(corpo: &[u8]) -> Resultado<Achados> {
    let (g, raiz) = decodificar(corpo)?;
    let lista = g
        .itens(raiz)
        .ok_or_else(|| protocolo("a resposta não é uma lista"))?;
    let ids: Vec<Vec<String>> = lista
        .iter()
        .map(|&v| {
            g.textos_alcancaveis(v)
                .into_iter()
                .filter(|t| t.starts_with(PREFIXO_ID))
                .map(str::to_owned)
                .collect()
        })
        .collect();
    Ok(Achados {
        ids,
        primeiro: lista.first().map(|&v| g.descrever(v)).unwrap_or_default(),
    })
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
    use crate::river::{Codificador, ID_CC_ARRAY_LIST, VERSAO};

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
        let lista = g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens: vec![criterio],
        });
        codificar(&g, lista)
    }

    #[test]
    fn invoke_com_o_serial_no_lugar_do_marcador() {
        let molde = molde_sintetico("EQUAL", MARCADOR_SERIAL);
        let m = mensagem_find(&molde, "TESTE0000001", 2).unwrap();
        assert_eq!(&m[..8], &[0x0C, 0, 0, 0, 2, 0x06, 0x02, 0x04]);
        let mut meio = vec![0x35, 0x08, 0, 0, 0, 13];
        meio.extend_from_slice(b"findCustomers");
        // um parâmetro, sem marcador de tipo: direto a lista.
        meio.extend_from_slice(&[0x05, 0, 0, 0, 1, 0x53, 1, 0x5A, 0x04, 0x09]);
        assert!(m.windows(meio.len()).any(|j| j == meio));
        let mut fim = vec![0x3E, 12];
        fim.extend_from_slice(b"TESTE0000001");
        fim.extend_from_slice(&[0x09, 0, 0, 0, 1, 0, 0, 0, 14]);
        fim.extend_from_slice(b"java.util.List");
        assert!(m.ends_with(&fim));
        let quadro = quadro_suid(&molde).unwrap();
        assert_eq!(quadro, [(String::from(CLASSE_CRITERIO), 42_i64)]);
    }

    #[test]
    fn recusa_curinga_outro_operador_e_molde_sem_marcador() {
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
    fn acha_o_id_no_resultado() {
        let mut g = Grafo::default();
        let id = g.texto("/elementNr=1/rackNr=1");
        let outro = g.texto("x");
        let cliente = g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens: vec![outro, id],
        });
        let lista = g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens: vec![cliente],
        });
        let a = achados(&codificar(&g, lista)).unwrap();
        assert_eq!(a.ids, [["/elementNr=1/rackNr=1"]]);
        assert!(a.primeiro.contains("lista[2]"));
    }

    /// A prova byte a byte contra o river do cliente. Só roda depois que o `OraculoRiver` gerar
    /// os dois arquivos (fora do repositório).
    #[test]
    fn oraculo_do_cliente() {
        let pasta = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../suite-gpon-evidence/ams-jmx-m2-golden");
        let (Ok(molde), Ok(invoke)) = (
            std::fs::read(pasta.join("findCustomers-molde.bin")),
            std::fs::read(pasta.join("findCustomers-invoke.bin")),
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
}
