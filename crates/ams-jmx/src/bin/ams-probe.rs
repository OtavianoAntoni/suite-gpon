//! Uma tentativa: conecta no AMS, autentica e executa uma leitura do `SmaService`:
//! `getSmaGroups` (sem argumentos) ou `findCustomers` com `--find <serial>`.
//!
//! Ambiente (nunca argv): `AMS_HOST`, `AMS_USER`, `AMS_PASS`; opcionais `AMS_PORT` (9999),
//! `AMS_CERT_SHA256` (fixa o certificado), `AMS_SEM_LOGIN=1` (para antes de enviar credencial) e
//! `AMS_DUMP=<arquivo>`. `--find` exige `AMS_MOLDE=<arquivo>` gerado pelo `OraculoRiver`.
//! Saída: 0 ok · 1 falha · 2 ambiente incompleto · 3 credencial recusada (NÃO repetir).

use std::net::{TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ams_jmx::{busca, hexdump, jmx, sessao, sma, tls, Erro, Resultado};

const OBJETO: &str = "application.sma:service=SmaService";
const OPERACAO: &str = "getSmaGroups";

/// O que pedir ao AMS, montado e validado antes de abrir a conexão.
struct Pedido {
    operacao: &'static str,
    mensagem: Vec<u8>,
}

fn montar_pedido(serial: Option<&str>) -> Resultado<Pedido> {
    let Some(serial) = serial else {
        return Ok(Pedido {
            operacao: OPERACAO,
            mensagem: jmx::invocar_sem_argumentos(sessao::CORRELACAO_INVOKE, OBJETO, OPERACAO)?,
        });
    };
    let caminho = ambiente("AMS_MOLDE")
        .ok_or_else(|| Erro::Protocolo("--find exige AMS_MOLDE".into()))?;
    let molde = std::fs::read(caminho)?;
    let mensagem = busca::mensagem_find(&molde, serial, sessao::CORRELACAO_INVOKE)?;
    for (classe, suid) in busca::quadro_suid(&molde)? {
        println!("molde: {classe} suid={suid}");
    }
    Ok(Pedido {
        operacao: busca::OPERACAO,
        mensagem,
    })
}

/// Mostra o que veio na resposta, conforme a operação.
fn relatar(operacao: &str, resposta: &jmx::Resposta) -> Resultado<()> {
    if !resposta.sucesso {
        println!("exceção: {}", busca::descrever_excecao(&resposta.corpo)?);
    } else if operacao == busca::OPERACAO {
        let achados = busca::achados(&resposta.corpo)?;
        println!("{} resultado(s)", achados.ids.len());
        for ids in &achados.ids {
            for id in ids {
                println!("MObjectId {id}");
            }
        }
        if achados.ids.iter().any(Vec::is_empty) {
            println!(
                "id não reconhecido; estrutura do primeiro item:\n{}",
                achados.primeiro
            );
        }
    } else {
        for g in sma::grupos(&resposta.corpo)? {
            println!("grupo {} {} ({} atributos)", g.id, g.nome, g.atributos.len());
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
    if let Err(e) = relatar(pedido.operacao, &resposta) {
        println!("não decodificado: {e}");
        print!("{}", hexdump(&resposta.corpo, 256));
        return Ok(false);
    }
    Ok(resposta.sucesso)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let serial = match args.as_slice() {
        [] => None,
        [opcao, serial] if opcao == "--find" => Some(serial.as_str()),
        _ => {
            println!("uso: ams-probe [--find <serial>]");
            return ExitCode::from(2);
        }
    };
    // Tudo que dá para recusar localmente é recusado antes de gastar um login.
    let pedido = match montar_pedido(serial) {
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
