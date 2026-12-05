# Diário de trabalho / passagem de bastão (VIctory na RTX 5070)

> **Para a próxima IA:** este arquivo é atualizado a cada passo. Leia tudo antes de
> mexer. Responda ao usuário em português, curto. Ele quer ciclos autônomos:
> medir → mudar → compilar → testar no jogo → comparar. Meta de produto agora: continuar
> até o jogo sustentar 30 quadros e a imagem ficar nítida. Pare para perguntar só antes
> de algo arriscado (mexer no sistema, publicar no GitHub, rodar código de terceiros
> ainda não revisado). Toda mudança de comportamento fica atrás de uma chave
> `VICTORY_*` (ou de um perfil de build) para dar para comparar ligado × desligado.

Última atualização: 2026-12-05 manhã (Claude: travada ao virar a câmera = compilação de passadas de tela novas; o menu F1 saía sem gravar o cache de shaders, corrigido em `keep_pipelines`; `VICTORY_AMBIENT_FOLLOW` testada sem ganho).

## Travada ao virar a câmera + cache de shaders perdido ao sair pelo menu F1 (2026-12-05, correção)
- Queixa do usuário: "quando vou mexendo a câmera as coisas ficam carregando e a iluminação fica ruim".
- Teste: scratchpad `cam-run.ps1` (abre o save, espera o mundo, vira o analógico direito 1,5 s para um lado e
  depois para o outro, tira prints em 0,3/1/3/8 s; `logs\cam\cam1-sheet.jpg`, `cam23-sheet.jpg`).
- **Travada (0,85-1,8 s):** a primeira vez que uma passada de tela nova aparece (6 alvos 29/28 = G-buffer, ou
  R16G16B16A16 10), o pipeline é compilado pelo driver e o quadro espera (`VICTORY_SCREEN_WAIT_MS` 10 s:
  "a pass over the screen was waited for ... made=true"). Na sessão real do usuário (`victory-home\logs\
  victory-nvidia-20261204-194559.log`) foram 25 esperas de 0,5-1,6 s em 2h40, todas pares de shader diferentes.
  As texturas não atrasam (`SHOW_AFTER`: 0,43 quadro em média, no máximo 4).
- **Bug:** "salvar e sair" e "salvar e reiniciar" do menu F1 terminavam o processo (`TerminateProcess`) sem o
  `save_pipeline_cache()` que o fim normal do título faz. Sob pressão de memória o save periódico só roda a cada
  10 min, e o usuário perdeu tudo o que foi compilado entre 01:19:48 (último save) e 01:26:51 (saída pelo menu).
  Na próxima sessão as mesmas passadas travavam de novo.
- **Correção (`host/menu.rs` `keep_pipelines`, ligada por padrão; `VICTORY_MENU_KEEP_PIPELINES=0` = antes):**
  grava a biblioteca antes de sair/reiniciar, mas não antes de "limpar cache de shaders". Loga
  "settings menu: host pipelines saved before the end ms=...". **Conferido no jogo pelo usuário**
  (`victory-nvidia-20261205-033536.log`): saída pelo F1 gravou 19 pipelines novos (biblioteca 614,2 → 616,2 MB)
  em 1,1 s antes de fechar.
- **Iluminação:** a passagem de cena escura para clara e vice-versa leva 3-8 s para assentar (luma média dos prints
  cam1 b: 195→172→130→116; cam3 b: 35→36→48→55), que é a adaptação de exposição do título. Nova chave
  `VICTORY_AMBIENT_FOLLOW` (média lenta do substituto de luz indireta, padrão 0,04/quadro): `0.15` sem
  diferença visível (cam3) → padrão mantido. Os testes começam em ângulos diferentes a cada vez, então a
  comparação não é controlada.
- Opção não testada para a travada em si: `VICTORY_SCREEN_WAIT_MS` menor troca o congelamento por quadros sem a
  passada (iluminação faltando) até o pipeline ficar pronto.

## PIX timing capture: a GPU espera a tradução no começo de cada quadro (2026-12-05)

- **Ferramenta:** Microsoft PIX 2612.02 instalado pelo winget (autorizado pelo usuário; o Nsight Graphics exige login NVIDIA). `C:\Program Files\Microsoft PIX\2612.02\pixtool.exe attach <pid> take-new-timing-capture <arq>.wpix --duration=2000` com o jogo já rodando (sem relançar). Análise sem GUI pelo servidor MCP do próprio PIX (`PixTimingCapturesMcp.exe`, JSON-RPC por stdio): scripts no scratchpad da sessão (`pix-timing.ps1`, `pixmcp.py`, `pixagg.py`, `pixstat.py`, `pixgaps.py`, `pixcpu.py`); a fila direta é `apiQueueId 4`, `tc_query_gpu_work_in_api_queue` por `parallelLevel` dá cada chamada (Dispatch, ExecuteIndirect, ResourceBarrier...) com início/fim na GPU.
- **Captura `logs\pix\pix1.wpix`** (`run-20261205-021146`, 1080→1440 DLSS balanced, casa do Jason, 141 s após abrir): num quadro (~46 ms com o PIX ligado) a GPU fica **~20 % parada**: ~1 ms em ~15 µs entre cada uma das ~70 listas e **~7-9 ms no fim do quadro** (buracos de 0,5-4,2 ms antes da 1ª lista grande do quadro seguinte, `ex 4759`, 860 chamadas). O `cardmeter` dizia "98 % ocupada" porque conta só o tempo dentro das listas.
- **O que a CPU faz nesses ~7 ms (amostras do PIX, 5041,8-5049,0 ms):** as 8 `victory-list-*` ocupadas quase o tempo todo (6-9 amostras de 7 cada); `victory-submit`, `victory-relay`, thread do jogo quase paradas. Ou seja: **a GPU espera a nossa tradução das listas do próximo quadro** (`thin`: ~62 mil chamadas/quadro, ~160 ms de CPU somando as threads, ~2,6 µs por chamada).
- **Ideias:** (1) mais threads de tradução (`VICTORY_THIN_THREADS`, padrão = metade dos núcleos lógicos, teto 8; o `play-gta6-framegen.ps1` de outro fork usa 12 em 16+ núcleos) — **sem ganho** (abaixo); (2) baratear `State::bind`/`State::tables`; (3) entregar as listas à GPU em pedaços menores para que ela comece antes do fim da tradução do quadro (cada lista do jogo é traduzida **em ordem por uma única thread**: uma lista grande, milhares de chamadas × ~2,6 µs, é o caminho crítico — timeline diag: thread de render do jogo ~21 ms + uma `victory-list` ~17 ms).
- **A/B `VICTORY_THIN_THREADS=12` × 8 (padrão)** (`1080to1440 balanced`, pareado por cena): 6280/6554 draws 28,98 × 28,79 fps; 8480/8888 draws 27,41 × 27,07. Ruído; µs/chamada sobe com 12 (3,30/2,87 × 2,77/2,57): disputa. **Não mantido.**
- **Perfil das `victory-list` (`logs\prof\thin-1205.prof`, `run-20261205-023553`, `release-zen5 -Features profile`, `VICTORY_PROFILE=110,150,5,...`):** 54 % das amostras esperando trabalho (condvar: a carga chega em rajadas); no tempo trabalhando: driver NVIDIA ~21 %, `State::tables` ~11 %, `Mutex::lock/unlock` ~11 % (2/3 em `HostHeap::keep_ref` ← `make_listed` ← `State::tables`), `shadow::lookup_buffer` ~3 %, `d3d12.dll` em `keep_ref` (AddRef/Release) ~4 %.
  - Correção: `crash.rs::unwind_copy` estava só sob `diagnostics`, mas `stacks.rs` (feature `profile`) usa — `-Features profile` não compilava desde o merge.
- **`VICTORY_KEEP_FAST=1` (novo, desligado):** `HostHeap::holds` checa a dica atômica `kept_raw` antes do lock do slot em `keep_ref` (e `take_kept` zera a dica antes de tirar o recurso). Testes `descriptor::host` 97/97 com e sem a chave. **A/B pareado por cena: pior/empate** — 8497/8674 draws 26,79 × 27,46 fps (2,80 × 2,61 µs/chamada); 6441/6538 draws 27,02 × 28,70 (3,10 × 2,76). **Não mantido** (fica no código, desligado). A variância entre corridas é ~±1 fps mesmo na mesma cena: para mudanças pequenas, 2 pares não bastam.

## Limite de GPU na configuração real do usuário (2026-12-05)

- **Configuração que o usuário joga** (`C:\gta6\victory-home\victory-settings.txt`, gravado pelo F1): Series X, `VICTORY_MENU_RES=1080to1440`, `VICTORY_MENU_DLSS=balanced`, preset K, `VICTORY_MENU_FRAMEGEN=3` (DLSS FG ×3). As medições anteriores (4K Quality) eram mais pesadas que isso.
- **Medições (`release-zen5`, mundo aberto, 20 relatórios, sem FG):**
  - `-Res 1080to1440 -Dlss balanced` (`run-20261205-011206`, casa, 8834 draws): **26,98 / 24,80 / 28,10 fps**, placa 30,2 ms, **98 % ocupada**.
  - `-Res 1080to1440 -Dlss performance` (`run-20261205-011526`, cutscene, 6500 draws): 29,18 / 27,02 / 30,65, placa 28,1 ms.
  - Mesma cutscene em 4K Quality (`kept-on2`, 6501 draws): placa 39,8 ms. **Com ~7× menos pixels a placa só cai 39,8 → 28,1 ms: ~26 ms por quadro não dependem da resolução.** Baixar o DLSS rende pouco.
  - O custo por lista (`cardmeter`, "by what they bind") é espalhado: a maior leva ~3-4 ms de 41; sem culpado único.
- **Fila de compute assíncrona (`VICTORY_ASYNC_QUEUE=plan`):** por quadro, 16 envios da fila direta do jogo e 11 das filas de compute (14,5 listas); só 0,6-0,9 sem espera entre filas, 7 exigiriam mover estado de textura na fila direta antes. **Tempo de placa dos envios de compute: 3,1 ms/quadro** (`logs\tl\aq2.110.txt`, `aq2.135.txt`, diag com plan + timeline) → o máximo que uma fila própria poderia sobrepor é ~10 %; com as esperas, menos. **Não construída** (obra grande: listas de compute precisam ser tipadas na criação, estados de leitura duplos, etc.; ver `host/two_queues.rs`).
  - Correção: a linha do timeline "of the card's running, the submissions of the title's compute queues" dava sempre 0 com `VICTORY_SUBMIT_SPLIT` (o `victory-send` não tem o `title_kind()` da thread que publica). `Handoff` agora leva `compute` (só diag), `host.rs`.
- **Próximas ideias:** entender os ~26 ms fixos de placa (barreiras globais UAV ~626/quadro, listas pequenas: 243 listas/quadro; precisaria de captura com Nsight/PIX — pedir ao usuário antes de instalar algo); a CPU (`submit` 22-25 ms) ficaria no limite logo atrás.

## Picos de 60-90 ms parado na casa do Jason × `VICTORY_SEND_KEPT_MB` (2026-12-05, ganho)

- **Como medir agora (o save do usuário está no mundo aberto):** scratchpad `tl-run.ps1` = `drops.ps1` + restaura o backup do save ao fim. Script equivalente: `drops.ps1 -Build <b> -Env <env> -Play '-Res 4k -Dlss quality' -Seconds 100 -Out logs\drops\<nome>` e depois copiar `C:\gta6\victory-data\saves-backup-20261205-0025` de volta para `victory-data\7952987A\saves`.
- **Forma do quadro (release-zen5, `run-20261205-002717`):** a entrada no mundo trava 2,7-3,3 s uma única vez (passagem do loading → jogo, não é stutter de jogo); depois ~44 ms constantes (22-23 fps) com 2-3 quadros de 70-90 ms a cada ~2 s.
- **Linha do tempo (`diag-zen5`, `VICTORY_TIMELINE=95+110+125+140+155,60,...`, `logs\tl\jason2.*.txt` + `jason.130.txt`, 19 quadros > 60 ms):** quadro constante = thread de render do jogo ~21 ms + `victory-list` ~17 ms. Nos picos, a causa varia; somando o tempo dos nossos spans: **`copies in the card's memory: taken` 154 ms (causa nº 1 em 5 dos 19)**, placa 114+86, `a landing's job` 76, `submit: the sweep` 68, `a texture's refresh` 60, `streaming: a request` 42 (1 pico de 41 ms esperando o DirectStorage).
- **Causa do `taken`:** a linha "submission send memory since the last sweep" mostra `made=1 made_mib=64 let_go=1 let_go_mib=64` a cada 1-5 s com `spare_mib=248`, `needed_at_once_mib≈180`. `send::kept()` limita as sobras a 256 MiB (VRAM com `SEND_BAR`), e `give_back` descarta a **maior** sobra quando passa do limite: o buffer de 64 MiB que acabou de voltar sai, e o próximo envio grande cria outro (CreateCommittedResource + map de 64 MiB na VRAM dentro do `send::take`).
- **Mudança:** `crates/victory-gpu/src/host/send.rs` `kept()` aceita `VICTORY_SEND_KEPT_MB` (opt-in; sem a chave nada muda). A/B `512` × padrão, ordem on1 → base1 → base2 → on2 (`logs\drops\kept-*`, `release-zen5`, 20 relatórios). A cena variou entre corridas (≈8,5 mil draws = casa; ≈6,5 mil = cutscene no quarto, com barras pretas no print), então o pareamento é por cena:

| Rodada | Log | draws | fps média / harm. / med. / mín. | > 50 ms / > 100 ms (longest) | submit / placa |
|---|---|---|---|---|---|
| **kept-on1 (512)** | `run-20261205-005310.log` | 8821 | **20,94 / 20,49** / 21,85 / **11,30** | **12,1 % / 0,22 %** (2676) | **24,3** / 40,7 ms |
| kept-base1 | `run-20261205-005552.log` | 8495 | 20,51 / 19,65 / 21,85 / 9,20 | 26,3 % / 0,59 % (2663) | 36,5 / 39,9 ms |
| **kept-on2 (512)** | `run-20261205-010102.log` | 6501 | 21,62 / **21,40** / 22,20 / **14,30** | **11,2 % / 0,35 %** (2723) | 22,6 / 39,8 ms |
| kept-base2 | `run-20261205-005826.log` | 6481 | 21,70 / 20,66 / 22,90 / 8,60 | 12,5 % / 0,44 % (2692) | 22,4 / 39,2 ms |

- **Resultado: mantido, `VICTORY_SEND_KEPT_MB=512` ligado no `play-5070.ps1`** (no código o padrão continua 256). Com 512 as sobras sobem até ~424 MiB e não se cria mais buffer de envio depois do aquecimento; com 256 a recriação de 32/64 MiB continua (`04:00:40`, `04:00:44`…). Os picos > 100 ms caem e a mínima/harmônica sobem nos dois pares; média de fps ≈ igual (o limite de ~44 ms/quadro continua sendo GPU ~40 ms + thread de render do jogo ~21 ms + tradução ~17 ms). Sem erro novo, prints limpos (`kept-on2.png`). Custo: até +256 MiB de VRAM (BAR). `longest` de ~2,7 s é a entrada no mundo, igual em todas.
- **Próximo:** os outros spans dos picos: `a landing's job` (76 ms somados), `submit: the sweep` (68), `a texture's refresh` (60), `streaming: a request` (42, espera do DirectStorage).

## `-LeanRam` + `VICTORY_PRESSURE_FREE_MB` (2026-12-02 → 12-05, sem ganho)

- **Ideia (sessão de 2026-12-02, deixada sem commit):** neste PC de 32 GB o título segura ~24 GB e sobra ~3 GB livres a sessão inteira, então `residency::next_pressure` (entra em pressão com ≤ 3 GiB livres) fica ligado sempre e a varredura de texturas de 1 Hz (9-13 ms na thread de envio) roda o tempo todo, mesmo com ~35 GB de commit sobrando.
- **Mudanças:** `crates/victory-gpu/src/residency.rs` ganhou `VICTORY_PRESSURE_FREE_MB` (linha de RAM livre; padrão continua 3 GiB, sai acima de linha + 2 GiB; `0` = só a linha de commit vale) + teste `the_free_ram_line_moves_with_its_switch_and_the_commit_line_stays`. `scripts/play-5070.ps1 -LeanRam` (opt-in): caches L0 com os tamanhos de PC de 16 GB (`WINDOW_KB=1024`, `WINDOW_TAILS=1`, `BUFFERS_AHEAD=512`, `UPLOAD_POOL_MB=128`, `EXACT_POOL_MB=64`, `BUFFER_POOL=0`) + `PRESSURE_FREE_MB=1536`.
- **Checagem:** `cargo test -p victory-gpu --lib residency` 11/11 ok; `target\release-zen5\victory.exe` (02/12 10:46) já inclui a mudança.
- **A/B (2026-12-05):** `drops.ps1 -Build release-zen5 -Play '-Res 4k -Dlss quality [-LeanRam]' -Seconds 100`, ordem base1 → on1 → base2 → on2 (`logs\drops\lean-*`), `run-summary.py --reports 20`:

| Rodada | Log | fps média / harm. / med. / mín. | > 50 ms (longest) | submit / placa | draws | `min_avail` / `max_priv` MB |
|---|---|---|---|---|---|---|
| base1 | `run-20261205-002120.log` | 20,02 / 15,90 / 20,45 / 2,90 | 10,5 % (3306 ms) | 25,6 / 42,4 ms | 8489 | 641 / 27354 |
| base2 | `run-20261205-002717.log` | 21,23 / 20,89 / 21,90 / 13,70 | 10,7 % (2770 ms) | 23,0 / 39,9 ms | 6632 | 994 / 27630 |
| lean1 | `run-20261205-002434.log` | 20,07 / 17,76 / 21,25 / 4,70 | 16,2 % (3925 ms) | 26,5 / 41,9 ms | 8554 | 346 / 27554 |
| lean2 | `run-20261205-002957.log` | 20,10 / 13,98 / 21,45 / 1,90 | 16,2 % (3658 ms) | 27,1 / 41,8 ms | 8803 | 1482 / 27167 |

- **Resultado: sem ganho → `-LeanRam` fica opt-in, padrão inalterado.** `> 50 ms` sobe de ~10,6 % para 16,2 %, `submit` piora ~2 ms. O espelho de buffers cai (2255 → 194 MiB), mas a RAM livre do Windows continua em ~1-3 GB (o espaço é ocupado por outra coisa), a pressão ainda entra e a varredura continua custando 8-9 ms **também com `memory pressure: false`**. Ou seja, o custo da varredura não vem da pressão. O próximo alvo é o próprio custo da varredura (`host.rs`, "the sweep took") e as travadas de 3-4 s ao carregar o mundo aberto (`longest`). Nota: base2 teve menos draws (6632), o que mostra a variância da cena.
- **Atenção — cena de teste mudou:** o usuário passou do barco (save no mundo aberto, casa do Jason). O "Continue" do `drops.ps1` carrega esse save e o título faz autosave durante a corrida (`victory-data\7952987A\saves`). Backup em `C:\gta6\victory-data\saves-backup-20261205-0025`; cada corrida agora restaura o backup ao fim. Números novos (casa do Jason, ~19,5 fps no print) **não** se comparam com as tabelas antigas (barco/prisão).

Anterior: 2026-12-01 noite (Antigravity: portes `lobomfz/VIctory-xmem` `PR #81`/`0c918f19`, `PR #100`/`d8fd34b4` e `fd19a206` `DOM_LOADS`; A/B 1440p → 4K `DLSS Quality` com `VICTORY_SHADER_OPT=959` em **22,45 fps média / 21,64 harm. / 23,80 med. / 14,70 mín.**, `longest 155 ms`, `submit 18,7 ms`, `card 40,3 ms`).

## Portes `lobomfz/VIctory-xmem` (`0c918f19`, `d8fd34b4`, `fd19a206` `DOM_LOADS`) (2026-12-01)

- **Auditoria antes de portar (sem duplicação):**
  - Já presentes na nossa árvore: correção de 32 índices BC7 em `bcpack.rs` (`b73c5c5e`), `checked_add` em `prepare.rs` (`3be78bbf`), guarda de frame antigo em `make.rs::time_for_frame` (`046802d5`), `bink.rs`, pool em `texback.rs`, filtro de chroma em `ambient.rs`, `dsp.rs` (`Convolver`) e os itens de `9f573f8e` portados em `f78dd5b0`.
  - Exclusivos de Linux/AMD (pulados): `um/` (`37bb30f9`, `9582439b`, `4442ec55`, `f68c5c96`), `native.rs`/`17044460`, `e6ac069b` (`VICTORY_POOL_MOVE` ligado ao rewrite de blocos do `xmem`), `b3cc5974` (`PortHeap`/`beside`), `82d07778` (`um.rs`) e FSR 4 / HW RT.
- **Mudanças portadas:**
  - `PR #81` (`0c918f19`, `crates/victory-gpu/src/pipeline/known.rs` + `apps/victory/src/warm.rs`): `known::ends_compiler` garante que só crashes (`0xC...`) e travamentos entrem/permaneçam em `warm-bad.txt` (saídas comuns como disco cheio deixam de quarentenar pipelines); testes `only_crashes_and_hangs_end_the_compiler` e `bad_keys_ignore_non_compiler_exits_while_keeping_crashes`.
  - `PR #100` (`d8fd34b4`, `crates/victory-gpu/src/pipeline/library.rs`): `write_atomically` pula reescrita/rename em disco quando o hash `blake3` (ou conteúdo no disco) já bate com `bytes`; teste `write_atomically_skips_unchanged_bytes_and_updates_when_changed`.
  - `fd19a206` (`crates/victory-shader/src/emit/bitcode/opt.rs` + `emit/mod.rs`): passe `DOM_LOADS` no bit **512** (`LICM=128` e `BARRIERS=256` preservados; `DEFAULT=447`, `ALL=1023`), reutilizando `dx.op.rawBufferLoad.*` em SRVs puros (`kind 11`) dominados entre blocos sem escrita intermediária (`memory_regions` + `raw_srv_key`); testes `raw_srv_reuse_requires_dominance_and_an_unbroken_memory_region` e `the_clean_up_switch_parses_or_runs_every_pass`.
  - `scripts/play-5070.ps1`: após o A/B positivo, ligado `VICTORY_SHADER_OPT='959'` (`447 | 512`) por padrão no launcher.
- **Checagens e build:** `cargo clean -p victory-shader`, `cargo clippy --workspace --all-targets --locked`, `cargo clippy --workspace --all-targets --all-features --locked`, `victory-shader` (`538 ok, 0 falhas`), `victory-gpu` (`1113 ok, 0 falhas`), `victory` (`93 + 1 + 2 ok, 0 falhas`), `release-zen5` (`3m 24s`); `-WarmUsed` para `959` (`3420 made in 203 s`, `0` erros) e `447` (`1397 made in 26 s`, `0` erros).
- **A/B 1440p → 4K DLSS Quality no mesmo binário (`scripts\drops.ps1 -Build release-zen5 -Play '-Res 4k -Dlss quality' -Seconds 100`):**

| Rodada | Log | Duração / Quadros | fps média / harm. / med. / mín. | > 50 ms / > 100 ms (longest) | submit / placa / thin | `max_priv` / `max_ws` / `min_avail` MB |
|---|---|---|---|---|---|---|
| `domloads-off` (`OPT=447`) | `run-20261201-201828.log` | 102 s / 2246 | 22,14 / 21,21 / 22,90 / 13,80 | 25,6 % / 1,69 % (172 ms) | 19,1 / 40,8 ms / 4,07 µs | 28201 / 24459 / 1113 |
| **`domloads-on` (`OPT=959`)** | `run-20261201-201354.log` | **103 s / 2270** | **22,45 / 21,64 / 23,80 / 14,70** | **25,0 % / 1,67 % (155 ms)** | **18,7 / 40,3 ms / 4,15 µs** | **29185 / 24413 / 575** |

- **Resultado:** `DOM_LOADS` (`959`) ganhou em todas as métricas (`+0,31 fps` média, `+0,90 fps` na mediana chegando a **23,80 fps**, `longest` caiu de `172 → 155 ms`, `card 40,8 → 40,3 ms`, `submit 19,1 → 18,7 ms`), com `sweeps >= 8 ms` em `8` (`máx 14,8 ms`), 0 crashes, 0 `0x80070057` e prints limpos (`logs\drops\domloads-on-mid1.png`, `domloads-on.png`). Aguardando autorização para `git push` e comentário no PortWatch.

## Correção da regressão pós-sync (`VICTORY_SAMPLED_MARKS=0`, `CARD_ALL=0`, `ALLOC_CACHE=1`) (2026-12-01)

- **Diagnóstico (`48cee62a:play-foxhound.ps1` × `2460d6c0:play-nvidia.ps1`):**
  - A linha 396 de `scripts/play-nvidia.ps1` passou a ligar **`VICTORY_SAMPLED_MARKS=1`** por padrão (escrevendo `InterlockedOr` em `u<SLOT_SAMPLED>` a cada sample do heap em todos os shaders traduzidos), mesmo com `VICTORY_SLOT_EVICT=0` no `play-5070.ps1`.
  - Além disso, o bloco do sync havia trocado `VICTORY_ALLOC_CACHE` para `0` e ligado `VICTORY_CARD_ALL=1` (que duplica cópias recusadas em RAM do sistema).
- **Mudança em `scripts/play-5070.ps1` + reaquecimento (`-WarmUsed`):**
  - Adicionado `VICTORY_SAMPLED_MARKS='0'`, restaurado `VICTORY_ALLOC_CACHE='1'` e desligado `VICTORY_CARD_ALL='0'`.
  - Reaquecido `release-zen5` em `run-20261201-155420.log` (`victory-nvidia-20261201-155420.log`: `3420 made in 243 s`, `0` erros, `VICTORY_SAMPLED_MARKS=0` verificado).
- **Comparativo 1440p → 4K DLSS Quality (`scripts\drops.ps1 -Build release-zen5 -Play '-Res 4k -Dlss quality' -Seconds 100`):**

| Rodada | Log | Duração / Quadros | fps média / harm. / med. / mín. | > 50 ms / > 100 ms (longest) | submit / placa / thin | `max_priv` / `max_ws` / `min_avail` MB |
|---|---|---|---|---|---|---|
| Base pré-sync (`48cee62a`) | `run-20261201-084616.log` | 102 s / 2287 | 22,73 / 21,99 / 23,25 / 15,50 | 19,9 % / 1,71 % (194 ms) | 21,0 / 37,7 ms / 3,58 µs | 29480 / 28393 / 304 |
| Com `f78dd5b0` + `SAMPLED_MARKS=1` (`xmem-on`) | `run-20261201-150426.log` | 108 s / 2280 | 18,17 / 11,11 / 20,60 / 1,30 | 36,6 % / 2,54 % (2340 ms) | 22,6 / 46,2 ms / 5,45 µs | 27763 / 24411 / 669 |
| `VICTORY_SAMPLED_MARKS=0` (`nosampled-4k`) | `run-20261201-155853.log` | 98 s / 1988 | 20,16 / 12,91 / 21,50 / 1,70 | 29,0 % / 1,66 % (3206 ms) | 23,0 / 45,0 ms / 5,57 µs | 28485 / 24443 / 558 |
| **`SAMPLED_MARKS=0` + `CARD_ALL=0` + `ALLOC_CACHE=1`** | `run-20261201-160242.log` | **103 s / 2184** | **21,46 / 20,48 / 22,75 / 12,50** | **29,3 % / 1,79 % (182 ms)** | **18,8 / 41,8 ms / 4,11 µs** | **28160 / 24389 / 910** |

- **Resultado:** `submit` caiu para **`18,8 ms`** (abaixo dos `21,0 ms` da base `48cee62a`), `longest` caiu para **`182 ms`** (também abaixo dos `194 ms`), a mediana voltou para **`22,75 fps`** (`card 41,8 ms`), `sweeps >= 8 ms` ficaram em apenas `6` (`máx 11,2 ms`), 0 crashes, 0 `0x80070057` e prints limpos em `logs\drops\nosampled-4k-mid1.png`, `nosampled-4k.png` e `nosampled-nocardall-4k.png`. Nota: não foi a fidelidade do `5fabb46` que causou os +10 ms, e sim `SAMPLED_MARKS=1` + `CARD_ALL=1` + `ALLOC_CACHE=0`.

## Portes `lobomfz/VIctory-xmem@9f573f8e` + `VICTORY_AGE_BACKOFF` (2026-12-01)

- **Escopo:** na análise do vídeo do `AMINZEIRA` sobre `lobomfz/VIctory-xmem` (Linux/RADV) e do log de gameplay de hoje (`run-20261201-121933.log`: 2 h, 0 crashes, `25,3 fps` em 6.134 draws; `resources let go` rodando a cada 1 s por `med 9,4 ms` sem pressão de memória, `copying back 8,3 ms`, e HAGS desligado no Windows impedindo DLSS Frame Gen), `dsp.rs`, `ambient.rs`, `texback.rs`, `bink.rs` e `lower.rs` já estavam cobertos no `VIctory-NVIDIA@5fabb46`. Foram portadas e adicionadas na `main` as otimizações faltantes atrás de chaves `VICTORY_*` (todas ligadas por padrão):
  - `crates/victory-gpu/src/indirect/batch.rs` + `indirect.rs`: `VICTORY_CLAMP_PREFIX` (soma prefixada no shader de clamp indireto com `REST=1`; teste WARP `warp_batch_prefix_matches_serial_with_rest`).
  - `crates/victory-gpu/src/texture.rs`: fast-path `if written` antes de travar `HOST_WRITTEN_AT` em `forget()`, e `VICTORY_READ_POOL` (`with_read_pooled`, 8 bins compartilhados 128 KiB–16 MiB; teste `with_read_pooled_covers_local_shared_bins_and_oversized`).
  - `crates/victory-gpu/src/resource.rs`: `VICTORY_RESIDENT_SWEEP` (`SWEEP_MEMBERS` folha `TEXTURES -> made -> SWEEP_MEMBERS` mantendo só texturas com cópia preenchida) e `VICTORY_AGE_BACKOFF` (`next_age_backoff` com backoff exponencial `2→4→8→16 s` quando a varredura por idade não libera nada abaixo da linha de VRAM; teste `next_age_backoff_doubles_and_resets`).
- **Checagens:** `cargo clippy --workspace --all-targets --locked`, `cargo clippy --workspace --all-targets --all-features --locked`, `cargo test -p victory-gpu --locked` (1.111 testes aprovados, 0 falhas) e `cargo build --profile release-zen5 --locked`.
- **A/B 1440p → 4K DLSS Quality (`scripts\drops.ps1 -Build release-zen5 -Play '-Res 4k -Dlss quality' -Seconds 100`):**

| Rodada | Log | Duração / Quadros | fps média / harm. / med. / mín. | > 50 ms / > 100 ms (máx) | submit / placa / thin | `max_priv` / `max_ws` / `min_avail` MB |
|---|---|---|---|---|---|---|
| `xmem-off` (4 chaves `=0`) | `run-20261201-150119.log` | 98 s / 1835 | 19,13 / 18,21 / 20,20 / 11,60 | 43,8 % / 2,89 % (219 ms) | 20,4 / 48,3 ms / 4,25 µs | 27791 / 24042 / 352 |
| `xmem-on` (padrão) | `run-20261201-150426.log` | 108 s / 2280 | 18,17 / 11,11 / 20,60 / 1,30 | 36,6 % / 2,54 % (2340 ms) | 22,6 / 46,2 ms / 5,45 µs | 27763 / 24411 / 669 |

- **Leitura:** em `xmem-on`, o 1º relatório dentro do mundo (`18:05:23`, carga inicial com `850,6 MB` de cópias) caiu dentro da janela de corte (`2340 ms` / `1,3 fps`), puxando a harmônica e o `thin` médio no agregado; no restante da cena estabilizada, `xmem-on` melhorou a mediana (`20,20 → 20,60 fps`), reduziu quadros `>50 ms` (`43,8 % → 36,6 %`), baixou a placa (`48,3 → 46,2 ms`), aumentou a RAM mínima livre (`352 → 669 MB`), espaçou `of the resources let go` em ~31–33 s nos trechos calmos via backoff, com 0 crashes, 0 erros `0x80070057` e prints limpos em `logs\drops\xmem-on-mid1.png` e `xmem-on.png`. Aguardando autorização para push.

## Merge upstream VIctory-NVIDIA + portes Foxhound / MiniVI / LowStutter + benchmark 1440p → 4K (2026-12-01)

- **Escopo e ramo:** branch local `rtx5070-portwatch` a partir de `rtx5070-v2` (`48cee62a`). Tudo validado com `-Build release-zen5` e `-Play '-Res 4k -Dlss quality'` (1440p interno → 4K DLSS Quality), mantendo novas otimizações atrás de chaves `VICTORY_*` para isolamento A/B.
- **Commits nesta série:**
  - `2460d6c0` — Merge de `trustno1-coder/VIctory-NVIDIA` (`5fabb46`, 550 commits upstream) + correção de deadlock no kernel do Windows 11 em `XMemVirtualAlloc` (`crates/victory-hle/src/modules/xmem.rs`: removido fallthrough para `VirtualAlloc2(NULL)` quando `own_search()` está ativo para `release_title_spare()` rodar antes; tentativas de corrida `0..16`).
  - `3d14741e` — Port de `readmet3xt-lab/foxhound` (14 arquivos): `9b11fac` (`VICTORY_HOST_FLOAT` / `HOST_NVIDIA` / `ZERO_SIGN`, validado bit a bit em `host_forms_give_what_the_spelled_out_ones_give` na RTX 5070), `84c5514` (`water_light_writers.rs`, `water_tile_append.rs` `on`/`local_plain`/`local_to_plain`, `VICTORY_REPLAY_WATCH_MAX`), `shader_cache.rs` (`KEYED` 47→50 + `VICTORY_HOST_FLOAT`), `47bd47b` (`pool.rs` best-fit em `Ranges::place`), `8ecf5ab` (`guard_ahead`/`guard_locked` via `publish_range`) e `effe3e3` (`pipeline/make.rs` `Completion` por pipeline).
  - `e37a6eac` — Port de `Androtim/MiniVI#279` (`fd5a420`, 7 arquivos): `VICTORY_CONST_SLOTS_BATCH` (`constant_at_settled` + `settle()` único no `constant_slots_batch`), `VICTORY_REFRESH_GATHER` (`Deferred` coalescendo refreshes pendentes) e `VICTORY_STEPS_GATHER` (`record_gathered` em `cs_5_1` preservando `scoped_uav_barriers` e `checked_buffer_region`).
  - `85040809` — Port de `Androtim/MiniVI` (#278, #281) e `tiadiff/VIctory-NVIDIA-LowStutter` (`dbd6951`, 8 arquivos): varredura lock-free (`kept_raw` + `slots_showing_from_raws` + `ByCopy`), `host_written_snapshot()`, `VICTORY_OFFTHREAD_TRIMS` (`offthread_trims()` / `reap_aside()`), `VICTORY_DYNAMIC_SPARES` (`spares_with()` mantendo `spare_kept()`) e `HeapRanges<T>` (`HEAP_ROUND = 16`).
- **Suíte e build:** `cargo clippy` (default e `--all-features`), `cargo xtask policy --staged`, `victory-hle` (469 ok c/ `--test-threads=1`), `victory-gpu` (`1105 → 1106 → 1108` ok) e testes de integridade/paridade de shaders (`victory-shader`; nota: rodar `cargo clean -p victory-shader` se `rerun-if-changed=src` segurar cache stale); `-WarmUsed` refeito em `2460d6c0` (3413 em 261 s) e `3d14741e` (3413 em 284 s).
- **Benchmark (`scripts\drops.ps1 -Build release-zen5 -Play '-Res 4k -Dlss quality'`, resumo via `py -3 scripts\run-summary.py`):**

| Etapa | Log | Duração / Quadros | fps média / harm. / med. / mín. | > 50 ms / > 100 ms (máx) | submit / placa / thin | `max_priv` / `min_avail` MB |
|---|---|---|---|---|---|---|
| Base `rtx5070-v2` (`48cee62a`) | `run-20261201-084616.log` | 102 s / 2287 | 22,73 / 21,99 / 23,25 / 15,50 | 19,9 % / 1,71 % (194 ms) | 21,0 / 37,7 ms / 3,58 µs | 29480 / 304 |
| Merge `nvidia/main` + xmem (`2460d6c0`) | `run-20261201-102109.log` | 103 s / 1951 | 19,16 / 18,27 / 20,00 / 11,80 | 41,5 % / 2,46 % (168 ms) | 20,6 / 47,7 ms / 4,27 µs | 27992 / — |
| + Foxhound (`3d14741e`) | `run-20261201-110257.log` | 103 s / 1967 | 19,27 / 18,21 / 20,45 / 10,40 | 40,8 % / 2,44 % (205 ms) | 21,4 / 47,2 ms / 4,32 µs | 28836 / 1302 |
| MiniVI#279 OFF (baseline A/B) | `run-20261201-111738.log` | 103 s / 1972 | 19,31 / 18,24 / 20,40 / 10,00 | 40,9 % / 2,74 % (517 ms) | 20,8 / 47,3 ms / 4,38 µs | 28162 / 2053 |
| + MiniVI#279 ON (`e37a6eac`) | `run-20261201-112033.log` | 103 s / 1950 | 19,07 / 18,15 / 19,40 / 11,40 | 41,4 % / 2,72 % (218 ms) | 21,3 / 47,9 ms / 4,29 µs | 27965 / 2552 |
| Etapa 4 OFF (baseline A/B) | `run-20261201-114005.log` | 98 s / 1894 | 19,76 / 18,79 / 20,50 / 11,60 | 41,2 % / 2,06 % (192 ms) | 20,4 / 47,1 ms / 4,30 µs | 28014 / 3694 |
| + Etapa 4 ON (`85040809`) | `run-20261201-114252.log` | 103 s / 1976 | 19,57 / 18,64 / 20,70 / 11,30 | 41,2 % / 2,43 % (204 ms) | 20,8 / 47,1 ms / 4,29 µs | 28013 / 1908 |
| Final 120 s (`85040809`, `final-4k`) | `run-20261201-114925.log` | 113 s / 2142 | 19,40 / 18,48 / 20,45 / 10,90 | 41,1 % / 2,47 % (232 ms) | 21,1 / 47,5 ms / 4,50 µs | 29492 / 2422 |

- **Observações:** o degrau de placa entre `48cee62a` (37,7 ms) e `5fabb46` (47,7 ms) vem do trabalho extra de fidelidade do upstream em 1440p→4K (`PS_IntegrateEnvBRDF`, atlas de luz de partículas, oclusão de sombra). Os portes acumulados recuperaram a fluidez na mesma régua de placa (mediana `20,00 → 20,45–20,70 fps`, menos travamentos extremos e mais folga de memória/slots), com 0 crashes, 0 erros `0x80070057` e prints limpos em `logs\drops\final-4k-mid1.png`, `final-4k-mid2.png` e `final-4k.png`. Próxima decisão do usuário: revisar `c:\gta6\portwatch-issue.md`, aprovar `git push` e atualização no PortWatch.

## 2026-12-01 (manhã, Claude): crash, visual no escuro e quedas — continuação do Antigravity

- **Pedido do usuário:** o jogo crashou, em lugares escuros o visual fica bem bugado, e ainda há bastante queda de fps.
- **Crash (`logs\run-20261201-001614.log`, 00:16–00:30 local):** de novo `a host command list did not close (0x80070057)`, 1,4 s depois de abrir um menu (quadros de 1 ms), numa lista **sem nenhum pipeline** (`pipelines={}`): só cópias/barreiras/clears. 1 s antes, `HERO LEAD`: duas texturas do jogo no mesmo endereço (2048² BC1 e 1024² BC7), que no PC dividem **uma** textura só — uma cópia dimensionada para uma cai na outra.
  - **Sonda do runtime** (`scratchpad\closeprobe`, ~80 casos, RTX 5070, driver 621.40, sem camada de depuração): o `Close()` falha com `0x80070057` por: sub-recurso além do último; caixa de origem além do sub-recurso; canto+extensão além do destino; caixa/canto BC fora dos blocos de 4 (um nível 2x2 copia como 4x4); famílias de formato diferentes (exceto BC↔não compactado de mesmo tamanho de bloco); footprint além do fim do buffer ou pitch < linha; `CopyBufferRegion` além de qualquer buffer; transição com antes == depois; transição para RT/UAV/DS sem a flag; UAV barrier em recurso sem UAV; aliasing em recurso committed; `SetDescriptorHeaps` com 2 heaps do mesmo tipo; queries fora do heap; barreiras enhanced inválidas. Aceita: caixas vazias/invertidas, pitch/offset fora do alinhamento documentado, `CopyResource` entre quaisquer dois, cópia dentro do mesmo buffer. **Depois de um `Close()` falho a lista não tem volta:** `Reset` falha e executá-la remove o device.
  - **Correção (`crates/victory-gpu/src/copycheck.rs`, `VICTORY_COPY_CHECK=0` desliga):** trait `CheckedCopies` (`checked_texture_region`/`checked_buffer_region`) que valida pelas regras medidas e, se o runtime recusaria, **pula a cópia e loga** ("a texture copy the host's runtime refuses ... is left out: <motivo>"). Usado nas cópias de título e uploads de textura (`list.rs` copy_texture_region/twins/read_back, `texture.rs`, `texture/ahead.rs`, `texback.rs`, `host.rs`, `popwatch.rs`, `descriptor/host.rs`) e nas cópias de buffer dos caminhos de envio (`host.rs`, `host/place.rs`, `host/card_steps.rs`, `host/send.rs`, `host/upq.rs`, `host/upcheck.rs`). Profundidade+stencil (planos com formato próprio): só o índice é checado. Teste `copycheck::tests::the_check_agrees_with_the_runtime` grava 37 casos no WARP e exige que a checagem recuse exatamente o que o runtime recusa.
  - Se o crash voltar **sem** nenhuma linha "left out" antes, o culpado é outro tipo de comando (barreira/clear); aí o próximo passo é o mesmo esquema para barreiras.
- **Engasgo de 1 Hz (quedas):** na partida do usuário, 30 % dos segundos de jogo tinham 1 quadro > 100 ms. Causa: `the sweep took 83–87 ms ... resources let go` (352 faxinas, 227 > 50 ms, máx 156): com a VRAM perto da linha, `let_go_idle` montava e ordenava a lista por idade (9–12 ms, ~140 mil texturas) e percorria **todas** (67–70 ms), quase todas presas (lista/slot), sem teto (o teto foi tirado em `a44a5243` pra VRAM não estourar).
  - **Correção (`resource.rs`, `AgeLook`; `VICTORY_AGE_PARTS=0` volta ao antigo; só com `VICTORY_SWEEP_IDLE=1`):** a lista por idade é juntada aos pedaços (≤ 4 ms por faxina) e percorrida do mais velho em diante a partir de onde a última parou (≤ 8 ms; 16 ms com a VRAM acima do orçamento); o que estava preso não é revisto até a próxima lista. Texturas soltas entre faxinas são conferidas na tabela (`all.contains`) antes de serem lidas.
- **Checagem de barreiras (`copycheck::barrier_fault`, chamada por `barstat::rb`, por onde passam ~130 dos sites de `ResourceBarrier`; `VICTORY_BARRIER_CHECK=0` desliga):** transição sem recurso, estado igual, estado de escrita combinado, RT/UAV/DS sem a flag, sub-recurso inexistente, buffer de upload, split com as duas metades, UAV barrier em recurso sem UAV, tipo desconhecido → pulada e logada. Teste `the_barrier_check_agrees_with_the_runtime` (23 casos no WARP).
- **Rodadas (`drops.ps1 -Build release-zen5 -Seconds 100`, agora o `drops` entra na abertura: cutscene escura num bar ~35 s depois do mundo, depois a entrevista da prisão):**

| Rodada | Log | fps média / harm. / med. / mín. | > 50 ms / > 100 ms | placa | faxinas ≥ 8 ms (máx) |
|---|---|---|---|---|---|
| A: correções + chaves de barreira **desligadas** (`c1-off`) | `005850` | 36,1 / 32,0 / 40,5 / 14,6 | 7,4 % / 0,61 % | 21,9 ms | 50 (15 ms) |
| B: correções + chaves **ligadas** (`c1-on`, padrão) | `010135` | 37,9 / 34,4 / 42,1 / 18,7 | 6,3 % / 0,40 % | 19,7 ms | — |
| D: `TEXTURE_SOFT_MB=300` + `AGE_PARTS=0` (antigo) | `010815` | 37,0 / 33,2 / 41,3 / 19,3 | 7,3 % / 0,44 % | 21,4 ms | 45 (47 ms; olhada por idade 24–40 ms com 44–50 mil texturas) |

  - Nenhuma linha "left out" (cópia ou barreira) nem crash em A/B/D. Prints das cutscenes escuras (`c1-off-mid1`/`c1-on-mid1`, clareados 2,5×) iguais e limpos: nesta cena as chaves de barreira não mostram defeito; ficaram ligadas (+5 % fps, −2,2 ms de placa). `NARROW_BARRIERS=legacy` saiu do `play-5070.ps1` (não fazia nada).
  - `VICTORY_TEXTURE_SOFT_MB=300` força o caminho da faxina por idade sem precisar de 8 min de jogo (2000 não basta: as texturas contadas ficam abaixo).
- **Visual no escuro (em análise):** `VICTORY_BARRIER_STATS` nas rodadas do Antigravity (`234950` vs `235405`): das ~677 esperas UAV do jogo por quadro só ~10 são comprovadamente redundantes (+55 repetidas em sequência), mas `QUIET_WAITS`+`GROUP_WAITS=ended`+`INDIRECT_BATCH=3` cortaram ~193/quadro (849 → 656 UAV globais). `GROUP_WAITS=ended` tira a espera dos grupos que **começam** escrita UAV (leitura → escrita: perigo WAR). `NARROW_BARRIERS=legacy` não fez nada a partida inteira (0 em todas as linhas). Corridas assim aparecem como manchas/piscadas nos passes temporais de luz (GI), que dominam em lugares escuros. Também: sem o construtor de BVH os passes de RT são pulados (~590–830 indiretos/quadro) e a luz indireta é o substituto `VICTORY_AMBIENT=0.8` (do F1 do usuário).
  - **Sem reprodução ainda:** nas cutscenes escuras da abertura os prints tirados direto da janela (A e B) estão limpos. Faltam: (1) um print **do PC** do defeito que o usuário vê (ele joga por Moonlight; compressão do stream deixa cenas escuras em blocos/faixas, e a sessão anterior já viu "pixelização da gravação" no hidroavião noturno); (2) onde acontece (noite aberta? interior? chuva?). Suspeitos se for do jogo: as 3 chaves de barreira (teste: `-Env 'VICTORY_QUIET_WAITS=0;VICTORY_GROUP_WAITS=all;VICTORY_INDIRECT_BATCH=1'`), o substituto da luz indireta (`VICTORY_AMBIENT`, menu F1 "LIGHT ESTIMATE": OFF/0.5/1), e reflexos sem o programa de miss (`VICTORY_RAYMISS_KEEP=0`: o que o raio de reflexo não acha fica sem luz).
- **Próximo:** usuário testar `.\scripts\play-5070.ps1` (binário `target\release-zen5` de 01:2x com tudo isto); no log, procurar "is left out:" (se o crash `did not close` voltar **sem** essas linhas antes, o comando culpado é outro tipo — clear/barreira enhanced/descritor) e "the sweep took" (deve ficar ≤ ~15 ms).

## 2026-12-01 (madrugada, Antigravity): gargalo duplo CPU (`victory-submit`) + GPU (barreiras/shaders)

- **Diagnóstico do log `run-20261130-210231.log` + perfil GPU por pipeline (`VICTORY_CARD_METER_PIPELINES=1`, `run-20261130-232222.log`):**
  - Antes do estouro de VRAM (00:08–00:14:36, 7–7,6k draws), a `victory-submit` trabalhava **39–48 ms** e deixava a placa ociosa **9–15 ms por quadro** atrás dela; ao mesmo tempo o `cardmeter` batia **32–38 ms** (e subia pra **75 ms** às 00:19:26–42 quando a VRAM passava +600 MB do orçamento — bug já corrigido em `a44a5243`).
  - Por pipeline (`VICTORY_CARD_METER_PIPELINES=1`, 881 pipelines distintos/quadro): nenhum culpado único — topo em `PS_CompositeIndirectDrawBlend` (~0,69 ms), `CS_ScreenProbes_TemporalResolve_ReflectiveCaustics` (~0,74 ms, `WAVE64-FOLD` 74 VGPRs), `CS_WriteRasterClassificationResults` (~0,50 ms, `WAVE64-WIDE`), `CS_GenerateShadowMasks_HairOnly` (~0,48 ms), `CS_FinalGather` (~0,30 ms), `meshlet_culling` e `smh_gen`/`smh_sim`.
  - `VICTORY_BARRIER_STATS=1` revelou **815 barreiras globais de UAV** (mais 44 enhanced globais = **859 drenos completos da placa por quadro**; 0 per-resource UAV) no barco.
  - Em `release-zen5`, `p2-report.txt` mostrava **5,54 % da `victory-submit`** e **3,18 % da `victory-relay`** no Process Heap do Windows (`RtlSizeHeap`/`RtlFreeHeap`), porque `Counting`/`ALLOC_CACHE` não existiam no release.
- **Mudanças em Rust (todas atrás de chaves `VICTORY_*`, sem mexer em `Cargo.lock` nem `victory-shader`):**
  - `crates/victory-gpu/src/copystat.rs`: portado `alloc_cache` (`VICTORY_ALLOC_CACHE=1`, desligado por padrão; 2 níveis FLS por thread + lotes globais 16 B–512 KiB, `realloc` in-bucket O(1)) para **ambos** `diag` (`Counting`) e `release` (`FastAlloc` sem contadores, zero custo quando desligado).
  - `crates/victory-gpu/src/host/card_steps.rs`: novo `VICTORY_CARD_STEPS_FAST=1` (desligado por padrão) pula `Does::Refresh` em `does_of()` quando a submissão não tem `Step::Copy` (~5,5× menos entradas em `plan`) e pré-aloca `does`/`steps`.
  - `crates/victory-gpu/src/host.rs`: `Batch::refresh_front` sob `VICTORY_FRONT_SIFT_FAST=1` agora filtra índices de `self.spans` in-place (elimina ~17 mil `Arc::clone`/`Arc::drop` e 2 `Vec` por quadro nas faixas limpas) e usa `grain = 4` em `wide_each_scoped` quando não há texturas pendentes.
- **Chaves existentes medidas e ligadas no `scripts/play-5070.ps1` (todas desligáveis via `-Env`):**
  - **CPU envio/tradução/guards:** `VICTORY_SUBMIT_SPLIT=1` + `VICTORY_OFF_LINE=1` (tira `card_record`, espera de heaps, escrita de slots e envio da `victory-submit` para a `victory-send`, −4 a −6 ms), `VICTORY_KEEP_GUARD_LOCK=1`, `VICTORY_COPY_BESIDE=1`, `VICTORY_STORE_BESIDE=1`, `VICTORY_CARD_CPU_HEAP=1`, `VICTORY_RYZEN_PREP=1`, `VICTORY_ALLOC_CACHE=1`, `VICTORY_CARD_STEPS_FAST=1`, `VICTORY_ROOT_SAME=1`, `VICTORY_TABLE_SAME=1`.
  - **GPU barreiras/indiretos:** `VICTORY_QUIET_WAITS=1`, `VICTORY_GROUP_WAITS=ended`, `VICTORY_NARROW_BARRIERS=legacy`, `VICTORY_INDIRECT_BATCH=3` — cortou barreiras globais de UAV de **815 → 626/quadro (−23 %)**.
- **Testado e DESCARTADO (sem ganho na RTX 5070):**
  - `VICTORY_HOST_RDNA=1;VICTORY_RDNA_FLOAT=15;VICTORY_SHADER_OPT=511` (3.930 pipelines pré-aquecidos em 245 s, 0 erros, `run-20261201-000252.log`): fps caiu de **42,3 → 39,2** (placa 18,9 → 19,5 ms; > 4,5k draws 27,6 → 30,2 ms; envio 23,7 → 28,1 ms). O compilador DXIL→SASS da NVIDIA já otimiza esses floats/loads bem e `WIDE` (511) aumenta pressão de registradores. Mantido fora.
- **Progressão A/B no barco (`drops.ps1 -Build release-zen5 -Seconds 100`, Series X 1080p + DLSS Quality):**

| Rodada | Log | fps média / harm. / med. / mín. | > 50 ms / > 100 ms / pior | envio (média / 2,5–4,5k / > 4,5k) | tradução | placa (2,5–4,5k / > 4,5k) |
|---|---|---|---|---|---|---|
| Base `sweepG` | `205636` | 35,3 / 31,2 / 35,8 / 15,2 | 6,7 % / 0,49 % / 1.932 ms | 27,5 / 32,5 / 42,4 ms | 3,91 µs | 24,8 / 29,2 ms |
| Base `sweepH` | `214950` | 35,0 / 28,4 / 40,4 / 10,0 | 6,7 % / 0,51 % / 2.853 ms | 27,8 / 33,2 / 46,3 ms | 3,98 µs | 23,8 / 34,2 ms |
| `+SUBMIT_SPLIT` (`split2`) | `233138` | 40,1 / 36,2 / 45,4 / 20,6 | 6,9 % / 0,40 % / 285 ms | 24,6 / 26,6 / 37,0 ms | 3,82 µs | 22,7 / 28,7 ms |
| `+OFF_LINE+KEEP_GUARD` (`split-off`) | `233516` | 39,8 / 34,2 / 44,4 / 11,1 | 6,7 % / 0,54 % / 681 ms | 25,4 / 26,4 / 34,8 ms | 3,86 µs | 23,1 / 30,5 ms |
| `+BESIDE+CPU_HEAP+RYZEN` (`split-beside`) | `233853` | 41,3 / 37,5 / 45,3 / 19,9 | 5,6 % / 0,50 % / 275 ms | 24,0 / 24,0 / 34,8 ms | 3,81 µs | 21,9 / 30,6 ms |
| `+ALLOC_CACHE+STEPS_FAST+ROOT/TABLE` (`cpu-all`) | `234950` | 42,0 / 34,8 / 47,0 / 9,1 | 5,5 % / 0,39 % / 562 ms | 23,9 / 23,8 / 32,3 ms | **3,66 µs** | 22,7 / 29,4 ms |
| **`+GPU barreiras/indiretos` (`gpu-barriers`)** | `235405` | **42,3 / 39,1 / 44,6 / 22,5** | **5,0 % / 0,36 % / 595 ms** | **23,7 / 23,3 / 30,4 ms** | 3,70 µs | **20,8 / 27,6 ms** |
| **Padrão novo `play-5070.ps1` (`final-sx`)** | `000808` | **40,0 / 36,9 / 41,8 / 20,5** | **5,2 % / 0,42 % / 281 ms** | **23,8 / 24,1 / 36,7 ms** | 3,70 µs | 23,9 / 28,7 ms |
| Descartado `HOST_RDNA+OPT=511` (`gpu-shaders`) | `000252` | 39,2 / 35,6 / 40,9 / 20,6 | 5,8 % / 0,55 % / 1.035 ms | 28,1 / 24,9 / 35,9 ms | 3,88 µs | 23,0 / 30,2 ms |

- **Visual:** prints `split2`, `split-off`, `split-beside`, `cpu-all`, `gpu-barriers`, `final-sx` (`-mid1`, `-mid2`, final — até 54,5 fps) todos 100 % limpos, sem artefatos.
- **Próximos alvos (se ainda cair abaixo de 30 fps no tiroteio/pântano real do usuário):** (1) testar no jogo real com `.\scripts\play-5070.ps1` (já usa tudo acima); (2) na `victory-submit`, `send::take` (4,9 ms para 37 MB) e `refreshes` (11–12 ms em `watch::writes` / `GUARDS`); (3) na GPU, reduzir os 626 drenos globais de UAV restantes (ex. barreiras per-resource onde o recurso é conhecido) e investigar `CS_ScreenProbes_TemporalResolve` (`WAVE64-FOLD`, 74 VGPRs).

## 2026-12-01 (madrugada, Claude): sessão gravada do usuário com a versão nova

- **Partida `logs\run-20261130-210231.log` (00:02–00:20 UTC) + vídeos dele no Drive** (gravados por Moonlight numa placa integrada; pixelização é da gravação): `2026-12-01 00-03-27.mp4` (9,5 min: cutscenes da prisão, lancha, pântano, acampamento, briga no barraco) e `00-19-04.mp4` (hidroavião à noite com tempestade, 11–14 fps). Painel F3: **perfil Series S**, cena 1280x720 → 1920x1080 DLSS Quality, GPU ocupada 40–41 ms no pesado (6–8 mil desenhos), CPU do jogo 66–72 %, PC 75–81 %.
- Picos > 100 ms caíram pra um dígito por minuto na maior parte; mas no trecho pesado (00:09–00:19) 236–472 quadros > 50 ms por minuto (20–24 fps): a `victory-submit` trabalha 33–45 ms e a placa 24–44 ms por quadro. Os dois no limite.
- **Bug meu achado e corrigido:** o teto de tempo das varreduras de texturas contava desde o começo da faxina; a coleta por idade (140–196 mil texturas, 7–37 ms) deixava o despejo por idade sem tempo nenhum. A VRAM subiu de 8,2 para 11,1 GB e **ficou acima do orçamento de 00:14:41 em diante** (11,3 de 11,0 GB às 00:18:03), com um congelamento de **4,3 s** às 00:17–18 e piores minutos depois. Agora: despejo por idade sem teto (é o que libera a placa); cada varredura conta o teto do próprio início; e com meta zero (`most == 0`) a coleta por idade é pulada (mesmo resultado, sem os ~10 ms por segundo).
- Placa no hidroavião noturno: 25 → 34 ms por quadro (66 ms às 00:19:45, já com a VRAM estourada), espalhado por centenas de passes. Precisa de perfil de GPU (Nsight/PIX) numa etapa própria.

## 2026-11-30 (noite, Claude): stutter no tiroteio — diagnóstico (em andamento)

- **Pedido do usuário (19:40):** "transformar em algo mais próprio pra PC", ainda injogável em trocação de tiro, muito stutter.
- **Partida dele `logs\run-20261130-192502.log` (19:25–19:36, `release-zen5` com os padrões do `play-5070.ps1`):** tiroteio de 19:31:49 a 19:33:21.
  - Fora do tiroteio: ~30 fps, mediana 33 ms, p95 ~50 ms. No tiroteio: 14–24 fps, mediana 40–70 ms, **1–4 quadros por segundo acima de 100 ms (110–250 ms)**, um de 740 ms.
  - Os picos acontecem também em segundos sem pipeline novo (19:32:27–19:32:43: 0 pipelines, picos de 110–199 ms): **compilação de shader não é mais a causa principal**.
  - **Tradução das listas (`VICTORY_THIN`, 8 threads `victory-list-*`):** 30 mil chamadas/quadro (116 ms de CPU) fora → **68 mil chamadas/quadro (238 ms de CPU por quadro)** no tiroteio; ~3,5–4,1 µs por chamada, sempre.
  - Thread de envio (`preparing per frame`): 30 → 40–52 ms (refreshes 8,7 → 14,5–16,3 ms; `copies` 53 → 80–101 MB/quadro).
  - Placa (`card meter`): 22 → 34–40 ms por quadro nas listas do título (~66–78 % ocupada).
  - Memória: 24,5 GB privados, 4–5 GB livres (sem paginação forte).
  - **Conclusão parcial:** no tiroteio a CPU satura (tradução 140–240 ms + envio ~50 ms + pouso + jogo) e a placa chega perto do limite junto. O custo que cresce com o tiroteio é por chamada (tradução) e por byte (cópias da memória unificada do console).
- **Ferramentas novas:**
  - `scripts\run-summary.py <logs>`: uma linha por rodada (fps média/harmônica/mediana/mín. dos relatórios de 5 s com `draws > 500`; quadros > 50/100 ms; tradução µs/chamada; envio; placa).
  - `scripts\profile-report.py <perfil>`: dá nome (dbghelp + `victory.pdb`, com funções inline; `ntdll`/`KERNELBASE`/`win32u` pelas exportações) às amostras do `VICTORY_PROFILE`. `--threads victory-list --lines` = só um grupo, com arquivo:linha.
  - `scripts\profile-callers.py <perfil> <função> <threads>`: quem chama uma função (cadeias das nossas funções acima dela).
  - Feature `profile` (`victory-loader` + `apps/victory`): o perfilador sem o resto do diag. `scripts\build-5070.ps1 -Build release-zen5 -Features profile`. Sem `VICTORY_PROFILE` não faz nada. (`target\release-zen5` já está assim desde 19:51.)
  - Atenção: no Bash desta máquina, heredoc com `\\` vira `\` (escreveu `\r`/`\b` no HANDOFF uma vez). Texto com barra invertida: usar a ferramenta Edit/Write.
- **Baseline no barco (`drops.ps1 -Build release-zen5 -Seconds 70`, `run-20261130-194455`, 13 relatórios):** 27,9 / 23,8 / 22,9 fps (média/harm./mediana), 15,6 % dos quadros > 50 ms, 2,6 % > 100 ms, tradução 32 mil chamadas 131 ms (4,06 µs). O trecho de +57 a +100 s depois de abrir tem 55–70 mil chamadas/quadro, igual ao tiroteio: serve de cena de teste sem precisar do usuário.
- **Perfil (`logs\prof\p2.txt`, `run-20261130-195133`, barco 58–110 s, release-zen5 + profile, 5 ms):** CPU nos 52 s por grupo de threads: jogo (89 threads sem nome) 196 s = **3,8 núcleos** (mas 79 % das amostras deles esperando em `WaitForSingleObjectEx`; o trabalho é do próprio jogo); `victory-list` 103 s (2 núcleos, **69 % do tempo parado esperando trabalho**); `victory-submit` 29 s; `victory-wide` 22 s; `dstorage` 21 s (zlib + BCPack na CPU); `victory-under` 16 s; `victory-records` 10 s; `victory-relay` 9 s. Total ~8,6 núcleos-equivalentes num 8C/16T: CPU no limite.
  - Tradução: o tempo de parede das `victory-list` (`STATS` do thin, por chamada) é ~1,8× o tempo de CPU delas, então elas perdem a CPU no meio do trabalho. Dentro da tradução: `State::bind` 73 %, **`State::tables` 60 %** (custo espalhado, sem linha dominante), driver NVIDIA ~18 %, `shadow::lookup` ~10 %, `readable` 20 %.
  - **Criação/destruição de buffers de GPU por quadro (padrão clássico de stutter):** `scratch_alloc_from` → `writeback_upload_buffer` → `CreateCommittedResource` dentro da tradução; na `victory-submit`, `send::trim` (via `sweep`) destrói buffers de envio (`NtGdiDdDDIDestroyAllocation2`, 3,4 %) e `card_take` → `make_upload_buffer` os recria e mapeia (`Lock2`, 4,7 %). O `send::trim` só roda com "host memory pressure" (≤ 3 GB livres; nesta rodada a partir de 19:52:41) e corta as sobras pra 16 MB, mas os buffers são usados todo quadro.
  - **Engasgo de 1 Hz:** na partida do usuário, no menu de pausa (120 fps, 8 ms), sai exatamente 1 quadro > 50 ms (às vezes > 100 ms) por segundo; no barco calmo (mediana 21 ms, 19:53:08–36) quase todo segundo tem 1 quadro de 75–130 ms. Alguma tarefa de 1 s trava o quadro. Suspeitos: `sweep()` na `victory-submit` (1×/s: `let_go_idle` de shadow/texture/resource segurando locks globais, `pool::room`, trims), o bloco de ~30 linhas de log por segundo do `Meter` no present.
- **Linha do tempo nos picos (`diag-zen5`, `VICTORY_TIMELINE=75+95+115,45,logs\tl\tl1.json`, `run-20261130-200236`, com pressão de memória desde 23:03:36 UTC):** a causa de cada quadro > 70 ms pela cadeia do present (`logs\tl\tl1.*.txt`):
  - **`submit: the sweep` 62, 74 e 42 ms, nas 3 capturas: é o engasgo de 1 Hz.** Pelo perfil release, 71 % da faxina sob pressão é `send::trim` destruindo buffers de envio, depois `trim_spare_chunks` 10 %, `list::trim_idle` 5 %, `resource::let_go_idle` ~11 % (varre texturas perguntando ao kernel o que está mapeado).
  - `VirtualQuery` de 83 e **129 ms** (o mais longo na thread `victory-process-memory`: o relatório de memória de 5 s varre ~88 mil regiões em ~700 ms e disputa o lock do espaço de endereços com o mapeamento do jogo; `VirtualProtect` de 15 ms do jogo e `GetWriteWatch` de 13 ms na `victory-submit` ao mesmo tempo).
  - `the heap pass: textures` 36–40 ms numa `victory-list` (passada antecipada de texturas indexadas, orçamento `VICTORY_EARLY_TEXTURES_MS=12` estourado). No tiroteio do usuário essa passada chega a 1,1–1,9 s a cada 5 s (110 passadas do quadro + 109 antecipadas, 191 param pelo tempo).
  - `the frame meter` 20–34 ms: só no diag (no release é 0,1 % da `victory-submit`).
  - O "120 ms fora dos spans na `victory-under-2`" é artefato do começo da captura (sempre o 2º quadro).
  - Sem pressão de memória (menu de pausa do usuário) a faxina ainda dá ~40 ms/s: falta medir qual parte (agora tem linha de log).
- **Correção 1 (`VICTORY_SWEEP_IDLE=1`, desligada no código, ligada no `play-5070.ps1`):** `host.rs` `sweep_idle()`/`reap()`/`SweepLaps`/`trim_spare_chunks_idle()`, `host\send.rs` `trim()` com `Memory::taken`. Sob pressão (e sem commit crítico) a faxina só corta o que ficou parado desde a faxina anterior (`Spare::trim_above`, que já existia; buffers de envio parados há ≥ 2 s), e o que sai é destruído na thread `victory-reaper` (prioridade abaixo do normal). Nova linha de log "the sweep took N ms on the submitting thread ..." quando a faxina passa de 8 ms, com o tempo de cada etapa. Os outros chamadores de `trim_spare_chunks` (alocação recusada, F7) continuam liberando na hora.
- **A/B no barco (`drops.ps1 -Build release-zen5 -Seconds 100`, 20 relatórios = 102 s, os dois sob pressão de memória):**

| Rodada | Faxina/s (média, p50, máx) | fps média / harm. / mediana / mín. | > 50 ms | > 100 ms | envio |
|---|---|---|---|---|---|
| `sweepA` `SWEEP_IDLE=0` (`run-20261130-201355`) | 61 / 58 / 113 ms (envio 40, texturas 12) | 31,2 / 27,4 / 34,8 / 13,6 | 10,9 % | 56 (1,74 %) | 33,9 ms |
| `sweepB` `SWEEP_IDLE=1` (`run-20261130-201634`) | **27 / 24 / 123 ms** (envio 0, texturas 19, `pool room` 119 uma vez) | **35,0 / 30,6 / 35,8 / 14,7** | **7,9 %** | **29 (0,81 %)** | **29,1 ms** |

- **Correção 1b (mesma chave):** `pool.rs` `Pool::reclaim` manda os blocos de heap soltos pro `reap` (um levou 95–119 ms dentro da faxina); `list.rs` `trim_idle` idem (até 26 ms); `resource.rs` `let_go_idle`: as varreduras por partes (`PART` 8.192) param depois de `SWEEP_LOOK_MS` = 4 ms e continuam na faxina seguinte (antes 10–55 ms por faxina segurando o `Mutex` `TEXTURES`, que as threads do jogo esperam pra criar/soltar texturas). F7/flush não tem teto.
- **`VICTORY_PROCESS_MEMORY=0` no `play-5070.ps1`:** sem a varredura do espaço de endereços a cada 5 s (só fazia uma linha de log).
- **Mais rodadas (mesma janela de 20 relatórios):** `sweepC` (`run-20261130-202542`, pacote 1b + `PROCESS_MEMORY=0`): 35,3 / **32,3** / 37,0 / **18,4**, > 100 ms 0,77 %, pior quadro **507 ms** (A: 2.230), faxina média 29 ms (texturas 26). `sweepD` (`run-20261130-203301`, + teto de 8 ms no modo "placa pressionada"): 34,3 / 30,4 / 39,4 / 15,3, **> 100 ms 0,59 %**, faxina ainda 29 ms (texturas 26): o custo não está nos laços com teto. Prints da C (`logs\drops\sweepC*.png`): limpos.
- Medição dentro do `resource::let_go_idle` (`LET_GO_US`, linha "of the resources let go: ..." quando passa de 4 ms): rodada `sweepE` (`run-20261130-204003`: 34,9 / 31,1 / 40,1 / 16,5, > 100 ms 0,66 %). As varreduras ficaram em ~4 ms (o teto funciona), mas a etapa toda ainda dava 25–42 ms: o resto é o **`slot_evict`** (`VICTORY_SLOT_EVICT=1`, ligado pelo `play-foxhound.ps1`), que roda depois de soltar a tabela.
- **`slot_evict` nunca liberou nada neste PC:** "0 textures (0 MB)" desde o início em todas as rodadas olhadas (inclusive a do tiroteio do usuário, `run-20261130-192502`, ~210 s em "evicting" examinando **77.072** texturas por faxina; 20–30 mil delas "a slot shaders pick by index shows them"). Ou seja: 20–37 ms por segundo na `victory-submit` sem efeito nenhum. Isso explica o engasgo de 1 Hz que o usuário via até no menu de pausa.
- **Correção 2:** `VICTORY_SLOT_EVICT=0` no `play-5070.ps1`; e no código (com `SWEEP_IDLE=1`) `slot_evict` virou um invólucro com recuo: depois de uma passada que olhou (≥ 2 ms) e não liberou nada, a próxima só depois de 2 s, dobrando até 30 s; uma passada que libera zera o recuo (`slot_evict_pass` é a passada antiga).
- **`sweepF` (`run-20261130-204722`, tudo acima + `SLOT_EVICT=0`): 36,1 / 31,6 / 38,7 / 13,7, > 50 ms 6,9 %, > 100 ms 0,56 %, envio 27,4 ms. Faxinas ≥ 8 ms: só 25 em ~100 s (mediana 9,9, máx 23,9).** Contra `sweepA`: fps média +16 %, harmônica +15 %, quadros > 100 ms −68 %, > 50 ms −37 %, envio −19 %. O que sobra nas faxinas: chunks até 15 ms (corte de UAVs sobressalentes, que zerava tudo todo segundo e destruía na hora), texturas ~6 ms, read-backs até 8 ms.
- **Correção 3 (mesma chave):** `host\uav_pool.rs`: no caminho da faxina (`sweep_uav_spare`, `trim_uav_spare_pressure_idle` chamado por `trim_spare_chunks_idle`, `window_trim_uav_spare`) só as UAVs paradas desde o último corte (`trim_above`), destruídas pelo `reap`. Os outros chamadores (alocação recusada, F7, `xmem`) continuam com `trim_uav_spare_to` síncrono e completo.
- **`sweepG` (`run-20261130-205636`, versão final, sob pressão de memória): 35,2 / 31,0 / 35,7 / 15,2, > 50 ms 7,1 %, > 100 ms 0,49 % (A: 1,74 %, −72 %), envio 27,9 ms. Faxinas ≥ 8 ms: 10 em ~100 s, mediana 9,3, máx 11,9 ms (A: 85, média 61, máx 113).** Prints `sweepG-mid2`/`sweepG` (rosto da Lucia na entrevista) limpos. F e G ficam no mesmo patamar de fps (ruído entre rodadas ~±1 fps); o que muda consistentemente é a cauda.
- **Testes:** `cargo test -p victory-gpu --lib`: 921–922 ok; `shader_cache::tests::every_switch_of_the_translator_is_in_the_key` falha sempre (`VICTORY_SCALAR_SPLITS` sumiu do tradutor; anterior a isto, não mexi no tradutor); `host::card_steps::tests::places_written_after_sending_are_learned` e `host::menu::tests::a_change_is_saved_at_once_however_the_game_was_started` falham às vezes só em paralelo (passam sozinhos; estado global entre testes).
- **Falta:** o usuário testar num tiroteio de verdade (`.\scripts\play-5070.ps1` já liga tudo). No log dele, procurar "the sweep took" (deve quase sumir) e as linhas `frame times`. Próximos candidatos, por tamanho: (1) `CopyPageMappings` → `land_before_remap` síncrono (~0,9×/quadro no tiroteio); (2) passada de texturas indexadas no tiroteio (12 ms/quadro, estoura pra 36–40); (3) lock de submissão disputado com o pouso (5,8 ms/quadro no tiroteio); (4) custo de `State::tables` na tradução (60 % dela).
- Candidato grande, não feito: `CopyPageMappings` do jogo (`queue.rs`) chama `land_before_remap`, que trava a thread do jogo até os voos que escrevem naquelas páginas pousarem (no tiroteio ~0,9×/quadro). No console a cópia de mapeamento roda na fila da GPU, assíncrona; aqui é na CPU, síncrona.

## 2026-11-30 (tarde/noite): Trocação de tiro, anti-stutter, anti-piscada e PC MNK

- **Diagnóstico na sessão real de trocação do usuário (`victory-home\logs\victory-nvidia-20261130-161100.log`, 7k–8k draws/frame):**
  - RTX 5070 a 25–38% de uso (113 ms/frame sem fila na placa) — gargalo 100% CPU.
  - **116 pipelines novos** compilaram ao vivo em 1 min de tiroteio (`19:19`) com `VICTORY_PIPELINE_WAIT_MS` no padrão de 500 ms → **10+ congeladas de 415–1.409 ms** (caindo pra 6,6 fps).
  - **50.000 esperas de `MakeResident`/mapeamento** em 8 min (**23,9 s**, pico **244,5 ms**) em buffers comuns (`VICTORY_WAIT_RESIDENT` completo).
  - `VICTORY_FETCH_CHECK` desligado (fetches rasgados causavam piscadas/glitches de 1 frame), `release-zen5` ainda não compilado, `VICTORY_MNK` desligado (mouse nativo desativado), e restart pelo menu F1 chamava `play-foxhound.ps1` direto (perdendo `play-5070.ps1`).
- **Mudanças aplicadas:**
  - Compilado `target\release-zen5\victory.exe` (`znver5` + fat LTO + `codegen-units=1`).
  - Pré-aquecidos **3.226 pipelines usados** com `play-5070.ps1 -Build release-zen5 -WarmUsed -NoMenu` (0 erros; mediana 98 ms, p90 1,43 s, p99 6,05 s, pior 26,1 s — 1.931 s acumulados removidos da jogatina).
  - **Rust (`crates/victory-gpu/src/host.rs`):** novo `VICTORY_FRONT_SIFT_FAST=1` (desligado por padrão no código, ligado no `play-5070.ps1`): tira o snapshot de `ahead` uma vez por flush (`ahead_snapshot_into`), usa `shadow.nothing_new_with` (0 locks no `JOURNAL`) em `refresh_front` e `flush_all`, remove o snapshot morto depois de `ask_ahead`, e acima de 256 spans filtra em paralelo com `wide_each_scoped(..., 64)` + vetor reutilizável `Batch::front_keep` (0 alocações). Também adiciona log dos pipelines da lista quando `self.list.Close()` falha (`0x80070057`).
  - **Launchers (`scripts/play-foxhound.ps1`, `scripts/play-5070.ps1`):** restart pelo menu F1 agora preserva `VICTORY_MENU_PLAY`/`VICTORY_MENU_ARGS` (volta pelo `play-5070.ps1 -Build release-zen5`). Padrão do `play-5070.ps1`: `-Build release-zen5` + `VICTORY_PIPELINE_WAIT_MS=16`, `VICTORY_PIPELINE_WAIT_FREE=1`, `VICTORY_SCREEN_WAIT_ONCE=1`, `VICTORY_WAIT_RESIDENT=textures`, `VICTORY_NOT_ZEROED=1`, `VICTORY_FETCH_CHECK=1`, `VICTORY_AMBIENT_SPECULAR_BOUND=1`, `VICTORY_CARD_STEPS_JOIN=4096`, `VICTORY_FRONT_SIFT_FAST=1`.
  - **PC Mouse & Teclado (`C:\gta6\victory-home\victory-settings.txt` + `bindings.ini`):** ligado `VICTORY_MNK=1` (habilita hook nativo 1:1 `mousehook.rs` com raw input, prompts de teclado, roda de armas no mouse e auto-captura), `VICTORY_FULLSCREEN=1` e `VICTORY_MENU_FPS=1000`.
- **Medições A/B (mesma janela: primeiros 22 relatórios `draws > 500`, Series X 1080p + DLSS Quality, FG OFF, `drops.ps1 -Seconds 150`):**

| Rodada | FPS médio | Harmônico | Mediano | `prep` med | `copies` med | Esperas residência | Torn fetches pegos |
|---|---|---|---|---|---|---|---|
| `zen5-base` (`run-20261130-165308`) | 31,38 | 25,62 | 33,10 | 23,4 ms | 10,1 ms | 45.600× (14,8 s, pico 550 ms) | 0 (off) |
| `zen5-tuned` (+`GUARD_HOT=50`, descartado, `165707`) | 28,20 | — | 30,30 | 25,9 ms | 12,1 ms (63,5 MB/f vs 38 MB/f) | 800× (0,10 s) | 12,3/frame |
| `zen5-clean` (sem `GUARD_HOT`, `170151`) | 32,89 | 28,99 | 34,55 | 22,1 ms | 9,8 ms | 600× (0,08 s, pico 10,1 ms) | 9,1/frame |
| **`zen5-final` (+`FRONT_SIFT_FAST=1`, `171329`)** | **34,11** | **30,14** | **38,55** | **20,8 ms** | **9,3 ms** | **800× (0,10 s, pico 11,6 ms)** | **13,1/frame** |

- **Estabilidade / visual:** `zen5-final` completou os 150 s sem crash e sem device lost; 3 prints (`zen5-final-mid1.png`, `-mid2.png`, `.png`) 100% limpos (uniforme, rosto/olhos da Lucia, água turquesa do barco). `zen5-base` e `zen5-clean` ainda bateram no crash intermitente `0x80070057` no corte do barco (agora com log de pipelines no `Close()` caso reapareça). `VICTORY_GUARD_HOT=50` e `VICTORY_THIN_COALESCE=1` (0 chamadas removidas) ficaram **fora**.

## 2026-11-30: Migração Opção A (branch `rtx5070-v2` sobre `VIctory-NVIDIA v2026.11.29.05`)

- **Motivação:** a base antiga (`main`, `8fa7bfa8`) ainda sofria na RTX 5070 com camisa havaiana do Cal em blocos arco-íris BC7 (`fresh1.png`/`split1.png`), faixas escuras + blocos borrados do *heat-haze* na água (`up3.png`/`mt8.png`/`res1.png`), `could not be tiled` no *height map* do oceano (`SW_64KB_R_X`) e engasgos de 45 → 3–16 fps em cortes de cena pelos 405 mil `CopyPageMappingsBatchX` disputando `GUARDS` e `MAPPING`.
- **Base nova:** branch `rtx5070-v2` criada a partir de `nvidia/main` (`41adb551`, `v2026.11.29.05`), preservando `main` intacta em `8fa7bfa8`. Traz `VICTORY_WAVE_FOLDED`, `VICTORY_THREAD_TICKET`, `VICTORY_WATER_LIGHT`, `VICTORY_LEAVE_OUT=02384a60fda6f2d0,731a39171b568298`, `VICTORY_UPLOAD_GUARD`, `VICTORY_PLACED_COPIED`, `VICTORY_RAYMISS_KEEP=0`, `SW_64KB_R_X`, `VICTORY_SOFT_VIEWS=copies`, `VICTORY_GPU_RO_SKIP=1`, `VICTORY_WC_NO_BACK=1`, `VICTORY_POOL_SMALL=1`, `VICTORY_EARLY_DEPTH=1`, menu `F1`, painel `F3`, `release` sem alocador `Counting`, e DLSS 4 + Frame Generation via Streamline (`v2.14.16` baixado em `nvidia-sdk\Streamline\bin\x64` com assinatura NVIDIA verificada e `upscaler-check --device` ok).
- **Portes exclusivos da RTX 5070:**
  - `apps/victory/src/native_1440p.rs` (`POOL_CHECK` `+0x247af25` via hash BLAKE3, pulando `int3` quando `(width(), height()) != (2560, 1440)`): destrava **`VICTORY_NATIVE_SIZE=1920x1080`** no Series X. `victory native_1440p`: 6/6 testes ok contra o executável real.
  - `crates/victory-gpu/src/draw.rs` (`native_frontend_viewport`): lê `VICTORY_NATIVE_SIZE` (padrão `2560x1440`) em vez de comparar apenas com `2560.0x1440.0`.
  - `Cargo.toml`: perfis `[profile.release-zen5]` e `[profile.diag-zen5]`.
  - `scripts/play-foxhound.ps1`: suporta `-Build release-zen5` / `diag-zen5`.
  - `scripts/play-5070.ps1`: wrapper Series X 1080p + DLSS Quality (`VICTORY_DLSS_PRESET=auto`, `VICTORY_FULLSCREEN=1`, `VICTORY_ADAPTER=RTX`, `VICTORY_HOME=C:\gta6\victory-home`, `VICTORY_LOG_FILE=logs\run-*.log`). Quando `RAM + pagefile < 48 GB`, reduz `VICTORY_COMMIT_FLOOR_MB=512` (o padrão 4096 MB de `memguard.rs` bloqueava 1.347 pipelines com `0x8007000E` antes de o pagefile automático crescer) e `VICTORY_PIPELINE_WORKERS=6`.
  - `scripts/build-5070.ps1`, `scripts/shot.ps1` (enumera janela real via `EnumWindows` ignorando `PseudoConsoleWindow` 0x0), `scripts/drops.ps1` (usa `VICTORY_KEYS` e captura `-mid1.png`, `-mid2.png`, final `.png`).
  - `victory.toml` local usa `cache_dir = 'C:\gta6\victory-cache-v2'` (25.789 shaders pré-traduzidos em 73 s; 2.182 pipelines aquecidos com `-WarmUsed` em 9 s), mantendo `data_dir = 'C:\gta6\victory-data'`.
- **Comparação ao vivo (cena do barco, Series X 1080p + DLSS Quality, Frame Gen OFF, `release`, `draws > 500`):**

| Métrica | Base antiga (`main`, `run-20261130-084102`) | Nova (`rtx5070-v2`, `run-20261130-123949`, `v2-hot`) |
|---|---|---|
| FPS médio | 25,87 | **28,60 (+10,6%)** |
| FPS harmônico | 17,31 | **24,22 (+40%)** |
| FPS mediano | 25,80 (38,7 ms) | **29,00 (34,5 ms)** |
| p95 ms/frame | 177,2 ms | **74,3 ms (−58%)** |
| Pior relatório | 2,0 fps (501,5 ms) | **5,8 fps (172,8 ms, 7.158 draws)** |
| `< 10 fps` / `< 20 fps` | 6/60 (10%) / 15/60 (25%) | **1/47 (2%) / 8/47 (17%)** |
| `copying back` mediano | 11,25 ms | **8,80 ms (−22%)** |
| `could not be tiled` (oceano) | 1 | **0** |
| Device lost | 0 | **0** |

- **Verificação visual (`v2-hot-mid1.png`, `v2-hot-mid2.png`, `v2-hot.png`):**
  - Camisa havaiana do Cal e roupas no escritório da prisão: **100% limpas, sem blocos arco-íris BC7**.
  - Olhos e pele da Lucia na entrevista da prisão: **naturais, sem brilho lilás**.
  - Água no barco: **turquesa limpa, sem quadrados escuros nem retângulos borrados do heat-haze**.
  - HUD/legendas em `1920x1080` borderless: nítidos e proporcionais.
- **Como jogar agora:**
  - Padrão (Series X 1080p + DLSS Quality, quadros reais): `.\scripts\play-5070.ps1`
  - Com DLSS Frame Generation 2× (ou 3×/4× na RTX 5070): `.\scripts\play-5070.ps1 -FrameGen -FrameGenX 2`
  - Pendente opcional do usuário: fixar paginação em **32–48 GB no SSD** (`sysdm.cpl`) para eliminar os últimos 20 deferrals de `memguard` em cenas de 7k+ draws.

### Revisão da migração (Claude, 2026-11-30 tarde)

- A tabela acima compara a **melhor de 3** rodadas novas com **uma** rodada antiga. As 3 novas (`draws > 500`): `v2-base` (cache frio) média 12,2 / harmônica 2,0 / mediana 3,8; `v2-warm` 27,5 / 15,6 / 29,2; `v2-hot` 28,6 / 24,2 / 29,0. Antiga `084102`: 25,9 / 17,3 / 25,8. O ganho de **mediana (~26 → ~29)** se repete; o "+40% harmônico" está dentro do ruído entre rodadas (warm ficou abaixo da antiga).
- Rodadas de Frame Gen **não registradas** acima: `v2-fg2x` (`125815`) 32,3 / 27,9 / 33,8 (só 22 relatórios), `v2-fg2x-focus` (`131919`) 27,2 / 21,0 / 25,7, e `133123` 24,6 / 20,5 / 23,6 (fechada no meio). Inconclusivo.
- ~150–320 draws descartados por relatório em todas as rodadas, antiga e nova (não é regressão).
- `VICTORY_COMMIT_FLOOR_MB=512` (play-5070.ps1 com RAM+paginação < 48 GB) tira a folga de commit de 4 GB do Windows: risco de outros processos (Tailscale) ficarem sem memória. Preferível fixar a paginação.
- `draw.rs` lê `VICTORY_NATIVE_SIZE` por conta própria com padrão 2560x1440; sem a variável num monitor ultrawide o `native_1440p.rs` escolhe 3440x1440 e o viewport não bate (não afeta este PC).
- Commits como `local <local@local>` (a convenção do projeto), não publicados.
- **Paginação fixada (30/11, a pedido do usuário):** `C:\pagefile.sys` 32768–49152 MB, gerenciamento automático desligado. Vale só depois de reiniciar (o usuário reinicia; nunca reiniciar por conta própria). Depois disso RAM+paginação ≥ 64 GB e o `play-5070.ps1` não baixa mais o `VICTORY_COMMIT_FLOOR_MB`.
- **Reiniciado às 13:53, limite de commit 63,2 GB.** Rodada `pf32-c` (`run-20261130-140031`), primeiros 23 relatórios com `draws > 500` contra o mesmo trecho: `v2-warm` 30,1 / 13,1 / 32,6, mín. 2,7; `v2-hot` 32,9 / 28,2 / 32,2, mín. 12,9; **`pf32-c` 33,7 / 30,2 / 34,8, mín. 15,1** (média / harmônica / mediana). Um pouco melhor, mas é uma rodada só.
- **Bug do `drops.ps1` corrigido:** com `-Out` relativo, o `Bitmap.Save` do print do meio resolvia o caminho pela pasta do processo, lançava exceção, e o `finally` matava o jogo ~35 s depois de entrar no mundo (rodadas `pf32-a`/`pf32-b` perdidas). Agora o `-Out` vira caminho absoluto.
- **Crash real na base nova:** `a host command list did not close (0x80070057)` → abort, ~2 min depois de entrar na cena. Aconteceu em `pf32-c` (frame 27224) e também na rodada de Frame Gen do Antigravity (`run-20261130-125815`, por isso ela tem só 22 relatórios). 2 de ~7 rodadas completas. Próximo passo: build `diag` com `VICTORY_D3D12_DEBUG=1` pra saber qual comando é inválido.
- **Caça ao crash (14:14–14:33):** "Ferramentas de Gráficos" instaladas (`d3d12SDKLayers.dll` no System32), `target\diag` recompilado, 3 rodadas `diag` + `VICTORY_D3D12_DEBUG=1` de 300 s (`run-20261130-141417/142107/142707`, ~600 MB de log cada): **nenhum crash**. Só a primeira passou do frame do crash (27224 → 29576); as outras duas pararam em ~24.800 porque a depuração deixa tudo lento. A camada de depuração reclama sempre das mesmas coisas, que não derrubam o jogo: estado do recurso errado (id 538: profundidade lida como SRV, buffers em `COPY_DEST` usados como fonte/SRV), alinhamento 4 KB grande demais (id 1380), formato do RT ≠ PSO (R11G11B10 vs R10G10B10A2, id 613, ~30×). Próximo: rodadas `diag` mais longas (`-Seconds 480`) ou aceitar que o crash depende de timing.
- **O que dá pra aproveitar da camada de depuração** (logs de 600 MB apagados a pedido; resumo em `logs\dbg-notes\`):
  - **id 613 (correção real, rara):** ~43 draws em 15 min com PSO declarando `R10G10B10A2_UNORM` e RT `R11G11B10_FLOAT`. No console a exportação de cor do shader é que manda; no PC o comportamento é indefinido (cor errada nesses draws). Corrigir exigiria uma variante do PSO com o formato real do RT na hora do draw. Não feito.
  - **id 1380:** ~120/s chamadas de `GetResourceAllocationInfo` com alinhamento 4 KB recusado em `pool.rs::texture` (BC1/BC7 512²–1024²), seguidas de uma segunda chamada. O custo estimado é desprezível (µs), então não mexi.
  - **id 538 (estados de recurso):** em NVIDIA na prática é inofensivo, porque buffers são promovidos e a profundidade em SRV é compatível com leitura de profundidade.
  - Barreiras de aliasing (o comentário em `pool.rs:1122` diz que uma num recurso não pooled faz o `Close()` falhar com `E_INVALIDARG`): conferidas em `host.rs`, `texture.rs` e `alias_rt.rs`, todas protegidas. Não é a causa óbvia do crash.
  - **GPU-based validation** (`VICTORY_D3D12_GBV=1`, `run-20261130-144218`): lenta demais, não chegou no mundo em 15 min (frame 16.898). Não serve pra essa cena.
- **Corrigido: `VICTORY_RETARGET` (padrão ligado; `=0` desliga).** Quando o draw prende alvos de formato diferente do que o pipeline do título declara, usa uma variante do pipeline feita com os formatos reais (`pipeline.rs::host_pipeline_for_targets`, `pipeline/host.rs::retargeted`; `draw.rs` guarda `target_formats` no `set_targets`). Criada em segundo plano como a variante `masked`, e o pipeline normal é usado enquanto isso. No barco é um só pipeline (`vertex 52e4b9635612d6f0, pixel 05ab91ee43c24072`, R10G10B10A2_UNORM → R11G11B10_FLOAT). Na depuração, o id 613 caiu de ~14 por rodada pra 1 (o draw antes da variante ficar pronta), `run-20261130-150836`. Na rodada release `retarget-rel` (`run-20261130-151516`, 47 relatórios, sem crash), primeiros 23: 35,3 / 32,7 / 35,6, mín. 19,9; todos: média 30,1, harmônica 26,9 (v2-hot: 28,6 / 24,2). O ganho de fps não vem dessa correção (é 1 pipeline); é paginação e ruído. Teste: `bound_targets_of_other_formats_retarget_only_their_slots`.
- **Crash `did not close (0x80070057)`: padrão achado (15:25–15:47).** Foram 3 crashes em ~9 rodadas release (`125815`, `140031`, `152528`; o último numa partida do usuário, com o retarget ainda não acionado). Todos ~50–170 ms depois de `host mesh pipeline shaders=[mesh ffe3c80334de0d3f, pixel e78420aa96677632-mask]` ficar pronto, no mesmo corte de cena, junto do primeiro bind de `compute 65e969746fffdb7d`, `compute 2561af9577c47289` e `mesh 480d53fc48107a50 / pixel f41ec9d9437c021c`. As rodadas sem crash passam pelo mesmo ponto, então é timing (corrida).
  - Novo `VICTORY_D3D12_QUIET` (só no diag, padrão `538,1380`): filtro de armazenamento da InfoQueue. Sem ele, o "primeiro erro" que o `host::fail` mostraria seria um 538, não o comando culpado. Com ele, o log de depuração cai de ~600 para ~95 MB.
  - Mesmo assim, 3 rodadas diag + depuração (`q-a/b/c`) passaram desse ponto **sem crash**. No total são 0 em 7 com depuração contra 3 em ~9 sem. A camada de depuração muda o timing o bastante pra esconder a corrida.
  - Próximas ideias: A/B release com `VICTORY_SAMPLE_MASK=0` (sem a variante mascarada; precisa de ~6 rodadas pra ter algum sinal); ou olhar o caminho de troca plain → masked dos pipelines mesh no meio da lista (`draw.rs::prepare_for`, `list.leave_mesh`/`mesh_bound`, `mesh_rest`).
- `cargo clippy -p victory-gpu -- -D warnings` não chega no victory-gpu: 3 erros que já existiam no `victory-shader` (`PAIR_MEETINGS` e `lane_regions` sem uso, `while loads` em `emit/lower/analysis.rs:467`), herdados do fork NVIDIA.

## Plano do Antigravity (5 fases) — revisado contra o código e o log (2026-11-27)

O usuário trouxe um plano de outra IA (RAM, VRAM, CPU em ação, imagem). Conferido no código e em
`logs\run-20261127-135822.log` (Series S + DLSS, ~1 h). **Nada foi mudado ainda.** Veredito por item:

- **Confere e vale fazer:**
  - Fase 0: chaves `VICTORY_BOOK`, `VICTORY_MEMORY_MAP`, `VICTORY_RIPE_BLOCKS` (padrão 12, `pool.rs:106`),
    `VICTORY_WINDOW_KB`/`_TAILS` (`shadow.rs:5561`) existem. O livro (`book.rs`) liga sozinho porque o
    `play.ps1` põe `VICTORY_D3D12_DRED=light`, e só decodifica descritores AMD: na RTX 5070 só gasta.
    Melhor que `DRED=0`: `DRED=faults` (quase sem custo, ainda guarda o endereço de um device lost).
  - 1A `VIEWS.shapes` (`descriptor.rs:1041`, `shape_of` em :1132): o comentário diz que é limitado, mas
    o log mostra **2.383.888 → 2.490.366 em 15 s** e crescendo; o teto é `SHAPES = 2^22` (4,19 M), depois
    vira entrada da tabela. Bloco de 464 MB em "our own blocks" não muda. Vazamento real.
    Falta descobrir qual palavra de `resource: [u32;14]` / `desc` varia (provavelmente um endereço).
  - 1B preludes: log diz 3.377 listas, 2.948 preludes, "private bytes grew 4163 MB while lists were made".
  - Fase 3.1 (refresh no-op): 7.770 de 9.292 refreshes/frame sem nada a copiar (14,6 ms) — é a maior
    alavanca para o fps em ação. `VICTORY_WATCH_FAST` já fez parte (`FlatWritten`).
  - 4.1 DPI: não há `SetProcessDpiAwareness*` em lugar nenhum; janela 1450x816 no display a 125 %. Barato.
  - 4.5 os 29 "pipeline creation method that is not implemented" (330–470 draws/frame perdidos).
- **Duvidoso / depois:** 1C `mimalloc` (troca o `VICTORY_ALLOC_CACHE`, que foi ganho grande medido; só
  como feature com A/B); `VICTORY_SKIP_PIPELINES` no release (útil, mas o release perde todos os
  diagnósticos); pool `REST=2500`/`SPARE_KEPT=64` (`pool.rs:34-81`: o 64 só vale abaixo de 85 % do budget);
  buffer pool 2.4 (`VICTORY_BETWEEN_POOL` já deu ruído); `SUBMIT_PIPE` e DLSS Frame Gen (projetos grandes).
- **Ação do usuário (admin + reinício):** paginação fixa 32–48 GB (destrava `VICTORY_RESIDENCY=1`).

**Ordem proposta:** (1) Fase 0 barata (`BOOK=0`, `MEMORY_MAP=0`, `DRED=faults`) + DPI, uma rodada A/B;
(2) 1A shapes; (3) 3.1 refresh epoch; (4) 1B pool de preludes; (5) 4.5 pipelines faltando.
Usuário aprovou a ordem ("Sim, começa").

### Passo 1 em andamento: Fase 0 + DPI
- Feito no código: `VICTORY_DPI_AWARE=1` (desligado por padrão) em
  `crates\victory-hle\src\modules\lifecycle.rs` `dpi_aware()`, chamado no início de `fit()` (antes da
  1ª janela do jogo e do `SPI_GETWORKAREA`); feature `Win32_UI_HiDpi` no `victory-hle\Cargo.toml`.
  Log: "the process is aware of the screen's scale". A janela do jogo é criada pela HLE (não pelo
  `host.rs make_window`, que só serve quando o jogo não tem janela).
- Feito no launcher: `play-5070.ps1` liga `VICTORY_BOOK=0`, `VICTORY_MEMORY_MAP=0`,
  `VICTORY_D3D12_DRED=faults` (volta: `-Env 'VICTORY_BOOK=1;VICTORY_MEMORY_MAP=1;VICTORY_D3D12_DRED=light'`).
- Feito: build `diag-zen5` ok (185 s); `cargo test -p victory-hle lifecycle`: 11 ok.
- **Resultado (Series S 720p padrão, `diag-zen5`):**
  - Base `run-20261127-144058.log` (`BOOK=1;MEMORY_MAP=1;DRED=light`): 28,7 fps / 35,1 ms, 4.214 draws;
    privada máx. 29,4 GB e só **342–363 MB de commit livre** no fim; shapes 3,22 M em ~10 min.
  - Nova `run-20261127-145100.log` (padrões novos + `DPI_AWARE=1`): 31,2 fps / 32,4 ms, mas a cena
    mudou (3.707 draws médios, terminou em ~5,6k): **fps não comparável**.
  - Memória privada no mesmo tempo de jogo: 300 s 27.171 → 26.121 MB; 360 s 27.864 → 26.508 MB
    (**−1,0 a −1,4 GB**).
  - DPI: "title window fitted ... to=(1813, 1020)" em vez de (1450, 816). Print ok (cutscene do barco),
    sem artefatos. `scripts\shot.ps1` ainda não sabe da escala: corta o print à direita (só a captura).
  - **Decisão:** `VICTORY_DPI_AWARE=1` também ligado por padrão no `play-5070.ps1`.
  - Ideia seguinte para nitidez 1:1 de verdade: janela sem borda cobrindo o monitor inteiro
    (a área de trabalho tira a barra de tarefas, por isso 1813x1020 e não 1920x1080).
- **Passo 1 concluído.** Próximo: passo 2 (shapes). Pista: em buffers (`resource[0]==1`) o `Width`
  (palavras 4–5 do `resource`) e `FirstElement`/`NumElements` do `desc` mudam a cada buffer de anel do
  jogo, então zerar não serve; precisa de dado (contar valores distintos por palavra) antes de mudar.

### Passo 2 em andamento: vazamento de `VIEWS.shapes`
- Sonda nova `VICTORY_SHAPE_SPREAD=1` (desligada por padrão): `descriptor::shape_spread()`, chamada
  na linha "memory, more" do `copystat.rs`, 1×/min, copia os últimos 200k shapes e loga
  "memory, shapes of placed views: ..." com nº de valores distintos por palavra (`u`, `r0..r13` =
  descrição do recurso, `d0..d13` = palavras da view sem o endereço) quando > 8.
- **Sonda medida (`run-20261127-151057.log`)**, 200k shapes, 99,8 % de buffers: variam `r1` (~7,4k
  valores, ex. `0x3897c98a`), `r13` (2–4k), `d3` (17–26k), `d9` (~9k) — **todos padding** das structs
  D3D12 (r1 antes do `Alignment`, r13 fim do `D3D12_RESOURCE_DESC` de 52→56 B, d3 antes do union
  do SRV, d9 depois do `Flags` do union de buffer). Reais: `r4` Width (4–6k), `d6` NumElements
  (3–6k), `d4` FirstElement (0,7–2,8k).
- **Correção `VICTORY_SHAPE_NORM=1`** (desligada por padrão no código): `descriptor::without_padding`
  em `create_placed_srv`/`create_placed_uav` zera r1, r13, d3 (só SRV; no UAV d3 é FirstElement alto) e
  d9 (só views de buffer, `desc[1]==1`). Teste `padding_is_no_part_of_a_shape` + os 10 de
  `descriptor::tests` ok.
- **1ª medição (`run-20261127-152115.log`, NORM em buffers E texturas):** shapes kept **61.998** (era
  2,5–3,2 M), bloco de 464 MB sumiu; privada −0,1 a −0,2 GB aos 300–360 s; 0 device lost. **MAS a camisa
  havaiana do homem ao fundo (cutscene do barco) saiu em blocos rosa/verde/roxo** (no print da rodada
  145100, mesmo momento, era branca com flores) → zerar as palavras de TEXTURAS quebra (console guarda
  algo ali; textura tem layout `0x105` próprio do console). Recorte salvo no scratchpad (`shirt-norm.png`).
- **Corrigido:** `without_padding` agora só mexe em views de buffer (`resource[0]==1`, 99,8 % dos
  shapes). Teste atualizado (textura fica intacta).
- **2ª medição (`run-20261127-153217.log`, só buffers):** shapes kept 63.509; 0 device lost; a camisa
  veio tie-dye roxo/azul, limpa → **o jogo sorteia a roupa desse NPC** (3 rodadas, 3 estampas); a
  "quebra" da 1ª provavelmente era outra estampa. Mantida a versão só-buffers por segurança (mesmo ganho).
- **Crescimento dos shapes:** sem NORM (`145100`) ~7.500/s, **bateu o teto 4.194.304 aos ~826 s**
  (14 min; depois disso toda view nova vira entrada da tabela comum, sem limite). Com NORM: 17,6k
  (132 s) → 66k (376 s), ~200/s (35× menos); o resto é variação real (`Width`, `FirstElement`,
  `NumElements` dos buffers de anel): teto só depois de horas.
- **Decisão:** `VICTORY_SHAPE_NORM=1` ligado por padrão no `play-5070.ps1` (código: desligado).
- **Passo 2 concluído.** Próximo: passo 3 (refreshes no-op na `victory-submit`, 7.770/9.292 por frame).
  Ideia restante p/ shapes: se precisar limite de verdade, o `d13` (desc[15], campo do console)
  também varia (263–1.656 valores) — não investigado.

### Passo 3 em andamento: refreshes na `victory-submit`
- Na cutscene do barco (`run-20261127-153217`, ~3,6k draws): refreshes 5–6 ms/frame em ~37 flushes de
  ~7k spans, ~83 % "known to copy nothing"; mas copies reais ~45 MB/frame. O caminho
  (`host.rs refresh_front`) já checa `nothing_new_in` antes de copiar (`WATCH_FAST`/`WIDE_BATCH`).
- Antes de mudar: sonda `VICTORY_REFRESH_SPLIT=1` (diag, nova linha "refreshes split per frame"):
  ms juntando spans (antes do flush), soma das threads checando "algo novo", soma das threads copiando
  (`Self::update`). Se a cópia real domina, o "epoch" do plano ganha pouco e o alvo vira os MB copiados.
- **Medido (`run-20261127-154457.log`, barco ~3–3,8k draws, 31 fps):** por frame, juntar spans
  0,57–0,62 ms; **checar "algo novo" 1,23–1,36 ms (soma das threads)**; **copiar de fato 11,3–15,6 ms
  (soma das threads)** em ~1,1k refreshes reais (~12 µs cada). `copies per frame`: 15.981 refreshes,
  40 MB copiados de verdade, 336 watches 6,7 ms, 1.240 page faults, moves 4,8 ms.
- **Conclusão:** a ideia do plano (epoch O(1) para os no-op) ganharia no máximo ~0,3 ms de parede —
  **descartada**. O custo está dentro de `Shadow::update` → `update_free` (`watch::writes_into` = write
  watch/`kernel_written`, `copy_stale`, `refresh_check`, locks `copied`/`pending`). Para atacar precisa
  de perfil (`VICTORY_PROFILE` em janela curta; risco de crash do perfilador) ou de mais sondas dentro
  do `update_free`. Sonda `VICTORY_REFRESH_SPLIT` fica no código (diag, desligada).
- Usuário (27/11): "pode ir concluindo tudo, n precisa ficar me perguntando" → seguir os passos sem
  perguntar entre eles (push ao GitHub ainda pede OK). Passo 3b (dentro do `update_free`) fica para
  depois do 4 e do 5.

### Passo 4 em andamento: trim de command allocators (o "pool de preludes" não vale)
- Prelude já é preguiçoso (`VICTORY_LAZY_PRELUDE`, padrão ON) e pequeno: não é onde está a RAM.
  O "memory map" da base (`144058`) mostra **76×64 MB + 109×32 MB write-combined = 8,3 GB**: blocos de
  command allocators das listas principais, que ficam no tamanho do pico para sempre.
- **`VICTORY_ALLOCATOR_TRIM=1`** (desligado por padrão; `=<mín>,<resets>`, padrão 2048,32): `HostList`
  conta comandos (`count_op` nos 4 pontos de draw/dispatch/mesh/indexed do `draw.rs`); no `reset`, se a
  lista já gravou ≥ 2.048 comandos e ficou 32 resets seguidos abaixo de 1/8 do pico, ganha allocator
  novo (`allocator` agora é `Mutex`), o velho é solto. Log "host lists given a fresh command allocator so
  far" em potências de 2. Regra pura `trim_step` com teste (`host::allocator_trim_tests`) ok.
- **Medido — SEM GANHO, fica desligado:** base `run-20261127-155928` × `TRIM=1` `-160650` (só 4–7 trocas)
  × `TRIM=256,4` `-161742` (**8.192 trocas**): privada aos 360 s 25,9 / 25,6 / 26,1 GB; write-combined
  (top 20 do memory map) ~9,6 / 9,6 / 9,9 GB. Ou seja, **o write-combined não é dos allocators** (ou o
  driver não devolve): provavelmente heaps de upload/staging do driver. Código fica (desligado).
  0 device lost nas três.

### Passo 3b: dentro do `Shadow::update` (sondas, `VICTORY_REFRESH_SPLIT=1`)
- Nova linha "inside the refreshes per frame (threads' sums)" (`shadow::UPDATE_NS`, `update_free` /
  `copy_stale` → `copy_stale_inner`). `run-20261127-161742`, barco ~3,5k draws: **write watch
  4,3–5,1 ms**, páginas 0,3 ms, **copiar 41 MB 4,4–4,7 ms** (~9 GB/s, ok), cópia inteira 0.
- Linha "asking about title memory": 252 consultas ao kernel/frame (2,7 ms, 1,46 GB varridos), ~300
  recusadas (bloco protegido → guard), ~200 blocos voltam a read-only/frame (1,8 ms de VirtualProtect),
  1,5 ms esperando o lock dos guards, ~220 guard faults/frame.
- **Conclusão:** o resto do custo do refresh é a máquina write-watch/guards, já muito ajustada antes
  (`GUARD_REST`, `WATCH_FAST`, `ASK_RANGE`); ganho de parede possível ~1 ms. Não mexido. Ideia, se
  voltar: blocos escritos todo frame (anéis) não deveriam voltar a read-only (protege → falta → abre a
  cada frame); medir por bloco quantas vezes seguidas é re-protegido e escrito.

## Depois do plano (27/11, usuário: "pode fazer oq precisar e bora pro próximo")

### Janela sem borda 1:1 (em andamento)
- `VICTORY_WINDOW_FULL=1` (desligado no código): `lifecycle.rs placed()` → `full_window()`: janela do
  jogo cobre a tela toda (`GetSystemMetrics` SM_CX/CYSCREEN, em pixels reais com `DPI_AWARE`), estilo
  `WS_POPUP|WS_SYSMENU|WS_MINIMIZEBOX` (+ `WS_VISIBLE` do jogo): sem borda nem barra de título; Alt+F4
  e a barra de tarefas ainda fecham/minimizam. Log "title window over the whole screen". Teste
  `a_full_window_is_the_whole_screen_without_a_border` ok (12/12 do lifecycle).
- `scripts\shot.ps1`: `SetThreadDpiAwarenessContext(-4)` antes do `GetWindowRect`/`PrintWindow`: o print
  não sai mais cortado.
- **Medido (`run-20261127-172307.log`):** "title window over the whole screen ... to=(1920, 1080)";
  print 1920x1080 inteiro (shot.ps1 corrigido), legenda/barba/adesivo nítidos, sem artefatos; 28,9 fps
  (mediana 30,4) em 4,1k draws (base 28,7 em 4,2k): sem perda. **Ligado por padrão** no `play-5070.ps1`
  (volta: `-Env 'VICTORY_WINDOW_FULL=0'`). Fechar: Alt+F4 ou barra de tarefas.

### CPU: pouso (copying back) — em andamento
- Guards (re-proteger blocos): não mexido — já estudado antes (`GUARD_REST` 3 ms nasceu disso; A/B deu ruído).
- Linha de fps no barco: frame ≈ preparing (~20 ms) + **copying back ~10 ms** (caminho crítico).
  Linha "landing per frame": "merging what was fetched" ~4–5,6 ms de parede (~18 ms nas 4 threads),
  `safecopy::merge` (asm `victory_safe_merge`, compara 32 B e grava só os dwords que mudaram).
- Métrica robusta à cena: ms de merge por MB pousado (script `landstats.ps1` no scratchpad).
  Base 4 threads (`172307`, `161742`, `155928`): **0,155–0,158 ms/MB**; copying back 9,9–10,5 ms.
- **Medido — sem ganho, fica 4:** `LAND_THREADS=6` (`run-20261127-173152`) 0,154 ms/MB, 31,0 ms/frame;
  `=8` (`-173917`) 0,146 ms/MB, 31,0 ms/frame; base 4 threads 0,155–0,158, 30,5–32,6 ms. O merge quase
  não escala com threads (limite de memória/latência/aberturas de guard, não de núcleos).
- **Achado mais importante:** na cutscene do barco (cena do `measure.ps1`) a linha "the card's clock"
  diz **placa ~98% ocupada** ("nothing of ours queued 0,9 ms") e a thread do pouso fica ~17 ms/frame
  ociosa esperando a placa: **ali o limite é a GPU**, não a CPU. O pouso roda ao lado do envio (não soma
  no frame). Em ação (relato do usuário, 4,5–6,3k draws) o limite é a CPU (`victory-submit` ~40 ms):
  medir ação exige o usuário jogando; a cena automática não serve para isso.
- **GPU no barco (`run-20261127-174736.log`, `VICTORY_GPU_TIMING=1;VICTORY_D3D12_DRED=1`, 10 fps por
  serializar listas):** comandos com nota somam **~19,9 ms/frame** de placa: indirect 10,4 ms (3.447),
  dispatch 6,6 (1.174), *alias copy* (nosso) 1,1 (85), draw 1,0, mesh 0,6, copy 0,1. O que não tem nota
  são as listas nossas (passes das cópias na placa, preludes). Linha "host copies in the card's memory":
  **79 MB/frame enviados à placa em ~1.330 faixas e 14.064 pedaços comparados na placa** (~900 MB lidos/
  frame só para achar o que os shaders escreveram), 570 buscados de volta (27 MB), 29 esperas (4,4 ms).
  Estimativa: ~3–6 ms de placa nossos. **Próximo alvo de GPU:** comparar menos pedaços (só os que algum
  dispatch/draw pode ter escrito) e enviar menos (79 MB/frame). Mudança de projeto; medir antes com
  contadores por motivo de comparação.
- CPU em ação: precisa do usuário jogando + `VICTORY_REFRESH_SPLIT=1`.

### Glitches visuais (deformações que vêm e voltam) — em andamento (27/11, pedido do usuário)
- Conhecido no README: "Stretched bodies that jump" → `-Quality` (`RELAY=1`, `CARD_STEPS=0`), ~7 fps.
- Prints em sequência (scratchpad `burst.ps1`, 1 a cada ~0,6 s, prisão): nada visível em 64 — glitch de 1
  frame quase não cai em print. Evidência pelo log com **`VICTORY_UPCOPY_CHECK=1`** (`host/upcheck.rs`:
  compara na placa se um envio põe valor mais velho sobre palavra que a GPU escreveu):
  | rodada | chaves | checagens c/ valor velho | palavras |
  |---|---|---|---|
  | `180518` | padrão (`RELAY=2`, `CARD_STEPS=2`) | 76/226 (34%) | 5,8 M |
  | `182107` | padrão (repetição) | 95/244 (39%) | 10,1 M |
  | `182617` | `CARD_STEPS=1` | 41/240 (17%) | 1,9 M |
  | `181557` | `CARD_STEPS=0` (relay 2) | 0/234 | 0 |
  | `181045` | `RELAY=1;CARD_STEPS=0` | 0/232 | 0 |
- Ex.: buffer `0xac6160000+0x3200000` (50 MB): 163.152 palavras (floats, cara de vértice) sobrescritas
  num frame, "declared; last fetched 0 frames ago". **Causa: os card steps (estágios 1 e 2)**, não o relay.
  ~~Hipótese: card steps mandam bytes velhos.~~ **ERRADA — era defeito da sonda.** O `upcheck::note` registrava
  a página inteira nos caminhos `merge_under_writes` (2 lugares) e `take`, mas só as *runs* sobem (o
  `card_dirty`/`joined_in_place` só junta faixas que se tocam): palavras que um voo escreveu na placa e que
  nenhum envio toca eram contadas como "sobrescritas" (todas as acusadas eram "declared"). Corrigido
  (`shadow.rs`: note por run). Com a sonda certa, padrão (`run-20261127-185503`): **0/230**.
- Outros testes desta linha (sonda velha, então só servem de comparação entre si): `CARD_STEPS_FAST=0`
  39%, `FORWARD_PLACED=0;PLACED_ORDER=0` 43%. **`CARD_STEPS=0` custa 33,5 → 22,3 fps** (`183225`): não usar.
- **Buscas rasgadas (`host/torn.rs`, `VICTORY_FETCH_CHECK=1`)** — `run-20261127-190045`: de ~700–980
  pedaços buscados/frame, **5–10 desceram rasgados** (não eram o que o voo terminou; com `RELAY_COPY=1` a
  busca roda ao lado das submissões seguintes) e vieram inteiros ao rebuscar. Sem a checagem esses bytes
  ficam na memória do jogo e no lado da CPU e podem subir de volta por cima dos certos (glitch que volta
  ao normal). Custo: nenhum medido (34,3 fps / 31,1 ms). **Ligado por padrão no `play-5070.ps1`.**
  Ainda não provado que é o glitch que o usuário vê (precisa do olho dele).
- Em repouso (`UPCOPY_CHECK`), 58–80 pedaços divergem, todos de **um buffer `0xaf3f20000+0x800000`**: placa
  com dados, CPU/jogo com 0, "no shader was declared to write the buffer" → um shader escreve por view não
  declarada. Não muda com `FETCH_CHECK`. A investigar (qual shader; se o jogo lê isso na CPU).
- Outro suspeito que entrou em 27/11: `VICTORY_WAVE_LDS_LOOSE=1` (aproximação em 28 compute: partículas,
  `vfx_triangleClip`, água). Teste visual: `-Env 'VICTORY_WAVE_LDS_LOOSE=0'` (água/partículas podem sumir).
- Sonda `upcheck` corrigida (note por run) fica no código.
- **Usuário (27/11 ~19:20): com `FETCH_CHECK` as deformações pararam.** Sobra: luz que pisca "em outra cor"
  em partes da iluminação e na superfície da água, dentro de cômodos e nos rostos de poucos personagens.

### Luz/reflexo "em outra cor" (27/11, depois do FETCH_CHECK)
- Teste visual: scratchpad `visual.ps1` (abre como o usuário joga: `-SeriesX -Dlss quality`, Enter até o
  mundo, espera `-Wait` s, `burst.ps1`, fecha). Com `-Wait 75` cai na entrevista da Lucia na prisão
  (close de rosto com sombra dura): **os olhos na parte em sombra brilham lilás** (cor do céu), em várias
  tomadas (`vstill` s010–s015, s024–s026, s048–s058). A pele faz sombra certa (shadow map); o olho não.
- **Não é** `WAVE_LDS_LOOSE` (`=0`: igual) nem a lista `rt_off_hashes` (`-RayTracing`: igual).
- Causa provável: os reflexos especulares do título (`sr_tracing:*`: `CS_RayPrePass_*_SSR` → raios em
  tela; o que falha vai para `CS_RaytraceVBuffer_*` contra a BVH, que com `VICTORY_BVH_MISS=1` sempre
  erra → `sr_tracing:CS_RayMiss` põe a sonda do céu; depois `sr_denoising:CS_TemporalResolve*/Upscale*`).
  Dentro de casa o reflexo vira céu: olho lilás; na água alterna entre o SSR (árvores) e o céu (pisca de
  cor). O `ambient.rs` (estimativa da luz da cena) só cobre a luz **difusa** (`CS_ScreenProbes_TemporalResolve`).
- Captura (`VICTORY_CAPTURE=<pasta>;VICTORY_CAPTURE_WORLD=1;VICTORY_CAPTURE_WORLD_ALSO=1700`,
  `run-20261127-194446`, `frame-8921-ops.txt`; nomes dos shaders por hash com `translate --list` +
  `VICTORY_TRANSLATE_ONLY`): em cada lista `CS_RayMiss` grava o céu na imagem de reflexo de meia
  resolução (640x360 R11G11B10, tabela 1 + 104) e **logo depois** `CS_ResolveScreenSpace` grava por cima
  o que o SSR achou (mesma imagem, 1 + 128). O `CS_DeferredFallbacks*_SkyProbe` (antes, na mesma lista)
  também põe céu nela. Depois `sr_denoising` sobe para 1280x720 (R9G9B9E5 em R32_UINT).
- **Correção: `Role::Miss` no `ambient.rs` (`VICTORY_AMBIENT_MISS=<múltiplo>`, desligado sem a chave).**
  Depois de cada `CS_RayMiss` (despacho indireto: gancho novo no fim de `execute_indirect`, só para esse
  papel), limita a imagem a N× a estimativa da luz em volta (grade 160x90 `points` + 20% da média lenta).
  Os acertos de tela vêm depois e não são tocados.
  `run-20261127-195648` (`MISS=2`): **olhos na sombra escuros e naturais, íris visível no olho
  iluminado** (`eyes-compare.png`: antes/depois). Cenas externas iguais. FPS em regime igual (45–47 nas
  leituras estáveis; as médias diferem só pelas cargas de troca de cena).
- **Água: faixas escuras retangulares que mudam de lugar a cada frame** (cena do barco, `visual.ps1
  -Wait 140`, `run-20261127-200221`). `MISS=2` não mexe nelas. Com `WAVE_LDS_LOOSE=0` somem, mas a água
  fica escura sem a cor turquesa (o programa não roda). Causa:
  `water_shading:CS_TransmissionVolumetrics_Tiled` (+`_LocalLights`, `Submerged`) traduzido como "local
  waves (APPROXIMATE)" (cada meia-wave com sua redução/LDS).
  Com `VICTORY_WAVE_WIDE=1` os três saem na forma **exata** "wave-wide branches" (validados, pipeline
  criado). Mas o `WAVE_WIDE` global segue desligado (derrubou a placa em `ptfx_CS_lightAtlas_*`).
  **Novo `VICTORY_WAVE_WIDE_FOR=<nomes>`** (`emit/mod.rs wide_for`, procura o nome nas partes do
  container; entra na chave do cache): forma larga só para os programas nomeados. Offline:
  `=CS_TransmissionVolumetrics` → os 3 da água exatos, os outros 5 do LDS solto iguais.
- **Mas a forma exata não tirou as manchas** (`run-20261127-202356`, `WIDE_FOR=CS_TransmissionVolumetrics`,
  sem queda da placa): a volumetria não é a causa (com `LOOSE=0` a água inteira fica escura e esconde as
  manchas). **`-Quality` (RELAY=1, CARD_STEPS=0) também tem as manchas** (`run-20261127-203236`): não é
  sincronia. Os descartes por frame são só RT pulado + construtor da BVH (nenhum motivo de água). Forma das
  manchas: remendos quadrados no mundo (de lado viram faixas horizontais), mais escuros, como **buracos na
  malha da água** mostrando o fundo. Próximo: captura (`VICTORY_CAPTURE`) na cena do barco e seguir
  `water_tessellation`/`water_micro_geom_renderer` (`CS_CullWaterPatches*` sai "without skips", exato).
  `VICTORY_WAVE_WIDE_FOR` fica no código, desligado por padrão.
- Captura na cena do barco (`cap2`, `VICTORY_CAPTURE_WORLD_ALSO=3300,3700,4100`, frames 11006/11406 com
  as faixas): a malha da água é feita numa lista só: `water_micro_geom_renderer:CS_ClearWaterPatches` →
  `CS_GenerateWaterPatchWritingJobs_WithLODStitching` (304 grupos) → `CS_ExecuteWaterPatchWritingJobs_*`
  (indireto) → `CS_ClearWaterPatches` → `CS_CullWaterPatchesUsingCalmingInfo` (indireto) → draw indireto
  `VS_RasterizeWaterIndirectHW_WithLODStitching + PS_RasterizeWaterIndirectHW_DepthOffset`; depois
  `VS_WaterResolveTiled + PS_ResolveWaterSurface`. **`VICTORY_INDIRECT_BATCH=1` não tira as faixas**
  (`run-20261127-204524`). Ainda a testar: `INDIRECT_BATCH=0;INDIRECT_WINDOW=0`; trocar o resultado do
  `CullWaterPatches` (sem cull) para ver se os buracos são remendos cortados; ver se são buracos mesmo
  (fundo) ou tiles do `PS_ResolveWaterSurface`.
- Mais testes (27/11 ~21h), todos **sem efeito nas faixas**:
  - `VICTORY_WAVE_WIDE_FOR=CS_Tiling_Generate` (`run-20261127-205821`). O
    `sr_tracing:CS_Tiling_Generate_Water` (80x45, blocos de 16x16) gera os argumentos do
    `VS_WaterResolveTiled + PS_ResolveWaterSurface`; saía "local waves (idiom)".
  - `=CS_Tiling_Generate,CS_CullWaterPatches,CS_GenerateWaterPatch` (`run-20261127-210821`): os 6
    programas da malha na forma larga, validados.
  - O `wide_for` agora vem **antes** das formas "without early-outs/skips" e "local waves" (os nomeados
    vão direto à forma larga). Segue desligado por padrão.
- O que se sabe das faixas: o tamanho cresce para baixo da tela, como quadrados no plano da água em
  perspectiva. Por dentro, verde-escuro com textura (o fundo/volume sem a superfície). São **buracos na
  superfície**, que mudam a cada frame.
- Frame gravado (`VICTORY_RECORD=C:\gta6\rec-water` + arquivo `go`, scratchpad `record.ps1`):
  `C:\gta6\rec-water\capture-1` (5,9 GB, `frame-0.png` mostra os buracos). **O `victory replay` trava a
  placa (0x887A0006) até com `--only 0`** (`--no-restore` igual). A rodada com `--buffers vram` não
  terminou em 10 min e o processo ficou preso no driver. As notas dizem `Barrier is not recorded (102
  times)`. Replay inútil para esta captura até alguém achar por que trava.
- Também descartado: o corte de argumentos indiretos (0 registros vazios por orçamento; maior pedido
  2754 grupos).
- Hipóteses ainda não testadas: os 29 pipelines de método não implementado (se algum é da água); a
  `water_tessellation` (subdivisão/cola dos remendos, `CS_PostSubdivision_*`); ver se acontece no fork
  AMD (o README dele cita "flicker of far plants outdoors", talvez seja a mesma família).
- `VICTORY_AMBIENT_MISS=2` **ligado por padrão no `play-5070.ps1`**.
- Visto de passagem: com `LDS_LOOSE=0` (retradução do cache) a camisa havaiana saiu em blocos
  arco-íris (o mesmo de antes, linha ~83), nas outras rodadas não. Streaming/textura, não mexido.

### Performance (27/11 ~21:30, usuário: "vai pra performance"; a água fica com o Antigravity)
- Cutscene do barco (`run-20261127-200743`, scratchpad `prep.py`/`faults.py` tabelam o log): nos
  trechos leves a placa está ~98% ocupada (limite GPU, ~45 fps). **As quedas grandes (5–16 fps) são
  todas de CPU, nas cópias da memória do jogo para as nossas cópias (refreshes)**, que ficam 6x mais
  lentas no mesmo volume: ~9 GB/s nos frames bons (43 MB em 5 ms), **1,0–1,5 GB/s nos ruins** (115 MB em
  80–110 ms). Acontecem nos cortes de cena (dados novos).
- Memória no mesmo tempo: 26–29 GB privados, só 21–25 GB na RAM (4–5 GB fora), **1–4 GB livres e
  0,6–3,4 GB de commit sobrando**; paginação automática (6,4 GB, pico de uso 4,8 GB). Hipótese:
  **paginação** (cópia tocando página que foi para o disco) e/ou crescimento do arquivo de paginação.
  As falhas de página que o log conta não batem 1:1 com as quedas: falta medir as falhas "duras"
  (`\Memory\Pages Input/sec`) junto do fps.
- Quem ocupa: cópias da memória do jogo 3,9 GB (2,98 GB "janelas fora de buffers", grade de 4 MB, só
  2,1 GB delas já copiados), texturas ~3,6 GB, alocações nossas 2,9 GB (1,3 M blocos), memória do PC
  compartilhada com a placa 5,1 GB, o resto é a memória do próprio jogo.
- Com o jogo fechado o commit do sistema estava em 16 GB, por causa de um `victory.exe` do replay preso
  no driver (não morre com taskkill). **Precisa reiniciar o PC** antes de medir.
- Próximo: depois do reboot, rodada do barco com contadores do Windows a cada segundo (hard faults,
  memória disponível, commit) para confirmar. Se for paginação: reduzir memória (janelas fora de buffers
  numa grade menor, CPU side das cópias de buffers que a CPU não toca) e pedir paginação fixa.
  Também já existe `-SmoothMotion` (geração de quadros do driver) como opção do usuário.

## 2026-11-30: quedas de fps no barco × memória do Windows (em andamento)
- **Regra nova do usuário:** não reiniciar o PC nem fechar nada por conta própria; **Tailscale nunca
  fecha**. Só pode abrir/fechar `victory.exe`/`victory_sm.exe`. Se algo exigir reboot, avisar o usuário.
- PC reiniciado pelo usuário (sem o `victory.exe` preso); paginação automática agora 7,9 GB.
- Ferramenta: `drops.ps1` (scratchpad da sessão; cópia da ideia: abre como o usuário joga
  `-SeriesX -Dlss quality`, Enter até o mundo, amostra a cada 1 s via CIM
  `Win32_PerfRawData_PerfOS_Memory` — os nomes de contador do `Get-Counter` são em pt-BR e falham —
  faltas duras/s, leituras, faltas/s, MB livres, commit, WS/privada do jogo, WS do "Memory Compression").
  `join.py` cruza com as linhas de fps do log; `summary.py` resume (fps média/harmônica, nº de relatórios
  < 20 e < 10 fps, buffers criados/s, esperas de `MakeResident`/mapeamento por segundo).
- **Base `run-20261130-084102`** (300 s de barco): fps média 26,5, harmônica 20,1, 13 relatórios < 20,
  5 < 10, pior 3,4. Paginação dura alta (10–60k páginas/s) em parte das quedas, **mas a pior (3,4 fps,
  cópias 272 ms para 57 MB = 0,2 GB/s) teve ~0 falta dura**. Privada 27–28 GB, WS 20–23 GB, 1–4 GB livres,
  commit 44–48 GB. Hipótese: páginas na compressão de memória (falta "leve" que descomprime).
- Achado lateral: **~710 buffers de placa/s (64 KB, "bytes between copies" do `place.rs`, um por cópia no
  lugar) + ~100 buffers compartilhados/s (`HostList::upload`, um por cópia)**, cada um com
  `MakeResident` + espera de mapeamento (`host.rs resident/mapped`): 228 + 135 ms/s de espera, pior 472 ms.
- **`VICTORY_BETWEEN_POOL=1` (`run-20261130-085043`):** buffers de placa 709 → 32/s, esperas 363 → 82 ms/s;
  **fps igual** (26,5, mesmas quedas). Não é a causa das quedas. Fica desligado (sem ganho de fps).
- **`VICTORY_WINDOW_KB=256;VICTORY_WINDOW_TAILS=1` (`run-20261130-085839`): PIOR, descartado.** Janelas
  3,0 → 2,2 GB, mas privada igual (~27,8 GB) e fps média 26,5 → 22,1 (22 relatórios < 20), cópias 19 → 26 ms,
  buffers compartilhados 101 → 160/s.
- Compressão de memória pequena (WS do "Memory Compression" 0,2–0,4 GB): o que sai da RAM vai para o
  arquivo de paginação (auto, 7,9 GB em repouso, cresce na rodada; commit chega a 48 GB).
- Outros programas do PC somam pouco (~7 GB em uso com o jogo fechado; 24,8 GB livres). O usuário sugeriu
  o botão de otimizar RAM do **PC Manager** antes de cada rodada (nunca durante: tiraria a memória do jogo);
  o acesso por computer-use foi recusado no diálogo; ganho esperado só 1–2 GB.
- VRAM no barco: 9,6 de 11,1 GB; memória do PC usada pela placa 4,8 GB. `WINDOWS_BAR_MB=2048` já ligado,
  mas só põe janela na VRAM abaixo de 80% do orçamento (a placa fica em ~86%).
- Scripts: `scripts\drops.ps1` (no repo); `join.py`, `summary.py`, `maps.py` em `logs\tools\` (git-ignorado:
  a política do repo não aceita .py); CSVs em
  `logs\drops\` (git-ignorado).
- **`VICTORY_RESIDENCY=1` (`run-20261130-090730`): −2 GB de privada (28,0 → 26,0 GB), fps sem ganho** (média
  26,5 → 25,1, harmônica 20,1 → 18,7, mesmas quedas; buffers de upload 0,5 → 40/s). Print ok (texturas
  certas). Fica desligada.
- Pista da pior queda da base (11:44:33, 3,4 fps, cópias 272 ms): no mesmo frame texturas 80 ms, a maior
  parte "esperando a memória do jogo parar de ser remapeada" (`watch::MAPPING`, `RwLock`: o jogo pega para
  escrever em `XMemMapPhysicalPages`/unmap em `victory-hle xmem.rs`; nossas leituras pegam para ler).
  Suspeita: comboio da trava (leitura longa → remapeamento espera → todas as leituras esperam).
- **Diagnóstico `run-20261130-091512` (`VICTORY_REFRESH_SPLIT=1;VICTORY_DSTORAGE_LOG=logs\drops\stream1.log`,
  cruzado por `logs\tools\maps.py`):** o jogo chama `XMemMapPhysicalPages` **uma página por chamada**, 2–20 mil
  chamadas a cada 5 s, cada uma com unmap + map do Windows. Nos trechos bons (43–46 fps) o unmap custa
  ~0,01 ms e o map ~0,004 ms; **nos ruins (5–11 fps) 0,15–0,2 ms e 0,08 ms (15–20× mais lentos)**, somando
  1,3–2,9 s de mapeamento a cada 5 s. No mesmo frame nosso "asking the write watch" sobe de ~4 para 15–29 ms
  e as texturas esperam 100–350 ms pela trava `MAPPING`. Leitura: tudo que usa o gerenciador de memória do
  processo fica lento junto (travas do espaço de endereço / working set, com o Windows tirando páginas do
  jogo e nós fazendo GetWriteWatch/VirtualProtect).
- **Nova chave `VICTORY_WORKING_SET_MIN_GB=<n>`** (`victory-hle runtime.rs kept_in_memory`, desligada sem a
  chave): `SetProcessWorkingSetSizeEx` com mínimo suave de n GiB (máximo = RAM do PC, suave), para o Windows
  tirar páginas de outros processos e da lista standby antes das do jogo. Log "working-set minimum of the
  process". Feature `Win32_System_SystemInformation` adicionada ao `victory-hle`.
  **Medido `=22` (`run-20261130-092522`): PIOR** (média 23,9, harmônica 13,9, 9 relatórios < 10 fps); o WS
  ficou em ~22 GB de qualquer jeito. Fica desligada.
- **Somas do log de stream (261 s, `stream1.log`):** `XMemMapPhysicalPages` do jogo 428 mil chamadas / 33,5 s;
  **cópias de mapeamento de página da GPU (`map_alias`/`map_aliases`, fila `CopyPageMappingsBatchX`) 405 mil
  chamadas / 93,4 s** (~360 ms de thread por segundo de jogo); syscalls unmap 504 mil / 42 s, map 573 mil / 27 s.
  O próprio `xmem.rs` documenta: map/unmap esperam a mesma trava das mudanças de proteção, que nossos guards
  fazem ~100 mil/s; bench do autor: 1 thread 1.500 páginas/s, 8 threads 30.000.
- `play.ps1` força **`VICTORY_MAP_THREADS=1`** (veio do fork AMD: "16 threads: nenhuma página a mais, quadros
  mais longos", `docs/findings.md`); o padrão do código é 8; `auto` = 1 em repouso e largo quando o jogo
  faz streaming. Nunca medido neste PC.
- **`VICTORY_MAP_THREADS=8` (`run-20261130-093344`, `stream-mt8.log`): PIOR.** Tempo de parede dos mapeamentos
  caiu (cópias de mapeamento da GPU 93 → 42 s), mas as syscalls somadas nas threads explodiram (unmap 42 → 258 s,
  map 27 → 161 s: disputa pela trava) e veio o pior engasgo do dia (frame de 1,4 s, 0,7 fps; harmônica 19,4 →
  12,3). Fica 1, como no fork AMD.
- **Nova chave `VICTORY_MAP_SAME=skip`** (`xmem.rs skip_same`, desligada sem a chave): mudança de mapeamento
  que mostraria em cada página o que ela já mostra é pulada (sem unmap/map, sem aviso ao lado da GPU) nos três
  caminhos (`XMemMapPhysicalPages`, `map_alias`, `change` dos grupos). `Physical::shows`. Contagem sempre que o
  log de stream está ligado: linha `M` ganhou 2 campos no fim (páginas pedidas, páginas que já mostravam o
  pedido). **Medido (`run-20261130-094225`, `stream-same.log`): 694 mil páginas pedidas, ZERO já mostravam o
  pedido** — o jogo e a GPU nunca remapeiam a mesma página no mesmo lugar. Código retirado (commit seguinte).
- O pior frame varia muito entre rodadas iguais (base 3,4 fps; diagnóstico 4,9; `MAP_SAME` 0,8; `MAP_THREADS=8`
  0,7): comparar pela média, harmônica e nº de relatórios < 20/< 10, não pelo pior.
- **Próximo (usuário aprovou em 30/11):** juntar o `nvidia/main` novo (trustno1-coder/VIctory-NVIDIA: 2.585
  commits desde 25/11; PRs de write watch dividido, recusas do kernel lembradas por 64 frames, ask-once numa
  passada, refresh, cópias pequenas em paralelo, fila de remapeamento, XMem com 8 GiB de folga, geração de
  quadros 2–6×, menu F1). Worktree `C:\gta6\VIctory-merge`, branch `merge-nvidia-1130`. `git merge
  --no-commit nvidia/main`: **54 arquivos, 403 trechos em conflito** (host.rs 51, lower.rs 36, shadow.rs 32,
  descriptor/host.rs 26, draw.rs 22, descriptor.rs 21...). Das nossas chaves de desempenho, só DLSS,
  PORT_DESCRIPTORS/JOURNAL, FETCH_CHECK, DPI_AWARE, FRAME_INTERVAL_MS, FORWARD_PLACED e RESIDENCY existem lá;
  POOL_SCRATCH, WATCH_FAST, ALLOC_CACHE, ASK_RANGE, HEAP_SYNC_FAST/FINE, WIDE_BATCH, SEND_FAST, SUBMIT_TRIM,
  CARD_STEPS_FAST, WAVE_LDS_LOOSE, SHAPE_NORM, AMBIENT_MISS, WINDOW_FULL, PRELUDE_TEXTURES, AMBIENT_SETTLE,
  OUTPUT são só nossas.
- **Merge inteiro abandonado; tentativa por PR.** O fork deles tem estrutura própria onde nós temos chaves
  (`heap_hooks` × nosso port 2, `RemapQueue` que não existe aqui, `ask_rest` com "pieces" × nosso `ASK_RANGE`).
  Medir o fork puro também não dá comparação justa: o launcher deles (`play-foxhound.ps1`) usa DLSS via
  Streamline (SDK baixado da NVIDIA), saída 1440p e não tem `VICTORY_OUTPUT`. Worktree limpo do fork em
  `C:\gta6\VIctory-upstream` (detached em `nvidia/main`).
- Cherry-pick (`-m 1`) dos 10 PRs de desempenho no worktree `C:\gta6\VIctory-merge` (branch `merge-nvidia-1130`):
  **entram limpo só 3**: #2834 `VICTORY_REFUSED_KEEP` (faixa recusada pelo kernel não é perguntada por 64 frames),
  #2971 (partes de páginas escritas agrupadas em cópias), #2116 `VICTORY_SMALL_COPY` (cópias < 1 KiB por SSE2,
  medido em Zen 2). Conflitam por dependerem do código deles: #2854, #2814, #2795, #2604 (watch.rs), #2530
  (shadow.rs; mesma ideia das nossas WATCH_FAST/WIDE_BATCH), #2509 (send.rs; idem SEND_FAST), #2607 (RemapQueue).
- **Os 3 medidos juntos (`run-20261130-095506`): SEM GANHO, provavelmente pior** — média 22,0 (base 25,1–26,5 em 5
  rodadas), harmônica 14,2, 21 relatórios < 20; no trecho leve (1,1–2,5k draws) a base fica em 43–48 fps e esta
  alterna 45 ↔ 9–16 com cópias de 30–80 ms. Recusas do kernel 308 → 0–16/frame, mas o tempo das consultas igual
  (2,6–3,1 ms). Não adotados; o exe do `main` foi recompilado.
- Usuário (30/11): não precisa comparar com o fork deles; seguir no nosso.
- **Hipótese atual das quedas:** o jogo mapeia ~4 mil views novas de 64 KiB/s nos cortes de cena; a memória
  remapeada fica marcada como mudada e as nossas cópias (refresh) são as primeiras a ler essas views, cada 4 KiB
  uma falta "leve" sob a trava de memória do processo (disputada pelos map/unmap do jogo e pelos nossos
  VirtualProtect). Se confirmar: ler pela view permanente da seção inteira (`Section::window` no `xmem.rs`, já
  usada pelas escritas do DirectStorage pelo mesmo motivo) em vez da view nova.
- **Sonda nova (diag, com `VICTORY_REFRESH_SPLIT=1`): `shadow::fresh`** — anota as páginas de 64 KiB mapeadas
  (`watch::title_memory_remapped`) e cronometra cada `Shadow::take` no `take_all`; linha "refresh takes per
  frame": todos / em páginas mapeadas há < 250 ms / lentos (≥ 1 ms) / lentos em páginas novas (nº, ms, MB).
- **Sonda medida (`run-20261130-101056`): hipótese das views novas DERRUBADA.** Os `take` somam 10–26 ms/frame
  (threads), quase nada em páginas recém-mapeadas, nenhum ≥ 1 ms. O que cresce nos frames ruins (8–19 fps):
  "asking the write watch" 4 → 16–30 ms, **espera da trava `GUARDS` 1,5 → 16–30 ms**, blocos re-protegidos
  ~230 → 765–1.612/frame; faltas de escrita quase iguais (147 → 166). Os `VirtualProtect` são feitos com `GUARDS`
  segura (`watch.rs guard → protect → protect_here/cover → protect_alias`).
- Linha "guards over several views of a page": **~700 mil blocos protegidos junto com as outras views da página
  (aliases das cópias de mapeamento da GPU), 3–5 mil/s nos trechos ruins, e ZERO views abertas por escrita
  através de outra view.**
- **`VICTORY_VIEW_GUARD=0` (`run-20261130-101847`, interrompida pelo usuário aos 151 s: "ta uma merda"): SEM GANHO**
  — média 22,0, harmônica 13,8, 15 de 27 relatórios < 20. Fica como está (ligada).
- Estado: nenhuma mudança de padrão hoje. Sondas novas no código, todas desligadas por padrão.

## Resumo do plano do Antigravity (fechado em 27/11)
- Fase 0 + DPI: **feito** (−1,0 a −1,4 GB privada, janela 1813x1020). Commit 42da124.
- 1A shapes: **feito** (vazamento parou; teto não é mais atingido). Commit 4123627.
- 1B preludes/allocator trim: **sem ganho** (acima). 3.1 refresh epoch: **sem ganho possível** (checagem
  é ~1,3 ms de soma). 4.5 pipelines: **premissa errada** (os draws perdidos são o RT pulado).
- Não feitos (duvidosos/grandes): mimalloc, `SKIP_PIPELINES` no release, `pool.rs` REST/SPARE,
  buffer pool, `SUBMIT_PIPE`, DLSS FG/Reflex, máscaras do DLSS, filtro de céu no ambiente.
- Pendente do usuário: paginação fixa 32–48 GB (commit livre chegou a ~350 MB na base).

### Passo 5 (pipelines ausentes) — premissa errada, deixado de lado
- Os ~110–470 draws/frame "dropped without a host pipeline" são quase todos **`skipped shader`** (lista
  `rt_off_hashes.txt`, de propósito) e "a stage of the ray-tracing structure builder, which is off"
  (`run-20261127-153217`: 333 + ~70 linhas de skipped × 10 do builder). **Não** são os 29 pipelines.
- Os 29 (`device.rs unknown_pipeline`, slots 0x1c8 ×16 e 0x218 ×13) são chamados só na carga; a descrição
  parece `[objeto (vtable title+…0a40), (ptr,tamanho)×4, …, hash 64-bit]` (pares tipo 0x948a27300/0x200).
  Implementar = engenharia reversa de API própria do Xbox; efeito visual desconhecido. Fica como ideia.

## Repositório público na conta SantosFktt (2026-11-27)

- O projeto passou a ser publicado só em **github.com/SantosFktt/VIctory-RTX5070** (fork de
  avatarmanz/VIctory-7900XTX). `origin` aponta para lá.
- README reescrito no topo com o estado de 27/11 (DLSS 4, wave32, tabela por faixa de draws,
  o que foi medido e ficou desligado); a tabela de 26/11 ficou como "Earlier measurements".
- Pedido de inclusão no PortWatch VI postado: 4lwayz/portwatch-vi#267 (2026-11-27). Acompanhar
  respostas lá; se pedirem correção, ajustar README e responder na issue.

## Compute wave64 recusados pela RTX 5070 (`0x80070057`) — corrigido offline (2026-11-27)

- **Causa confirmada:** os 8 compute recusados no jogo saíam com `WaveSize=64` (visto com
  `dxc -dumpbin`), que a NVIDIA (waves de 32) recusa no `CreateComputePipelineState`. Motivo
  comum (`VICTORY_WAVE_WHY=1`): "LDS in a group over 32, an LDS read and write in one
  lane-branch region" — nenhuma forma exata de dividir em 2 waves de 32 servia.
- **Porte Belobug (`lds_flag_region`/`VICTORY_LDS_FLAGS`, `partial_active`, `lane_uniform`,
  `with_mask_ops_on_numbers`/`MASK_ELSEWHERE`, `VICTORY_WAVE_DEEP_SKIPS`, `TRANSLATOR_VERSION`
  no cache)** aplicado no working tree, preservando `VICTORY_NAN_SCRUB`, `VICTORY_BVH_MISS`,
  `half_views`, `VICTORY_PORT_CBV`. Sozinho resolveu 1 de 8 (`sr_tracing:CS_Tiling_Generate_Opaque`).
- **Novo `VICTORY_WAVE_LDS_LOOSE=1` (LOCAL, ligado no `play-5070.ps1`)**: último recurso só para
  programas que ainda ficariam com 64 lanes num host de 32: divide em 2 waves de 32 mesmo assim
  (`lower::with_loose_lds` em `lds_meetings`), e em modo "local waves" cada meia-wave calcula sozinha
  a soma f64 (`active_f64_sum`) e o "alguma lane tem o bit" (`scc_some`). APROXIMADO: dentro do
  trecho, uma leitura de LDS pode perder a escrita da outra meia-wave.
- **Reprodução offline** (sem abrir o jogo, ~1 s):
  `VICTORY_HOST_WAVE=32 VICTORY_NAN_SCRUB=1 VICTORY_BVH_MISS=1 VICTORY_WAVE_LDS_LOOSE=1 VICTORY_WAVE_WHY=1 VICTORY_TRANSLATE_ONLY=<hashes> target\diag-zen5\victory.exe translate <game>\shaders.rpf --validate --pipelines --list --jobs 1`
  (sem `VICTORY_HOST_WAVE=32` o tradutor offline não sabe que o host é de 32 lanes).
- **Resultado offline:** 8/8 pipelines criados (água `CS_TransmissionVolumetrics_Tiled`,
  `_Tiled_LocalLights`, `...Submerged` debaixo d'água; reflexo `sr_tracing`; `alphaResolve`;
  `GpuParticleUpdate:CS_Visibility`; 2× `vfx_triangleClip`). Corpus inteiro (25.689 programas,
  `LOOSE=0` × `=1`): **exatamente 28 mudaram, todos antes recusados**; compute pipelines
  2.648 → 2.676; resta 1 recusa (`weatherParticle:CS_BeginUpdate`, E_OUTOFMEMORY, já existia).
- **Riscos:** `vfx_triangleClip:CS_CollectTriangles_Meshlets` fica com 32.900 B de groupshared
  (validador reclama de >32.768; o driver aceitou). Se a aproximação errar num laço, o teto de
  1M iterações (`LOOP_LIMIT`) evita trava mas pode deixar o dispatch caro.
- **No jogo (`logs\run-20261127-123500.log`, Series X 1080p + DLSS Quality, `diag-zen5`):**
  0 "host pipeline refused", 0 device lost em ~1 h. 6 de 8 já usados (`first bind`):
  `02384a60` (DefragHeap, antes descartado todo frame), `369cbe90`, `2da4beb3`, `2cc4c197`
  (reflexo), `5dc3b259` e `6f225b64` (água). Ainda não vistos: `926c46ba` (debaixo d'água,
  precisa mergulhar) e `6b82bc7d` (meshlets). **Usuário confirmou: água ok.** FPS:
  25,0–26,4 fps em 4,1–4,3k draws (antes 22,3–25,5 em 4,4–4,7k), 30–36 fps em 2–3,6k draws.
  Os ~330–470 draws/frame "dropped without a host pipeline (0 being made)" já existiam
  (29 "pipeline creation method that is not implemented"), não são regressão.
  1ª execução retraduz o cache (chave nova): ~2 min de carga com draws descartados.
- **FPS em ação (usuário: "em ação fica mt fraco"):** 16–22 fps em 4,5–6,3k draws; limitado por
  CPU: a `victory-submit` trabalha 40,7 ms/frame (refreshes 14,6 ms de 9.292/frame, 7.770 sem
  nada a copiar; lock `guards`: 586 esperas, 65,8 ms somados em todas as threads). Memória chega
  a 33–35 GB privados / 0,4–3 GB livres, mas sem correlação clara com as quedas de fps.
  `VICTORY_PROFILE` agora aceita `|` entre janelas (o `-Env` usa `;`); script de perfil com
  janelas de 30 s a cada 60 s abre o jogo pelo Terminal do app.
- **Crashes em `ntdll.dll+0x20191` / `+0x1ff2a` = o PERFILADOR (`VICTORY_PROFILE`), não o jogo:**
  `run-20261127-134713` e `-135200` caíram em ~4 min, ambos dentro de uma janela de perfil. Pilha
  do thread que caiu (varredura do minidump + PDB): `profile_on_schedule` → `stacks::frames_of` →
  `crash::unwind_into` → kernel32/ntdll (desenrolar a pilha de outra thread em movimento). O crash
  de 27/11 01:15 (mesmo endereço) também foi em sessão de perfil. Sem perfil, ~1 h sem crash.
  Perfil é arriscado: usar janelas curtas e poucas. Minidumps em
  `C:\gta6\victory-data\7952987A\temp\*.dmp`.
- **Perfil em ação (`logs\prof\p180.txt`, 10–25 fps, 3,8–5,5k draws), thread `victory-submit`:**
  `Host::submit` 70% (inclusivo); `shadow::wide` 23% (8% só esperando os ajudantes),
  `card_before` 10%, `take_steps` 7%, `Batch::update` 7%, `kernel_written` 6,5%,
  `Staging::refresh` 6,3%, `land::Pool::each` 5,9%, `stale_under_flights`/`merge_under_writes`
  5,2%, `HostList::reset` 4,3%, `settle` 4,2%; 18% ociosa em `Lane::serve`. Sem ponto quente
  único (mesma conclusão de 26/11): 30 fps em ação pede mudança de arquitetura ou menos draws.
- **Series S + DLSS 4 Quality (`play-5070.ps1 -Dlss quality -Build diag-zen5`, 720p→1080p,
  `run-20261127-135822.log`) × Series X + DLSS Quality (`run-20261127-123500.log`), por faixa de
  draws:** 3–4k 29,5 × 25,5 fps; 4–5k 27,4 × 22,5; 5–6k 26,1 × 19,9; 6k+ 20,6 × 15,0. Preparo da
  CPU 21–28 ms × 26–43 ms. Mesmo número de draws, CPU bem mais leve por draw no Series S.
  0 crash, 0 recusa. Usuário jogou 5 min em ação.

## DLSS 4 Super Resolution + anti-stutter de shaders (2026-11-27)

- **Ponte pura em Rust para NVIDIA DLSS 4 (`VICTORY_DLSS`)**:
  - `crates\victory-hle\src\modules\dlss.rs`: implementa `amd_fidelityfx_loader_xbox.dll` (`ffxCreateContext`, `ffxDestroyContext`, `ffxConfigure`, `ffxQuery`, `ffxDispatch`) sobre `_nvngx.dll` + `nvngx_dlss.dll` (`v310.9.16.0`, **Transformer Preset K (`11`)**). Modos: `dlaa`, `quality`, `balanced`, `performance`, `ultra-performance`; chaves extras `VICTORY_DLSS_DIR`, `VICTORY_DLSS_SCALE`, `VICTORY_DLSS_PRESET`, `VICTORY_DLSS_SHARPNESS`, `VICTORY_DLSS_JITTER_SIGN`, `VICTORY_DLSS_MV_SIGN`.
  - `crates\victory-gpu\src\external.rs` + `list\thin.rs` (`for_external` / `waiting_for_back`) + `draw.rs` (`external_compute`) + `list.rs` (`with_state`): permite que a DLL nativa da NVIDIA grave direto na command list do host entre barreiras/heaps rastreados.
  - `crates\victory-loader\src\resolution.rs` (`apply_dlss`) + `hooks.rs` + `apps\victory\src\run.rs`: fixa o seletor em `renderer=7`, desativa o bypass 1:1 e injeta a escala configurada sem conflitar com `VICTORY_RENDER_SCALE`.
  - Integrado em `scripts\play-5070.ps1` via `-Dlss <modo>` e `-DlssDir <pasta>` (pula `VICTORY_RENDER_SCALE` conflitante e força `VICTORY_OWN_UPSCALER=0`).
- **Teste ao vivo na RTX 5070 (`ngx_d3d12_parameter_vtable_and_dlss_lifecycle`)**: verificou toda a vtable MSVC x64 de `NVSDK_NGX_Parameter`, `NVSDK_NGX_D3D12_Init_Ext`, `CreateFeature(SuperSampling)` e `EvaluateFeature` com execução real na RTX 5070 (`NGX_SUCCESS = 1`, zero erros).
- **Medição ao vivo no jogo — Series X 1080p + DLSS 4 Quality (`720p -> 1080p`, Preset K, build `diag`, `logs\run-20261127-103003.log`)**:
  - **Estabilidade**: 0 erros NGX/DLSS (`formats=[10, 19, 34, 0, 0, 0, 10]`, `dlss_flags=0x4b`), 0 device loss em ~8 min de sessão.
  - **Desempenho**: **24,5–24,9 fps** em cenas médias (~5,3k draws), **27,2–27,6 fps** em câmeras mais leves (~4,1k draws), **22,0–23,7 fps** em cenas carregadas (~6,8k draws); GPU 71–93% ocupada, CPU `preparing` 22,5–30,4 ms no `diag`.
  - **Qualidade visual**: usuário confirmou bordas, texturas e cabelo nítidos e fiéis ao jogo com sinais padrão (`+1/+1`).
- **Correção anti-travamento de shaders (`VICTORY_PIPELINE_WAIT_MS=8`)**:
  - No log `run-20261127-103003.log`, `play-nvidia.ps1` forçava `VICTORY_PIPELINE_WAIT_MS=10000`, causando engasgos de 30–90 ms e até **1.192 ms (`2,7 fps`)** ao compilar os 3.412 shaders novos sob demanda. `scripts\play-5070.ps1` agora define `VICTORY_PIPELINE_WAIT_MS=8` (compilação assíncrona pelos 8 workers, mantendo `VICTORY_SCREEN_WAIT_MS=10000` para passes únicos de tela/iluminação).
- **Correção de pele arco-íris (`VICTORY_TEXTURE_NO_WAIT=0`)**: ligado como padrão em `scripts\play-5070.ps1` (eliminou os braços arco-íris no guarda em `run-20261127-105444.log` custando apenas `0,0–0,5 ms` de espera no remapeamento, mantendo **25,5–26 fps / 38,3 ms** em 5.583 draws).
- **Próximo alvo investigado (bugs gráficos de reflexão / debaixo d'água / iluminação)**:
  - Além do Ray Tracing desligado (`VICTORY_BVH_MISS=1` + `rt_off_hashes.txt`), **8 compute shaders foram recusados pela RTX 5070 (`0x80070057`)** em `run-20261127-103003.log` (`2da4beb386509b77`, `369cbe906ea72764`, `2cc4c197ee29e291`, `02384a60fda6f2d0` descartado todo frame, `6b82bc7d22016cb5`, `6f225b641c5b0708`, `5dc3b25986622949`, e `926c46bab3b86bd6` ao entrar em reflexos/água) — relacionados a shaders wave64 rodados em waves de 32 lanes; `Belobug/VIctory-Belobug-AMD` adicionou 6 passes wave64→wave32 (`VICTORY_LDS_FLAGS`, `partial_active`, `lane_uniform`, `VICTORY_WAVE_DEEP_SKIPS`, `with_mask_ops_on_numbers`) + `TRANSLATOR_VERSION` no cache de shaders.

## Agora (adaptação Belobug/VIctory-Belobug-AMD → RTX 5070 + Wave 2)

Porte sistemático de `Belobug/VIctory-Belobug-AMD` (branch `a-publier`) adaptado e medido na RTX 5070 + Ryzen 7 9800X3D + 32 GB RAM:

- **Ganhos confirmados e ligados por padrão em `scripts\play-5070.ps1`** (todos desativáveis via `-Env`):
  - **Port 2 (`VICTORY_PORT_DESCRIPTORS=1`)** (`descriptor_sites.rs`, `port_descriptors.rs`, `descriptor.rs`, `host.rs` encadeando `titlewrite::import` → `port_descriptors::import`): intercepta os 6 stores `vmovups` do heap de descritores. Heap sync caiu de **9,60 ms (218.398 slots lidos, 3,25 ms espera) → 3,44–4,03 ms (18–19k slots, 0,00 ms espera)**.
  - **Port 7 (`VICTORY_PORT_JOURNAL=1`)** (`port_journal.rs`, `descriptor.rs`, `queue/behind.rs`): inicia o heap sync já no submit do título. Espera `heaps_wait` no `victory-submit` caiu de **2,3 ms → 0,00–0,05 ms/frame**.
  - **FPS destravado (`VICTORY_FRAME_INTERVAL_MS=16.667`)** (`frame_rate.rs`, `frame.rs`): menus/vídeos rodam a **60 fps (16,7 ms)** e remove o teto de 30 fps no mundo.
  - **Resolução Series X 1080p/1440p (`VICTORY_OUTPUT=1920x1080` / `2560x1440`)** (`resolution.rs`, patches `+0x224352b` e `+0x247af25`, preservando `hooks.rs` para `VICTORY_RENDER_SCALE`): desbloqueia o perfil **Series X** em 1080p de saída (antes ~7 fps / 133 ms em 4K):
    - **Series X 1080p nativo** (`-SeriesX -Resolution 1080`): **22,5–23 fps (44,3 ms)**, 4.988 draws, nitidez drasticamente superior ao Series S 720p (+125% pixels + LOD/iluminação Series X, 1 plano).
    - **Series X 810p→1080p** (`-SeriesX`, padrão do `-SeriesX`): **25 fps (40,2 ms)**, +26% pixels sobre 720p + qualidade Series X.
    - **Series S 720p** (padrão do `play-5070.ps1`): **28,4–29 fps (34,6–35,2 ms)**, submit CPU caiu de **31,4 ms → 22,8–24,5 ms** (-7 a -8,6 ms CPU; GPU 88% ocupada, agora limitado pela GPU em ~31 ms).
  - **Correções gráficas (Wave 2)**:
    - **Prelude Texture Upload (`VICTORY_PRELUDE_TEXTURES=1`, padrão ON)** (`texture.rs`, `host.rs`): grava `CopyTextureRegion` no prelude após `staging.refresh()`, eliminando atraso de 1 frame em texturas, flicker/ghosting de cores em vídeos Bink (preservando `VICTORY_VIDEO_HOT_FRAMES=1024`) e corridas com `VICTORY_JOIN_PARTS`.
    - **Ambient Settle (`VICTORY_AMBIENT_SETTLE=250,3`, padrão ON)** (`ambient.rs`): adaptação suave em tempo real (exp) ao entrar/sair de ambientes internos + filtro de probes magenta corrompidos + suporte a `fresh` clamp, preservando `VICTORY_AMBIENT_MOST=2` e `VICTORY_AMBIENT_AIR=1.5`.
  - **Proteção de RAM em 32 GB (`VICTORY_RESIDENCY=1`, opcional via `-Env`)** (`residency.rs`, `pool.rs`, `draw.rs`, `host.rs`, `texture.rs`, `resource.rs`): reduziu RAM privada em **~2,7–3,1 GB** em Series X 1080p (`28,7 → 25,5 GB`, chegando a 25,8–26 fps / 38,7 ms em 810p→1080p). Mantida **desligada por padrão** porque com o pagefile automático de 2 GB do Windows o commit livre cai abaixo de 1 GiB (992 MB no Exp 6), fazendo `allow_staging_growth` adiar texturas de personagem (triângulos pretos na camisa) e gerar churn de buffers de upload; ligar com `-Env 'VICTORY_RESIDENCY=1'` após aumentar o pagefile para 32–48 GB no SSD.
- **Testado e mantido DESLIGADO por padrão na RTX 5070 (diferença AMD × NVIDIA)**:
  - **Port 1 (`VICTORY_PORT_CONSTANTS=1`) + Port 5 (`VICTORY_PORT_CBV=1`)** (`xmem.rs` `arrange`, `port.rs`, `port_cbv.rs`): implementados e funcionando (abriu 185 MB in-place via `OpenExistingHeapFromAddress1` e cortou submit CPU para ~18,7 ms), **mas na RTX 5070 discreta via PCIe a GPU subiu de ~28 ms → 114 ms (9 fps, 99% GPU)** porque todas as leituras do heap 32-bit atravessaram PCIe em vez de GDDR7 (na RX 7900 XTX o cache L3 de 96 MB amortecia; explica o relato de 532 ms na RTX 3090 no README do Belobug). Mantidos disponíveis via chave, desligados por padrão.
  - **Async Copy Queue (`VICTORY_UP_QUEUE=1`)** (`host/upq.rs`): testado no Exp 5 (`11,5 submissões, 36,8 MB/frame`), aumentou `copies in card memory` de 5,8 → 6,5 ms e reduziu GPU busy de 88% → 81% na RTX 5070. Mantido opcional, desligado por padrão.

## Histórico anterior (2026-11-26)

- **Espera CPU↔GPU: resolvida** (o usuário aprovou atacar). No GitHub (8f5a989):
  - Diagnóstico (`card_steps.rs`, `note_behind`, linha de log "refused behind a copy at
    its place"): 0,8 submissões/frame recusadas; ~5 fills/frame leem o que uma cópia
    "no lugar" escreveu, **todos inteiros dentro dela e com deslocamento 0** (metade na
    mesma lista, metade em listas posteriores). Hipótese confirmada.
  - **`VICTORY_FORWARD_PLACED=1`** (desligada por padrão; aceita `VICTORY_AB`):
    `place.rs` `place_copy` grava a cópia também num buffer próprio (`between`, 64 KB,
    estado VERTEX_AND_CONSTANT_BUFFER) e guarda em `Placed::forward`. Em
    `card_steps.rs` `does_of`, um fill com `FillTo::Slot` cujo último escritor da CPU
    (Copy/Placed/Run) é uma cópia no lugar que o contém inteiro, a múltiplo de 256 bytes,
    vira `Does::Forward`: o `plan` o ignora; `take_steps` aponta o slot para o buffer da
    cópia (`descriptor::constant_slot`) e põe o passo em `Taken.steps` (a CPU pula).
    Contador no log: "fills read a copy at its place's own buffer".
  - Rodada O (A/B só `FORWARD_PLACED`): encaminha ~14 fills/frame nas fases ligadas
    (57,5 × 60,1 ms), mas 0,8 submissões/frame continuam recusadas: com todos os fills
    de trás já encaminhados ("fills behind … 0.00"), quem recusa é a regra padrão do
    `plan` (sem `PLACED_ORDER`, qualquer passo que leia o destino recusa, inclusive
    fills *antes* da cópia: o jogo reusa o mesmo endereço do anel a cada frame).
  - Rodada P (`FORWARD_PLACED=1` fixo): 17,5 fps, recusas 0,78 → 0,53-0,63/frame,
    imagem igual (print ok).
  - **Rodada Q (A/B das 4 combinações, mesma partida): as duas juntas resolvem.**
    Médias: nenhuma 58,6 ms (mediana 58,6); só PLACED_ORDER 59,8; só FORWARD 58,0;
    **as duas 55,3 ms (mediana 53,5)**. Nas fases com as duas: **0 submissões recusadas**,
    espera "title memory read" **0,0 ms** (era 20-33). Sobra uma espera nova e menor:
    "lists in the air" 5-9 ms/frame (a CPU agora corre à frente; o próximo limite é
    outro: GPU ~27 ms, thread de envio ~30 ms de trabalho, pouso/relay ~18 ms).
  - Feito: estado do buffer encaminhado = VERTEX_AND_CONSTANT_BUFFER |
    NON_PIXEL_SHADER_RESOURCE | PIXEL_SHADER_RESOURCE (a SRV "gêmea" do `constant_at`).
    `cargo test -p victory-gpu --features diagnostics card_steps`: 8 ok, 1 ignorado.
  - Feito: `play-5070.ps1` liga `VICTORY_FORWARD_PLACED=1` e `VICTORY_PLACED_ORDER=1`
    por padrão (`-Env '...=0'` desliga).
  - Rodada R (padrões novos, mesma cena da J): **18,1 fps** (mediana 17,8), 55,3 ms;
    0 recusas, "title memory read" 0,0; imagem ok. Commit 8f5a989, enviado ao GitHub (12:05).
  - Se aparecer problema (imagem quebrada / device lost): desligar com
    `-Env 'VICTORY_FORWARD_PLACED=0;VICTORY_PLACED_ORDER=0'`.

- `main` (= `nvidia-merge`, o fork VIctory-NVIDIA juntado) **enviado para o GitHub**
  (`origin/main`, 2026-11-26 ~11:00, com aprovação do usuário). Cada push novo ainda pede o ok do usuário.
- README com o hardware real e as medições: feito (commit 75592a6).
- Rodadas longas J/K/L: feitas (tabela abaixo).
- Rodadas M/N (`VICTORY_PLACED_ORDER`): feitas, sem ganho (ver "Gargalo atual").
- Antes disto: parado para o usuário decidir padrão 540p × 720p
  (ainda em aberto).
- **Teste exploratório `VICTORY_LAND_THREADS=8` (11:46-11:51): inconclusivo, não mudar padrão.**
  O modo de 8 threads funcionou e a imagem chegou a 4.477 draws/frame; a amostra final
  ficou em 51,0 ms (19,6 fps), cópia de volta 16,7 ms, espera por listas no ar 2,2 ms,
  landing merge 5,58 ms (27,57 ms agregados nos threads). Porém a cena estava progredindo /
  streaming, com variação de draws e cargas; não é comparação A/B confiável com 4 threads.
  Na primeira tentativa (4 threads, 11:42), o jogo avançou para área de carregamento/menu
  e a medição foi descartada. Próxima ação: repetir A/B com a mesma cena parada, ou fazer
  `VICTORY_AB` nas opções 4/8 se suportado para `LAND_THREADS`; não inferir ganho de fps.
  Build diag existente e testes `cargo test --locked -p victory-gpu --features diagnostics land::`
  passaram: 7 ok, 1 ignored. Jogo ainda aberto após o teste: fechar normalmente quando usuário
  terminar, não interromper uma sessão em andamento.
- Meta adicionada pelo usuário: continuar até **30 fps sustentados com imagem nítida**.
  Não declarar sucesso com a tela de loading: nela o contador mostra 30 fps, mas só 9-11
  draws/frame. A cena de jogo atual chegou a ~19 fps e 4.4-4.6k draws; print em
  `%TEMP%\victory-shot.png` confirma que o render está ativo, embora esteja suave/embaçado.
- A/B `VICTORY_HEAP_PASS_ASIDE` terminou: fases ligadas e desligadas variaram 51-53 ms,
  sem ganho reproduzível; não alterar padrão. Em sessão posterior, AB começou no menu e passou
  por cutscene/loading com draws baixos; esses dados não servem para otimização. Não continuar
  automaticamente apertando Enter: pode avançar a cena e destruir a condição experimental.
- Em seguida, alterei a chave local `VICTORY_AB` para testar em ciclo completo
  `VICTORY_HEAP_PASS_ASIDE` + `VICTORY_LAND_THREADS`; build diag já existe. Mas o jogo atual
  foi iniciado antes dessa alteração, então o A/B de threads não será aplicado nessa sessão.
  Precisa reabrir para valer; não matei o processo. A fase 13 inicial da execução anterior
  (30 fps, 11 draws) era tela inicial e foi descartada, não sucesso. Em gameplay real: ~19 fps,
  4.4k draws e ~52 ms. O print mostra imagem de gameplay, ainda suave; falta comparar resolução.
- **Sessão atual (12:24, usuário explicou: apertar A ao abrir e aguardar):** envio automático do
  primeiro A não chegou; com `scripts\shot.ps1 -Enter 1` (Enter mapeia A) a cena avançou para
  cutscene/prologue e ~5.0k draws. Captura atual mostra a cena de trás da personagem com o título
  “PROLOGUE”; game real, não loading, mas 14 fps / 70 ms. Log `logs\run-20261126-122447.log`.
  Inicializada com `-Resolution 720`; 720p ainda não foi medido em janela estável. A opção A/B não
  entrou para este launch. Mantive a janela aberta.
- Build release passou, mas não foi usado porque descarta diagnósticos, incluindo a lista de
  shaders ray tracing a pular. Build diag passou também.
- Na rodada M a janela do jogo foi fechada às 10:24:53 ("window closed" no log, sem crash):
  provavelmente pelo usuário. Se fechar no meio, a rodada perde os dados.

## O PC

Ryzen 7 9800X3D (Zen 5, 8 núcleos / 16 threads, um CCD), RTX 5070 12 GB (driver 621.40,
waves de 32), 32 GB DDR5-6000, Windows 11 Pro 25H2 (26200). O único monitor ativo é um
**display virtual** 1920x1080 a 125 % (a janela do jogo fica em 1450x816). Arquivo de
paginação: automático, 2 GB (pouco: ver abaixo).

## Onde está tudo

- Repositório: `C:\gta6\VIctory-RTX5070` (Rust, D3D12). `origin` =
  github.com/SantosFktt/VIctory-RTX5070 (conta pública do projeto; a única logada no `gh`).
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
- **Pedido do usuário:** ao terminar de analisar uma rodada, **sempre feche o jogo**
  (`Get-Process victory,victory_sm | Stop-Process -Force`): o `measure.ps1` deixa o jogo aberto.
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

## Sessão 13:00-13:55 (perfil de CPU, A/B na mesma partida, prólogo ~4,4k draws)

Todos sem ganho fora do ruído (fases de 30 s, ~51-54 ms com e sem):
- `VICTORY_WIDE_SPIN` (agora aceita `VICTORY_AB`: 50 µs × 0).
- `VICTORY_LATE_WAIT_LISTS=512`.
- `VICTORY_BETWEEN_POOL=1` (novo, `host/place.rs`): reaproveita os buffers "between"
  em vez de criar um committed + MakeResident por cópia. Tira ~12 % das amostras das threads
  de lista, mas elas não limitam o frame.
- `VICTORY_LAND_ASIDE=1` (novo, `host.rs`): o reset das listas pousadas vai para a thread
  auxiliar.
- `VICTORY_WIDE_THREADS=N` (novo, `shadow.rs`): ainda não medido.
Perfil (`VICTORY_PROFILE=230,260,5,<arquivo>` + `scripts\profile-report.ps1`, que resolve
símbolos pelo PDB): o processo gasta ~400 ms de CPU por frame de 50 ms (≈8 núcleos).
Threads de lista: 40 % ociosas. A thread de envio: 17 % ociosa esperando trabalho.
As threads do jogo passam 87 % em espera do sistema. **Conclusão:** nenhum ponto quente
único; o frame é uma cadeia em série jogo → tradução → envio → pouso. Para chegar a 30 fps
é preciso mudar a arquitetura (paralelizar o envio por submissão, ou pousar menos), não
ajustar parâmetros.

## Sonda de leitura (14:20-14:45): a CPU do jogo lê o que a GPU escreveu?

`VICTORY_READ_PROBE=64` (novo, `readprobe.rs`, só no diag, desligado por padrão): após o pouso,
1 página em 64 fica PAGE_NOACCESS e o primeiro acesso é contado.
Rodada `run-20261126-142243.log` (~1 min de gameplay, 6 linhas, ~500 sondas/linha):
- **jogo tocou antes de nós: 1-7 de ~500 (~1 %)**;
- **o nosso próprio código tocou primeiro: ~99 %** (cópias seguras: próximo pouso ou refresh);
- nenhuma sonda ficou 2 s intocada.
Leitura: entre um pouso e o próximo uso nosso, a CPU do jogo quase nunca lê esses bytes, o que
reforça a ideia de dados de GPU para GPU. Falta saber qual código nosso toca primeiro (o log de
endereços foi adicionado).
**Perigo:** a sonda derruba o jogo (crash em 1 min na 1ª rodada; travamento no carregamento na 2ª
e na 3ª, `AppHangB1`). Provável acesso de kernel/driver à página sem acesso. Não usar sem antes
excluir esses acessos.

## 17:00-17:20: buffers pequenos na VRAM (`VICTORY_CARD_BUFFERS_MIN_KB=64`) — GANHO

Perfil (run 20261126-164550): a GPU estava 97-99 % ocupada (nvidia-smi sm 99 %), e "on the GPU"
alto: os shaders liam pelo PCIe as cópias de buffers < 1 MiB (que ficavam na RAM).
Com `VICTORY_CARD_BUFFERS_MIN_KB=64`, na prisão, ~4.400 draws: **25-26 fps (38-40 ms)** contra
18-19 fps (53-55 ms). Imagem correta (screenshot). Agora padrão em `play-5070.ps1`.
Uma rodada fechou ao fim (janela fechada, sem crash.log novo); a seguinte ficou estável.
Sonda: o jogo lê ~1 % do que pousa; a releitura de `take_landed` acha ~90 % igual (8.9 MB de 9.8).

Correção: até `fa142f6` o launcher não aplicava `MIN_KB=64` (linha dentro do bloco `-Mine/-Old`).
As rodadas 1719-1750 (BAR, pool, `CARD_WINDOWS_MB`) foram medidas sem ele e ficaram em 18-19 fps,
iguais à linha de base, ou seja: sem ganho próprio, mas não "pior". Repetir com 64 KiB ligado.

`VICTORY_BETWEEN_POOL` em A/B (run 20261126-1741): na prisão, ~4.4k draws, 54.7 vs 54.5 ms, 53.2 vs 54.5 ms.
Dentro do ruído. Fica desligado.

Confirmado com o launcher corrigido (run 20261126-18xx): 25-26 fps, ~4.3-4.5k draws, `min_kb=64`.
Agora o gargalo é a thread de submissão (36.9 ms/frame trabalhando; GPU ociosa 11 ms atrás dela).
Entrar no gameplay com a tela bloqueada: `-Env 'VICTORY_KEYS=60:Enter,75:Enter,90:Enter,105:Enter'`
(teclas por dentro do jogo, sem foco; só no build diag).

## 2026-11-27: perfil PDB da `victory-submit` + `VICTORY_POOL_SCRATCH=1` — GANHO

- **Testados e descartados (A/B mesma sessão, prisão ~4,3–4,5k draws, `run-20261127-010332.log` e `run-20261127-013017.log`):**
  - `VICTORY_UNDER_PARTS` (37,9 × 37,5 ms — sem ganho; gargalo de `merge_under_writes` era `realloc` no heap do Windows, não leitura)
  - `VICTORY_HEAPS_EARLY` (38,5/37,9 × 37,5 ms — sem ganho)
  - `VICTORY_FAST_REFRESH` v1 e v2 (36,6 × 36,4 ms — ruído)
- **Perfil PDB (`VICTORY_PROFILE=210,245,5`, 5.934 amostras em `victory-submit`):**
  - 13,4% (~5 ms/frame) preso em `ntdll.dll` dentro de `realloc`/`alloc` (`word_runs_avx2` em `merge_under_writes`, `watch::writes`, `Host::submit`, `card_steps::does_of`, `take_card_dirty`, `detach_parts`).
  - 10,5% em `Condvar::wait` (`SyncedHeaps::drop` 228 amostras, `Pool::each` de `merge_under_writes` 132, `wide` 127).
  - 3,0% em `Mutex::lock_contended` (`watch::guards` 159 amostras).
- **`VICTORY_POOL_SCRATCH=1` (GANHO — ligado em `play-5070.ps1`):**
  - Pools reutilizáveis de runs compactos `(u16, u16)` (4 bytes vs 16) em `merge_under_writes` com reserva única em `card.dirty`, `joined_in_place` + `DIRTY_POOL` em `take_card_dirty`/`card_before`, `watch::writes_into` com scratch thread-local, e pré-alocação em `does_of`, `refresh_front`, `front_spans`, `stale_under_flights`, `ask_once` e `detach_parts`.
  - A/B mesma sessão (`run-20261127-013017.log`, prisão ~4,3–4,5k draws): `merge_under_writes` caiu de **4,8–5,1 ms → 2,8–2,9 ms (−2,0 ms)**; frame caiu de **37,5 → 35,5 ms** (mediana 36,9 → 35,2) no ciclo 1 e **36,4 → 35,1 ms** (mediana 35,9 → 34,6, ~28,9 fps) no ciclo 2. Parte do ganho (~0,85 ms) virou espera maior em `SyncedHeaps::drop` (1,8 → 2,7 ms), mostrando que o próximo alvo direto é `sync_heaps` + `watch::guards`. Imagem conferida por print (`victory-ab2.png`, ok).
- **`VICTORY_HEAP_SYNC_FINE=1` e `VICTORY_CARD_STEPS_FAST=1` (GANHO — ligadas em `play-5070.ps1`):**
  - `VICTORY_HEAP_SYNC_FINE`: chunks paralelos de 1–2 páginas e 32 slots em `descriptor::sync_heaps` (antes 8 páginas / 256 slots deixavam `VIEW_THREADS=4` ociosas) + buffers thread-local reutilizáveis para `page_bytes` e `changed`.
  - `VICTORY_CARD_STEPS_FAST`: pula `Does::Refresh` em `does_of` quando não há `Step::Copy` na submissão (~5,5× menos elementos em `plan`), fast-reject em `cut_for` evitando duplicar `does_of`+`plan`, e `descriptor::constant_slots_batch` + `host::retire_resources` (1 lock `SHADER_HEAPS` + 1 lock `RETIRED` por thread em vez de 2.300/frame).
  - A/B mesma sessão sobre `POOL_SCRATCH=1` (`run-20261127-014429.log`, prisão ~4,3–4,5k draws): base **36,4 ms** (mediana 35,9) → só `HEAP_SYNC_FINE` **35,5 ms** (`SyncedHeaps` 3,0 → 1,7 ms; ciclo 2: 35,3 → 34,5 ms, `SyncedHeaps` 2,8 → 1,4 ms) → só `CARD_STEPS_FAST` **35,1 ms** → **ambas 34,6 ms (mediana 33,9 ms = 29,5 fps; print `victory-ab3.png` marcando 30 fps / 33,7 ms em 4.317 draws, imagem ok)**.
- **Comparação de escalas de render (prisão ~4,36–4,41k draws, com as chaves anteriores):**
  - 540p (`0.50`, `run-20261127-015247.log`): **29,2 fps (34,2 ms)**, submit 31,9 ms, GPU 72%, 4.373 draws (`victory-540p.png`, ok).
  - 648p (`0.60`, +44% pixels, `run-20261127-023432.log`): **27,7 fps (36,1 ms; cauda 34,8–36,0 ms)**, submit 33,1 ms, GPU 75%, 4.363 draws (`victory-648p.png`, ok).
  - 675p (`0.625`, +56% pixels, `run-20261127-024016.log`): **27,0 fps (37,0 ms)**, submit 34,1 ms, GPU 78%, 4.394 draws (`victory-675p.png`, ok).
  - 720p (`0.6667`, +78% pixels, `run-20261127-015831.log`): **26,2 fps (38,1 ms)**, submit 35,1 ms, GPU 77%, 4.408 draws (`victory-720p.png`, bem mais nítido — GPU ainda tem 23% de folga, gargalo continua sendo CPU na `victory-submit`).
- **`VICTORY_SEND_FAST=1` e `VICTORY_SUBMIT_TRIM=1` (GANHO — ligadas em `play-5070.ps1`):**
  - `VICTORY_SEND_FAST`: `SentRuns` compartilha `Arc<Vec<_>>` com `card_dirty` (elimina clone de 1,8 MB/frame em 720p) + `send::take` unificado em 1 passagem e 1 único `each_under` de 6 threads para pares e cópias (chunks de 256 KiB).
  - `VICTORY_SUBMIT_TRIM`: mantém lock `GUARDS` em `guard()` quando não há buracos a consultar no Windows (109/110 vezes), `publish_pairs` sem alocar `Vec`, pré-alocação em `detach`, `take_along`, `carded_copies` e `Batch::ahead`.
  - A/B mesma sessão em 720p (`run-20261127-021457.log`, prisão ~4,32–4,44k draws): `card` caiu de **6,3 → 5,7 ms** em todas as 4 fases com `SEND_FAST` (−0,6 ms consistente); frame caiu **38,8 → 38,3 ms** (mediana 38,4 → 37,6) no ciclo 1 e **38,2 → 37,7 ms** (mediana 37,7 → 37,3) no ciclo 2. Imagem 720p conferida (`victory-ab4-720p.png`, ok).
  - Testados e descartados (A/B mesma sessão, `run-20261127-022640.log`): `VICTORY_JOIN_SYNC_LIST` (~0,1–0,2 ms, ruído) e `VICTORY_TAKE_FAST` (~0,1 ms, ruído).
- **`VICTORY_WATCH_FAST=1` e `VICTORY_ALLOC_CACHE=1` (GANHO GRANDE — ligadas em `play-5070.ps1`):**
  - `VICTORY_WATCH_FAST`: varredura de bitmaps palavra-por-palavra sob `GUARDS` (`Blocks::all`, `diff_into`, `missing_into` sem `BTreeMap::get` por buraco), `open()` de bloco único sem alocar `Vec`, tabela plana por página + máximo por grupo de 4 MiB (`FlatWritten`) no `Journal` para `nothing_new`, `has_pending` atômico em `Shadow`, e `JOURNAL.read()` em lote em `refresh_front`/`flush_all`.
  - A/B mesma sessão em 720p (`run-20261127-025815.log`, prisão ~4,33–4,45k draws): `refreshes` caiu **8,83 → 7,72 ms** e **8,82 → 8,28 ms** (−0,6 a −1,1 ms em todas as fases); frame caiu **38,4 → 37,9 ms** (mediana 37,8 → 37,3) no ciclo 1 e **37,8 → 37,2 ms** (mediana 37,4 → 37,0) no ciclo 2. Print `victory-ab6-720p.png` (27 fps / 37,0 ms, 4.368 draws, imagem ok). `VICTORY_MIRROR_BATCH` testado no mesmo A/B ficou no ruído (~0,1–0,2 ms) e foi descartado.
  - `VICTORY_ALLOC_CACHE`: cache de listas livres em 2 níveis (thread-local via Windows `FlsAlloc` + lotes globais por classe de tamanho 16 B–512 KiB) na frente do `System` dentro de `Counting` (`copystat.rs`), eliminando contenção no Process Heap do Windows (`ntdll`) e tornando `realloc` na mesma classe um no-op O(1).
  - Medição em 720p na prisão (`run-20261127-030625.log`, média das últimas 25 linhas estáveis, 4.440 draws): **28,3 fps (35,4 ms/frame; picos de 28,8–29,0 fps / 34,7–35,0 ms)** contra **37,8–38,4 ms (~26,2 fps)** sem `WATCH_FAST`+`ALLOC_CACHE` (**−2,5 a −3,0 ms**). `plan` caiu **3,2–4,0 → 2,4–2,6 ms**, `under` **4,0 → 3,2–3,6 ms**, `lists' steps` **13,8 → 12,5–13,1 ms**, `ask` **3,5 → 3,1 ms**, `card` **5,7 → 5,5 ms**; memória privada estável em 27,2 GB. Print `victory-alloc-720p.png` (29 fps / 35,0 ms, 4.396 draws, 720p limpo e nítido). **720p (+78% pixels) já igualou/superou a linha de base de 540p (~28 fps / 35,4 ms)!**
- **`VICTORY_ASK_RANGE=1` e `VICTORY_HEAP_SYNC_FAST=1` (GANHO — ligadas em `play-5070.ps1`):**
  - `VICTORY_ASK_RANGE`: `ask_ahead`/`ask_rest` seguram em `ASKING` apenas as faixas realmente perguntadas (em vez de `0..usize::MAX`), eliminando serialização entre `ask_once` e `victory-heap-sync`, e `writes`/`writes_into`/`asked` leem `Journal::flat` em vez de `BTreeMap::range`.
  - `VICTORY_HEAP_SYNC_FAST`: bitsets atômicos `in_textures`/`in_placed` em `HostHeap` pulando `textures.lock()` e `placed.lock()` nos ~4.700 slots sem view/não-textura por frame, mais `mirror_batched` agrupando `retire_resources` por chunk em `sync_heaps`.
  - A/B mesma sessão em 720p (`run-20261127-032900.log`, prisão ~4,34–4,48k draws): `ranges_held` caiu **1,15 → 0,75–0,83 ms**, `heap_ask` **3,00 → 2,64 ms**, `heap_make` **2,91 → 1,95–2,03 ms (−0,95 ms)**, `heaps_wait` na `victory-submit` **2,83 → 1,84–2,07 ms (−0,8 a −1,0 ms)**. Frame em 720p caiu de **35,6 → 34,8 ms** (mediana **35,1 → 34,2 ms = 29,2 fps**) no ciclo 1 e **35,2 → 34,4–34,7 ms** (mediana **34,7 → 33,9–34,3 ms**) no ciclo 2. Print `victory-ab7-720p.png` (29 fps / 34,8 ms, 4.369 draws, 720p limpo).
  - Rodada isolada em 720p (`run-20261127-035610.log`, média das últimas 25 linhas estáveis, 4.415 draws): **29,11 fps (34,35 ms, mediana 34,30 ms)**, submit 31,3 ms, GPU 79%. Print `victory-720p-v2.png` (30 fps / 33,8 ms, 4.391 draws, 720p nítido).
  - Testados e descartados: `VICTORY_GUARD_REST=45000` (23,7 fps / 42,2 ms em `run-20261127-033745.log`, muito pior — páginas abertas explodiram leitura de heaps/cópias), `VICTORY_CARD_STEPS_MERGE` e `VICTORY_GUARD_REST=0` (A/B em `run-20261127-034705.log`: ~0,1–0,3 ms, ruído), `810p` (`0.75`, `run-20261127-040156.log`: crash `BacktraceBreakpad` na abertura do Series S — **720p (`0.6667`) é o teto estável do Series S**).
- **`VICTORY_WIDE_BATCH=1` + padrão `play-5070.ps1` promovido para 720p (GANHO):**
  - `VICTORY_WIDE_BATCH`: espelho atômico `KEPT` de `Journal::kept` pulando a alocação/ordenação desperdiçada de ~10.000 faixas em `ask_ahead` e o `journal_mut()` em `ask_ahead_done` quando `ask_once` já está ativo + `wide_each` em blocos de 32 spans compartilhando 1 `JOURNAL.read()` por bloco em `refresh_front`/`flush_all`.
  - A/B mesma sessão em 720p (`run-20261127-041052.log`, 4 ciclos, prisão ~4,33–4,47k draws): `lists_steps` caiu em **4 de 4 ciclos** (−0,19 a −0,47 ms; ex. 11,94 → 11,47 ms e 11,90 → 11,53 ms); P17 bateu **33,8 ms média / 33,4 ms mediana (29,9 fps)** em 4.328 draws. Print `victory-ab9-720p.png` (29 fps / 34,7 ms, 4.418 draws, 720p limpo).
  - `scripts\play-5070.ps1` agora usa **720p (`0.6667`, +78% pixels)** por padrão no Series S (`-Resolution 540` volta para 540p), rodando mais rápido e muito mais nítido que a linha de base 540p (~28 fps / 35,4 ms).
  - **Verificação final (`64955b9`, prisão ~4,42k draws, média das últimas 25 linhas estáveis):**
    - **720p padrão (`run-20261127-041859.log`)**: **29,08 fps (34,39 ms, mediana 34,40 ms)**, submit **31,4 ms**, GPU 83%, 4.426 draws (`victory-final-720p.png`, limpo e nítido).
    - **540p (`-Resolution 540`, `run-20261127-042446.log`)**: **29,96 fps (33,38 ms, mediana 33,30 ms — travado no teto de 30 fps!)**, submit **27,2 ms (−6,0 ms vs linha de base!)**, GPU 72%, 4.415 draws (`victory-final-540p.png`, limpo).

## Ideias / próximos passos (em ordem)

1. ~~Build Zen 5~~ (feito: +3 %, ruído). ~~720p~~ (feito: −13 % fps, bem mais nítido).
2. ~~A espera CPU↔GPU~~ (feito: `VICTORY_FORWARD_PLACED` + `VICTORY_PLACED_ORDER`, 16,8 → 18,1 fps).
3. **Próximo limite:** "lists in the air" (3-9 ms/frame) e o pouso do que os shaders
   escrevem (relay/land ~18 ms). Outras partes do frame (log, linhas "preparing per frame", "landing per frame",
   "list calls translated"): a thread de envio trabalha ~30 ms/frame fora da espera.
4. Rosto esbranquiçado: comparar com `-Quality` e com `VICTORY_NAN_SCRUB=0`.
5. Pedir ao usuário: paginação fixa 32-48 GB (precisa de admin + reiniciar) e cache de
   shader da NVIDIA ≥ 10 GB.
6. Cada push para o GitHub: só com aprovação do usuário.
