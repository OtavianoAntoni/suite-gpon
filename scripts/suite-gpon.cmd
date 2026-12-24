@echo off
chcp 65001 >nul
rem ---------------------------------------------------------------------------
rem  suite-gpon.cmd - duplo-clique: compila se preciso e abre o app desktop.
rem
rem  Receita de build sem MSVC (toolchain GNU), medida nesta estacao:
rem    1. PATH com o shim de `gcc -E` (windres do icone) e o `dlltool` do mingw;
rem    2. UI: npm --prefix ui run build;
rem    3. cargo com a feature tauri/custom-protocol (sem ela o exe procura o
rem       servidor de desenvolvimento em 127.0.0.1:1420) e com -j 1 (com -j 4 o
rem       rustc morre com STATUS_STACK_BUFFER_OVERRUN numa maquina de 8 GB).
rem  Build "debug" nao serve: o Tauri carrega a devUrl.
rem
rem  SUITE_GPON_SO_COMPILAR=1 compila e nao abre o app.
rem ---------------------------------------------------------------------------
setlocal
cd /d "%~dp0.." || (echo [erro] nao encontrei a pasta do projeto. & pause & exit /b 1)

set "PATH=%USERPROFILE%\tools\rc-preproc;%USERPROFILE%\tools\mingw-binutils\mingw64\bin;%PATH%"
set "EXE=target\release\suite-gpon.exe"
set "MARCA=target\release\suite-gpon.marca"

rem Recompila se faltar o exe/marca ou se algum fonte for mais novo que o ultimo build.
powershell -NoProfile -Command "if (-not (Test-Path '%EXE%') -or -not (Test-Path '%MARCA%')) { exit 1 }; $t = (Get-Item '%MARCA%').LastWriteTimeUtc; $pastas = 'ui\src','ui\static','ui\scripts','crates','src-tauri\src','src-tauri\capabilities','src-tauri\icons','fixtures' | Where-Object { Test-Path $_ -PathType Container }; $soltos = 'ui\package.json','ui\vite.config.ts','ui\svelte.config.js','src-tauri\build.rs','src-tauri\Cargo.toml','src-tauri\tauri.conf.json','Cargo.toml','Cargo.lock' | Where-Object { Test-Path $_ -PathType Leaf }; $n = @(Get-ChildItem -Path $pastas -Recurse -File; Get-Item -Path $soltos) | Where-Object { $_.LastWriteTimeUtc -gt $t } | Select-Object -First 1; if ($n) { exit 1 }; exit 0"
if not errorlevel 1 goto abrir

where cargo >nul 2>&1 || (echo [erro] cargo nao esta no PATH. Instale o Rust e rode de novo. & goto falhou)
where npm >nul 2>&1 || (echo [erro] npm nao esta no PATH. Instale o Node 20+ e rode de novo. & goto falhou)

if not exist ui\node_modules (
  echo Instalando as dependencias da interface ^(uma vez so^)...
  call npm --prefix ui ci --no-audit --no-fund || (echo [erro] npm ci falhou. Veja a mensagem acima. & goto falhou)
)

rem A marca leva a hora do INICIO do build: o que for editado durante ele recompila depois.
if not exist target\release mkdir target\release
type nul > "%MARCA%.nova"

echo Compilando a interface...
call npm --prefix ui run build || (echo [erro] o build da interface falhou. Veja a mensagem acima. & goto falhou)

echo Compilando o app ^(a primeira vez demora bastante^)...
cargo build --release -p suite-gpon --features tauri/custom-protocol -j 1
if errorlevel 1 (
  echo [erro] o build do app falhou. Veja a mensagem acima.
  echo        Se for "acesso negado" no suite-gpon.exe, feche o app aberto e rode de novo.
  goto falhou
)
move /y "%MARCA%.nova" "%MARCA%" >nul

:abrir
if "%SUITE_GPON_SO_COMPILAR%"=="1" (
  echo Pronto: %EXE%
  exit /b 0
)
start "" "%EXE%" || (echo [erro] nao consegui abrir %EXE%. & goto falhou)
exit /b 0

:falhou
pause
exit /b 1
