/**
 * Servidor NM de consulta (AMS / Nokia 5520): **uma** fonte de verdade para o dropdown do topo, a
 * árvore e a área Inventário. Nenhuma regra mora aqui — validação, cofre e limites são do núcleo
 * (`gpon-app::ams`). Só há chamada ao AMS por ação do operador; no start lê-se apenas o cadastro.
 */
import {
	ponteAms,
	type FonteAms,
	type OltAms,
	type OntAms,
	type OntDaOltAms,
	type OntsDaOltAms
} from '#lib/ipc';

export const ams = $state({
	servidores: [] as FonteAms[],
	/** id do servidor de consulta ativo (o do dropdown). */
	sel: null as string | null,
	/** OLTs do domínio do servidor ativo. */
	olts: [] as OltAms[],
	olt: null as OltAms | null,
	/** PON escolhida na árvore; `'sem'` = as ONUs sem LT/PON. */
	pon: null as { lt: number; pon: number } | 'sem' | null,
	/** ONT aberta (linha da árvore/tabela). */
	ont: null as OntDaOltAms | null,
	/** ONT aberta pela busca do topo que não está na lista da árvore: o painel lê pelo `moid`. */
	achada: null as OntAms | null,
	filtro: '',
	lendo: false,
	erro: null as string | null
});

/** Resposta que chega depois de o operador trocar de servidor é descartada. */
let geracao = 0;

const texto = (e: unknown) => String(e).replace(/^Error:\s*/, '');

/** ONUs carregadas por ação do operador; valem só para o par (servidor, OLT) de onde vieram. */
class OnusDaOlt {
	fonte = $state<string | null>(null);
	ne = $state<number | null>(null);
	lendo = $state(false);
	erro = $state<string | null>(null);
	/** `raw`: até milhares de linhas, sempre trocadas por inteiro. */
	dados = $state.raw<OntsDaOltAms | null>(null);
}
export const onus = new OnusDaOlt();

/** Resposta de uma OLT que o operador já deixou é descartada. */
let pedidoOnus = 0;

/** PON e ONT apontam para a lista na tela: caem junto com ela. */
function limparEscolha() {
	ams.pon = null;
	ams.ont = null;
	ams.achada = null;
}

export function descartarOnusDeOutraOlt() {
	if (onus.fonte === ams.sel && onus.ne === (ams.olt?.ne_id ?? null)) return;
	limparEscolha();
	pedidoOnus++;
	onus.fonte = null;
	onus.ne = null;
	onus.lendo = false;
	onus.erro = null;
	onus.dados = null;
}

/** Uma consulta ao AMS (~2 s, até ~1,4 MB; nunca fala com o NE); só por gesto do operador. */
export async function carregarOnus() {
	const fonte = ams.sel;
	const ne = ams.olt?.ne_id;
	if (!fonte || ne === undefined) return;
	if (onus.lendo && onus.fonte === fonte && onus.ne === ne) return;
	// Recarga da mesma OLT mantém a PON/ONT abertas; OLT nova começa sem escolha.
	if (onus.fonte !== fonte || onus.ne !== ne) limparEscolha();
	const meu = ++pedidoOnus;
	onus.fonte = fonte;
	onus.ne = ne;
	onus.lendo = true;
	onus.erro = null;
	onus.dados = null;
	try {
		const r = await ponteAms.ontsDaOlt(fonte, ne);
		if (meu === pedidoOnus) onus.dados = r;
	} catch (e) {
		if (meu === pedidoOnus) onus.erro = texto(e);
	} finally {
		if (meu === pedidoOnus) onus.lendo = false;
		await atualizarEstado();
	}
}

/** Consulta as ONUs se ainda não houver lista do par (servidor, OLT) atual. Não repete se já tem. */
export async function garantirOnus() {
	if (onus.dados && onus.fonte === ams.sel && onus.ne === ams.olt?.ne_id) return;
	// Pedido em voo do mesmo par é barrado dentro de `carregarOnus`.
	await carregarOnus();
}

/** Escolhe a OLT e já dispara a carga das ONUs (sem botão). `null` limpa OLT/pon/ont e descarta. */
export async function escolherOlt(o: OltAms | null) {
	ams.olt = o;
	descartarOnusDeOutraOlt();
	if (!o) {
		limparEscolha();
		return;
	}
	await garantirOnus();
}

/** Escolhe a PON (`null` limpa; `'sem'` = sem LT/PON). Limpa a ONT aberta. */
export function selecionarPon(sel: { lt: number; pon: number } | 'sem' | null) {
	ams.pon = sel;
	ams.ont = null;
	ams.achada = null;
}

/** Abre/fecha a ONT na árvore/tabela. */
export function selecionarOnt(o: OntDaOltAms | null) {
	ams.ont = o;
	ams.achada = null;
}

/** Só o último resultado clicado abre. */
let pedidoAchada = 0;

/**
 * Abre um resultado AMS da busca do topo: escolhe a OLT dele (mesma carga do clique na árvore) e a
 * ONT na PON. Sem a OLT ou a ONT na lista, o painel mostra o detalhe pelo `moid`.
 */
export async function abrirOntDaBusca(o: OntAms) {
	const meu = ++pedidoAchada;
	const fonte = ams.sel;
	const olt = ams.olts.find((x) => x.ne_id === o.ne_id) ?? null;
	await escolherOlt(olt);
	// O operador já foi para outro lugar enquanto a lista carregava.
	if (meu !== pedidoAchada || ams.sel !== fonte || ams.olt?.ne_id !== olt?.ne_id) return;
	const i = olt && o.moid ? (onus.dados?.onts.findIndex((x) => x.moid === o.moid) ?? -1) : -1;
	const u = i >= 0 ? onus.dados?.onts[i] : undefined;
	if (!u) {
		limparEscolha();
		ams.achada = o;
		return;
	}
	selecionarPon(u.lt === null || u.pon === null ? 'sem' : { lt: u.lt, pon: u.pon });
	selecionarOnt({ ...u });
}
export function servidorAtivo(): FonteAms | null {
	return ams.servidores.find((s) => s.id === ams.sel) ?? null;
}

export function oltsFiltradas(): OltAms[] {
	const f = ams.filtro.trim().toLowerCase();
	return f
		? ams.olts.filter((o) => o.nome.toLowerCase().includes(f) || String(o.ne_id) === f)
		: ams.olts;
}

export async function atualizarServidores() {
	ams.servidores = await ponteAms.fontes();
}

/** Estado da sessão (conectada/motivo) depois de uma chamada; falha aqui não derruba o resultado. */
export async function atualizarEstado() {
	try {
		await atualizarServidores();
	} catch (e) {
		ams.erro = texto(e);
	}
}

/** Tira da tela um servidor já removido no núcleo; se era o ativo, limpa a seleção. */
export function esquecerServidor(id: string) {
	ams.servidores = ams.servidores.filter((s) => s.id !== id);
	if (ams.sel !== id) return;
	geracao++;
	ams.sel = null;
	ams.olts = [];
	ams.olt = null;
	ams.filtro = '';
	ams.erro = null;
	ams.lendo = false;
	limparEscolha();
	descartarOnusDeOutraOlt();
}

function ativar(id: string) {
	ams.sel = id;
	ams.olts = [];
	ams.olt = null;
	ams.filtro = '';
	ams.erro = null;
	ams.lendo = true;
	limparEscolha();
	descartarOnusDeOutraOlt();
}

/** Torna `id` o servidor de consulta e lista as OLTs do domínio dele. */
export async function selecionarServidor(id: string) {
	const meu = ++geracao;
	ativar(id);
	try {
		const lista = await ponteAms.olts(id);
		if (meu === geracao) ams.olts = lista;
	} catch (e) {
		if (meu === geracao) ams.erro = texto(e);
	} finally {
		if (meu === geracao) ams.lendo = false;
		await atualizarEstado();
	}
}

export async function reconectarServidor(id: string) {
	const meu = ++geracao;
	ativar(id);
	try {
		await ponteAms.reconectar(id);
	} catch (e) {
		if (meu === geracao) {
			ams.erro = texto(e);
			ams.lendo = false;
		}
		await atualizarEstado();
		return;
	}
	await atualizarEstado();
	if (meu === geracao) await selecionarServidor(id);
}
