//! Smoke ao vivo do **canal TL1** (telnet 1023) — exercita `TelnetTl1` + `Tl1Transport` como
//! estão no app, sem precisar de CLI.
//!
//! ```text
//! NOKIA_TL1_SENHA=... cargo run -q -p gpon-tl1 --bin tl1_ao_vivo -- --host <ip> --aid ONT-1-1-1-1-6 [--porta 1023] [--usuario SUPERUSER]
//! ```
//!
//! R1: 1 sessão; `ACT-USER` + 1 `RTRV-ONT` de UMA ONT + 1 `RTRV-ALM-ALL` (exceção medida) + `LOGOFF;`.
//! A senha vem do ambiente e nunca é impressa; SN/descrição saem mascarados.

use gpon_tl1::sessao::{SessaoTl1, TelnetTl1};
use gpon_tl1::transport::{Tl1Config, Tl1Transport};
use gpon_transport::cmd::{CanonicalCmd, OnuId, SourceId};
use gpon_transport::result::CanonicalResult;
use gpon_transport::testing::bloquear;
use gpon_transport::Transport;
use std::time::{Duration, Instant};

fn arg(args: &[String], nome: &str) -> Option<String> {
    args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let host = arg(&args, "--host").unwrap_or_default();
    let porta: u16 = arg(&args, "--porta").and_then(|p| p.parse().ok()).unwrap_or(1023);
    let usuario = arg(&args, "--usuario").unwrap_or_else(|| "SUPERUSER".into());
    let aid = arg(&args, "--aid").unwrap_or_default();
    let senha = std::env::var("NOKIA_TL1_SENHA").unwrap_or_default();

    if host.is_empty() || aid.is_empty() || senha.is_empty() {
        eprintln!("uso: NOKIA_TL1_SENHA=... tl1_ao_vivo --host <ip> --aid ONT-1-1-1-1-6 [--porta 1023] [--usuario SUPERUSER]");
        std::process::exit(2);
    }

    let t0 = Instant::now();
    let mut sessao = match TelnetTl1::conectar(&host, porta, &usuario, &senha, Duration::from_secs(20)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("conectar TL1 {host}:{porta} falhou: {e}");
            std::process::exit(1);
        }
    };
    println!("telnet {host}:{porta} conectado ({} ms)", t0.elapsed().as_millis());

    if let Err(e) = sessao.logar(&usuario, &senha) {
        eprintln!("ACT-USER falhou: {e}");
        std::process::exit(1);
    }
    println!("ACT-USER {usuario}: COMPLD ({} ms)", t0.elapsed().as_millis());

    let transporte = Tl1Transport::novo(
        Tl1Config::novo("smoke-tl1", "olt-7360-tl1", &host),
        Box::new(sessao),
    );

    match bloquear(transporte.exec(CanonicalCmd::GetOnu { onu: OnuId::novo(&aid) })) {
        Ok(CanonicalResult::Onu(o)) => {
            let sn = o.sn.chars().take(4).collect::<String>();
            println!(
                "RTRV-ONT {aid}: {} — pon={} estado={} sn={sn}… vendor={} ({} ms)",
                o.id,
                o.pon,
                o.estado.as_str(),
                o.vendor,
                t0.elapsed().as_millis()
            );
        }
        Ok(outro) => println!("RTRV-ONT devolveu {}", outro.tipo()),
        Err(e) => println!("RTRV-ONT {aid}: falhou: {e}"),
    }

    match bloquear(transporte.exec(CanonicalCmd::ListAlarms {
        source: SourceId::novo("smoke-tl1"),
        filtro: None,
    })) {
        Ok(CanonicalResult::Alarms(a)) => {
            println!("RTRV-ALM-ALL: {} alarme(s) — {}", a.len(), a.first().map(|x| format!("{} {}", x.objeto, x.tipo)).unwrap_or_default());
        }
        Ok(outro) => println!("RTRV-ALM-ALL devolveu {}", outro.tipo()),
        Err(e) => println!("RTRV-ALM-ALL: falhou: {e}"),
    }
    println!("duração total: {} ms", t0.elapsed().as_millis());
    transporte.encerrar();
    println!("LOGOFF enviado");
}
