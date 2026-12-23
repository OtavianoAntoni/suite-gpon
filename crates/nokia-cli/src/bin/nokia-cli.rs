//! Exercita o adaptador A contra UM NE (read-only, um comando por operação).
//!
//!   NOKIA_CLI_SENHA=... cargo run -q -p gpon-nokia-cli -- --host <ip> --usuario <conta> 1/1/1/1
//!
//! A senha vem do ambiente (nunca de argv/arquivo). R1: só comandos por PON/AID.

use gpon_nokia_cli::sessao::TelnetCli;
use gpon_nokia_cli::transport::{CliConfig, CliTransport};
use gpon_transport::cmd::{CanonicalCmd, OltId, OrdemOnu, Page, PonRef, ProfileKind, SegmentoOnu, SourceId};
use gpon_transport::testing::bloquear;
use gpon_transport::{CanonicalResult, Transport};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut host, mut usuario, mut pon_txt) = (String::new(), String::new(), String::new());
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--host" => {
                host = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--usuario" => {
                usuario = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            outro => {
                pon_txt = outro.to_string();
                i += 1;
            }
        }
    }
    let senha = std::env::var("NOKIA_CLI_SENHA").unwrap_or_default();
    if host.is_empty() || usuario.is_empty() || senha.is_empty() || pon_txt.is_empty() {
        eprintln!("uso: NOKIA_CLI_SENHA=... nokia-cli --host <ip> --usuario <conta> <rack/subrack/slot/pon>");
        std::process::exit(2);
    }
    let partes: Vec<u8> = pon_txt.split('/').filter_map(|n| n.parse().ok()).collect();
    if partes.len() != 4 {
        eprintln!("PON invalida: {pon_txt} (esperado rack/subrack/slot/pon, ex. 1/1/1/1)");
        std::process::exit(2);
    }
    let pon = PonRef::new(partes[0], partes[1], partes[2], partes[3]);

    let mut sessao = match TelnetCli::conectar(&host, 23, &usuario, &senha, Duration::from_secs(15)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("falha no login CLI: {e}");
            std::process::exit(1);
        }
    };
    println!("login ok em {host} (telnet 23)");

    if std::env::var("NOKIA_CLI_DUMP").is_ok() {
        use gpon_nokia_cli::sessao::SessaoCli;
        match sessao.executar("show equipment slot") {
            Ok(t) => {
                println!("--- bruto ({} bytes) ---", t.len());
                println!("{}", t.chars().take(1200).collect::<String>());
            }
            Err(e) => println!("dump falhou: {e}"),
        }
        return;
    }

    let mut cfg = CliConfig::padrao("olt-cli", "cli", &host);
    cfg.sw_version = String::new();
    let t = CliTransport::novo(cfg, Box::new(sessao));

    match bloquear(t.exec(CanonicalCmd::GetOltInfo { olt: OltId::novo("olt-cli") })) {
        Ok(CanonicalResult::Olt(o)) => println!("slots: {} ({} {})", o.slots, o.vendor, o.modelo),
        Ok(_) => {}
        Err(e) => println!("get_olt_info: {e}"),
    }

    match bloquear(t.exec(CanonicalCmd::ListOnus {
        olt: OltId::novo("olt-cli"),
        pon: Some(pon),
        filtro: None,
        segmento: SegmentoOnu::Todas,
        page: Page::primeira(5),
        ordenar_por: OrdemOnu::Sn,
    })) {
        Ok(CanonicalResult::Onus { itens, total }) => {
            println!("PON {pon}: {total} ONTs (mostrando {})", itens.len());
            for o in &itens {
                println!(
                    "  {} sn={} estado={} dist={:?}m nome={}",
                    o.id, o.sn, o.estado.as_str(), o.distancia_m, o.nome
                );
            }
        }
        Ok(_) => {}
        Err(e) => println!("list_onus: {e}"),
    }

    for (nome, kind) in [("bandwidth", ProfileKind::Bandwidth), ("shaper", ProfileKind::Line)] {
        match bloquear(t.exec(CanonicalCmd::ListProfiles {
            source: SourceId::novo("cli"),
            kind,
        })) {
            Ok(CanonicalResult::Profiles(v)) => {
                let alguns: Vec<&str> = v.iter().take(4).map(|p| p.nome.as_str()).collect();
                println!("perfis {nome}: {} (ex.: {})", v.len(), alguns.join(", "));
            }
            Ok(_) => {}
            Err(e) => println!("list_profiles {nome}: {e}"),
        }
    }
}
