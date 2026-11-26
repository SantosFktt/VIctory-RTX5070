# Diário de trabalho / passagem de bastão (VIctory na RTX 5070)

> **Para a próxima IA:** este arquivo é atualizado a cada passo. Leia tudo antes de
> mexer. Responda ao usuário em português, curto. Ele quer ciclos autônomos:
> medir → mudar → compilar → testar no jogo → comparar. Pare para perguntar só antes
> de algo arriscado (mexer no sistema, publicar no GitHub, rodar código de terceiros
> ainda não revisado). Toda mudança de comportamento fica atrás de uma chave
> `VICTORY_*` (ou de um perfil de build) para dar para comparar ligado × desligado.

Última atualização: 2026-11-26 10:50.

## Agora (o que está em andamento)

- O `main` local = `nvidia-merge` (o fork VIctory-NVIDIA juntado; é o novo padrão).
  O usuário aprovou o push para `origin/main`, mas o GitHub recusou (403): a única
  conta logada neste PC (`gh auth status`, credential manager) é **SantosFktt**, sem
  permissão em SantosFktt/VIctory-RTX5070. Não mexa em credenciais: o usuário
  precisa dar acesso (colaborador) ou logar a outra conta (`gh auth login`). Depois:
  `git push origin main` (é fast-forward a partir de 0a43566).
- README com o hardware real e as medições: feito (commit 75592a6).
- Rodadas longas J/K/L: feitas (tabela abaixo).
- Rodadas M/N (`VICTORY_PLACED_ORDER`): feitas, sem ganho (ver "Gargalo atual").
- Nada rodando. Parado para o usuário decidir: acesso ao GitHub, padrão 540p × 720p,
  e se ataco a espera CPU↔GPU (mudança funda, abaixo).
- Na rodada M a janela do jogo foi fechada às 10:24:53 ("window closed" no log, sem crash):
  provavelmente pelo usuário. Se fechar no meio, a rodada perde os dados.

## O PC

Ryzen 7 9800X3D (Zen 5, 8 núcleos / 16 threads, um CCD), RTX 5070 12 GB (driver 621.40,
waves de 32), 32 GB DDR5-6000, Windows 11 Pro 25H2 (26200). O único monitor ativo é um
**display virtual** 1920x1080 a 125 % (a janela do jogo fica em 1450x816). Arquivo de
paginação: automático, 2 GB (pouco: ver abaixo).

## Onde está tudo

- Repositório: `C:\gta6\VIctory-RTX5070` (Rust, D3D12). `origin` =
  github.com/SantosFktt/VIctory-RTX5070 (o nome diz 5090, a placa é 5070).
  `upstream` = avatarmanz/VIctory-7900XTX. `nvidia` = trustno1-coder/VIctory-NVIDIA.
- Jogo: pasta em `victory.toml` (`game_dir`, git-ignorado). Cache/dados em
  `C:\gta6\victory-cache` e `C:\gta6\victory-data`.
- Commits: use `git -c user.name=local -c user.email=local@local commit ...` (não há
  identidade configurada; não ponha o e-mail do usuário). Antes, rode
  `cargo xtask policy --staged` (política: nada do jogo no repositório).

## Como compilar e medir

- `cargo` não está no PATH: `& "$env:USERPROFILE\.cargo\bin\cargo.exe" build --locked --profile diag -p victory --features diagnostics`.
- Build para este processador: `scripts\build-5070.ps1` → `target\diag-zen5\victory.exe`
  (perfil `diag-zen5` no Cargo.toml: fat LTO, 1 codegen unit, `-C target-cpu=znver5`; ~4 min).
- Feche o jogo antes de compilar (`Stop-Process -Name victory,victory_sm -Force`).
- Jogar: `scripts\play-5070.ps1` (preset NVIDIA: Series S, mundo em 540p). Chaves:
  `-Resolution 720|540|480`, `-SeriesX`, `-Mine`, `-Old` (Series X em 4K, o jeito antigo),
  `-Build diag-zen5`, `-SmoothMotion`, `-Env 'VICTORY_X=1;VICTORY_Y=2'`.
- Medir: `scripts\measure.ps1 [-NoBuild] [-Seconds 240] [-Build diag-zen5] [-Play '-Mine'] [-Env '...']`.
  Fecha o jogo, abre, aperta Enter (=A) até >1000 draws/frame, espera, imprime fps,
  ms, **GPU** e **preparing** (CPU), draws, descartes, memória. Print em `%TEMP%\victory-shot.png`.
  Log de cada rodada: `logs\run-*.log` (leia com FileStream compartilhado; o arquivo fica travado).
- **Armadilhas:** o `play.ps1` apaga todo `VICTORY_*` herdado (passe por `-Env`).
  O script traz a janela do jogo para a frente e aperta Enter: o usuário pode fechar
  a janela sem querer (aconteceu numa rodada: "AppHangTransient", log parou no menu).
  **A cena muda entre rodadas** (cutscene da prisão; a 5 fps o tempo do jogo anda
  mais devagar e a cutscene dura bem mais de 80 s): compare com cuidado, olhe também
  draws/frame e o print. Diferenças < ~15 % entre rodadas são ruído.

## Medições (2026-11-26, prólogo na prisão)

| Rodada | Configuração | fps (média) | GPU ms | CPU "preparing" ms | draws/frame |
|---|---|---|---|---|---|
| antes | Series X 4K (`-Old`), diag | ~5 | 140 | 42 | ~4900 |
| B | + `VICTORY_DISPLAY_MODE=1920x1080` | 5,4 | 133 | 43 | 5220 |
| D | Series X 4K, build `diag-zen5` | 5,3 | 133 | 45 | 7230 |
| **G** | **preset NVIDIA (Series S 540p), diag** | **18,1** | **13** | **32** | 4010 |
| H | G + `-Mine` | 15,0 | 25 | 31 | 4907 |
| **I** | **G com build `diag-zen5`** | **17,5** | 25 | **24** | 4404 |
| J | preset NVIDIA, diag, 400 s (janela parada da prisão) | 16,8 | 32,5 | 19,8 | 4521 |
| K | o mesmo com `diag-zen5` (mesma cena) | 17,3 | 29,5 | 20,9 | 4551 |

| L | K em 720p (`-Resolution 720`) | 15,1 | 35,8 | 23,2 | 4509 |

**720p:** −13 % de fps contra 540p, imagem mais nítida (cabelo menos serrilhado).

**Conclusão Zen 5:** na mesma cena (J × K) o build `diag-zen5` dá +3 %, dentro do ruído.
O "32 → 24 ms" de G × I era a cena diferente. Fica disponível, mas não é o caminho.

Leituras:
- `VICTORY_DISPLAY_MODE` não muda nada: o jogo continua desenhando em 3840x2160.
- **Por que o jogo fica em 4K:** a resolução dinâmica dele vai de 2/3 a 1 da saída
  conforme o tempo de GPU lido de 4 timestamps por frame (`crates/victory-gpu/src/queue.rs`,
  `Written::GpuTimestamp`). O VIctory escreve os 4 juntos quando o frame pousa → o jogo
  lê ~0 ms → fica em 1.0. `VICTORY_GPU_LOAD_MS=N` finge N ms (não testado; no máximo
  baixaria para 2/3). O patch `VICTORY_RENDER_SCALE` (do VIctory-NVIDIA,
  `crates/victory-loader/src/hooks.rs`, só na build 1.0.2.1, conferindo hash e bytes)
  fixa a escala: é o que funciona.
- Com Series S 540p a GPU sobra (13-25 ms); **o gargalo agora é a CPU** (preparing 24-32 ms
  + copiar de volta).
- O build Zen 5 baixou o preparing de ~32 para ~24 ms (cenas não idênticas; confirmar).
- `-Mine` (threads para 16, INDIRECT_WIDE=2, SLOTS_AT_LANDING=1) não mostrou ganho.
- ~590 "indirect-dropped" por frame no preset NVIDIA: muito provavelmente os ~1.034
  shaders de ray tracing que o preset pula de propósito (`scripts\rt_off_hashes.txt`);
  no Series X sem a lista eram 0. Não confirmado.
- Memória: no Series X o processo chegou a 28 GB privados com 1,3 GB para commit
  (paginação 2 GB). No Series S 540p: ~23-24 GB.

## Imagem

- Series S 540p: cena correta, mais suave que 4K, barras pretas da cutscene normais.
  Defeito visto: rosto de uma personagem esbranquiçado (escritório da prisão).

## Decisões já tomadas

- `VICTORY_SLOTS_AT_LANDING` (sessão anterior): no Series X 4K zerou tabelas recusadas e
  draws indiretos perdidos. Agora só com `-Mine`.
- No merge, o conflito em `VICTORY_DYNAMIC_SLOTS` (`descriptor/host.rs`) ficou com a
  versão do VIctory-NVIDIA (até metade do heap). `VICTORY_ADAPTER` existe dos dois
  lados: o do NVIDIA (`host.rs`, parte do nome ou `#índice`) é consultado primeiro.
- Testado e descartado antes (sessão anterior): tabelas esparsas (cena branca),
  compartilhar tabelas entre listas (perde o device).

## Gargalo atual (Series S 540p, build Zen 5) e a ideia em teste

Do log da rodada I (`logs\run-20261126-094117.log`): a thread que envia (ASYNC_SUBMIT)
trabalha ~52 ms por frame, e **~22 ms disso esperando a GPU** ("settles" por "title
memory read": "a fill of upload memory +0x1e0/+0x180" dentro de 0x8870000+0xae00000,
uma faixa de 174 MB que 11 dispatches por frame (skinning) "declaram" escrever por uma
view de tabela). O `VICTORY_CARD_STEPS=2` faria esse fill na placa, mas recusa com
"a copy at its place in a list writes what it reads...". CPU e GPU ficam em série.

**Testado (rodadas M e N, 10:16-10:34): `VICTORY_PLACED_ORDER=1` não ajuda.** A/B na mesma
partida: 58,0 ms com × 58,3 sem. Com ela fixa (N, 17,0 fps) a recusa e a espera
continuam (17,9 ms/frame). Motivo (lendo `plan` e `cut_for` em `card_steps.rs`): com
`by_order` a recusa vem quando um passo *depois* da cópia "no lugar" mexe nos bytes
dela; `cut_for` só resolve cortando a submissão entre listas, e só se esse passo
estiver numa lista posterior. **Hipótese:** a cópia (na fila de constantes do jogo) e o
fill que lê o que ela escreveu estão na *mesma* lista → nada a cortar.
Próximo passo para isso: (a) diagnóstico em `plan`/`cut_for` contando "mesma lista ×
lista posterior" para confirmar; (b) se confirmar, ou cortar a lista no meio, ou
"encaminhar" a cópia: o fill que lê só bytes que a cópia escreveu lê da origem da
cópia (src + deslocamento), que pode ir para a placa. Arriscado: conferir imagem.
Ganho possível: os ~18-20 ms/frame de espera → ~38-40 ms/frame (25+ fps).

Ideia original (para referência): `VICTORY_PLACED_ORDER=1` (`crates/victory-gpu/src/host/card_steps.rs`
`placed_order`): só recusa se a cópia "no lugar" estiver *antes* na lista, e corta a
submissão atrás dela. Desligada por padrão porque o autor nunca viu o caso; aqui ele
aparece a cada frame. Aceita `VICTORY_AB`. Esperado: frame de ~57 → ~35 ms.
Risco: só tem testes unitários; conferir imagem (corpos esticados, texturas) e device.

## Ideias / próximos passos (em ordem)

1. ~~Build Zen 5~~ (feito: +3 %, ruído). ~~720p~~ (feito: −13 % fps, bem mais nítido).
2. **A espera CPU↔GPU de ~18-20 ms/frame** (ver "Gargalo atual"): diagnóstico
   mesma-lista × lista-posterior, depois cortar a lista ou encaminhar a cópia.
3. Outras partes do frame (log, linhas "preparing per frame", "landing per frame",
   "list calls translated"): a thread de envio trabalha ~30 ms/frame fora da espera.
4. Rosto esbranquiçado: comparar com `-Quality` e com `VICTORY_NAN_SCRUB=0`.
5. Pedir ao usuário: paginação fixa 32-48 GB (precisa de admin + reiniciar) e cache de
   shader da NVIDIA ≥ 10 GB.
6. Push do branch para o GitHub do usuário: só com aprovação.
