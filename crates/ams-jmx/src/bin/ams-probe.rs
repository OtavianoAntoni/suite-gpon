//! Uma tentativa: conecta no AMS, autentica e executa uma leitura.
//!
//! ```text
//! ams-probe                                    getSmaGroups
//! ams-probe --find <serial>                    SmaService.findCustomers (EQUAL)
//! ams-probe --find --op like <valor>           operador amplo: custo desconhecido (R1)
//! ams-probe --find <serial> --gui              QueryService.findCustomers (caminho da GUI)
//! ams-probe --ne <elementNr>                   neNameQueryService.getNeNamesCache
//! ams-probe --ler <arquivo>                    decodifica um AMS_DUMP de --find, sem conectar
//! ```
//!
//! Ambiente (nunca argv): `AMS_HOST`, `AMS_USER`, `AMS_PASS`; opcionais `AMS_PORT` (9999),
//! `AMS_CERT_SHA256` (fixa o certificado), `AMS_SEM_LOGIN=1` (para antes de enviar credencial) e
//! `AMS_DUMP=<arquivo>`. `--find` exige `AMS_MOLDE=<arquivo>` gerado pelo `OraculoRiver`;
//! `--gui` aceita `AMS_MOLDE_IDS=<moid-lista.bin>`; operador diferente de `equal` exige
//! `AMS_AUTORIZA_AMPLO=1`, que só se põe com autorização do dono.
//! Saída: 0 ok · 1 falha · 2 uso ou ambiente incompleto · 3 credencial recusada (NÃO repetir).

use std::net::{TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ams_jmx::busca::{Alvo, Operador};
use ams_jmx::{busca, hexdump, jmx, ne, sessao, sma, tls, Erro, Resultado};

const OBJETO: &str = "application.sma:service=SmaService";
const OPERACAO: &str = "getSmaGroups";
const USO: &str = "uso: ams-probe [--find [--op equal|like|contains|begin_with] <serial> [--gui] \
                   | --ne <elementNr> | --ler <arquivo>]";

#[derive(Debug, PartialEq)]
enum Comando<'a> {
    Grupos,
    Find {
        serial: &'a str,
        operador: Operador,
        gui: bool,
    },
    Ne(u32),
    Ler(&'a str),
}

fn interpretar(args: &[String]) -> Option<Comando<'_>> {
    match args {
        [] => Some(Comando::Grupos),
        [opcao, arquivo] if opcao == "--ler" => Some(Comando::Ler(arquivo)),
        [opcao, numero] if opcao == "--ne" => numero.parse().ok().map(Comando::Ne),
        [opcao, resto @ ..] if opcao == "--find" => interpretar_find(resto),
        _ => None,
    }
}

fn interpretar_find(resto: &[String]) -> Option<Comando<'_>> {
    let mut serial = None;
    let mut operador = Operador::Igual;
    let mut gui = false;
    let mut args = resto.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--gui" => gui = true,
            "--op" => operador = Operador::de_nome(args.next()?)?,
            valor if !valor.starts_with("--") && serial.is_none() => serial = Some(valor),
            _ => return None,
        }
    }
    Some(Comando::Find {
        serial: serial?,
        operador,
        gui,
    })
}

/// Como interpretar a resposta.
enum Leitura {
    Grupos,
    Clientes,
    Ne(u32),
}

/// O que pedir ao AMS, montado e validado antes de abrir a conexão.
struct Pedido {
    operacao: &'static str,
    leitura: Leitura,
    mensagem: Vec<u8>,
}

fn sem_argumentos(objeto: &str, operacao: &'static str, leitura: Leitura) -> Resultado<Pedido> {
    Ok(Pedido {
        operacao,
        leitura,
        mensagem: jmx::invocar_sem_argumentos(sessao::CORRELACAO_INVOKE, objeto, operacao)?,
    })
}

fn pedido_find(serial: &str, operador: Operador, gui: bool) -> Resultado<Pedido> {
    if operador.custo_desconhecido() && ambiente("AMS_AUTORIZA_AMPLO").is_none() {
        return Err(Erro::Protocolo(format!(
            "{} tem custo desconhecido no servidor (R1): exige autorização do dono \
             (AMS_AUTORIZA_AMPLO=1)",
            operador.constante()
        )));
    }
    let caminho = ambiente("AMS_MOLDE")
        .ok_or_else(|| Erro::Protocolo("--find exige AMS_MOLDE".into()))?;
    let molde = std::fs::read(caminho)?;
    let ids = match ambiente("AMS_MOLDE_IDS") {
        Some(caminho) if gui => Some(std::fs::read(caminho)?),
        _ => None,
    };
    let alvo = if gui {
        Alvo::Gui { ids: ids.as_deref() }
    } else {
        Alvo::Sma
    };
    let mensagem = busca::mensagem(&molde, serial, operador, alvo, sessao::CORRELACAO_INVOKE)?;
    for (classe, suid) in busca::quadro_suid(&molde)? {
        println!("molde: {classe} suid={suid}");
    }
    Ok(Pedido {
        operacao: busca::OPERACAO,
        leitura: Leitura::Clientes,
        mensagem,
    })
}

fn relatar_clientes(corpo: &[u8]) -> Resultado<()> {
    let achados = busca::achados(corpo)?;
    println!("{} resultado(s)", achados.itens.len());
    for (n, item) in achados.itens.iter().enumerate() {
        println!(
            "#{} serial={}",
            n + 1,
            item.serial.as_deref().unwrap_or("?")
        );
        match &item.moid {
            Some(m) => println!("   moid={} elementNr={}", m.texto, m.element_nr),
            None => println!("   moid=? (formato não reconhecido)"),
        }
        for a in &item.atributos {
            println!("   {}={}", a.nome, a.valor);
        }
    }
    if let Some(arvore) = &achados.sem_id {
        println!("estrutura do primeiro item sem id:\n{arvore}");
    }
    Ok(())
}

/// Mostra o que veio na resposta, conforme o que foi pedido.
fn relatar(leitura: &Leitura, resposta: &jmx::Resposta) -> Resultado<()> {
    if !resposta.sucesso {
        println!("exceção: {}", busca::descrever_excecao(&resposta.corpo)?);
        return Ok(());
    }
    match *leitura {
        Leitura::Clientes => relatar_clientes(&resposta.corpo)?,
        Leitura::Ne(element_nr) => match ne::ne_do_element_nr(&resposta.corpo, element_nr)? {
            Some(nome) => println!("elementNr={element_nr} NE={nome}"),
            None => println!("elementNr={element_nr}: não achado (use AMS_DUMP e mapeie)"),
        },
        Leitura::Grupos => {
            for g in sma::grupos(&resposta.corpo)? {
                println!("grupo {} {} ({} atributos)", g.id, g.nome, g.atributos.len());
            }
        }
    }
    Ok(())
}

fn ambiente(nome: &str) -> Option<String> {
    std::env::var(nome).ok().filter(|v| !v.is_empty())
}

fn conectar(host: &str, porta: u16) -> Resultado<TcpStream> {
    let endereco = (host, porta)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| Erro::Protocolo("host sem endereço".into()))?;
    let tcp = TcpStream::connect_timeout(&endereco, Duration::from_secs(10))?;
    tcp.set_read_timeout(Some(Duration::from_secs(30)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(30)))?;
    tcp.set_nodelay(true)?;
    Ok(tcp)
}

fn executar(
    host: &str,
    porta: u16,
    usuario: &str,
    senha: &str,
    pedido: &Pedido,
) -> Resultado<bool> {
    let mut tcp = conectar(host, porta)?;
    println!("1 TCP ok");

    let (nome, _) = sessao::ate_starttls(&mut tcp)?;
    println!("2 STARTTLS ok (servidor: {})", nome.as_deref().unwrap_or("?"));

    let fixada = ambiente("AMS_CERT_SHA256");
    let (mut fluxo, impressao) = tls::subir(tcp, host, fixada.as_deref())?;
    let estado = if fixada.is_some() {
        "fixado"
    } else {
        "NAO fixado"
    };
    println!("3 TLS ok, certificado {estado} sha256={impressao}");

    let caps = sessao::trocar_capacidades(&mut fluxo)?;
    println!("4 mecanismos SASL: {:?}", caps.mecanismos);
    if ambiente("AMS_SEM_LOGIN").is_some() {
        sessao::encerrar(&mut fluxo)?;
        println!("parado antes do login (AMS_SEM_LOGIN)");
        return Ok(true);
    }

    sessao::autenticar(&mut fluxo, &caps, usuario, senha)?;
    println!("5 SASL PLAIN ok");

    let id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(1);
    let resposta = sessao::invocar_mensagem(&mut fluxo, id, &pedido.mensagem, &mut || {
        println!("CONECTOU");
    });
    // Libera a sessão no AMS mesmo quando a chamada falhou.
    let fim = sessao::encerrar(&mut fluxo);
    let resposta = resposta?;
    if let Err(e) = fim {
        println!("aviso: fechamento não enviado: {e}");
    }

    println!(
        "{}: {}, tipo 0x{:02x}, resposta recebida, {} bytes",
        pedido.operacao,
        if resposta.sucesso { "SUCESSO" } else { "FALHA" },
        resposta.tipo,
        resposta.corpo.len()
    );
    // Opcional: grava o corpo cru (bytes do river) para virar fixture/decodificacao offline.
    if let Some(caminho) = ambiente("AMS_DUMP") {
        std::fs::write(&caminho, &resposta.corpo).map_err(Erro::Io)?;
        println!("corpo cru salvo em {caminho} ({} bytes)", resposta.corpo.len());
    }
    if let Err(e) = relatar(&pedido.leitura, &resposta) {
        println!("não decodificado: {e}");
        print!("{}", hexdump(&resposta.corpo, 256));
        return Ok(false);
    }
    Ok(resposta.sucesso)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(comando) = interpretar(&args) else {
        println!("{USO}");
        return ExitCode::from(2);
    };
    // Tudo que dá para recusar localmente é recusado antes de gastar um login.
    let pedido = match comando {
        Comando::Grupos => sem_argumentos(OBJETO, OPERACAO, Leitura::Grupos),
        Comando::Find {
            serial,
            operador,
            gui,
        } => pedido_find(serial, operador, gui),
        Comando::Ne(n) => sem_argumentos(ne::OBJETO, ne::OPERACAO, Leitura::Ne(n)),
        Comando::Ler(arquivo) => {
            let lido = std::fs::read(arquivo)
                .map_err(Erro::Io)
                .and_then(|corpo| relatar_clientes(&corpo));
            return match lido {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    println!("FALHOU {e}");
                    ExitCode::from(1)
                }
            };
        }
    };
    let pedido = match pedido {
        Ok(p) => p,
        Err(e) => {
            println!("FALHOU {e}");
            return ExitCode::from(2);
        }
    };
    let (Some(host), Some(usuario), Some(senha)) = (
        ambiente("AMS_HOST"),
        ambiente("AMS_USER"),
        ambiente("AMS_PASS"),
    ) else {
        println!("faltam AMS_HOST / AMS_USER / AMS_PASS");
        return ExitCode::from(2);
    };
    let Ok(porta) = ambiente("AMS_PORT")
        .unwrap_or_else(|| "9999".into())
        .parse::<u16>()
    else {
        println!("AMS_PORT inválida");
        return ExitCode::from(2);
    };

    match executar(&host, porta, &usuario, &senha, &pedido) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            println!("FALHOU {e}");
            ExitCode::from(if matches!(e, Erro::Recusado(_)) { 3 } else { 1 })
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn linha_de_comando() {
        let find = |operador, gui| Comando::Find {
            serial: "X",
            operador,
            gui,
        };
        let a = args(&["--find", "X"]);
        assert_eq!(interpretar(&a), Some(find(Operador::Igual, false)));
        let a = args(&["--find", "--op", "like", "X"]);
        assert_eq!(interpretar(&a), Some(find(Operador::Like, false)));
        let a = args(&["--find", "X", "--gui"]);
        assert_eq!(interpretar(&a), Some(find(Operador::Igual, true)));
        let a = args(&["--ne", "149"]);
        assert_eq!(interpretar(&a), Some(Comando::Ne(149)));
        for ruim in [
            &["--find"][..],
            &["--find", "X", "Y"],
            &["--find", "--op", "nada", "X"],
            &["--ne", "x"],
            &["--outra"],
        ] {
            assert_eq!(interpretar(&args(ruim)), None, "{ruim:?}");
        }
    }
}
