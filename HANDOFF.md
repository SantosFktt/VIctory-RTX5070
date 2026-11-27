# Diário de trabalho / passagem de bastão (VIctory na RTX 5070)

> **Para a próxima IA:** este arquivo é atualizado a cada passo. Leia tudo antes de
> mexer. Responda ao usuário em português, curto. Ele quer ciclos autônomos:
> medir → mudar → compilar → testar no jogo → comparar. Meta de produto agora: continuar
> até o jogo sustentar 30 quadros e a imagem ficar nítida. Pare para perguntar só antes
> de algo arriscado (mexer no sistema, publicar no GitHub, rodar código de terceiros
> ainda não revisado). Toda mudança de comportamento fica atrás de uma chave
> `VICTORY_*` (ou de um perfil de build) para dar para comparar ligado × desligado.

Última atualização: 2026-11-27 (revisão do plano do Antigravity).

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
- `VICTORY_AMBIENT_MISS=2` **ligado por padrão no `play-5070.ps1`**.
- Visto de passagem: com `LDS_LOOSE=0` (retradução do cache) a camisa havaiana saiu em blocos
  arco-íris (o mesmo de antes, linha ~83), nas outras rodadas não. Streaming/textura, não mexido.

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
