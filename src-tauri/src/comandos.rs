//! Comandos Tauri — **só tradução** de `#[tauri::command]` para as funções de `gpon-app`.
//!
//! Nenhuma regra mora aqui: se um número ou uma validação aparecer neste arquivo, ela está no
//! lugar errado (o núcleo é `crates/app`, que roda em teste sem Tauri).

use gpon_app::ams::{
    BuscaAmsDto, FonteAmsDto, FonteAmsEntrada, OltAmsDto, OntAmsDto, OntsDoNeDto,
};
use gpon_app::ao_vivo::{ConfigAoVivo, FonteAoVivoEntrada};
use gpon_app::ne::{
    self, Aplicacao, AlarmeDto, AuditoriaDto, BuscaDto, BuscaTodasDto, CofreDto, ConectividadeDto, ConfirmacaoDto,
    DesempenhoDto, FonteDto,InventarioDto, MassivaDto, ModoAuthDto, OltDetalheDto, OltDto, OnuDto, OperacionalDto, OpticaDto,
    PaginaOnusDto, PedidoEntrada, PerfilDto, PonDto, PreviaDto,
};
use gpon_transport::OrdemOnu;

#[tauri::command]
pub fn fontes(app: tauri::State<'_, Aplicacao>) -> Vec<FonteDto> {
    ne::fontes_de(&app)
}

#[tauri::command]
pub fn listar_olts(app: tauri::State<'_, Aplicacao>, fonte: String) -> Result<Vec<OltDto>, String> {
    ne::olts_de(&*app, &fonte)
}

#[tauri::command]
pub fn listar_pons(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    olt: String,
) -> Result<Vec<PonDto>, String> {
    ne::pons_de(&*app, &fonte, &olt)
}

#[tauri::command]
pub fn detalhe_onu(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    onu: String,
) -> Result<OnuDto, String> {
    ne::onu_de(&*app, &fonte, &onu)
}

#[tauri::command]
pub fn detalhe_olt(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    olt: String,
) -> Result<OltDetalheDto, String> {
    ne::detalhe_olt_de(&*app, &fonte, &olt)
}

#[tauri::command]
pub fn listar_onus(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    olt: String,
    rack: Option<u8>,
    subrack: Option<u8>,
    slot: Option<u8>,
    porta: Option<u8>,
    filtro: Option<String>,
    ordem: Option<String>,
) -> Result<PaginaOnusDto, String> {
    let pon = match (rack, subrack, slot, porta) {
        (Some(r), Some(sr), Some(s), Some(p)) => Some((r, sr, s, p)),
        _ => None,
    };
    let ordem = match ordem.as_deref() {
        Some("ultima_queda") => OrdemOnu::UltimaQueda,
        _ => OrdemOnu::Sn,
    };
    ne::onus_da_pon(&*app, &fonte, &olt, pon, filtro, ordem)
}

#[tauri::command]
pub fn buscar_onu(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    criterio: String,
    valor: String,
) -> Result<BuscaDto, String> {
    ne::busca_de(&*app, &fonte, &criterio, &valor)
}

// `command(async)`: percorre várias OLTs pela rede, fora da thread da janela.
#[tauri::command(async)]
pub fn buscar_onu_em_todas(
    app: tauri::State<'_, Aplicacao>,
    criterio: String,
    valor: String,
) -> Result<BuscaTodasDto, String> {
    ne::busca_em_todas_de(&*app, &criterio, &valor)
}

#[tauri::command]
pub fn massiva(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    olt: String,
    rack: u8,
    subrack: u8,
    slot: u8,
    porta: u8,
    janela_min: Option<i64>,
) -> Result<MassivaDto, String> {
    ne::massiva_de(&*app, &fonte, &olt, rack, subrack, slot, porta, janela_min)
}

#[tauri::command]
pub fn listar_alarmes(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    filtro: Option<String>,
) -> Result<Vec<AlarmeDto>, String> {
    ne::alarmes_de(&*app, &fonte, filtro)
}

/// `test_connectivity` — conexão com o servidor AMS (SPEC §3.3 P3: não afirma alcance à OLT).
#[tauri::command]
pub fn testar_conexao(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
) -> Result<ConectividadeDto, String> {
    ne::conectividade_de(&*app, &fonte)
}

/// `list_profiles` — perfis do NE por tipo (`bandwidth`, `line`, …).
#[tauri::command]
pub fn listar_perfis(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    kind: Option<String>,
) -> Result<Vec<PerfilDto>, String> {
    ne::perfis_de(&*app, &fonte, kind.as_deref().unwrap_or("bandwidth"))
}

/// `get_profile` — um perfil pelo tipo e nome exato.
#[tauri::command(async)]
pub fn perfil(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    kind: String,
    nome: String,
) -> Result<PerfilDto, String> {
    ne::perfil_de(&*app, &fonte, &kind, &nome)
}

/// `get_onu_optical` — óptica de uma ONU. `async`: é lida ao abrir a ONU e não pode congelar a
/// janela enquanto o NE responde.
#[tauri::command(async)]
pub fn optica_onu(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    onu: String,
) -> Result<OpticaDto, String> {
    ne::optica_de(&*app, &fonte, &onu)
}

/// Dados operacionais de uma ONU. `async` pelo mesmo motivo da óptica: é leitura no NE.
#[tauri::command(async)]
pub fn operacional_onu(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    onu: String,
) -> Result<OperacionalDto, String> {
    ne::operacional_de(&*app, &fonte, &onu)
}

/// `get_performance` — contadores TC do intervalo corrente. `async`: é leitura no NE.
#[tauri::command(async)]
pub fn desempenho_onu(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    onu: String,
) -> Result<DesempenhoDto, String> {
    ne::desempenho_de(&*app, &fonte, &onu)
}

/// `get_onu_auth_mode` — modo de autenticação da ONU.
#[tauri::command]
pub fn modo_auth_onu(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    onu: String,
) -> Result<ModoAuthDto, String> {
    ne::modo_auth_de(&*app, &fonte, &onu)
}

/// `export_inventory` — inventário da fonte (recusado no NE ao vivo pelo núcleo, R1).
#[tauri::command]
pub fn exportar_inventario(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
) -> Result<InventarioDto, String> {
    ne::exportar_inventario_de(&*app, &fonte)
}

#[tauri::command]
pub fn previa_escrita(
    app: tauri::State<'_, Aplicacao>,
    pedido: PedidoEntrada,
) -> Result<PreviaDto, String> {
    ne::previa_escrita_de(&*app, pedido)
}

#[tauri::command]
pub fn confirmar_escrita(
    app: tauri::State<'_, Aplicacao>,
    token: String,
) -> Result<ConfirmacaoDto, String> {
    ne::confirmar_escrita_de(&*app, &token)
}

#[tauri::command]
pub fn auditoria_recente(app: tauri::State<'_, Aplicacao>, n: Option<usize>) -> Vec<AuditoriaDto> {
    ne::auditoria_recente_de(&*app, n.unwrap_or(50))
}

#[tauri::command]
pub fn cofre_estado(app: tauri::State<'_, Aplicacao>) -> Vec<CofreDto> {
    ne::cofre_estado_de(&*app)
}

#[tauri::command]
pub fn cofre_gravar(
    app: tauri::State<'_, Aplicacao>,
    referencia: String,
    segredo: String,
) -> Result<(), String> {
    ne::cofre_gravar_de(&*app, &referencia, &segredo)
}

/// Cadastra uma fonte ao vivo (NE Nokia): autentica, grava o segredo no cofre do SO e persiste
/// a config **sem segredo** no diretório de dados do app.
#[tauri::command]
pub fn adicionar_fonte_ao_vivo(
    app: tauri::State<'_, Aplicacao>,
    entrada: FonteAoVivoEntrada,
) -> Result<FonteDto, String> {
    app.adicionar_fonte_ao_vivo(entrada)
}

/// Abre sessão nova para uma fonte ao vivo já cadastrada.
#[tauri::command]
pub fn reconectar_fonte_ao_vivo(
    app: tauri::State<'_, Aplicacao>,
    id: String,
) -> Result<FonteDto, String> {
    app.reconectar_fonte_ao_vivo(&id)
}

/// Cadastro salvo de uma fonte ao vivo, para a tela preencher o "editar". `ConfigAoVivo` é o que
/// vai para o disco: não tem segredo. Não toca na rede.
#[tauri::command]
pub fn config_fonte_ao_vivo(
    app: tauri::State<'_, Aplicacao>,
    id: String,
) -> Result<ConfigAoVivo, String> {
    app.nes()
        .iter()
        .filter_map(|ne| ne.config.as_ref())
        .find(|cfg| cfg.id == id)
        .cloned()
        .ok_or_else(|| format!("fonte ao vivo desconhecida: {id}"))
}

/// Remove cadastro, segredo do cofre e sessão. `async`: fechar a sessão fala com o NE.
#[tauri::command(async)]
pub fn remover_fonte_ao_vivo(
    app: tauri::State<'_, Aplicacao>,
    id: String,
) -> Result<(), String> {
    app.remover_fonte_ao_vivo(&id)
}

// ---------- Fonte AMS (servidor Nokia 5520) ----------
//
// `command(async)`: estes falam com a rede e saem da thread da janela, para ela não congelar.

#[tauri::command]
pub fn fontes_ams(app: tauri::State<'_, Aplicacao>) -> Vec<FonteAmsDto> {
    app.fontes_ams_de()
}

#[tauri::command(async)]
pub fn adicionar_fonte_ams(
    app: tauri::State<'_, Aplicacao>,
    entrada: FonteAmsEntrada,
) -> Result<FonteAmsDto, String> {
    app.adicionar_fonte_ams(entrada)
}

#[tauri::command(async)]
pub fn reconectar_fonte_ams(
    app: tauri::State<'_, Aplicacao>,
    id: String,
) -> Result<FonteAmsDto, String> {
    app.reconectar_fonte_ams(&id)
}

/// Remove cadastro, senha do cofre e sessão de um servidor AMS.
#[tauri::command(async)]
pub fn remover_fonte_ams(
    app: tauri::State<'_, Aplicacao>,
    id: String,
) -> Result<(), String> {
    app.remover_fonte_ams(&id)
}

#[tauri::command(async)]
pub fn listar_olts_ams(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
) -> Result<Vec<OltAmsDto>, String> {
    app.olts_ams_de(&fonte)
}

/// O argumento da tela é `ne` (neId da OLT escolhida).
#[tauri::command(async)]
pub fn buscar_ont_ams(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    ne: Option<i64>,
    criterio: String,
    valor: String,
) -> Result<BuscaAmsDto, String> {
    app.buscar_ont_ams(&fonte, ne, &criterio, &valor)
}

/// As ONUs de uma OLT (LT > PON > ONU). Uma consulta ao AMS, só quando o operador pede.
#[tauri::command(async)]
pub fn listar_onts_ams(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    ne: i64,
) -> Result<OntsDoNeDto, String> {
    app.onts_do_ne_ams(&fonte, ne)
}

#[tauri::command(async)]
pub fn detalhar_ont_ams(
    app: tauri::State<'_, Aplicacao>,
    fonte: String,
    moid: String,
) -> Result<OntAmsDto, String> {
    app.detalhe_ont_ams(&fonte, &moid)
}

/// Avisos do start (ex.: fonte salva que não autenticou). A tela mostra; não é erro fatal.
#[tauri::command]
pub fn avisos_fontes(app: tauri::State<'_, Aplicacao>) -> Vec<String> {
    app.avisos_de()
}
