<script lang="ts">
	/**
	 * Servidor AMS (Nokia 5520): cadastro, lista de OLTs e busca de ONT **dentro da OLT escolhida**.
	 * Nenhuma regra mora aqui: validação, cofre e limites são do núcleo (`gpon-app::ams`).
	 */
	import { onMount } from 'svelte';
	import {
		dentroDoTauri,
		ponteAms,
		type BuscaAms,
		type CriterioAms,
		type FonteAms,
		type OltAms,
		type OntAms
	} from '#lib/ipc';

	const vazio = () => ({ id: '', rotulo: '', host: '', porta: 9999, usuario: '', senha: '' });

	let fontes = $state<FonteAms[]>([]);
	let form = $state(vazio());
	let cadastrando = $state(false);
	let salvando = $state(false);
	let erroCadastro = $state<string | null>(null);

	let fonte = $state<string | null>(null);
	let olts = $state<OltAms[]>([]);
	let lendoOlts = $state(false);
	let erroOlts = $state<string | null>(null);
	let filtro = $state('');
	let olt = $state<OltAms | null>(null);

	let criterio = $state<CriterioAms>('serial');
	let termo = $state('');
	let buscando = $state(false);
	let busca = $state<BuscaAms | null>(null);
	let erroBusca = $state<string | null>(null);

	let ont = $state<OntAms | null>(null);
	let detalhe = $state<OntAms | null>(null);
	let lendoDetalhe = $state(false);
	let erroDetalhe = $state<string | null>(null);

	// Resposta que chega depois de o operador trocar de fonte/OLT é descartada.
	let pedido = 0;

	const oltsFiltradas = $derived(
		filtro.trim()
			? olts.filter(
					(o) =>
						o.nome.toLowerCase().includes(filtro.trim().toLowerCase()) ||
						String(o.ne_id) === filtro.trim()
				)
			: olts
	);

	const texto = (e: unknown) => String(e).replace(/^Error:\s*/, '');

	async function atualizarFontes() {
		fontes = await ponteAms.fontes();
	}

	onMount(async () => {
		if (!dentroDoTauri) return;
		try {
			await atualizarFontes();
		} catch (e) {
			erroOlts = texto(e);
		}
	});

	function limparBusca() {
		pedido++;
		busca = null;
		erroBusca = null;
		buscando = false;
		ont = null;
		detalhe = null;
		erroDetalhe = null;
		lendoDetalhe = false;
	}

	function limparOlts() {
		limparBusca();
		olts = [];
		olt = null;
		filtro = '';
		erroOlts = null;
	}

	async function cadastrar() {
		erroCadastro = null;
		salvando = true;
		try {
			const f = await ponteAms.adicionar({
				id: form.id.trim(),
				rotulo: form.rotulo.trim(),
				host: form.host.trim(),
				porta: Number(form.porta) || 9999,
				usuario: form.usuario.trim(),
				senha: form.senha
			});
			form = vazio();
			cadastrando = false;
			await atualizarFontes();
			await abrirFonte(f.id);
		} catch (e) {
			erroCadastro = texto(e);
			// Sem a senha no campo, um segundo clique não repete a tentativa (bloqueio de conta).
			form.senha = '';
		} finally {
			salvando = false;
		}
	}

	async function abrirFonte(id: string) {
		limparOlts();
		fonte = id;
		lendoOlts = true;
		const meu = pedido;
		try {
			const lista = await ponteAms.olts(id);
			if (meu === pedido) olts = lista;
		} catch (e) {
			if (meu === pedido) erroOlts = texto(e);
		} finally {
			lendoOlts = false;
			await atualizarFontes();
		}
	}

	async function reconectar(id: string) {
		limparOlts();
		fonte = id;
		lendoOlts = true;
		try {
			await ponteAms.reconectar(id);
		} catch (e) {
			erroOlts = texto(e);
			lendoOlts = false;
			await atualizarFontes();
			return;
		}
		await atualizarFontes();
		await abrirFonte(id);
	}

	function escolherOlt(o: OltAms) {
		limparBusca();
		olt = o;
	}

	async function procurar() {
		if (!fonte || !olt) {
			erroBusca = 'escolha uma OLT antes de buscar';
			return;
		}
		limparBusca();
		buscando = true;
		const meu = pedido;
		try {
			const r = await ponteAms.buscarOnt(fonte, olt.ne_id, criterio, termo);
			if (meu === pedido) busca = r;
		} catch (e) {
			if (meu === pedido) erroBusca = texto(e);
		} finally {
			if (meu === pedido) buscando = false;
			await atualizarFontes();
		}
	}

	async function abrirOnt(o: OntAms) {
		ont = o;
		detalhe = null;
		erroDetalhe = null;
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
			await atualizarFontes();
		}
	}

	function atributos(o: OntAms): [string, string][] {
		const fixos: [string, string | null][] = [
			['serial', o.serial],
			['alias 1 (desc1)', o.alias1],
			['alias 2 (desc2)', o.alias2],
			['subscriber loc id', o.loc_id]
		];
		return [...fixos.map(([n, v]): [string, string] => [n, v ?? 'não informado']), ...o.outros];
	}
</script>

<section class="ams">
	<header>
		<h1>Servidor AMS (Nokia 5520)</h1>
		<span class="meta">os dados vêm do inventário do AMS, não do NE</span>
	</header>

	{#if !dentroDoTauri}
		<p class="meta">no navegador não há conexão com o AMS: abra o app (scripts/suite-gpon.cmd).</p>
	{:else}
		<div class="bloco">
			{#each fontes as f (f.id)}
				<div class="fonte">
					<button class="item" class:sel={fonte === f.id} onclick={() => abrirFonte(f.id)}>
						<strong>{f.rotulo}</strong>
						<span class="meta mono">{f.usuario}@{f.host}:{f.porta}</span>
						<span class="meta">{f.conectada ? 'conectada' : 'sem sessão'}</span>
					</button>
					<button class="link" onclick={() => reconectar(f.id)} disabled={lendoOlts}
						>reconectar</button
					>
					{#if f.motivo}<p class="falha">{f.motivo}</p>{/if}
				</div>
			{:else}
				<p class="meta">nenhum AMS cadastrado.</p>
			{/each}

			<button class="link" onclick={() => (cadastrando = !cadastrando)}>
				{cadastrando ? 'cancelar' : '＋ cadastrar AMS'}
			</button>
			{#if cadastrando}
				<form class="cadastro" onsubmit={(e) => (e.preventDefault(), cadastrar())}>
					<input bind:value={form.id} placeholder="id (ex.: ams-1)" class="mono" />
					<input bind:value={form.rotulo} placeholder="rótulo" />
					<input bind:value={form.host} placeholder="host / IP" class="mono" />
					<input bind:value={form.porta} type="number" min="1" max="65535" placeholder="porta" />
					<input bind:value={form.usuario} placeholder="usuário AMS" autocomplete="off" />
					<input bind:value={form.senha} type="password" placeholder="senha" autocomplete="off" />
					<button
						type="submit"
						disabled={salvando ||
							!form.id.trim() ||
							!form.rotulo.trim() ||
							!form.host.trim() ||
							!form.usuario.trim() ||
							!form.senha}>{salvando ? 'autenticando…' : 'autenticar e gravar'}</button
					>
					{#if erroCadastro}<p class="falha" role="alert">{erroCadastro}</p>{/if}
					<p class="meta">
						uma tentativa de login por clique. A senha vai para o cofre do Windows, nunca para
						arquivo, e só é gravada se o AMS aceitar.
					</p>
				</form>
			{/if}
		</div>

		{#if fonte}
			<div class="colunas">
				<div class="bloco olts">
					<strong>OLTs {olts.length ? `(${olts.length})` : ''}</strong>
					{#if lendoOlts}
						<p class="meta">lendo…</p>
					{:else if erroOlts}
						<p class="falha" role="alert">{erroOlts}</p>
					{:else}
						<input bind:value={filtro} placeholder="filtrar por nome ou neId" />
						<ul>
							{#each oltsFiltradas as o (o.ne_id)}
								<li>
									<button class="item" class:sel={olt?.ne_id === o.ne_id} onclick={() => escolherOlt(o)}>
										<span>{o.nome}</span>
										<span class="meta">neId {o.ne_id} · {o.regiao}</span>
									</button>
								</li>
							{/each}
						</ul>
					{/if}
				</div>

				<div class="bloco consulta">
					<strong>buscar ONT {olt ? `em ${olt.nome}` : ''}</strong>
					<form class="linha" onsubmit={(e) => (e.preventDefault(), procurar())}>
						<select bind:value={criterio} aria-label="critério da busca no AMS">
							<option value="serial">Serial</option>
							<option value="alias">Alias/descrição</option>
						</select>
						<input
							bind:value={termo}
							disabled={!olt}
							class="mono"
							aria-label="valor da busca no AMS"
							autocomplete="off"
							placeholder={!olt
								? 'escolha uma OLT na lista'
								: criterio === 'serial'
									? 'ex.: ALCL e 8 hexadecimais'
									: 'trecho do alias (mín. 3)'}
						/>
						<button type="submit" disabled={!olt || !termo.trim() || buscando}>
							{buscando ? 'buscando…' : 'buscar'}
						</button>
					</form>

					{#if erroBusca}<p class="falha" role="alert">{erroBusca}</p>{/if}
					{#if busca}
						<p class="meta">
							origem {busca.origem} · {busca.olt} · {busca.criterio} “{busca.valor}” ·
							{busca.itens.length} resultado(s){busca.no_teto ? ' (no teto: pode haver mais)' : ''}
						</p>
						{#if busca.itens.length}
							<table>
								<thead>
									<tr><th>caminho</th><th>serial</th><th>alias</th></tr>
								</thead>
								<tbody>
									{#each busca.itens as o, i (i)}
										<tr class:sel={ont === o} onclick={() => abrirOnt(o)}>
											<!-- o clique (ou Enter) no botão sobe para a linha: uma consulta só -->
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

					{#if ont}
						<div class="detalhe-ont">
							<strong>{ont.caminho ?? 'ONT'}</strong>
							<div class="meta mono">{ont.nome_amigavel ?? ''}</div>
							<div class="mono">{ont.moid ?? 'moid não reconhecido'}</div>
							<!-- chave por índice: o AMS pode repetir um nome de atributo -->
							<dl>
								{#each atributos(ont) as [nome, valor], i (i)}
									<dt>{nome}</dt>
									<dd>{valor}</dd>
								{/each}
							</dl>
							{#if lendoDetalhe}
								<p class="meta">consultando o detalhe no AMS…</p>
							{:else if erroDetalhe}
								<p class="falha">detalhe por moid: {erroDetalhe}</p>
							{:else if detalhe}
								<p class="meta">lido pelo moid:</p>
								<dl>
									{#each atributos(detalhe) as [nome, valor], i (i)}
										<dt>{nome}</dt>
										<dd>{valor}</dd>
									{/each}
								</dl>
							{/if}
						</div>
					{/if}
				</div>
			</div>
		{/if}
	{/if}
</section>

<style>
	.ams header {
		display: flex;
		align-items: baseline;
		gap: 12px;
		margin-bottom: 10px;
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
	.colunas {
		display: grid;
		grid-template-columns: minmax(200px, 280px) 1fr;
		gap: 10px;
		align-items: start;
	}
	.fonte {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.cadastro {
		display: flex;
		flex-direction: column;
		gap: 0.35rem;
		max-width: 320px;
		margin-top: 0.4rem;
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
	.olts input {
		width: 100%;
		margin: 6px 0;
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
	button.item.sel,
	tr.sel {
		background: var(--cor-fundo);
		outline: 1px solid var(--cor-acento);
	}
	.linha {
		display: flex;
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
	.detalhe-ont {
		border-top: 1px solid var(--cor-borda);
		margin-top: 10px;
		padding-top: 8px;
		user-select: text;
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
