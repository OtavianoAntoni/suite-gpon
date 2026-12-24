//! Smoke **ao vivo** da fonte AMS — usa o caminho real do app (cadastro, lista de OLTs, busca e
//! detalhe de uma ONT). Não abre janela e não grava nada em disco (cofre em memória).
//!
//! ```text
//! NOKIA_AMS_SENHA=... cargo run -q -p gpon-app --bin ams_smoke -- --host <ams> --usuario <conta> \
//!     [--porta 9999] [--ne <neId>] [--sn <serial> | --alias <trecho> | --listar-onts]
//! ```
//!
//! `--listar-onts --ne <id>`: as ONTs e o FDB daquele NE (um `queryData` cada, com teto). Imprime
//! contagens e posições; alias e MAC só como "quantos vieram".
//!
//! R1: 1 login, 1 `getNeNamesCache`; com `--ne` e `--sn`/`--alias`, 1 (serial) ou 2 (alias)
//! `queryData` presos àquele NE e 1 `queryByMObjectId` da primeira ONT achada. Sem `--ne` só lista
//! as OLTs. **Credencial recusada: não repetir** (saída 3).
//!
//! A saída tem nomes de NE e dados de cliente: é evidência local, não vai para o repositório.

use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;
use std::time::Instant;

use gpon_app::ams::{FonteAmsEntrada, OntAmsDto, OntDoNeDto};
use gpon_app::ne::Aplicacao;
use gpon_cofre::CofreEmMemoria;

const USO: &str = "uso: NOKIA_AMS_SENHA=... ams_smoke --host <ams> --usuario <conta> \
                   [--porta 9999] [--ne <neId>] [--sn <serial> | --alias <trecho> | --listar-onts]";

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

/// Acima disto (ou no teto de linhas) a leitura das ONTs não autoriza a do FDB. O de bytes é o da
/// sessão (8 MiB), que já derruba a leitura.
const FDB_SE_MS: u128 = 30_000;

/// `moid` para amostra: só os valores de `…Nr` ficam.
fn sanear_moid(moid: &str) -> String {
    moid.split('/')
        .map(|p| match p.split_once('=') {
            Some((k, _)) if !k.ends_with("Nr") => format!("{k}=X"),
            _ => p.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Medição de `--listar-onts`: ONTs do NE e depois o FDB, na mesma sessão.
fn listar_onts(app: &Aplicacao, ne: i64) -> Result<(), String> {
    let inicio = Instant::now();
    let onts = app.onts_do_ne_ams("smoke", ne);
    let tempo = inicio.elapsed().as_millis();
    match &onts {
        Err(e) => println!("ONTs: ERRO em {tempo} ms: {e}"),
        Ok(o) => {
            println!(
                "ONTs de {} (neId {ne}): {} | {} bytes | {tempo} ms | no teto: {}",
                o.olt,
                o.onts.len(),
                o.bytes,
                o.no_teto
            );
            println!("  resultado: {:?}", o.cabecalho);
            let com = |f: fn(&OntDoNeDto) -> bool| o.onts.iter().filter(|x| f(x)).count();
            println!(
                "  com moid {} | posição {} | serial {} | alias1 {} | alias2 {} | locId {}",
                com(|x| x.moid.is_some()),
                com(|x| x.lt.is_some()),
                com(|x| x.serial.is_some()),
                com(|x| x.alias1.is_some()),
                com(|x| x.alias2.is_some()),
                com(|x| x.loc_id.is_some())
            );
            let mut pons = BTreeMap::new();
            for x in &o.onts {
                *pons.entry((x.lt, x.pon)).or_insert(0) += 1;
            }
            println!("  PONs: {}", pons.len());
            for ((lt, pon), n) in &pons {
                println!("    LT {lt:?} PON {pon:?}: {n}");
            }
            // Como o `moid` se relaciona com a posição do nome.
            let campo = |m: &str, nome: &str| {
                m.split('/')
                    .find_map(|p| p.strip_prefix(nome)?.strip_prefix('='))
                    .map(str::to_owned)
            };
            let mut slots = BTreeSet::new();
            let mut portas = BTreeSet::new();
            for x in &o.onts {
                if let Some(m) = &x.moid {
                    slots.insert((campo(m, "slotNr"), x.lt));
                    portas.insert((campo(m, "portNr"), x.pon));
                }
            }
            println!("  (slotNr, LT): {slots:?}");
            println!("  (portNr, PON): {portas:?}");
            for x in o.onts.iter().take(3) {
                println!(
                    "  amostra: {} | {} | serial {}",
                    x.moid.as_deref().unwrap_or("?"),
                    x.nome_amigavel.as_deref().unwrap_or("?"),
                    if x.serial.is_some() { "X" } else { "(não veio)" }
                );
            }
        }
    }
    // Sessão caída: a próxima leitura abriria outro login. Para aqui.
    if !app.fontes_ams_de().iter().any(|f| f.conectada) {
        return Err("a sessão caiu na leitura das ONTs; FDB não consultado".into());
    }
    // O FDB só vai se as ONTs vieram rápidas e pequenas.
    match &onts {
        Err(e) => return Err(format!("FDB não consultado: as ONTs falharam ({e})")),
        Ok(o) if o.no_teto || tempo > FDB_SE_MS => {
            println!("FDB: não consultado (ONTs no teto ou lentas)");
            return Ok(());
        }
        Ok(_) => {}
    }
    let inicio = Instant::now();
    let fdb = app.fdb_do_ne_ams("smoke", ne);
    let tempo = inicio.elapsed().as_millis();
    match &fdb {
        Err(e) => println!("FDB: ERRO em {tempo} ms: {e}"),
        Ok(f) => {
            println!(
                "FDB (neId {ne}): {} linha(s) | {} bytes | {tempo} ms | no teto: {}",
                f.itens.len(),
                f.bytes,
                f.no_teto
            );
            println!("  resultado: {:?}", f.cabecalho);
            let com_ont: Vec<_> = f.itens.iter().filter_map(|m| m.ont_moid()).collect();
            let distintas: BTreeSet<_> = com_ont.iter().collect();
            let casam = onts.as_ref().map_or(0, |o| {
                let ids: BTreeSet<_> = o.onts.iter().filter_map(|x| x.moid.as_deref()).collect();
                distintas.iter().filter(|m| ids.contains(**m)).count()
            });
            println!(
                "  com MAC {} | com ontNr no moid {} | ONTs distintas {} | achadas na lista {casam}",
                f.itens.iter().filter(|m| m.mac.is_some()).count(),
                com_ont.len(),
                distintas.len()
            );
            for m in f.itens.iter().take(3) {
                let mascara = m.mac.as_deref().map(|mac| {
                    mac.chars()
                        .map(|c| if c.is_ascii_alphanumeric() { 'x' } else { c })
                        .collect::<String>()
                });
                let mut nome = m.nome_amigavel.clone().unwrap_or_else(|| "?".into());
                if let (Some(mac), Some(mascara)) = (&m.mac, &mascara) {
                    nome = nome.replace(mac.as_str(), mascara);
                }
                println!(
                    "  amostra: {} | {nome} | MAC {}",
                    m.moid.as_deref().map_or_else(|| "?".into(), sanear_moid),
                    mascara.as_deref().unwrap_or("(não veio)")
                );
            }
        }
    }
    onts.map(drop).and(fdb.map(drop))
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
        if args.iter().any(|a| a == "--listar-onts") {
            let ne = ne.ok_or("--listar-onts exige --ne <neId>")?;
            let olt = olts.iter().find(|o| o.ne_id == ne);
            let olt = olt.ok_or_else(|| format!("neId {ne} não está na lista"))?;
            println!("getNeNamesCache: {ne} → {} ({})", olt.nome, olt.regiao);
            return listar_onts(&app, ne);
        }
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
