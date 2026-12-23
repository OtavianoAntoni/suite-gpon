//! Smoke **ao vivo** da v1 (leitura) — usa o caminho real do app: cadastro da fonte, sessões e
//! as funções `*_de` de `gpon-app`. Não abre janela.
//!
//! ```text
//! NOKIA_CLI_SENHA=... cargo run -q -p gpon-app --bin ao_vivo_smoke -- --host <ip> --usuario isadmin [--olt olt-7360-1] [--pon 1/1/1/1]
//! ```
//!
//! TL1 é opcional (`NOKIA_TL1_USUARIO` + `NOKIA_TL1_SENHA`). Senha nunca é impressa; SN sai
//! mascarado (o repo é público, o terminal pode ser salvo em evidência).
//!
//! R1: 1 sessão, 3 comandos CLI (`show equipment slot` ×2 + `show equipment ont status pon` de
//! UMA PON) e, com TL1, 1 `ACT-USER` + 1 `RTRV-ONT` de UMA ONT + 1 `RTRV-ALM-ALL`.

use gpon_app::ao_vivo::FonteAoVivoEntrada;
use gpon_app::ne::{self, Aplicacao, PedidoEntrada};
use gpon_cofre::CofreEmMemoria;
use gpon_transport::OrdemOnu;

fn arg(args: &[String], nome: &str) -> Option<String> {
    args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1).cloned())
}

fn mascarar_sn(sn: &str) -> String {
    let limpo: String = sn.chars().filter(|c| *c != ':').collect();
    let n = limpo.chars().count();
    if n <= 6 {
        return "…".into();
    }
    let ini: String = limpo.chars().take(4).collect();
    let fim: String = limpo.chars().skip(n - 2).collect();
    format!("{ini}…{fim}")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let host = arg(&args, "--host").unwrap_or_default();
    let usuario = arg(&args, "--usuario").unwrap_or_default();
    let olt_id = arg(&args, "--olt").unwrap_or_else(|| "olt-7360-1".into());
    let pon_txt = arg(&args, "--pon").unwrap_or_else(|| "1/1/1/1".into());
    let senha_cli = std::env::var("NOKIA_CLI_SENHA").unwrap_or_default();
    let tl1_usuario = std::env::var("NOKIA_TL1_USUARIO").ok().filter(|s| !s.trim().is_empty());
    let tl1_senha = std::env::var("NOKIA_TL1_SENHA").ok().filter(|s| !s.trim().is_empty());

    if host.is_empty() || usuario.is_empty() || senha_cli.is_empty() {
        eprintln!(
            "uso: NOKIA_CLI_SENHA=... ao_vivo_smoke --host <ip> --usuario <conta> [--olt <id>] [--pon r/sr/slot/pon]"
        );
        std::process::exit(2);
    }
    let partes: Vec<u8> = pon_txt.split('/').filter_map(|n| n.parse().ok()).collect();
    let (rack, subrack, slot, porta) = match partes.as_slice() {
        [a, b, c, d] => (*a, *b, *c, *d),
        _ => {
            eprintln!("PON inválida: {pon_txt} (esperado rack/subrack/slot/pon)");
            std::process::exit(2);
        }
    };

    let app = Aplicacao::carregar(Box::new(CofreEmMemoria::novo()));
    let entrada = FonteAoVivoEntrada {
        id: "smoke".into(),
        rotulo: "NE smoke".into(),
        host: host.clone(),
        olt_id: olt_id.clone(),
        olt_modelo: Some("7360 ISAM FX-8".into()),
        cli_usuario: usuario.clone(),
        cli_senha: senha_cli,
        tl1_usuario,
        tl1_senha,
    };
    let fonte = match app.adicionar_fonte_ao_vivo(entrada) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("cadastro/login falhou: {e}");
            std::process::exit(1);
        }
    };
    println!("login ok — fonte '{}' ({}), módulo {}", fonte.id, fonte.protocolo, fonte.modulo);

    match ne::olts_de(&app, &fonte.id) {
        Ok(v) => println!(
            "list_olts: {} OLT(s) — {}",
            v.len(),
            v.first().map(|o| format!("{} / {}", o.modelo, o.id)).unwrap_or_default()
        ),
        Err(e) => println!("list_olts: falhou: {e}"),
    }

    match ne::detalhe_olt_de(&app, &fonte.id, &olt_id) {
        Ok(d) => println!(
            "get_olt_info: slots={} serial={} uptime={:?} temp={:?} pons={:?}",
            d.slots,
            if d.serial.is_empty() { "não informado" } else { "informado" },
            d.uptime_dias,
            d.temperatura_c,
            d.pons
        ),
        Err(e) => println!("get_olt_info: falhou: {e}"),
    }

    match ne::pons_de(&app, &fonte.id, &olt_id) {
        Ok(p) => println!(
            "list_pon_ports: {} PON(s) — {pon_txt} listada? {}",
            p.len(),
            p.iter().any(|x| (x.rack, x.subrack, x.slot, x.porta) == (rack, subrack, slot, porta))
        ),
        Err(e) => println!("list_pon_ports: falhou: {e}"),
    }

    let pagina = match ne::onus_da_pon(&app, &fonte.id, &olt_id, Some((rack, subrack, slot, porta)), None, OrdemOnu::Sn) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("list_onus: {e}");
            std::process::exit(1);
        }
    };
    println!("list_onus {pon_txt}: {} ONU(s), total {}", pagina.itens.len(), pagina.total);
    for o in pagina.itens.iter().take(3) {
        println!(
            "  {} sn={} estado={} dist={:?} hora_queda={}",
            o.id,
            mascarar_sn(&o.sn),
            o.estado,
            o.distancia_m,
            if o.ultima_queda.is_none() { "não informada" } else { "informada" }
        );
    }
    if let Some(primeira) = pagina.itens.first() {
        match ne::onu_de(&app, &fonte.id, &primeira.id) {
            Ok(o) => println!(
                "get_onu {}: ok — nome={} descrição={} vendor={} modelo_hw={}",
                o.id,
                if o.nome.is_empty() { "—" } else { "informado" },
                if o.descricao.is_empty() { "—" } else { "informada" },
                o.vendor,
                if o.modelo_hw.is_empty() { "—" } else { "informado" }
            ),
            Err(e) => println!("get_onu {}: falhou: {e}", primeira.id),
        }
    }

    match ne::alarmes_de(&app, &fonte.id, None) {
        Ok(a) => println!("list_alarms: {} alarme(s)", a.len()),
        Err(e) => println!("list_alarms: falhou: {e}"),
    }

    // Travas da v1: no NE ao vivo, escrita e massiva têm de ser recusadas.
    let previa = ne::previa_escrita_de(
        &app,
        PedidoEntrada {
            tipo: "reset".into(),
            olt: olt_id.clone(),
            rack,
            subrack,
            slot,
            porta,
            onu: pagina.itens.first().map(|o| o.id.clone()).unwrap_or_default(),
            sn: String::new(),
            nome: String::new(),
            atual: String::new(),
            novo: String::new(),
            modo: None,
            perfil: None,
        },
    );
    println!(
        "trava escrita: {}",
        match previa {
            Err(e) => format!("recusada — {e}"),
            Ok(_) => "NÃO recusou (BUG)".to_string(),
        }
    );
    let m = ne::massiva_de(&app, &fonte.id, &olt_id, rack, subrack, slot, porta, None);
    println!(
        "trava massiva: {}",
        match m {
            Err(e) => format!("recusada — {e}"),
            Ok(_) => "NÃO recusou (BUG)".to_string(),
        }
    );
    println!(
        "referência de credencial: {}",
        ne::cofre_estado_de(&app).last().map(|c| c.referencia.clone()).unwrap_or_default()
    );
}
