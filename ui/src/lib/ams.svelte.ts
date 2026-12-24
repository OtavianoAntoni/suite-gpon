/**
 * Servidor NM de consulta (AMS / Nokia 5520): **uma** fonte de verdade para o dropdown do topo, a
 * árvore e a área Inventário. Nenhuma regra mora aqui — validação, cofre e limites são do núcleo
 * (`gpon-app::ams`). Só há chamada ao AMS por ação do operador; no start lê-se apenas o cadastro.
 */
import { ponteAms, type FonteAms, type OltAms, type OntsDaOltAms } from '#lib/ipc';

export const ams = $state({
	servidores: [] as FonteAms[],
	/** id do servidor de consulta ativo (o do dropdown). */
	sel: null as string | null,
	/** OLTs do domínio do servidor ativo. */
	olts: [] as OltAms[],
	olt: null as OltAms | null,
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

export function descartarOnusDeOutraOlt() {
	if (onus.fonte === ams.sel && onus.ne === (ams.olt?.ne_id ?? null)) return;
	pedidoOnus++;
	onus.fonte = null;
	onus.ne = null;
	onus.lendo = false;
	onus.erro = null;
	onus.dados = null;
}

/** Uma consulta ao AMS (~2 s, até ~1,3 MB); só por clique do operador. */
export async function carregarOnus() {
	const fonte = ams.sel;
	const ne = ams.olt?.ne_id;
	if (!fonte || ne === undefined) return;
	if (onus.lendo && onus.fonte === fonte && onus.ne === ne) return;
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
	descartarOnusDeOutraOlt();
}

function ativar(id: string) {
	ams.sel = id;
	ams.olts = [];
	ams.olt = null;
	ams.filtro = '';
	ams.erro = null;
	ams.lendo = true;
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
