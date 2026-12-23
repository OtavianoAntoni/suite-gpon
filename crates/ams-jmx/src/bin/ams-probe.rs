//! Uma tentativa: conecta no AMS, autentica e executa `SmaService.getSmaGroups` (leitura).
//!
//! Ambiente (nunca argv): `AMS_HOST`, `AMS_USER`, `AMS_PASS`; opcionais `AMS_PORT` (9999),
//! `AMS_CERT_SHA256` (fixa o certificado) e `AMS_SEM_LOGIN=1` (para antes de enviar credencial).
//! Saída: 0 ok · 1 falha · 2 ambiente incompleto · 3 credencial recusada (NÃO repetir).

use std::net::{TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ams_jmx::{hexdump, sessao, tls, Erro, Resultado};

const OBJETO: &str = "application.sma:service=SmaService";
const OPERACAO: &str = "getSmaGroups";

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

fn executar(host: &str, porta: u16, usuario: &str, senha: &str) -> Resultado<bool> {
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
    let resposta = sessao::invocar(&mut fluxo, id, OBJETO, OPERACAO, &mut || {
        println!("CONECTOU");
    });
    // Libera a sessão no AMS mesmo quando a chamada falhou.
    let fim = sessao::encerrar(&mut fluxo);
    let resposta = resposta?;
    if let Err(e) = fim {
        println!("aviso: fechamento não enviado: {e}");
    }

    println!(
        "{OPERACAO}: {}, tipo 0x{:02x}, resposta recebida, {} bytes",
        if resposta.sucesso { "SUCESSO" } else { "FALHA" },
        resposta.tipo,
        resposta.corpo.len()
    );
    print!("{}", hexdump(&resposta.corpo, 256));
    // Opcional: grava o corpo cru (bytes do river) para virar fixture/decodificacao offline.
    if let Some(caminho) = ambiente("AMS_DUMP") {
        std::fs::write(&caminho, &resposta.corpo).map_err(Erro::Io)?;
        println!("corpo cru salvo em {caminho} ({} bytes)", resposta.corpo.len());
    }
    Ok(resposta.sucesso)
}

fn main() -> ExitCode {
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

    match executar(&host, porta, &usuario, &senha) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            println!("FALHOU {e}");
            ExitCode::from(if matches!(e, Erro::Recusado(_)) { 3 } else { 1 })
        }
    }
}
