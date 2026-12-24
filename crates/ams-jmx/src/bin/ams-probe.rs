//! Uma tentativa: conecta no AMS, autentica e executa uma leitura.
//!
//! ```text
//! ams-probe                                    getSmaGroups
//! ams-probe --find <serial>                    SmaService.findCustomers (EQUAL)
//! ams-probe --find --op like <valor>           operador amplo: custo desconhecido (R1)
//! ams-probe --find <serial> --gui [--ne <N>]   QueryService.findCustomers (caminho da GUI)
//! ams-probe --alias <texto> --ne <N> [--tipo ont|ng2Ont|…]   QueryService.findObjectsByType
//! ams-probe --ne <elementNr>                   neNameQueryService.getNeNamesCache (um NE)
//! ams-probe --nes [<número|trecho do nome>]    idem, lista número → nome
//! ams-probe --tipos-ont [--filtro <trecho>]    getObjectTypesByNeModel
//! ams-probe --atributos-ont [--tipo <serviço>] [--filtro <trecho>]   getAttributesByObjectType
//! ams-probe --desc <texto> --atributo <nome> [--ver <nome>]… [--ne <neId>]
//!           [--op equal|like|contains|begin_with] [--max <n>]        queryData (busca de alias)
//! ams-probe --desc <serial> [--ver <nome>]… [--candidatos] [--nomes-nulos] [--ne <neId>]
//!                                              sem --atributo: descobre os atributos de uma ONT
//! ams-probe --ont <moid> [--ver <nome>]… [--candidatos]            queryByMObjectId (uma ONT)
//! ams-probe --ler <arquivo>                    decodifica um AMS_DUMP de --find, sem conectar
//! ams-probe --ler-alias|--ler-nes|--ler-tipos|--ler-atributos|--ler-desc <arquivo>   idem
//!                                              (`--ler-desc` serve também para `--ont`)
//! ```
//!
//! `--idm` (em `--tipos-ont`, `--atributos-ont`, `--desc` e `--ont`) troca o plugin de SMA pelo
//! `basicIdmQueryService`. `--candidatos` pede os nomes supostos para `desc1`/`desc2`.
//! `--ont` só funciona com `--idm`: o plugin de SMA não tem `queryByMObjectId` (MBeanInfo).
//!
//! Ambiente (nunca argv): `AMS_HOST`, `AMS_USER`, `AMS_PASS`; opcionais `AMS_PORT` (9999),
//! `AMS_CERT_SHA256` (fixa o certificado), `AMS_SEM_LOGIN=1` (para antes de enviar credencial) e
//! `AMS_DUMP=<arquivo>`. `AMS_MOLDE=<arquivo>` (só para comparação) troca os critérios de `--find`
//! pelos do `OraculoRiver`. `--desc` monta o argumento em Rust; `AMS_MOLDE_CONSULTA=<arquivo>` (o
//! `queryData-molde.bin` do `OraculoQueryData`) fica só para comparação. `--alias`, operador
//! diferente de `equal` e `--desc` sem `--ne` exigem `AMS_AUTORIZA_AMPLO=1`, que só se põe com
//! autorização do dono.
//! Saída: 0 ok · 1 falha · 2 uso ou ambiente incompleto · 3 credencial recusada (NÃO repetir).

use std::net::{TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ams_jmx::argumentos::TipoMo;
use ams_jmx::busca::{Alvo, Operador};
use ams_jmx::consulta::{self, Consulta, Pedir};
use ams_jmx::{alias, busca, hexdump, jmx, modelo, ne, sessao, sma, tls, Erro, Resultado};

const OBJETO: &str = "application.sma:service=SmaService";
const OPERACAO: &str = "getSmaGroups";
const USO: &str = "uso: ams-probe [--find [--op equal|like|contains|begin_with] <serial> \
                   [--gui [--ne <N>]] | --alias <texto> --ne <N> [--tipo <serviço>] \
                   | --ne <elementNr> | --nes [<número|trecho>] \
                   | --tipos-ont [--filtro <t>] [--idm] \
                   | --atributos-ont [--tipo <serviço>] [--filtro <t>] [--idm] \
                   | --desc <texto> [--atributo <nome>] [--ver <nome>] [--candidatos] \
                   [--nomes-nulos] [--ne <neId>] [--op <op>] [--max <n>] [--idm] \
                   | --ont <moid> [--ver <nome>] [--candidatos] [--idm] \
                   | --ler|--ler-alias|--ler-nes|--ler-tipos|--ler-atributos|--ler-desc <arquivo>]";
/// Teto de itens impressos por `--alias`.
const MAX_OBJETOS: usize = 20;
/// Teto de linhas das listagens e das árvores.
const MAX_LINHAS: usize = 500;
/// `m_maxRetrievalResults` quando `--max` não vem.
const MAX_PADRAO: u32 = 20;

#[derive(Debug, PartialEq)]
enum Comando<'a> {
    Grupos,
    Find {
        serial: &'a str,
        operador: Operador,
        gui: bool,
        /// Restringe o caminho da GUI a um NE.
        ne: Option<u32>,
    },
    Alias {
        trecho: &'a str,
        ne: u32,
        tipo: TipoMo,
    },
    Ne(u32),
    Nes(Option<&'a str>),
    TiposOnt(Modelo<'a>),
    AtributosOnt(Modelo<'a>),
    Desc {
        valor: &'a str,
        /// `None`: descoberta, com `valor` sendo o número de série.
        atributo: Option<&'a str>,
        ver: Vec<&'a str>,
        nomes_nulos: bool,
        ne: Option<i64>,
        operador: Operador,
        maximo: u32,
        idm: bool,
    },
    Ont {
        moid: &'a str,
        ver: Vec<&'a str>,
        idm: bool,
    },
    Ler(&'a str),
    LerAlias(&'a str),
    LerNes(&'a str),
    LerTipos(&'a str),
    LerAtributos(&'a str),
    LerDesc(&'a str),
}

/// Opções de `--tipos-ont` e `--atributos-ont`.
#[derive(Debug, PartialEq)]
struct Modelo<'a> {
    tipo: TipoMo,
    filtro: Option<&'a str>,
    idm: bool,
}

fn interpretar(args: &[String]) -> Option<Comando<'_>> {
    match args {
        [] => Some(Comando::Grupos),
        [opcao, arquivo] if opcao == "--ler" => Some(Comando::Ler(arquivo)),
        [opcao, arquivo] if opcao == "--ler-alias" => Some(Comando::LerAlias(arquivo)),
        [opcao, arquivo] if opcao == "--ler-nes" => Some(Comando::LerNes(arquivo)),
        [opcao, arquivo] if opcao == "--ler-tipos" => Some(Comando::LerTipos(arquivo)),
        [opcao, arquivo] if opcao == "--ler-atributos" => Some(Comando::LerAtributos(arquivo)),
        [opcao, arquivo] if opcao == "--ler-desc" => Some(Comando::LerDesc(arquivo)),
        [opcao, numero] if opcao == "--ne" => numero.parse().ok().map(Comando::Ne),
        [opcao] if opcao == "--nes" => Some(Comando::Nes(None)),
        [opcao, filtro] if opcao == "--nes" && !filtro.starts_with("--") => {
            Some(Comando::Nes(Some(filtro)))
        }
        [opcao, resto @ ..] if opcao == "--tipos-ont" => {
            interpretar_modelo(resto, false).map(Comando::TiposOnt)
        }
        [opcao, resto @ ..] if opcao == "--atributos-ont" => {
            interpretar_modelo(resto, true).map(Comando::AtributosOnt)
        }
        [opcao, resto @ ..] if opcao == "--desc" => interpretar_desc(resto),
        [opcao, resto @ ..] if opcao == "--ont" => interpretar_ont(resto),
        [opcao, resto @ ..] if opcao == "--find" => interpretar_find(resto),
        [opcao, resto @ ..] if opcao == "--alias" || opcao == "--nome" => interpretar_alias(resto),
        _ => None,
    }
}

fn interpretar_modelo(resto: &[String], aceita_tipo: bool) -> Option<Modelo<'_>> {
    let mut modelo = Modelo {
        tipo: TipoMo::ONT,
        filtro: None,
        idm: false,
    };
    let mut args = resto.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--idm" => modelo.idm = true,
            "--filtro" => modelo.filtro = Some(args.next()?),
            "--tipo" if aceita_tipo => modelo.tipo = TipoMo::de_nome(args.next()?)?,
            _ => return None,
        }
    }
    Some(modelo)
}

fn interpretar_desc(resto: &[String]) -> Option<Comando<'_>> {
    let mut valor = None;
    let mut atributo = None;
    let mut ver: Vec<&str> = Vec::new();
    let mut ne: Option<i64> = None;
    let mut operador = Operador::Igual;
    let mut maximo = MAX_PADRAO;
    let mut idm = false;
    let mut nomes_nulos = false;
    let mut args = resto.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--idm" => idm = true,
            "--atributo" => atributo = Some(args.next()?.as_str()),
            "--ver" => ver.push(args.next()?),
            "--candidatos" => ver.extend(consulta::CANDIDATOS_ALIAS),
            "--nomes-nulos" => nomes_nulos = true,
            "--ne" => ne = Some(args.next()?.parse().ok()?),
            "--op" => operador = Operador::de_nome(args.next()?)?,
            "--max" => maximo = args.next()?.parse().ok()?,
            texto if !texto.starts_with("--") && valor.is_none() => valor = Some(texto),
            _ => return None,
        }
    }
    // Lista nula não leva nomes; e a descoberta é sempre por serial exato.
    if (nomes_nulos && !ver.is_empty()) || (atributo.is_none() && operador != Operador::Igual) {
        return None;
    }
    Some(Comando::Desc {
        valor: valor?,
        atributo,
        ver,
        nomes_nulos,
        ne,
        operador,
        maximo,
        idm,
    })
}

fn interpretar_ont(resto: &[String]) -> Option<Comando<'_>> {
    let mut moid = None;
    let mut ver: Vec<&str> = Vec::new();
    let mut idm = false;
    let mut args = resto.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--idm" => idm = true,
            "--ver" => ver.push(args.next()?),
            "--candidatos" => ver.extend(consulta::CANDIDATOS_ALIAS),
            texto if !texto.starts_with("--") && moid.is_none() => moid = Some(texto),
            _ => return None,
        }
    }
    Some(Comando::Ont {
        moid: moid?,
        ver,
        idm,
    })
}

/// O que `--desc` pede. Sem `--atributo`, a condição é o serial e a lista de nomes vai vazia (ou
/// com os de `--ver`), para o servidor mostrar o que o objeto tem.
struct Busca<'a> {
    atributo: &'a str,
    valor: String,
    pedir: Pedir,
}

fn montar_busca<'a>(
    valor: &str,
    atributo: Option<&'a str>,
    ver: &[&str],
    nomes_nulos: bool,
) -> Busca<'a> {
    let pedir = if nomes_nulos {
        Pedir::Nulo
    } else if atributo.is_none() && ver.is_empty() {
        Pedir::Vazio
    } else {
        Pedir::Nomeados
    };
    match atributo {
        Some(atributo) => Busca {
            atributo,
            valor: valor.to_owned(),
            pedir,
        },
        // O serial é gravado em maiúsculas (medido no PoC).
        None => Busca {
            atributo: consulta::ATRIBUTO_SERIAL,
            valor: valor.to_ascii_uppercase(),
            pedir,
        },
    }
}

fn interpretar_find(resto: &[String]) -> Option<Comando<'_>> {
    let mut serial = None;
    let mut operador = Operador::Igual;
    let mut gui = false;
    let mut ne: Option<u32> = None;
    let mut args = resto.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--gui" => gui = true,
            "--op" => operador = Operador::de_nome(args.next()?)?,
            "--ne" => ne = Some(args.next()?.parse().ok()?),
            valor if !valor.starts_with("--") && serial.is_none() => serial = Some(valor),
            _ => return None,
        }
    }
    if ne.is_some() && !gui {
        return None;
    }
    Some(Comando::Find {
        serial: serial?,
        operador,
        gui,
        ne,
    })
}

fn interpretar_alias(resto: &[String]) -> Option<Comando<'_>> {
    let mut trecho = None;
    let mut ne: Option<u32> = None;
    let mut tipo = TipoMo::ONT;
    let mut args = resto.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ne" => ne = Some(args.next()?.parse().ok()?),
            "--tipo" => tipo = TipoMo::de_nome(args.next()?)?,
            valor if !valor.starts_with("--") && trecho.is_none() => trecho = Some(valor),
            _ => return None,
        }
    }
    Some(Comando::Alias {
        trecho: trecho?,
        ne: ne?,
        tipo,
    })
}

/// Como interpretar a resposta. Os textos são o filtro da listagem.
enum Leitura {
    Grupos,
    Clientes,
    Objetos,
    Ne(u32),
    Nes(Option<String>),
    Tipos(Option<String>),
    Atributos(Option<String>),
    Consulta,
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

/// Recusa busca parcial sem a autorização explícita no ambiente (R1).
fn exigir_autorizacao_ampla(o_que: &str) -> Resultado<()> {
    if ambiente("AMS_AUTORIZA_AMPLO").as_deref() == Some("1") {
        return Ok(());
    }
    Err(Erro::Protocolo(format!(
        "{o_que} tem custo desconhecido no servidor (R1): exige autorização do dono \
         (AMS_AUTORIZA_AMPLO=1)"
    )))
}

fn pedido_find(serial: &str, operador: Operador, gui: bool, ne: Option<u32>) -> Resultado<Pedido> {
    if operador.custo_desconhecido() {
        exigir_autorizacao_ampla(operador.constante())?;
    }
    let id = ne.map(|n| format!("/elementNr={n}"));
    let ids: Vec<&str> = id.iter().map(String::as_str).collect();
    let alvo = if gui {
        Alvo::Gui { ids: &ids }
    } else {
        Alvo::Sma
    };
    let correlacao = sessao::CORRELACAO_INVOKE;
    let mensagem = match ambiente("AMS_MOLDE") {
        Some(caminho) => {
            let molde = std::fs::read(caminho)?;
            println!("critérios do molde (AMS_MOLDE)");
            busca::mensagem_do_molde(&molde, serial, operador, alvo, correlacao)?
        }
        None => busca::mensagem(serial, operador, alvo, correlacao)?,
    };
    Ok(Pedido {
        operacao: busca::OPERACAO,
        leitura: Leitura::Clientes,
        mensagem,
    })
}

fn pedido_alias(trecho: &str, ne: u32, tipo: TipoMo) -> Resultado<Pedido> {
    exigir_autorizacao_ampla("busca por trecho do nome")?;
    Ok(Pedido {
        operacao: alias::OPERACAO,
        leitura: Leitura::Objetos,
        mensagem: alias::mensagem(ne, tipo, trecho, true, sessao::CORRELACAO_INVOKE)?,
    })
}

fn objeto_de_consulta(idm: bool) -> &'static str {
    if idm {
        consulta::OBJETO_IDM
    } else {
        consulta::OBJETO_SMA
    }
}

fn pedido_tipos(m: &Modelo<'_>) -> Resultado<Pedido> {
    let objeto = objeto_de_consulta(m.idm);
    Ok(Pedido {
        operacao: modelo::OPERACAO_TIPOS,
        leitura: Leitura::Tipos(m.filtro.map(str::to_owned)),
        mensagem: modelo::mensagem_tipos(objeto, sessao::CORRELACAO_INVOKE)?,
    })
}

fn pedido_atributos(m: &Modelo<'_>) -> Resultado<Pedido> {
    let objeto = objeto_de_consulta(m.idm);
    Ok(Pedido {
        operacao: modelo::OPERACAO_ATRIBUTOS,
        leitura: Leitura::Atributos(m.filtro.map(str::to_owned)),
        mensagem: modelo::mensagem_atributos(objeto, m.tipo, sessao::CORRELACAO_INVOKE)?,
    })
}

fn pedido_desc(consulta: &Consulta<'_>, idm: bool) -> Resultado<Pedido> {
    if consulta.operador.custo_desconhecido() || consulta.ne_id.is_none() {
        exigir_autorizacao_ampla("busca por descrição por trecho ou sem --ne")?;
    }
    let (objeto, correlacao) = (objeto_de_consulta(idm), sessao::CORRELACAO_INVOKE);
    let mensagem = match ambiente("AMS_MOLDE_CONSULTA") {
        Some(caminho) => {
            let molde = std::fs::read(caminho)?;
            println!("argumento do molde (AMS_MOLDE_CONSULTA)");
            consulta::mensagem(&molde, consulta, objeto, correlacao)?
        }
        None => consulta::mensagem_pura(consulta, objeto, correlacao)?,
    };
    Ok(Pedido {
        operacao: consulta::OPERACAO,
        leitura: Leitura::Consulta,
        mensagem,
    })
}

fn pedido_ont(moid: &str, ver: &[&str], idm: bool) -> Resultado<Pedido> {
    Ok(Pedido {
        operacao: consulta::OPERACAO_POR_ID,
        leitura: Leitura::Consulta,
        mensagem: consulta::mensagem_por_id(
            objeto_de_consulta(idm),
            TipoMo::ONT,
            moid,
            ver,
            sessao::CORRELACAO_INVOKE,
        )?,
    })
}

fn imprimir_arvore(arvore: Option<&str>) {
    for linha in arvore.iter().flat_map(|a| a.lines()).take(MAX_LINHAS) {
        println!("{linha}");
    }
}

/// Sem filtro tudo casa; com ele, trecho sem diferenciar maiúsculas.
fn casa(filtro: Option<&str>, texto: &str) -> bool {
    filtro.map_or(true, |f| texto.to_lowercase().contains(&f.to_lowercase()))
}

fn imprimir_linhas(total: usize, linhas: &[String], o_que: &str) {
    println!("{total} {o_que}, {} após o filtro", linhas.len());
    for linha in linhas.iter().take(MAX_LINHAS) {
        println!("{linha}");
    }
    if linhas.len() > MAX_LINHAS {
        println!("... {} não mostrados", linhas.len() - MAX_LINHAS);
    }
}

fn relatar_tipos(corpo: &[u8], filtro: Option<&str>) -> Resultado<()> {
    let lista = modelo::tipos(corpo)?;
    let linhas: Vec<String> = lista
        .itens
        .iter()
        .filter(|t| casa(filtro, t))
        .cloned()
        .collect();
    imprimir_linhas(lista.itens.len(), &linhas, "tipo(s)");
    imprimir_arvore(lista.arvore.as_deref());
    Ok(())
}

fn relatar_atributos(corpo: &[u8], filtro: Option<&str>) -> Resultado<()> {
    let lista = modelo::atributos(corpo)?;
    // O filtro olha o nome e o resumo do valor (o rótulo da tela pode estar só no valor).
    let linhas: Vec<String> = lista
        .itens
        .iter()
        .map(|(nome, resumo)| format!("{nome}  [{resumo}]"))
        .filter(|l| casa(filtro, l))
        .collect();
    imprimir_linhas(lista.itens.len(), &linhas, "atributo(s)");
    imprimir_arvore(lista.arvore.as_deref());
    Ok(())
}

fn relatar_nes(corpo: &[u8], filtro: Option<&str>) -> Resultado<()> {
    let lista = ne::nomes(corpo)?;
    let linhas: Vec<String> = lista
        .itens
        .iter()
        .filter(|(id, nome)| ne::casa(filtro, *id, nome))
        .map(|(id, nome)| format!("{id} → {nome}"))
        .collect();
    imprimir_linhas(lista.itens.len(), &linhas, "NE(s)");
    imprimir_arvore(lista.arvore.as_deref());
    Ok(())
}

fn relatar_consulta(corpo: &[u8]) -> Resultado<()> {
    let achados = consulta::achados(corpo)?;
    println!("{} resultado(s)", achados.itens.len());
    let teto = consulta::MAX_RESULTADOS as usize;
    for (n, item) in achados.itens.iter().take(teto).enumerate() {
        println!(
            "#{} {}",
            n + 1,
            item.nome_amigavel.as_deref().unwrap_or("(sem friendlyName)")
        );
        match &item.moid {
            Some(m) => println!("   moid={}", m.texto),
            None => println!("   moid=? (formato não reconhecido)"),
        }
        if let Some(ne) = &item.ne_id {
            println!("   neId={ne}");
        }
        for (nome, valor) in &item.atributos {
            println!("   {nome}={valor}");
        }
    }
    if achados.itens.len() > teto {
        println!("... {} não mostrados", achados.itens.len() - teto);
    }
    imprimir_arvore(achados.arvore.as_deref());
    Ok(())
}

fn relatar_objetos(corpo: &[u8]) -> Resultado<()> {
    let achados = alias::achados(corpo)?;
    println!("{} resultado(s)", achados.len());
    for (n, item) in achados.iter().take(MAX_OBJETOS).enumerate() {
        match &item.moid {
            Some(m) => println!("#{} moid={}", n + 1, m.texto),
            None => println!("#{} moid=? (formato não reconhecido)", n + 1),
        }
        // A árvore só do primeiro: basta para mapear o formato.
        if n == 0 {
            if let Some(arvore) = &item.detalhe {
                println!("{arvore}");
            }
        }
    }
    if achados.len() > MAX_OBJETOS {
        println!("... {} não mostrados", achados.len() - MAX_OBJETOS);
    }
    Ok(())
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
    let corpo = &resposta.corpo;
    match leitura {
        Leitura::Clientes => relatar_clientes(corpo)?,
        Leitura::Objetos => relatar_objetos(corpo)?,
        Leitura::Ne(element_nr) => match ne::ne_do_element_nr(corpo, *element_nr)? {
            Some(nome) => println!("elementNr={element_nr} NE={nome}"),
            None => println!("elementNr={element_nr}: não achado (use AMS_DUMP e mapeie)"),
        },
        Leitura::Nes(filtro) => relatar_nes(corpo, filtro.as_deref())?,
        Leitura::Tipos(filtro) => relatar_tipos(corpo, filtro.as_deref())?,
        Leitura::Atributos(filtro) => relatar_atributos(corpo, filtro.as_deref())?,
        Leitura::Consulta => relatar_consulta(corpo)?,
        Leitura::Grupos => {
            for g in sma::grupos(corpo)? {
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

/// Decodifica um corpo salvo, sem conectar.
fn ler(arquivo: &str, relato: fn(&[u8]) -> Resultado<()>) -> ExitCode {
    let lido = std::fs::read(arquivo)
        .map_err(Erro::Io)
        .and_then(|corpo| relato(&corpo));
    match lido {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            println!("FALHOU {e}");
            ExitCode::from(1)
        }
    }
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
            ne,
        } => pedido_find(serial, operador, gui, ne),
        Comando::Alias { trecho, ne, tipo } => pedido_alias(trecho, ne, tipo),
        Comando::Ne(n) => sem_argumentos(ne::OBJETO, ne::OPERACAO, Leitura::Ne(n)),
        Comando::Nes(filtro) => sem_argumentos(
            ne::OBJETO,
            ne::OPERACAO,
            Leitura::Nes(filtro.map(str::to_owned)),
        ),
        Comando::TiposOnt(m) => pedido_tipos(&m),
        Comando::AtributosOnt(m) => pedido_atributos(&m),
        Comando::Desc {
            valor,
            atributo,
            ver,
            nomes_nulos,
            ne,
            operador,
            maximo,
            idm,
        } => {
            let busca = montar_busca(valor, atributo, &ver, nomes_nulos);
            if atributo.is_none() {
                println!(
                    "sem --atributo: o texto é o número de série ({})",
                    consulta::ATRIBUTO_SERIAL
                );
            }
            let consulta = Consulta {
                atributo: busca.atributo,
                valor: &busca.valor,
                operador,
                ver: &ver,
                pedir: busca.pedir,
                ne_id: ne,
                maximo,
            };
            pedido_desc(&consulta, idm)
        }
        Comando::Ont { moid, ver, idm } => pedido_ont(moid, &ver, idm),
        Comando::Ler(arquivo) => return ler(arquivo, relatar_clientes),
        Comando::LerAlias(arquivo) => return ler(arquivo, relatar_objetos),
        Comando::LerNes(arquivo) => return ler(arquivo, |c| relatar_nes(c, None)),
        Comando::LerTipos(arquivo) => return ler(arquivo, |c| relatar_tipos(c, None)),
        Comando::LerAtributos(arquivo) => return ler(arquivo, |c| relatar_atributos(c, None)),
        Comando::LerDesc(arquivo) => return ler(arquivo, relatar_consulta),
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
            ne: None,
        };
        let a = args(&["--find", "X"]);
        assert_eq!(interpretar(&a), Some(find(Operador::Igual, false)));
        let a = args(&["--find", "--op", "like", "X"]);
        assert_eq!(interpretar(&a), Some(find(Operador::Like, false)));
        let a = args(&["--find", "X", "--gui"]);
        assert_eq!(interpretar(&a), Some(find(Operador::Igual, true)));
        let a = args(&["--ne", "149"]);
        assert_eq!(interpretar(&a), Some(Comando::Ne(149)));
        let a = args(&["--alias", "abc", "--ne", "9"]);
        let alias = Comando::Alias {
            trecho: "abc",
            ne: 9,
            tipo: TipoMo::ONT,
        };
        assert_eq!(interpretar(&a), Some(alias));
        let a = args(&["--nome", "abc", "--tipo", "ng2ont", "--ne", "9"]);
        let alias = Comando::Alias {
            trecho: "abc",
            ne: 9,
            tipo: TipoMo::NG2_ONT,
        };
        assert_eq!(interpretar(&a), Some(alias));
        for ruim in [
            &["--find"][..],
            &["--find", "X", "Y"],
            &["--find", "--op", "nada", "X"],
            &["--find", "X", "--ne", "9"],
            &["--alias", "abc"],
            &["--alias", "abc", "--ne", "9", "--tipo", "nada"],
            &["--ne", "x"],
            &["--nes", "--x"],
            &["--tipos-ont", "--tipo", "ont"],
            &["--desc", "--atributo", "a"],
            &["--desc", "abc", "--op", "like"],
            &["--desc", "abc", "--nomes-nulos", "--ver", "x1"],
            &["--ont"],
            &["--ont", "/a", "--ne", "9"],
            &["--outra"],
        ] {
            assert_eq!(interpretar(&args(ruim)), None, "{ruim:?}");
        }
    }

    #[test]
    fn linha_de_comando_das_consultas() {
        let a = args(&["--nes"]);
        assert_eq!(interpretar(&a), Some(Comando::Nes(None)));
        let a = args(&["--nes", "149"]);
        assert_eq!(interpretar(&a), Some(Comando::Nes(Some("149"))));
        let a = args(&["--atributos-ont", "--filtro", "desc", "--idm"]);
        let esperado = Modelo {
            tipo: TipoMo::ONT,
            filtro: Some("desc"),
            idm: true,
        };
        assert_eq!(interpretar(&a), Some(Comando::AtributosOnt(esperado)));
        let a = args(&[
            "--desc", "abc", "--atributo", "x1", "--ver", "x2", "--ne", "81", "--op", "contains",
        ]);
        let esperado = Comando::Desc {
            valor: "abc",
            atributo: Some("x1"),
            ver: vec!["x2"],
            nomes_nulos: false,
            ne: Some(81),
            operador: Operador::Contem,
            maximo: MAX_PADRAO,
            idm: false,
        };
        assert_eq!(interpretar(&a), Some(esperado));
        let a = args(&["--desc", "abc", "--ne", "81", "--idm"]);
        let esperado = Comando::Desc {
            valor: "abc",
            atributo: None,
            ver: Vec::new(),
            nomes_nulos: false,
            ne: Some(81),
            operador: Operador::Igual,
            maximo: MAX_PADRAO,
            idm: true,
        };
        assert_eq!(interpretar(&a), Some(esperado));
        let a = args(&["--ont", "/elementNr=1/ontNr=2", "--candidatos"]);
        let esperado = Comando::Ont {
            moid: "/elementNr=1/ontNr=2",
            ver: consulta::CANDIDATOS_ALIAS.to_vec(),
            idm: false,
        };
        assert_eq!(interpretar(&a), Some(esperado));
    }

    #[test]
    fn busca_sem_atributo_vai_pelo_serial() {
        let b = montar_busca("abcd1234", None, &[], false);
        assert_eq!(b.atributo, consulta::ATRIBUTO_SERIAL);
        assert_eq!(b.valor, "ABCD1234");
        assert_eq!(b.pedir, Pedir::Vazio);
        assert_eq!(montar_busca("x", None, &["a1"], false).pedir, Pedir::Nomeados);
        assert_eq!(montar_busca("x", None, &[], true).pedir, Pedir::Nulo);
        let b = montar_busca("Fulano", Some("x1"), &[], false);
        assert_eq!((b.atributo, b.valor.as_str()), ("x1", "Fulano"));
        assert_eq!(b.pedir, Pedir::Nomeados);
    }
}
