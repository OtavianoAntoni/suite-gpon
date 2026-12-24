//! Smoke **ao vivo** da fonte AMS — usa o caminho real do app (cadastro, lista de OLTs, busca e
//! detalhe de uma ONT). Não abre janela e não grava nada em disco (cofre em memória).
//!
//! ```text
//! NOKIA_AMS_SENHA=... cargo run -q -p gpon-app --bin ams_smoke -- --host <ams> --usuario <conta> \
//!     [--porta 9999] [--ne <neId>] [--sn <serial> | --alias <trecho>]
//! ```
//!
//! R1: 1 login, 1 `getNeNamesCache`; com `--ne` e `--sn`/`--alias`, 1 (serial) ou 2 (alias)
//! `queryData` presos àquele NE e 1 `queryByMObjectId` da primeira ONT achada. Sem `--ne` só lista
//! as OLTs. **Credencial recusada: não repetir** (saída 3).
//!
//! A saída tem nomes de NE e dados de cliente: é evidência local, não vai para o repositório.

use std::process::ExitCode;

use gpon_app::ams::{FonteAmsEntrada, OntAmsDto};
use gpon_app::ne::Aplicacao;
use gpon_cofre::CofreEmMemoria;

const USO: &str = "uso: NOKIA_AMS_SENHA=... ams_smoke --host <ams> --usuario <conta> \
                   [--porta 9999] [--ne <neId>] [--sn <serial> | --alias <trecho>]";

fn arg(args: &[String], nome: &str) -> Option<String> {
    args.iter()
        .position(|a| a == nome)
        .and_then(|i| args.get(i + 1).cloned())
}

fn imprimir(ont: &OntAmsDto) {
    println!("  {}", ont.nome_amigavel.as_deref().unwrap_or("(sem friendlyName)"));
    println!("    caminho: {}", ont.caminho.as_deref().unwrap_or("?"));
    println!("    moid:    {}", ont.moid.as_deref().unwrap_or("?"));
    if let Some(olt) = &ont.olt {
        println!("    OLT:     {olt} (neId {})", ont.ne_id.unwrap_or_default());
    }
    for (nome, valor) in [
        ("serial", &ont.serial),
        ("alias1", &ont.alias1),
        ("alias2", &ont.alias2),
        ("locId", &ont.loc_id),
    ] {
        println!("    {nome}: {}", valor.as_deref().unwrap_or("(não veio)"));
    }
    for (nome, valor) in &ont.outros {
        println!("    {nome}: {valor}");
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let senha = std::env::var("NOKIA_AMS_SENHA").unwrap_or_default();
    let (Some(host), Some(usuario), false) = (
        arg(&args, "--host"),
        arg(&args, "--usuario"),
        senha.is_empty(),
    ) else {
        eprintln!("{USO}");
        return ExitCode::from(2);
    };
    let porta = arg(&args, "--porta").and_then(|p| p.parse().ok());
    let ne = arg(&args, "--ne").and_then(|n| n.parse::<i64>().ok());

    let app = Aplicacao::carregar(Box::new(CofreEmMemoria::novo()));
    let entrada = FonteAmsEntrada {
        id: "smoke".into(),
        rotulo: "smoke".into(),
        host,
        porta,
        usuario,
        senha,
        regravar: false,
    };
    if let Err(e) = app.adicionar_fonte_ams(entrada) {
        eprintln!("FALHOU login: {e}");
        return ExitCode::from(if e.contains("recusou") { 3 } else { 1 });
    }
    println!("login ok");

    let resultado = (|| -> Result<(), String> {
        let olts = app.olts_ams_de("smoke")?;
        println!("listar_olts: {} NE(s)", olts.len());
        // `--sn` sem `--ne`: busca por serial em TODO o servidor (findCustomers sem neIds).
        if ne.is_none() {
            if let Some(sn) = arg(&args, "--sn") {
                let busca = app.buscar_ont_ams("smoke", None, "serial", &sn)?;
                println!(
                    "buscar_ont (serial) em todo o servidor: {} resultado(s){}",
                    busca.itens.len(),
                    if busca.no_teto { " (no teto)" } else { "" }
                );
                busca.itens.iter().for_each(imprimir);
                if let Some(moid) = busca.itens.first().and_then(|o| o.moid.as_deref()) {
                    println!("detalhe_ont:");
                    imprimir(&app.detalhe_ont_ams("smoke", moid)?);
                }
                return Ok(());
            }
        }
        let Some(ne) = ne else {
            for o in &olts {
                println!("  {} → {} ({})", o.ne_id, o.nome, o.regiao);
            }
            return Ok(());
        };
        let (criterio, valor) = match (arg(&args, "--sn"), arg(&args, "--alias")) {
            (Some(sn), _) => ("serial", sn),
            (None, Some(alias)) => ("alias", alias),
            (None, None) => return Err("com --ne, informe --sn ou --alias".into()),
        };
        let busca = app.buscar_ont_ams("smoke", Some(ne), criterio, &valor)?;
        println!(
            "buscar_ont ({criterio}) em {}: {} resultado(s){}",
            busca.olt.as_deref().unwrap_or("todo o servidor"),
            busca.itens.len(),
            if busca.no_teto { " (no teto)" } else { "" }
        );
        busca.itens.iter().for_each(imprimir);
        if let Some(moid) = busca.itens.first().and_then(|o| o.moid.as_deref()) {
            println!("detalhe_ont:");
            imprimir(&app.detalhe_ont_ams("smoke", moid)?);
        }
        Ok(())
    })();

    // Fecha a sessão no AMS antes de sair.
    app.ams.encerrar();
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("FALHOU {e}");
            ExitCode::from(1)
        }
    }
}
