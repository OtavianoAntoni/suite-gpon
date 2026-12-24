// Teste do vínculo "aviso → servidor AMS": erro aqui põe o botão "Credenciais" no servidor errado.

import assert from 'node:assert/strict';

import { avisoResolvido, servidorDoAviso } from '../src/lib/avisos.ts';

const um = { id: 'ams-1', host: 'ams.lab', conectada: false };
const dez = { id: 'ams-10', host: 'ams.lab2', conectada: true };
const todos = [um, dez];
const de = (aviso, lista = todos) => servidorDoAviso(aviso, lista)?.id ?? null;

// pelo id entre aspas, sem confundir ams-1 com ams-10
assert.equal(de("fonte AMS 'ams-1' sem sessão: credencial ausente no cofre"), 'ams-1');
assert.equal(de("fonte AMS 'ams-10' sem sessão: o AMS já recusou a senha guardada"), 'ams-10');
// pelo host inteiro
assert.equal(de('não conectei no AMS ams.lab:9999: tempo esgotado'), 'ams-1');
assert.equal(de('o certificado do AMS ams.lab2:9999 mudou'), 'ams-10');
assert.equal(de('não conectei no AMS ams.lab.', [um]), 'ams-1');
// sem correspondência segura, sem botão
assert.equal(de('não conectei no AMS x.ams.lab:9999'), null);
assert.equal(de('não conectei no AMS ams.lab.exemplo:9999'), null);
assert.equal(de("fonte 'ams-1' sem sessão em ams.lab"), null);
assert.equal(de('fontes AMS não carregadas: JSON inválido'), null);
assert.equal(de("fonte AMS 'ams-1' sem sessão", []), null);
assert.equal(de('não conectei no AMS ams.lab:9999', [um, { ...um, id: 'ams-2' }]), null);

// o aviso do start some só quando aquele servidor conecta
assert.equal(avisoResolvido("fonte AMS 'ams-10' sem sessão: x", todos), true);
assert.equal(avisoResolvido("fonte AMS 'ams-1' sem sessão: x", todos), false);
assert.equal(avisoResolvido('fontes AMS não carregadas: x', todos), false);

console.log('  ok  avisos → servidor AMS');
