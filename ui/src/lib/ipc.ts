/**
 * Ponte única UI ↔ núcleo Rust (`invoke`).
 *
 * Regra: a UI **não** inventa dado. Todo dado canônico vem do núcleo (`gpon-domain` /
 * `gpon-transport`). Fora do Tauri, os comandos de inventário caem em **modo demo** — um conjunto
 * mínimo embutido, sempre anunciado na tela com faixa própria; nada de demo silencioso.
 */
import { invoke } from '@tauri-apps/api/core';

export type Modulo = 'A' | 'B' | 'C' | 'D';

export const GLIFOS_EVIDENCIA = ['E', 'P', '?', '—'] as const;
export type GlifoEvidencia = (typeof GLIFOS_EVIDENCIA)[number];

export interface ModuloInfo {
	tag: Modulo;
	rotulo: string;
}

export interface Operacao {
	n: number;
	id: string;
	assinatura: string;
	precondicoes: string;
	destrutiva: boolean;
	evidencias: Record<Modulo, GlifoEvidencia>;
}

export interface EscopoFase1 {
	modulo: Modulo;
	leitura: string[];
	escrita: string[];
	/** Nível de evidência esperado em C, por operação (SPEC §7.2). */
	esperado_no_piloto: [string, GlifoEvidencia][];
}

export const dentroDoTauri: boolean =
	typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

async function chamar<T>(cmd: string, args?: Record<string, unknown>): Promise<T | null> {
	if (!dentroDoTauri) return null;
	try {
		return await invoke<T>(cmd, args);
	} catch (e) {
		console.error(`invoke ${cmd} falhou`, e);
		return null;
	}
}

export const listarModulos = () => chamar<ModuloInfo[]>('modulos');
export const listarOperacoes = () => chamar<Operacao[]>('operacoes_canonicas');
export const escopoFase1 = () => chamar<EscopoFase1>('escopo_fase1');

/** Manifesto de capacidades do módulo (§3.1) — nível e evidência vêm do núcleo, não da UI. */
export interface ManifestoCapacidades {
	modulo: Modulo;
	vendor: string;
	family: string;
	level: 'read_only' | 'read_write' | 'experimental';
	evidence: string;
	operacoes: { id: string; nivel: 'read_only' | 'read_write' | 'experimental'; evidencia: string }[];
}

export const manifestoCapacidades = () => chamar<ManifestoCapacidades>('manifesto_capacidades');

/** Marca na tela se um módulo pode servir a operação (SPEC §3.1: nunca mostrar botão morto). */
export function serve(g: GlifoEvidencia): boolean {
	return g !== '—';
}

// ---------------------------------------------------------------------------------------------
// Inventário (Fase 1): tudo abaixo passa por `CanonicalCmd` no Rust.
// ---------------------------------------------------------------------------------------------

export type Fonte = {
	id: string;
	rotulo: string;
	perfil: string;
	modelo: string;
	host: string;
	protocolo: string;
	modulo: string;
	/** `true` = NE ao vivo (telnet). Na v1 a tela desliga escrita e massiva. */
	ao_vivo: boolean;
	/** `false` = cadastro existe mas a sessão não está aberta (ver `motivo`). */
	conectada: boolean;
	motivo: string | null;
};

/** Entrada do cadastro de fonte ao vivo (NE Nokia 7360). */
export type FonteAoVivoEntrada = {
	id: string;
	rotulo: string;
	host: string;
	olt_id: string;
	olt_modelo?: string;
	cli_usuario: string;
	cli_senha: string;
	tl1_usuario?: string;
	tl1_senha?: string;
};

export type Olt = {
	id: string;
	modelo: string;
	vendor: string;
	ip: string;
	sw_version: string;
	slots: number;
	/** `null` = o NE não informou uptime (não é zero). */
	uptime_dias: number | null;
	temperatura_c: number | null;
};

/** Resposta de `get_olt_info` — o que a lista de OLTs não traz (serial, uptime cru). */
export type OltDetalhe = {
	id: string;
	fonte: string;
	modelo: string;
	vendor: string;
	serial: string;
	ip: string;
	sw_version: string;
	slots: number;
	uptime_dias: number | null;
	uptime_horas: number | null;
	temperatura_c: number | null;
	/** `null` = a contagem de PONs não pôde ser lida agora (não é "0 PONs"). */
	pons: number | null;
};

export type Pon = {
	olt: string;
	rack: number;
	subrack: number;
	slot: number;
	porta: number;
	rotulo: string;
	tecnologia: string;
	admin_up: boolean;
	split_ratio: number;
	onus: number;
};

export type Onu = {
	id: string;
	olt: string;
	rack: number;
	subrack: number;
	slot: number;
	porta: number;
	sn: string;
	nome: string;
	descricao: string;
	estado: string;
	modelo_hw: string;
	modelo_sw: string;
	vendor: string;
	distancia_m: number | null;
	/** Hora da queda ("last down time"). `null` = o NE não informa. */
	ultima_queda: string | null;
	/** Hora do retorno ("last up time"). `null` = não voltou ou não informa. */
	ultimo_up: string | null;
	/** Motivo no vocabulário do NE ("LOS", "DyingGasp"). */
	motivo_queda: string | null;
	/** Ausente ou `null` = o NE não informou. */
	mac?: string | null;
};

export type PaginaOnus = {
	total: number;
	itens: Onu[];
	aviso: string | null;
	modulo: string;
};

export type Busca = {
	criterio: string;
	valor: string;
	itens: Onu[];
	aviso: string | null;
	modulo: string;
};

export type FonteBusca = { id: string; rotulo: string; host: string };

/** Busca por SN em todas as fontes. `itens` vazio = nenhuma consultada devolveu a ONU. */
export type BuscaTodas = Busca & {
	achada_em: FonteBusca | null;
	consultadas: FonteBusca[];
	/** Sem sessão, recusa ou erro: não é "não achou". */
	nao_consultadas: { fonte: FonteBusca; motivo: string }[];
};

export type Queda = {
	/** Id da ONU: é o que a tela usa para abrir o cliente ao clicar em SN/ALIAS. */
	id: string;
	sn: string;
	nome: string;
	quando: string;
	ultimo_up: string | null;
	motivo: string | null;
};

export type Cluster = {
	inicio: string;
	fim: string;
	tamanho: number;
	duracao_min: number;
	quedas: Queda[];
};

export type Massiva = {
	janela_min: number;
	com_hora: number;
	sem_hora: number;
	maior_cluster: number;
	clusters: Cluster[];
	modulo: string;
};

export type Alarme = {
	id: string;
	severidade: string;
	ne: string;
	objeto: string;
	tipo: string;
	primeira: string;
	ultima: string;
	ack: boolean;
};

export type Previa = {
	token: string;
	token_curto: string;
	validade_s: number;
	operacao: string;
	alvo: string;
	resumo: string;
};

export type Confirmacao = {
	ok: boolean;
	mensagem: string;
	id_operacao: string | null;
	operacao: string;
	aviso_auditoria: string | null;
};

export type AuditoriaItem = {
	quando: string;
	operacao: string;
	alvo: string;
	resumo: string;
	resultado: string;
	mensagem: string;
};

/** `test_connectivity`. */
export type ConectividadeDto = {
	fonte: string;
	modulo: string;
	alcancou_servidor: boolean;
	/** `null` = o passo AMS → NE não existe nesta fase (não é "não alcançou"). */
	alcancou_ne: boolean | null;
	latencia_ms: number | null;
	mensagem: string;
	/** Ressalva P3 (SPEC §3.3): a tela mostra junto do resultado. */
	ressalva: string;
};

/** `list_profiles`. */
export type PerfilDto = {
	nome: string;
	tipo: string;
	detalhe: string;
};

/** `get_onu_optical`. `null` = o NE não informou (não é zero). */
export type OpticaDto = {
	onu: string;
	ont_idx: string;
	rx_dbm: number | null;
	tx_dbm: number | null;
	temperatura_c: number | null;
	tensao_v: number | null;
	laser_bias: number | null;
	olt_rx_dbm: number | null;
	modulo: string;
};

/** Dados operacionais da ONT. `null` = o NE não informou; não há data de queda. */
export type OperacionalDto = {
	onu: string;
	loss_of_signal: boolean | null;
	loss_of_ack: boolean | null;
	loss_of_gem: boolean | null;
	ont_disabled: boolean | null;
	ont_inactive: boolean | null;
	dying_gasp: boolean | null;
	/** Texto cru do NE (`ont-olt distance`); unidade não provada. */
	distance: string | null;
	tod_sync: boolean | null;
	last_restart_reason: string | null;
	down_reason: string | null;
	modulo: string;
};

/** Contadores TC do intervalo corrente, como o NE imprime (sem duração nem hora). */
export type DesempenhoDto = {
	onu: string;
	ont_idx: string;
	intervalo: string;
	lost_frags_down: number | null;
	lost_frags_up: number | null;
	receive_frags: number | null;
	transmit_frags: number | null;
	receive_blocks: number | null;
	transmit_blocks: number | null;
	bad_headers: number | null;
	modulo: string;
};

/** Cadastro de fonte ao vivo como está em disco — **sem segredo**. Preenche o "editar". */
export type ConfigFonteAoVivo = {
	id: string;
	rotulo: string;
	host: string;
	olt_id: string;
	olt_modelo: string;
	cli_usuario: string;
	tl1_usuario: string | null;
};

/** `get_onu_auth_mode` (`modo`: sn | loid | password | none). */
export type ModoAuthDto = {
	onu: string;
	modo: string;
	modulo: string;
};

/** `export_inventory`. */
export type InventarioDto = {
	fonte: string;
	modulo: string;
	caminho: string;
	linhas: number;
	sha256: string;
	/** Preenchido quando o resultado veio do mock, não de um arquivo real. */
	aviso: string | null;
};

export type PedidoEscrita = {
	tipo: 'reset' | 'descricao' | 'autorizar' | 'desautorizar';
	olt: string;
	rack: number;
	subrack: number;
	slot: number;
	porta: number;
	onu: string;
	sn: string;
	nome: string;
	atual: string;
	novo: string;
	/** Só em `autorizar`: modo do contrato (sn | loid | password | none). */
	modo?: string;
	/** Só em `autorizar`: perfil a aplicar (opcional — o NE usa o padrão). */
	perfil?: string;
};

export type Ponte = {
	fontes(): Promise<Fonte[]>;
	olts(fonte: string): Promise<Olt[]>;
	detalheOlt(fonte: string, olt: string): Promise<OltDetalhe>;
	/** `get_onu`: a ONU pelo id, mesmo quando ela não está na página carregada. */
	detalheOnu(fonte: string, onu: string): Promise<Onu>;
	pons(fonte: string, olt: string): Promise<Pon[]>;
	onus(fonte: string, olt: string, pon?: { rack: number; subrack: number; slot: number; porta: number }, ordem?: string): Promise<PaginaOnus>;
	buscar(fonte: string, criterio: string, valor: string): Promise<Busca>;
	/** Só SN: o núcleo consulta as fontes em sequência até achar. */
	buscarEmTodas(criterio: string, valor: string): Promise<BuscaTodas>;
	massiva(fonte: string, olt: string, pon: { rack: number; subrack: number; slot: number; porta: number }, janelaMin: number): Promise<Massiva>;
	alarmes(fonte: string, filtro?: string): Promise<Alarme[]>;
	previaEscrita(pedido: PedidoEscrita): Promise<Previa>;
	confirmarEscrita(token: string): Promise<Confirmacao>;
	auditoria(n?: number): Promise<AuditoriaItem[]>;
	/** Cadastro de fonte ao vivo: autentica, guarda o segredo no cofre do SO e persiste a config. */
	adicionarFonteAoVivo(entrada: FonteAoVivoEntrada): Promise<Fonte>;
	/** Abre sessão nova para fonte ao vivo já cadastrada. */
	reconectarFonteAoVivo(id: string): Promise<Fonte>;
	/** Avisos do start (ex.: fonte salva que não autenticou). */
	avisosFontes(): Promise<string[]>;
	testarConexao(fonte: string): Promise<ConectividadeDto>;
	/** `kind` default no núcleo: `bandwidth`. */
	perfis(fonte: string, kind?: string): Promise<PerfilDto[]>;
	modoAuth(fonte: string, onu: string): Promise<ModoAuthDto>;
	exportarInventario(fonte: string): Promise<InventarioDto>;
	/** `get_onu_optical`: uma leitura no NE por chamada. */
	optica(fonte: string, onu: string): Promise<OpticaDto>;
	/** Dados operacionais da ONT: uma leitura no NE por chamada. */
	operacional(fonte: string, onu: string): Promise<OperacionalDto>;
	desempenho(fonte: string, onu: string): Promise<DesempenhoDto>;
	/** `get_profile`: um perfil pelo tipo e nome exato. */
	perfil(fonte: string, kind: string, nome: string): Promise<PerfilDto>;
	/** Cadastro salvo (sem senha) de uma fonte ao vivo. */
	configFonteAoVivo(id: string): Promise<ConfigFonteAoVivo>;
	/** Apaga cadastro **e** senha do cofre; falha não altera nada. */
	removerFonteAoVivo(id: string): Promise<void>;
	removerFonteAms(id: string): Promise<void>;
};

async function real<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
	return invoke<T>(cmd, args);
}

export const ponte: Ponte = {
	fontes: () => real<Fonte[]>('fontes', {}),
	olts: (fonte) => real<Olt[]>('listar_olts', { fonte }),
	detalheOlt: (fonte, olt) => real<OltDetalhe>('detalhe_olt', { fonte, olt }),
	detalheOnu: (fonte, onu) => real<Onu>('detalhe_onu', { fonte, onu }),
	pons: (fonte, olt) => real<Pon[]>('listar_pons', { fonte, olt }),
	onus: (fonte, olt, pon, ordem = 'sn') =>
		real<PaginaOnus>('listar_onus', {
			fonte,
			olt,
			rack: pon?.rack ?? null,
			subrack: pon?.subrack ?? null,
			slot: pon?.slot ?? null,
			porta: pon?.porta ?? null,
			filtro: null,
			ordem
		}),
	buscar: (fonte, criterio, valor) => real<Busca>('buscar_onu', { fonte, criterio, valor }),
	buscarEmTodas: (criterio, valor) => real<BuscaTodas>('buscar_onu_em_todas', { criterio, valor }),
	massiva: (fonte, olt, pon, janelaMin) =>
		real<Massiva>('massiva', {
			fonte,
			olt,
			rack: pon.rack,
			subrack: pon.subrack,
			slot: pon.slot,
			porta: pon.porta,
			janelaMin
		}),
	alarmes: (fonte, filtro = undefined) => real<Alarme[]>('listar_alarmes', { fonte, filtro: filtro ?? null }),
	previaEscrita: (pedido) => real<Previa>('previa_escrita', { pedido }),
	confirmarEscrita: (token) => real<Confirmacao>('confirmar_escrita', { token }),
	auditoria: (n = 50) => real<AuditoriaItem[]>('auditoria_recente', { n }),
	adicionarFonteAoVivo: (entrada) => real<Fonte>('adicionar_fonte_ao_vivo', { entrada }),
	reconectarFonteAoVivo: (id) => real<Fonte>('reconectar_fonte_ao_vivo', { id }),
	avisosFontes: () => real<string[]>('avisos_fontes', {}),
	testarConexao: (fonte) => real<ConectividadeDto>('testar_conexao', { fonte }),
	perfis: (fonte, kind) => real<PerfilDto[]>('listar_perfis', { fonte, kind: kind ?? null }),
	modoAuth: (fonte, onu) => real<ModoAuthDto>('modo_auth_onu', { fonte, onu }),
	exportarInventario: (fonte) => real<InventarioDto>('exportar_inventario', { fonte }),
	optica: (fonte, onu) => real<OpticaDto>('optica_onu', { fonte, onu }),
	operacional: (fonte, onu) => real<OperacionalDto>('operacional_onu', { fonte, onu }),
	desempenho: (fonte, onu) => real<DesempenhoDto>('desempenho_onu', { fonte, onu }),
	perfil: (fonte, kind, nome) => real<PerfilDto>('perfil', { fonte, kind, nome }),
	configFonteAoVivo: (id) => real<ConfigFonteAoVivo>('config_fonte_ao_vivo', { id }),
	removerFonteAoVivo: (id) => real<void>('remover_fonte_ao_vivo', { id }),
	removerFonteAms: (id) => real<void>('remover_fonte_ams', { id })
};

/** Ponte usada pela tela: a real dentro do app, a de demonstração no navegador. */
export async function ponteDaTela(): Promise<{ ponte: Ponte; demo: boolean }> {
	if (dentroDoTauri) return { ponte, demo: false };
	const { ponteDemo } = await import('./demo');
	return { ponte: ponteDemo, demo: true };
}

// ---------------------------------------------------------------------------------------------
// Fonte AMS (servidor Nokia 5520): a resposta vem do inventário do AMS, não do NE. Sem modo
// demo — no navegador a seção só avisa.
// ---------------------------------------------------------------------------------------------

export type FonteAms = {
	id: string;
	rotulo: string;
	host: string;
	porta: number;
	usuario: string;
	conectada: boolean;
	motivo: string | null;
};

export type FonteAmsEntrada = {
	id: string;
	rotulo: string;
	host: string;
	porta: number;
	usuario: string;
	senha: string;
	/** Popup "Credenciais": troca o acesso de um servidor já cadastrado, mesmo conectado. */
	regravar?: boolean;
};

export type OltAms = {
	origem: 'AMS';
	ne_id: number;
	nome: string;
	regiao: string;
};

export type OntAms = {
	origem: 'AMS';
	ne_id: number | null;
	/** Nome da OLT achado pelo `elementNr` (só na busca em todo o servidor). */
	olt: string | null;
	nome_amigavel: string | null;
	/** Caminho legível (LT/PON/ONT), tirado do `friendlyName`. */
	caminho: string | null;
	moid: string | null;
	serial: string | null;
	alias1: string | null;
	alias2: string | null;
	loc_id: string | null;
	outros: [string, string][];
};

export type CriterioAms = 'serial' | 'alias';

export type BuscaAms = {
	origem: 'AMS';
	/** `null` = busca no servidor inteiro (serial exato, sem OLT escolhida). */
	ne_id: number | null;
	olt: string | null;
	criterio: CriterioAms;
	valor: string;
	itens: OntAms[];
	/** Bateu no teto de resultados: pode haver mais. */
	no_teto: boolean;
};

export type OntDaOltAms = {
	moid: string | null;
	nome_amigavel: string | null;
	rack: number | null;
	subrack: number | null;
	lt: number | null;
	pon: number | null;
	ont: number | null;
	serial: string | null;
	alias1: string | null;
	alias2: string | null;
	loc_id: string | null;
};

/** `nao_carregada`: a lista não permite afirmar que a PON está sem ONU. */
export type PonAms = {
	pon: number;
	estado: 'com_onus' | 'sem_onu' | 'nao_carregada';
	/** Índices em `OntsDaOltAms.onts`. */
	onts: number[];
};

export type OntsDaOltAms = {
	origem: 'AMS';
	ne_id: number;
	olt: string;
	onts: OntDaOltAms[];
	lts: { lt: number; pons: PonAms[] }[];
	/** Índices das ONUs sem LT/PON. */
	sem_posicao: number[];
	/** LT calculada do slot do AMS (o nome não veio). */
	lt_pelo_slot: boolean;
	/** Bateu no teto de linhas: a lista é parcial. */
	no_teto: boolean;
	bytes: number;
};

export const ponteAms = {
	ontsDaOlt: (fonte: string, ne: number) => real<OntsDaOltAms>('listar_onts_ams', { fonte, ne }),
	fontes: () => real<FonteAms[]>('fontes_ams', {}),
	adicionar: (entrada: FonteAmsEntrada) => real<FonteAms>('adicionar_fonte_ams', { entrada }),
	reconectar: (id: string) => real<FonteAms>('reconectar_fonte_ams', { id }),
	olts: (fonte: string) => real<OltAms[]>('listar_olts_ams', { fonte }),
	buscarOnt: (fonte: string, ne: number | null, criterio: CriterioAms, valor: string) =>
		real<BuscaAms>('buscar_ont_ams', { fonte, ne, criterio, valor }),
	detalheOnt: (fonte: string, moid: string) => real<OntAms>('detalhar_ont_ams', { fonte, moid })
};

/** `HH:MM` a partir do texto que o NE mandou — sem reinterpretar fuso. */
export function horaCurta(texto: string | null): string {
	if (!texto) return '—';
	const m = texto.match(/[T ](\d{2}:\d{2})/);
	return m ? m[1] : texto;
}

export function csvDasQuedas(clusters: Cluster[]): string {
	const linhas = ['cluster_inicio,cluster_fim,sn,nome,quando'];
	for (const c of clusters) {
		for (const q of c.quedas) {
			linhas.push([c.inicio, c.fim, q.sn, `"${q.nome.replace(/"/g, '""')}"`, q.quando].join(','));
		}
	}
	return linhas.join('\n');
}
