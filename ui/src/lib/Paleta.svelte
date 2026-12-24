<script lang="ts">
	/**
	 * Paleta de comandos (Ctrl+K). `<dialog>` modal: o foco fica preso nela e o Esc fecha.
	 * Escolher uma operação só **navega** — nenhum comando é disparado daqui.
	 */
	import { tick } from 'svelte';
	import {
		destinoDe,
		filtrarItens,
		itensDaPaleta,
		moverSelecao,
		type Contexto,
		type Destino,
		type ItemPaleta
	} from '#lib/paleta';
	import type { Operacao } from '#lib/ipc';

	let {
		operacoes,
		manifesto,
		conectados,
		contexto,
		aoIr
	}: {
		operacoes: Operacao[];
		manifesto: Record<string, { nivel: string }>;
		conectados: string[];
		contexto: (id: string) => Contexto;
		aoIr: (id: string, destino: Extract<Destino, { ok: true }>) => void;
	} = $props();

	let dialogo = $state<HTMLDialogElement>();
	let campo = $state<HTMLInputElement>();
	let lista = $state<HTMLUListElement>();
	let termo = $state('');
	let indice = $state(0);
	let recusa = $state<string | null>(null);

	let itens = $derived(filtrarItens(itensDaPaleta(operacoes, manifesto), termo));
	let atual = $derived(itens[indice]);

	export function fechar() {
		dialogo?.close();
	}

	export function alternar() {
		if (!dialogo) return;
		if (dialogo.open) {
			dialogo.close();
			return;
		}
		termo = '';
		indice = 0;
		recusa = null;
		dialogo.showModal();
		campo?.focus();
	}

	function escolher(item: ItemPaleta | undefined) {
		if (!item) return;
		const destino = destinoDe(item.id, contexto(item.id));
		if (!destino.ok) {
			recusa = `${item.id}: ${destino.motivo}`;
			return;
		}
		dialogo?.close();
		aoIr(item.id, destino);
	}

	async function teclas(e: KeyboardEvent) {
		if (e.key === 'Enter') {
			e.preventDefault();
			if (!e.repeat) escolher(atual);
		} else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) {
			e.preventDefault();
			indice = moverSelecao(indice, e.key, itens.length);
			recusa = null;
			await tick();
			lista?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
		}
	}

	function situacao(item: ItemPaleta): string {
		const d = destinoDe(item.id, contexto(item.id));
		return d.ok ? 'ir para a tela' : d.motivo;
	}
</script>

<dialog class="paleta" bind:this={dialogo} aria-label="Paleta de comandos">
	<input
		bind:this={campo}
		bind:value={termo}
		oninput={() => {
			indice = 0;
			recusa = null;
		}}
		onkeydown={teclas}
		role="combobox"
		aria-expanded="true"
		aria-controls="paleta-lista"
		aria-activedescendant={atual ? `paleta-op-${atual.n}` : undefined}
		aria-label="buscar operação"
		placeholder="buscar operação… (↑ ↓ Enter · Esc fecha)"
		autocomplete="off"
	/>
	{#if recusa}
		<p class="recusa" role="alert">{recusa}</p>
	{/if}
	{#if !operacoes.length}
		<!-- mesma regra da matriz: a lista não é copiada em TypeScript -->
		<p class="nota">a lista de operações vem do núcleo — só está disponível dentro do app.</p>
	{:else if !itens.length}
		<p class="nota">nenhuma operação com “{termo}”.</p>
	{/if}
	<ul id="paleta-lista" role="listbox" aria-label="operações" bind:this={lista} data-sem-modulo="catálogo do manifesto, não é dado lido de módulo">
		{#each itens as item, i (item.id)}
			<!-- o teclado é tratado no campo (aria-activedescendant); o clique é o atalho do mouse -->
			<!-- svelte-ignore a11y_click_events_have_key_events -->
			<li
				id="paleta-op-{item.n}"
				role="option"
				aria-selected={i === indice}
				onclick={() => {
					indice = i;
					escolher(item);
				}}
			>
				<div class="linha">
					<strong>{item.nome}</strong>
					<code>{item.id}</code>
					{#if item.destrutiva}<span class="marca" title="destrutiva">⚠</span>{/if}
					<span class="nivel" class:experimental={item.nivel === 'experimental'}>
						{item.nivel ?? 'fora do manifesto A'}
					</span>
				</div>
				<div class="linha meta">
					<span>
						módulo:
						{#each item.modulos as m (m.tag)}
							<span class="modulo" class:conectado={conectados.includes(m.tag)}>{m.tag} {m.glifo}</span>
						{:else}
							nenhum com evidência
						{/each}
					</span>
					<span>{situacao(item)}</span>
				</div>
			</li>
		{/each}
	</ul>
</dialog>

<style>
	.paleta {
		width: min(90vw, 720px);
		max-height: 80vh;
		margin-top: 10vh;
		padding: 0;
		border: 1px solid var(--cor-borda);
		background: var(--cor-fundo);
		color: var(--cor-texto);
		font-size: var(--fonte-tamanho);
	}
	.paleta[open] {
		display: flex;
		flex-direction: column;
	}
	input {
		font: inherit;
		color: var(--cor-texto);
		background: var(--cor-superficie);
		border: 0;
		border-bottom: 1px solid var(--cor-borda);
		padding: 8px 10px;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		overflow: auto;
		min-height: 0;
	}
	li {
		padding: 4px 10px;
		border-bottom: 1px solid var(--cor-borda);
		cursor: pointer;
	}
	li[aria-selected='true'] {
		background: var(--cor-superficie);
		box-shadow: inset 2px 0 0 var(--cor-acento);
	}
	.linha {
		display: flex;
		gap: 8px;
		align-items: baseline;
		justify-content: flex-start;
	}
	.meta {
		justify-content: space-between;
		color: var(--cor-texto-suave);
		font-size: 11px;
	}
	.nivel {
		margin-left: auto;
		border: 1px solid var(--cor-borda);
		padding: 0 4px;
		font-size: 11px;
		color: var(--cor-texto-suave);
	}
	.nivel.experimental,
	.marca {
		color: #b45309;
	}
	.modulo {
		margin-right: 6px;
	}
	.modulo.conectado {
		color: var(--cor-acento);
		font-weight: 600;
	}
	.recusa,
	.nota {
		margin: 0;
		padding: 6px 10px;
		border-bottom: 1px solid var(--cor-borda);
	}
	.recusa {
		color: #b45309;
	}
	.nota {
		color: var(--cor-texto-suave);
	}
</style>
