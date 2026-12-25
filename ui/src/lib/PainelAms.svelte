<script lang="ts">
	/**
	 * Inventário do servidor AMS (Nokia 5520) escolhido no topo. A **árvore** (Rack > Subrack > Slot >
	 * PON > ONU) mora em `+page.svelte`; aqui fica a tela da PON escolhida e a busca de ONT.
	 * Servidor, OLTs e lista de ONUs vêm de `#lib/ams.svelte` (fonte única). Nenhuma regra mora aqui:
	 * limites são do núcleo (`gpon-app::ams`).
	 */
	import { untrack, type Snippet } from 'svelte';
	import {
		ams,
		atualizarEstado,
		carregarOnus,
		descartarOnusDeOutraOlt,
		escolherOlt,
		esquecerServidor,
		onus,
		reconectarServidor,
		selecionarOnt,
		servidorAtivo
	} from '#lib/ams.svelte';
	import { caminhoPonAms, type OnuAms } from '#lib/ams-arvore';
	import {
		ponte,
		ponteAms,
		type BuscaAms,
		type CriterioAms,
		type FonteAms,
		type OltAms,
		type OntAms,
		type OntDaOltAms
	} from '#lib/ipc';

	let {
		origem,
		aoCredenciais,
		aoEditar,
		aoRemover
	}: {
		/** Selo "via {módulo}" da tela (SPEC §3.4) — o mesmo das demais telas de resultado. */
		origem: Snippet<[string | undefined, string?]>;
		aoCredenciais: (servidor: FonteAms) => void;
		aoEditar: (servidor: FonteAms) => void;
		aoRemover: (id: string) => void;
	} = $props();

	/** Confirmação de remoção em aberto; vale só para o servidor do `id`. */
	let remocao = $state<{ id: string; enviando: boolean; erro?: string } | null>(null);

	async function remover(id: string) {
		if (remocao?.enviando) return;
		remocao = { id, enviando: true };
		try {
			await ponte.removerFonteAms(id);
		} catch (e) {
			remocao = { id, enviando: false, erro: texto(e) };
			return;
		}
		remocao = null;
		esquecerServidor(id);
		aoRemover(id);
	}

	let criterio = $state<CriterioAms>('serial');
	let termo = $state('');
	let buscando = $state(false);
	let busca = $state<BuscaAms | null>(null);
	let erroBusca = $state<string | null>(null);

	/** ONT aberta na busca (o detalhe é o mesmo por `moid` nos dois caminhos). */
	let ont = $state<OntAms | null>(null);
	let detalhe = $state<OntAms | null>(null);
	let lendoDetalhe = $state(false);
	let erroDetalhe = $state<string | null>(null);
	/** A ONT aberta veio da árvore/tabela (os dados da linha já estão à vista; não repete a ficha). */
	let ontDaArvore = $state(false);

	const daOlt = $derived(onus.fonte === ams.sel && onus.ne === (ams.olt?.ne_id ?? null));
	const lista = $derived(daOlt ? onus.dados : null);
	/** PON escolhida na árvore; `'sem'` = as ONUs sem LT/PON. */
	const ponAberta = $derived.by((): { pon: number; lt: number; estado: string; onts: number[] } | null => {
		const sel = ams.pon;
		if (!lista || !sel || sel === 'sem') return null;
		for (const l of lista.lts) {
			if (l.lt !== sel.lt) continue;
			const p = l.pons.find((x) => x.pon === sel.pon);
			if (p) return { estado: p.estado, onts: p.onts, pon: p.pon, lt: sel.lt };
		}
		return null;
	});
	const linhas = $derived<OnuAms[]>(
		lista
			? (ams.pon === 'sem' ? lista.sem_posicao : (ponAberta?.onts ?? [])).map((i) => ({
					...lista.onts[i],
					indice: i
				}))
			: []
	);
	const caminhoDaPon = $derived(
		ponAberta
			? caminhoPonAms(
					linhas[0]?.rack ?? 1,
					linhas[0]?.subrack ?? 1,
					ponAberta.lt,
					ponAberta.pon
				)
			: ''
	);

	// Resposta que chega depois de o operador trocar de servidor/OLT é descartada.
	let pedido = 0;

	const servidor = $derived(servidorAtivo());

	const texto = (e: unknown) => String(e).replace(/^Error:\s*/, '');

	function limparBusca() {
		pedido++;
		busca = null;
		erroBusca = null;
		buscando = false;
		limparDetalhe();
	}

	// Servidor ou OLT trocados (aqui, na árvore ou no topo): o resultado anterior não vale mais.
	$effect(() => {
		void ams.sel;
		void ams.olt;
		untrack(() => {
			limparBusca();
			descartarOnusDeOutraOlt();
		});
	});

	// ONT escolhida na árvore/tabela: abre o detalhe pelo moid (o mesmo da busca).
	$effect(() => {
		const o = ams.ont;
		untrack(() => {
			const atual = lista;
			if (!o || !atual) {
				limparDetalhe();
				return;
			}
			abrirOnt(
				{
					origem: 'AMS',
					ne_id: atual.ne_id,
					olt: atual.olt,
					nome_amigavel: o.nome_amigavel,
					caminho: caminhoDe(o),
					moid: o.moid,
					serial: o.serial,
					alias1: o.alias1,
					alias2: o.alias2,
					loc_id: o.loc_id,
					outros: []
				},
				true
			);
		});
	});

	function limparDetalhe() {
		ont = null;
		ontDaArvore = false;
		detalhe = null;
		erroDetalhe = null;
		lendoDetalhe = false;
	}

	const caminhoDe = (o: OntDaOltAms) =>
		o.lt === null || o.pon === null ? 'ONU sem posição' : `LT${o.lt} · PON ${o.pon} · ONT ${o.ont ?? '?'}`;

	/** Onde a ONT está: nome da OLT (resolvido ou vindo do AMS), senão o `elementNr` do moid. */
	function ondeEsta(o: OntAms): string {
		if (o.olt) return o.olt;
		if (o.nome_amigavel) return o.nome_amigavel.split(':')[0];
		const el = o.outros.find(([n]) => n === 'elementNr')?.[1];
		if (el) return `NE interno ${el} (nome a mapear)`;
		return o.ne_id ? `NE ${o.ne_id}` : '—';
	}

	async function procurar() {
		const fonte = ams.sel;
		const olt = ams.olt;
		if (!fonte) {
			erroBusca = 'escolha um servidor AMS';
			return;
		}
		if (criterio === 'alias' && !olt) {
			erroBusca = 'busca por alias exige escolher a OLT: no AMS o trecho só foi medido com filtro de NE';
			return;
		}
		limparBusca();
		buscando = true;
		const meu = pedido;
		try {
			// Serial sem OLT: busca no servidor inteiro (findCustomers sem neIds, medido 23/12).
			const r = await ponteAms.buscarOnt(fonte, olt?.ne_id ?? null, criterio, termo);
			if (meu === pedido) busca = r;
		} catch (e) {
			if (meu === pedido) erroBusca = texto(e);
		} finally {
			if (meu === pedido) buscando = false;
			await atualizarEstado();
		}
	}

	async function abrirOnt(o: OntAms, daArvore = false) {
		ont = o;
		ontDaArvore = daArvore;
		lendoDetalhe = false;
		detalhe = null;
		erroDetalhe = null;
		const fonte = ams.sel;
		if (!fonte || !o.moid) return;
		lendoDetalhe = true;
		const meu = pedido;
		const moid = o.moid;
		try {
			const r = await ponteAms.detalheOnt(fonte, moid);
			if (meu === pedido && ont?.moid === moid) detalhe = r;
		} catch (e) {
			if (meu === pedido && ont?.moid === moid) erroDetalhe = texto(e);
		} finally {
			if (ont?.moid === moid) lendoDetalhe = false;
			await atualizarEstado();
		}
	}

	/** O que `OntAmsDto` manda além do tipo comum da ponte. */
	type FichaAms = OntAms & {
		ip_gerencia: string | null;
		mac: string | null;
		auth_logico: string | null;
		grupos: { familia: string; atributos: [string, string][] }[];
		aviso_operacional: string;
	};

	/** Os 4 pedidos na consulta aparecem sempre; os outros 3, só se o AMS mandar. */
	function nomeados(o: FichaAms): [string, string][] {
		const pedidos: [string, string | null][] = [
			['serial', o.serial],
			['alias 1 (desc1)', o.alias1],
			['alias 2 (desc2)', o.alias2],
			['subscriber loc id', o.loc_id]
		];
		const seVierem: [string, string | null][] = [
			['IP de gerência', o.ip_gerencia],
			['MAC', o.mac],
			['logical auth id', o.auth_logico]
		];
		return [
			...pedidos.map(([n, v]): [string, string] => [n, v ?? 'não veio nesta consulta']),
			...seVierem.flatMap(([n, v]): [string, string][] => (v ? [[n, v]] : []))
		];
	}

	/** Clique na OLT pela lista do painel: a árvore é a da esquerda, a carga é a mesma (`escolherOlt`). */
	const escolher = (o: OltAms) => escolherOlt(o);
</script>

{#snippet ficha(o: FichaAms, como: string)}
	<div class="ficha" data-resultado="ONT no AMS">
		{@render origem('A')}
		<span class="meta">{como}</span>
		<!-- chave por índice: o AMS pode repetir um nome de atributo -->
		<dl>
			{#each nomeados(o) as [nome, valor], i (i)}
				<dt>{nome}</dt>
				<dd>{valor}</dd>
			{/each}
		</dl>
		{#each o.grupos as g (g.familia)}
			<strong class="familia">{g.familia}</strong>
			<dl>
				{#each g.atributos as [nome, valor], i (i)}
					<dt>{nome}</dt>
					<dd>{valor}</dd>
				{/each}
			</dl>
		{/each}
		{#if !o.ip_gerencia || !o.mac || !o.auth_logico}
			<p class="meta">
				IP de gerência, MAC e logical auth id: esta consulta não os pede ao AMS (ainda não medido).
			</p>
		{/if}
		<p class="meta">{o.aviso_operacional}</p>
	</div>
{/snippet}

{#snippet painelDetalhe()}
	{#if ont}
		<div class="detalhe-ont" data-resultado="ONT aberta no AMS">
			<strong>{ont.caminho ?? 'ONT'}</strong>
			<div class="meta mono">{ont.nome_amigavel ?? ''}</div>
			<div class="mono">{ont.moid ?? 'moid não reconhecido'}</div>
			<!-- na árvore os dados da linha já estão na tabela; a ficha é a do detalhe -->
			{#if !ontDaArvore}{@render ficha(ont as FichaAms, 'o que veio na busca')}{/if}
			{#if lendoDetalhe}
				<p class="meta">consultando o detalhe no AMS…</p>
			{:else if erroDetalhe}
				<p class="falha">detalhe por moid: {erroDetalhe}</p>
			{:else if detalhe}
				{@render ficha(detalhe as FichaAms, 'lido pelo moid')}
			{/if}
		</div>
	{/if}
{/snippet}

{#snippet tabela(itens: OnuAms[])}
	<div class="tabela-pon" data-resultado="ONUs da PON no AMS">
		{@render origem('A', 'list_onus')}
		<p class="meta">{itens.length} registro(s) nesta PON</p>
		<table>
			<thead>
				<tr>
					<th>ONT</th><th>SN</th><th>alias 1 (desc1)</th><th>alias 2 (desc2)</th>
					<th>locId</th><th>moid</th>
				</tr>
			</thead>
			<tbody>
				{#each itens as o (o.indice)}
					<tr
						class:sel={o.moid !== null && ams.ont?.moid === o.moid}
						onclick={() => selecionarOnt(o)}
					>
						<td><button class="link">{o.ont ?? '—'}</button></td>
						<td class="mono">{o.serial ?? '—'}</td>
						<td>{o.alias1 ?? '—'}</td>
						<td>{o.alias2 ?? '—'}</td>
						<td>{o.loc_id ?? '—'}</td>
						<td class="mono moid">{o.moid ?? '—'}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
{/snippet}

{#if servidor}
	<section class="ams" data-resultado="servidor AMS">
		<header>
			<h1>{servidor.rotulo}</h1>
			{@render origem('A')}
			<span class="meta">servidor AMS (Nokia 5520) · os dados vêm do inventário do AMS, não do NE</span>
		</header>

		<div class="bloco fonte">
			<span class="meta mono">{servidor.usuario}@{servidor.host}:{servidor.porta}</span>
			<span class="meta">{servidor.conectada ? 'conectada' : 'sem sessão'}</span>
			<button class="link" onclick={() => reconectarServidor(servidor.id)} disabled={ams.lendo}
				>reconectar</button
			>
			<button class="link" onclick={() => aoCredenciais(servidor)}>credenciais</button>
			<button class="link" onclick={() => aoEditar(servidor)}>editar</button>
			<button class="link" onclick={() => (remocao = { id: servidor.id, enviando: false })}
				>remover</button
			>
			{#if remocao?.id === servidor.id}
				<div class="confirmacao" role="alertdialog" aria-label="Confirmar remoção do servidor">
					<p>
						remover “{servidor.rotulo}”? Apaga o cadastro <b>e</b> a senha guardada no cofre do
						Windows. Não dá para desfazer.
					</p>
					<button class="perigo" disabled={remocao.enviando} onclick={() => remover(servidor.id)}>
						{remocao.enviando ? 'removendo…' : 'remover cadastro e senha'}
					</button>
					<button disabled={remocao.enviando} onclick={() => (remocao = null)}>cancelar</button>
					{#if remocao.erro}<p class="falha" role="alert">{remocao.erro}</p>{/if}
				</div>
			{/if}
			{#if servidor.motivo}
				<p class="falha">
					{servidor.motivo}
					<button onclick={() => reconectarServidor(servidor.id)} disabled={ams.lendo}
						>reconectar</button
					>
					<button onclick={() => aoCredenciais(servidor)}>Credenciais</button>
				</p>
			{/if}
		</div>

		{#if !ams.olt}
			<div class="bloco" data-resultado="OLT não escolhida">
				{@render origem('A')}
				<p class="meta">
					escolha uma OLT na árvore à esquerda (ou em <b>OLTs</b> abaixo): as ONUs dela carregam
					sozinhas, e a PON mostra a tabela com um clique.
				</p>
				<strong>OLTs {ams.olts.length ? `(${ams.olts.length})` : ''}</strong>
				{#if ams.lendo}
					<p class="meta">lendo…</p>
				{:else if ams.erro}
					<p class="falha" role="alert">{ams.erro}</p>
				{:else}
					<ul>
						{#each ams.olts as o (o.ne_id)}
							<li>
								<button class="item" onclick={() => escolher(o)}>
									<span>{o.nome}</span>
									<span class="meta">neId {o.ne_id} · {o.regiao}</span>
								</button>
							</li>
						{/each}
					</ul>
				{/if}
			</div>
		{:else}
			<div class="bloco" data-resultado="PON no AMS">
				<header class="pon-cab">
					<h1 data-op="list_onus" tabindex="-1">
						{#if ams.pon === 'sem'}
							ONUs sem LT/PON · {ams.olt.nome}
						{:else if ponAberta}
							PON {caminhoDaPon} · {ams.olt.nome}
						{:else if ams.pon}
							PON {ams.pon.lt}/{ams.pon.pon} · {ams.olt.nome}
						{:else}
							{ams.olt.nome}
						{/if}
					</h1>
					{@render origem('A', 'list_onus')}
					<span class="meta">cadastro do AMS (tipo ont) · não fala com o NE</span>
				</header>

				<div class="linha">
					{#if daOlt && onus.lendo && !lista}
						<span class="meta">lendo as ONUs de {ams.olt.nome} no AMS… (~2 s, até ~1,4 MB)</span>
					{:else if daOlt && onus.erro && !lista}
						<p class="falha" role="alert">
							{onus.erro}
							<button onclick={() => carregarOnus()}>tentar de novo</button>
						</p>
					{:else if lista}
						<span class="meta">
							{lista.onts.length} ONU(s) no inventário do AMS{lista.lt_pelo_slot
								? ' · LT calculada do slot (slotNr − 2)'
								: ''}
						</span>
						<button
							class="link"
							disabled={onus.lendo}
							title="Uma consulta ao inventário do AMS (~2 s, até ~1,4 MB). Não fala com o NE."
							onclick={() => carregarOnus()}
						>
							{onus.lendo ? 'recarregando…' : 'recarregar'}
						</button>
					{/if}
				</div>

				{#if lista?.no_teto}
					<p class="parcial" role="alert">
						<b>Lista PARCIAL:</b>
						{lista.onts.length} ONUs carregadas — o AMS pode ter mais. LTs e PONs podem faltar ou
						estar incompletas.
					</p>
				{/if}

				{#if lista && !lista.onts.length}
					<p class="falha">
						o AMS não devolveu ONUs nesta consulta — isso não prova que a OLT não tem.
					</p>
				{:else if lista && ams.pon === null}
					<p class="meta">escolha uma PON na árvore à esquerda para ver a tabela das ONUs.</p>
				{:else if lista && ams.pon === 'sem'}
					{#if linhas.length}
						{@render tabela(linhas)}
					{:else}
						<p class="meta">nenhuma ONU sem LT/PON nesta OLT.</p>
					{/if}
				{:else if lista && ams.pon && !ponAberta}
					<p class="falha">a PON escolhida não está na lista atual — recarregue a OLT.</p>
				{:else if ponAberta?.estado === 'sem_onu'}
					<p class="meta">PON sem ONU no inventário do AMS (tipo ont).</p>
				{:else if ponAberta?.estado === 'nao_carregada'}
					<p class="falha">
						PON não carregada: a lista não permite dizer se há ONU nela. Para uma ONU específica, use
						a busca por serial.
					</p>
				{:else if ponAberta}
					{@render tabela(linhas)}
				{/if}
			</div>

			{#if ontDaArvore}{@render painelDetalhe()}{/if}
		{/if}

		<div class="bloco consulta">
			<strong
				>buscar ONT {criterio === 'serial' && !ams.olt
					? 'em todo o servidor'
					: ams.olt
						? `em ${ams.olt.nome}`
						: ''}</strong
			>
			<form class="linha" onsubmit={(e) => (e.preventDefault(), procurar())}>
				<select bind:value={criterio} aria-label="critério da busca no AMS">
					<option value="serial">Serial</option>
					<option value="alias">Alias/descrição</option>
				</select>
				<input
					bind:value={termo}
					disabled={!ams.sel || (criterio === 'alias' && !ams.olt)}
					class="mono"
					aria-label="valor da busca no AMS"
					autocomplete="off"
					placeholder={criterio === 'alias' && !ams.olt
						? 'alias exige escolher a OLT'
						: criterio === 'serial'
							? 'ex.: ALCL e 8 hexadecimais (todo o servidor)'
							: 'trecho do alias (mín. 3)'}
				/>
				<button
					type="submit"
					disabled={!ams.sel || (criterio === 'alias' && !ams.olt) || !termo.trim() || buscando}
				>
					{buscando ? 'buscando…' : 'buscar'}
				</button>
			</form>

			{#if erroBusca}<p class="falha" role="alert">{erroBusca}</p>{/if}
			{#if busca}
				<p class="meta">
					origem {busca.origem} · {busca.olt ?? 'todo o servidor'} · {busca.criterio} “{busca.valor}” ·
					{busca.itens.length} resultado(s){busca.no_teto ? ' (no teto: pode haver mais)' : ''}
				</p>
				{#if busca.itens.length}
					<table>
						<thead>
							<tr>
								{#if !busca.olt}<th>OLT</th>{/if}
								<th>caminho</th><th>serial</th><th>alias</th>
							</tr>
						</thead>
						<tbody>
							{#each busca.itens as o, i (i)}
								<tr class:sel={ont === o} onclick={() => abrirOnt(o)}>
									<!-- o clique (ou Enter) no botão sobe para a linha: uma consulta só -->
									{#if !busca.olt}
										<td>{ondeEsta(o)}</td>
									{/if}
									<td>
										<button class="link">{o.caminho ?? o.nome_amigavel ?? 'sem caminho'}</button>
									</td>
									<td class="mono">{o.serial ?? '—'}</td>
									<td>{o.alias1 ?? o.alias2 ?? '—'}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				{/if}
			{/if}

			{#if ont && !ontDaArvore}{@render painelDetalhe()}{/if}
		</div>
	</section>
{/if}

<style>
	.ams header {
		display: flex;
		align-items: baseline;
		gap: 12px;
		margin-bottom: 10px;
	}
	.pon-cab {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: 10px;
		margin-bottom: 6px;
	}
	h1 {
		font-size: 15px;
		font-weight: 600;
		margin: 0;
	}
	.bloco {
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		padding: 8px 10px;
		margin-bottom: 10px;
	}
	.fonte {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.confirmacao {
		flex-basis: 100%;
		border-top: 1px solid var(--cor-borda);
		padding-top: 6px;
	}
	.confirmacao p {
		margin: 0 0 6px;
	}
	button.perigo {
		color: #b91c1c;
		border-color: #b91c1c;
	}
	input,
	select,
	button {
		font: inherit;
		color: var(--cor-texto);
	}
	input,
	select {
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		padding: 0.3rem;
	}
	button {
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		cursor: pointer;
	}
	button:disabled {
		cursor: default;
		color: var(--cor-texto-suave);
	}
	button.link {
		border: 0;
		background: transparent;
		color: var(--cor-acento);
		padding: 2px 0;
		text-align: left;
	}
	button.item {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		align-items: baseline;
		border: 0;
		background: transparent;
		text-align: left;
		padding: 4px 6px;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		max-height: 60vh;
		overflow: auto;
	}
	ul button.item {
		width: 100%;
		justify-content: space-between;
	}
	tr.sel {
		background: var(--cor-fundo);
		outline: 1px solid var(--cor-acento);
	}
	.linha {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin-top: 6px;
	}
	.linha input {
		flex: 1;
		min-width: 0;
	}
	table {
		width: 100%;
		border-collapse: collapse;
	}
	th,
	td {
		text-align: left;
		padding: 4px 8px;
		height: var(--altura-linha);
		border-bottom: 1px solid var(--cor-borda);
	}
	th {
		font-weight: 500;
		font-size: 11px;
		text-transform: uppercase;
		color: var(--cor-texto-suave);
	}
	tbody tr {
		cursor: pointer;
	}
	.parcial {
		border: 1px solid #b45309;
		color: #b45309;
		padding: 6px 8px;
		margin: 6px 0;
	}
	.tabela-pon {
		max-height: 55vh;
		overflow: auto;
		margin-top: 4px;
	}
	.moid {
		overflow-wrap: anywhere;
		user-select: text;
	}
	.detalhe-ont {
		border-top: 1px solid var(--cor-borda);
		margin-top: 10px;
		padding-top: 8px;
		user-select: text;
	}
	.ficha {
		margin-top: 8px;
	}
	.familia {
		font-size: 11px;
		text-transform: uppercase;
		color: var(--cor-texto-suave);
	}
	dl {
		display: grid;
		grid-template-columns: max-content 1fr;
		gap: 2px 12px;
		margin: 8px 0;
	}
	dt {
		color: var(--cor-texto-suave);
	}
	dd {
		margin: 0;
		overflow-wrap: anywhere;
	}
	.meta {
		color: var(--cor-texto-suave);
		font-size: 11px;
	}
	.mono {
		font-family: ui-monospace, 'SF Mono', Menlo, Consolas, monospace;
		font-size: 12px;
	}
	.falha {
		color: #b45309;
		margin: 4px 0;
		flex-basis: 100%;
	}
</style>
