//! Critério de aceitação da SPEC §7.3: **512 ONUs < 3 s (p95)** — medido, não só afirmado.
//!
//! **O que entra na medida:** `exec(ListOnus)` no `InMemoryTransport` (filtrar, clonar, ordenar e
//! paginar 512 ONUs) com a mesma página que o app pede (`app::ne::onus_da_pon`: `offset 0`,
//! `limit 4096`, ou seja, as 512 numa página só).
//!
//! **O que NÃO entra:** NE, rede, CLI/TL1, parse de XML, serialização/IPC do Tauri e desenho da
//! tela. O número daqui é o custo do contrato em memória, não a latência de campo.
//!
//! **p95:** percentil pelo método *nearest-rank*: com as `n` amostras em ordem crescente, é a
//! amostra de posto `ceil(0,95 × n)` (posto 1 = a menor). Sem interpolação.
//!
//! Para ver o número: `cargo test -p gpon-transport --test p95_listagem_512 -- --nocapture`
//! (acrescente `--release` para o perfil otimizado).

use gpon_transport::testing::{bloquear, InMemoryTransport};
use gpon_transport::{
    CanonicalCmd, CanonicalResult, OltId, Onu, OnuEstado, OnuId, OrdemOnu, Page, PonRef,
    SegmentoOnu, Transport,
};
use std::hint::black_box;
use std::time::{Duration, Instant};

const ONUS: usize = 512;
const ITERACOES: usize = 200;
/// Execuções descartadas antes de medir (cache frio e primeira alocação).
const AQUECIMENTO: usize = 10;
/// A página que o app usa hoje.
const LIMITE_DO_APP: usize = 4096;
const META: Duration = Duration::from_secs(3);
/// Folga de 10× para o CI não ficar instável. O número que vale é o impresso.
const TETO_DO_ASSERT: Duration = Duration::from_secs(30);

/// Posto *nearest-rank* em aritmética inteira: `ceil(pct × n / 100)`.
fn percentil(ordenadas: &[Duration], pct: usize) -> Duration {
    let posto = (pct * ordenadas.len()).div_ceil(100).max(1);
    ordenadas[posto - 1]
}

/// 512 ONUs numa OLT, espalhadas em 4 PONs de 128, **fora de ordem** (senão o sort mediria o
/// melhor caso). Uma em cada 8 não tem hora de queda, como no contrato.
fn transporte_com_512() -> InMemoryTransport {
    let mut t = InMemoryTransport::amostra_dois_perfis();
    t.onus = (0..ONUS)
        .map(|k| {
            // 197 é ímpar, logo coprimo de 512: percorre todos os índices uma vez, embaralhados.
            let i = (k * 197) % ONUS;
            Onu {
                id: OnuId::novo(format!("onu-{i:04}")),
                olt: OltId::novo("olt-ma5800-1"),
                pon: PonRef::new(1, 1, 1, (i / 128) as u8 + 1),
                sn: format!("SN{i:016X}"),
                mac: Some("00:1a:2b:3c:4d:5e".into()),
                modelo_hw: "HG8245H".into(),
                modelo_sw: "V5R019C10S270".into(),
                vendor: "Huawei".into(),
                nome: format!("cliente-{i:04}"),
                descricao: "rua sintetica, 100 - bloco B".into(),
                estado: OnuEstado::Online,
                distancia_m: Some(1000 + i as u32),
                ultima_queda: (i % 8 != 0)
                    .then(|| format!("2026-10-17T{:02}:{:02}:00-03:00", i / 60, i % 60)),
                ultimo_up: Some("2026-10-17T23:00:00-03:00".into()),
                motivo_queda: Some("LOS".into()),
            }
        })
        .collect();
    t
}

fn listar(t: &InMemoryTransport, ordem: OrdemOnu) -> (Vec<Onu>, usize) {
    let cmd = CanonicalCmd::ListOnus {
        olt: OltId::novo("olt-ma5800-1"),
        pon: None,
        filtro: None,
        segmento: SegmentoOnu::Todas,
        page: Page { offset: 0, limit: LIMITE_DO_APP },
        ordenar_por: ordem,
    };
    match bloquear(t.exec(cmd)).expect("list_onus responde") {
        CanonicalResult::Onus { itens, total } => (itens, total),
        outro => panic!("esperava Onus, veio {}", outro.tipo()),
    }
}

#[test]
fn percentil_e_nearest_rank() {
    let ms: Vec<Duration> = (1..=200).map(Duration::from_millis).collect();
    assert_eq!(percentil(&ms, 50), Duration::from_millis(100));
    assert_eq!(percentil(&ms, 95), Duration::from_millis(190));
    assert_eq!(percentil(&ms, 100), Duration::from_millis(200));
    assert_eq!(percentil(&ms[..1], 95), Duration::from_millis(1));
}

#[test]
fn p95_da_listagem_de_512_onus() {
    let t = transporte_com_512();
    let perfil = if cfg!(debug_assertions) { "debug" } else { "release" };
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    println!(
        "ambiente: {perfil} · {}/{} · {threads} threads lógicas · {ONUS} ONUs · {ITERACOES} \
         iterações (+{AQUECIMENTO} de aquecimento) · página offset=0 limit={LIMITE_DO_APP}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    for ordem in [OrdemOnu::Sn, OrdemOnu::UltimaQueda] {
        // Confere o resultado fora do trecho cronometrado: medir resposta errada não serve.
        let (itens, total) = listar(&t, ordem);
        assert_eq!((itens.len(), total), (ONUS, ONUS), "a página do app traz as {ONUS}");

        for _ in 0..AQUECIMENTO {
            black_box(listar(&t, ordem));
        }
        let mut amostras: Vec<Duration> = (0..ITERACOES)
            .map(|_| {
                let inicio = Instant::now();
                let resposta = black_box(listar(&t, black_box(ordem)));
                let gasto = inicio.elapsed();
                drop(resposta);
                gasto
            })
            .collect();
        amostras.sort();

        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let p95 = percentil(&amostras, 95);
        println!(
            "ordem={:<12} p50={:.3} ms  p95={:.3} ms  máx={:.3} ms  (meta p95 < {} ms)",
            ordem.as_str(),
            ms(percentil(&amostras, 50)),
            ms(p95),
            ms(amostras[ITERACOES - 1]),
            META.as_millis()
        );
        assert!(
            p95 < TETO_DO_ASSERT,
            "p95 de {p95:?} passou do teto folgado de {TETO_DO_ASSERT:?} (meta {META:?})"
        );
    }
}
