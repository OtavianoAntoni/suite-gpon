/**
 * De qual servidor AMS cadastrado fala um aviso do núcleo. O aviso é texto livre: só vale
 * correspondência segura (e única) num aviso que cite o AMS. Testado em `scripts/avisos.test.mjs`.
 */
type Servidor = { id: string; host: string; conectada: boolean };

export function servidorDoAviso<S extends Servidor>(
	aviso: string,
	servidores: readonly S[]
): S | null {
	if (!/\bAMS\b/.test(aviso)) return null;
	// O núcleo cita o id entre aspas; solto, `ams-1` também casaria com `ams-10`.
	const porId = servidores.filter((s) => aviso.includes(`'${s.id}'`));
	if (porId.length) return porId.length === 1 ? porId[0] : null;
	const porHost = servidores.filter((s) => citaHost(aviso, s.host));
	return porHost.length === 1 ? porHost[0] : null;
}

/** O host inteiro, nunca um pedaço de outro (`ams.lab` não é `ams.lab2` nem `x.ams.lab`). */
function citaHost(aviso: string, host: string): boolean {
	const literal = host.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
	return new RegExp(`(^|[^\\w.-])${literal}(?![\\w-]|\\.\\w)`, 'i').test(aviso);
}

/** Aviso de "sem sessão" do start cujo servidor já conectou. */
export function avisoResolvido(aviso: string, servidores: readonly Servidor[]): boolean {
	return servidores.some(
		(s) => s.conectada && aviso.startsWith(`fonte AMS '${s.id}' sem sessão`)
	);
}
