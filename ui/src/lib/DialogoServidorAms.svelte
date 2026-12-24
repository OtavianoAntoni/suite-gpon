<script lang="ts">
	/**
	 * "+ Servidor": cadastro do servidor NM (AMS / Nokia 5520). Validação e cofre são do núcleo.
	 */
	import { atualizarServidores } from '#lib/ams.svelte';
	import { dentroDoTauri, ponteAms } from '#lib/ipc';

	let { aoCadastrar }: { aoCadastrar: (id: string) => void } = $props();

	const vazio = () => ({ id: '', rotulo: '', host: '', porta: 9999, usuario: '', senha: '' });

	let dialogo = $state<HTMLDialogElement>();
	let form = $state(vazio());
	let salvando = $state(false);
	let erro = $state<string | null>(null);

	export function abrir() {
		if (!dialogo || dialogo.open) return;
		dialogo.showModal();
	}

	/** A senha não fica no campo depois de fechar. */
	function aoFechar() {
		form.senha = '';
		if (!salvando) erro = null;
	}

	async function cadastrar() {
		erro = null;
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
			await atualizarServidores();
			dialogo?.close();
			aoCadastrar(f.id);
		} catch (e) {
			erro = String(e).replace(/^Error:\s*/, '');
			// Sem a senha no campo, um segundo clique não repete a tentativa (bloqueio de conta).
			form.senha = '';
		} finally {
			salvando = false;
		}
	}
</script>

<dialog bind:this={dialogo} aria-labelledby="servidor-titulo" onclose={aoFechar}>
	<header>
		<h1 id="servidor-titulo">Servidor AMS (Nokia 5520)</h1>
		<button class="link" onclick={() => dialogo?.close()}>fechar (Esc)</button>
	</header>

	{#if !dentroDoTauri}
		<p class="meta">no navegador não há conexão com o AMS: abra o app (scripts/suite-gpon.cmd).</p>
	{:else}
		<form onsubmit={(e) => (e.preventDefault(), cadastrar())}>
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
			{#if erro}<p class="falha" role="alert">{erro}</p>{/if}
			<p class="meta">
				uma tentativa de login por clique. A senha vai para o cofre do Windows, nunca para arquivo,
				e só é gravada se o AMS aceitar.
			</p>
		</form>
	{/if}
</dialog>

<style>
	dialog {
		width: 340px;
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		color: var(--cor-texto);
		padding: 12px 14px;
	}
	header {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 12px;
		margin-bottom: 8px;
	}
	h1 {
		font-size: 15px;
		font-weight: 600;
		margin: 0;
	}
	form {
		display: flex;
		flex-direction: column;
		gap: 0.35rem;
	}
	input,
	button {
		font: inherit;
		color: var(--cor-texto);
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
	}
	input {
		padding: 0.3rem;
	}
	button {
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
	}
</style>
