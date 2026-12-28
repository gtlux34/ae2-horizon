# Onde paramos no AE2 Horizon

## Prévia 13.2 · 28/12/2026

Use `git pull --ff-only origin main`. O SDK fixado é [050b304](https://github.com/horizon-rust/horizon/releases/tag/sdk-050b30414bdb49c022cc73e0bcdee6af25f6ea6a) para Minecraft 26.4.1. A revisão 0ee5716 mantém a mesma superfície de 32847fd. O SDK preserva a compatibilidade Wasm com 050b304.

- [Prévia 13.2 publicada](https://github.com/gtlux34/ae2-horizon/releases/tag/v0.8.7-preview.13.2) a partir de [843d2b3](https://github.com/gtlux34/ae2-horizon/tree/843d2b3cfd7fb2fca5b338197de3a95709799080). [Pedido de atualização #4286](https://github.com/horizon-rust/horizon-mods/pull/4286) enviado. O usuário pediu para não acompanhar depois do envio. A versão baixada passou no verificador do catálogo. SHA-256 `e59727172ba0e78b1485a800f57bfc94beb6c7e72cea38a3c349c199c1f18445`.
- Instalado e habilitado em `%APPDATA%/horizon/horizon-mods/ae2_horizon.hmod`. A pasta estava sem outros pacotes. O perfil pessoal não foi aberto durante os testes. O ZIP opcional em `outputs/preview13.2/AE2-13.2-Requester-Chemicals.zip` contém os três módulos compatíveis. Evite duas cópias do AE2.
- Passaram 129 testes do AE2 e 3 do Requester. Os dois testes ignorados na suíte normal são medições manuais e também rodaram durante a otimização. No 050b304, a sonda confirmou leitura sem escrita, barramentos, reversão e persistência de 750 mB. No 0ee5716 passaram `smoke.ps1` e `requester.ps1 -Chemicals` sem Jade nem JEI. O pedido de oito tábuas usou dois dos três troncos, preservou os dois tipos de célula e não se repetiu após recarregar.
- [Thomas vai desenvolver e publicar o Applied Mekanistics separadamente](https://github.com/gtlux34/ae2-horizon/issues/1#issuecomment-8148427383). Pode usar o exemplo das células com os créditos. Os PRs [#12](https://github.com/gtlux34/ae2-horizon/pull/12) e [#13](https://github.com/gtlux34/ae2-horizon/pull/13) trouxeram a [API 0.6](docs/API_06.md), a ponte do exemplo para Mekanism 0.7.0, o teste transacional de extração pela face e o bloqueio dos padrões de recursos personalizados. Mantivemos as portas v1 e o teto de extração confirmado de 4.294.967.295 unidades por chave. A lista de segurança das células continua ativa.
- Pendente para fabricação química real, preservar a quantidade na codificação, entregar à máquina e testar cancelamento sem perda. Até lá, padrões antigos com recursos personalizados ficam inativos. Conferir também o clique de recipientes e equipamentos com o Mekanism real. Os testes locais isolados usam uma porta de teste e o addon de exemplo.
- A [consulta de células](src/storage/item_view.rs) atende `ITEM_STORAGE` nas cinco células comuns de itens. A ordem das páginas acompanha os dados salvos. A escrita fica no caminho da rede. `scripts/chemicals.ps1` usa outro módulo para verificar duas quantidades e recusa de escrita. O SDK 050b304 interrompe o consumidor Wasm em `ItemStorage::page`. Verifique páginas só no teste nativo até nova versão do SDK. Não distribua a sonda nem o agrupador de testes.
- A leitura de conteúdo e configuração evita copiar o NBT inteiro. Mil consultas ao campo de uma célula de 63 tipos passaram de 6,745 ms para 0,783 ms na mediana de sete execuções locais. O teste mede apenas a leitura desse campo. O terminal compartilha padrões decodificados no tick e monta rotas só quando precisa planejar ou executar trabalhos.
- `src/transfer_index.rs` usa a API pública `recipes_of_type`. O novo SDK tornou `guest::host_via` privada. O servidor ainda entrega a lista inteira de uma vez. O índice processa até 128 IDs por tick e verifica o orçamento a cada 32. A primeira leitura e a memória em modpacks muito grandes ainda precisam de medição.
- Arquivos locais em `Documents/Codex/2026-12-22/c/work/p132`. O teste nativo do Requester no Windows usa cópias com `rlib` para evitar o limite de símbolos de DLL. Não edite os manifestos públicos para contornar essa limitação. Os addons vinculados devem corresponder ao hash exato do AE2. Os intermediários locais de compilação foram limpos. Os pacotes e logs foram preservados.

## Otimização da prévia 13.1 · 27/12/2026

O [convite a Thomas](https://github.com/gtlux34/ae2-horizon/issues/1#issuecomment-8130916863) foi publicado no tópico da API. Não é preciso reenviá-lo.

- O índice em `grid.rs` agora registra apenas a posição recém-adicionada. A remoção ainda reconstrói as posições para respeitar os deslocamentos. Extrações usam a prioridade crescente e a ordem original em cada grupo. Leituras do estoque reutilizam o índice da operação, mas consultam novamente armazenamentos voláteis. Monitores e emissores com chave exata evitam ordenar todo o inventário.
- `power.rs` reutiliza o mapa de blocos entre a descoberta da rede e o cálculo de canais na mesma consulta. Os filtros de exportação e a busca aproximada evitam alocações repetidas. A consulta pública de pilhas continua ordenada. Não há cache de conteúdo entre ticks.
- O [teste manual](BUILD.md#storage-performance-check) compara a base `64904cf` com o mesmo teste adicionado e esta revisão. Medianas locais de sete execuções em Rust com o módulo do AE2 otimizado. Montar 100, 500 e 1.000 armazenamentos vazios passou de 0,318 / 5,915 / 22,200 ms para 0,009 / 0,071 / 0,123 ms. Consultar 64 quantidades em 2.000 variantes já indexadas passou de 3,175 para 0,006 ms. Esses números não incluem leitura do mundo, renderização ou tráfego de rede.
- O próximo passo para medir em modpacks grandes é instrumentar a leitura das células dos drives e a montagem de `autocrafting::catalog` com muitos provedores e dois jogadores. Evite reaproveitar o estoque entre transações sem invalidar as alterações externas.
- Passaram 121 testes Rust e a medição manual. Na Nightly 0342a42, o tanque de teste, a importação e a exportação mantiveram 750 mB após recarregar. O ME Requester Lite com Jade, JEI e as células químicas fabricou oito tábuas e recuperou a meta sem duplicação. Na Nightly 050b304, `scripts/smoke.ps1` passou com o diretório de recursos oficiais registrado do Minecraft 26.4.1 em `AE2_TEST_RESOURCES`. O SDK permanece em 0342a42.
- O conjunto local atualizado é `Documents/Codex/2026-12-22/c/outputs/preview13.1/AE2-13.1-otimizado-Requester-Chemicals.zip`. O pacote anterior é de outra compilação. O perfil instalado e o catálogo não foram alterados.
- Registros locais em `Documents/Codex/2026-12-22/c/work/p14/perf`. A revisão mantém a versão da API. Recompile os addons vinculados ao novo hash do AE2.

## Prévia 13.1 · 27/12/2026

**Comece aqui.** Use `git pull --ff-only origin main`. A revisão `0.8.7-preview.13.1` inclui a [API 0.5](docs/API_05.md) e os dois PRs de allenplay7. O pedido é publicar código na main. Esta etapa não substitui o perfil do launcher nem atualiza o catálogo. Não monitore o pedido anterior sem solicitação.

- [#10](https://github.com/gtlux34/ae2-horizon/pull/10) preserva os slots da CPU ao gravar trabalhos e separa os comandos de pausa e retomada. Atualize os dois lados do jogo. O teste de cliques repetidos cobre a decisão do servidor. Ainda falta reproduzir duas pessoas olhando simultaneamente a mesma CPU.
- [#11](https://github.com/gtlux34/ae2-horizon/pull/11) reparte a resolução de ícones, traduções e a leitura de receitas entre ticks. O catálogo local é descartado ao trocar de conexão e as IDs de receitas expiram ao invalidar o índice. Em outra versão do SDK, confira a assinatura de `Host::recipes_of_type` em `src/transfer_index.rs`. O host ainda entrega a lista inicial inteira. Não há medição nova em um modpack grande.
- Gere o [addon de células](examples/ae2_chemicals) com `python scripts/new-addon.py --example ae2_chemicals`. O tipo `appmek:chemical` usa mB, 125 por AE, 8.000 por byte e cinco tipos por célula. A lista de 63 químicos exclui os quatro radioativos, entradas desconhecidas e o marcador vazio. Os barramentos, a bancada e o terminal consomem o contrato em `src/api/ports.rs`.
- Use `scripts/prepare-mekanism.py` apenas para uma cópia de desenvolvimento da versão 0.6.0. O mod nativo distribuído não oferece a extensão. O adaptador foi verificado com o SDK 0342a42 e um teste do manipulador de tanque do próprio Mekanism. O cliente do Horizon usou um tanque de teste separado. Falta executar um jogo nativo recompilado com o adaptador, testar recipientes no cursor, química na fabricação, P2P químico e QIO.
- Os registros desta etapa ficam em `Documents/Codex/2026-12-22/c/work/p14`. Veja `tests.log` (119 testes Rust), `native-check.log`, `ntest.log` e `merged-game.log`. Os testes em `requester-game.log` e `combo.log` passaram com Jade e JEI. O Requester produziu oito tábuas a partir de dois troncos, preservou o terceiro e recuperou a meta sem duplicar a tarefa. O segundo teste manteve também uma célula química no mesmo drive após reabrir o mundo. Reproduza com `pwsh -File scripts/requester.ps1 -Packages <pasta> -WithInstalled -Chemicals`. O conjunto local está em `Documents/Codex/2026-12-22/c/outputs/preview13.1/chemical-cells`. Use os três pacotes compatíveis juntos em um perfil separado. A sonda é exclusiva de mundos descartáveis. Não instale `ae2_status_check.hmod` no perfil do usuário.

## Prévia 13 · 25/12/2026

A versão dessa etapa era `0.8.7-preview.13`. O [pedido #4083](https://github.com/horizon-rust/horizon-mods/pull/4083) é da 12.1. [Nikita recebeu a resposta sobre os três pós](https://github.com/horizon-rust/horizon-mods/pull/4083#issuecomment-8081044699). Preserve as referências aos recursos do jogo. O usuário pediu para não acompanhar o PR. Não envie outra atualização ao catálogo sem novo pedido.

### Ambiente e pacotes

- [AE2 NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7), Minecraft 26.4.1, Horizon Nightly e SDK `0342a42`. Conferido o SHA-256 do launcher instalado com a versão [0.2.134](https://github.com/horizon-rust/horizon/releases/tag/launcher%400.2.134). O [armazenamento em itens](https://github.com/horizon-rust/horizon/pull/28745) ainda não consta na superfície do SDK instalado. Reavaliar as células portáteis quando a próxima Nightly publicar a API.
- Nesta máquina, a base é `Documents/Codex/2026-12-22/c`. Os scripts aceitam os recursos compartilhados do launcher. O verificador de texturas funcionou com eles. A execução isolada recebeu código 78 por falta de registro da pasta. Usamos `AE2_TEST_RESOURCES` apontando para `work/p12/official-resources/26.4.1`, já preparado oficialmente.
- Siga [BUILD.md](BUILD.md) para preparar o Requester em `target/requester-lite` e rodar `cargo horizon-mod build --wasm` de lá. Compile os dois juntos. Confira `uses.json` em cada arquivo. O empacotamento local precisou do scanner separado do SDK, com 2.336 usos no AE2 e 200 no addon. Verifique o par com `python scripts/check-addons.py <ae2.hmod> <requester.hmod>`.
- Pacotes locais em `outputs/preview13`. Backup do par 12.1 em `work/installed-before-preview13`. SHA-256 do AE2 `4a35971ae7f23e8a25987a0a1e72b79be316a173700d2b79d24820d9518ab397`. SHA-256 do ME Requester Lite 0.1.0 `3611a8daeaa0085f55ea53a507f8af9efff5481845ae64c25c81bd607f011df6`.

### Mudanças e limites

- Veja os controles em [README.md](README.md). As travas dos provedores distinguem ingredientes, borda de sinal e retorno parcial do resultado principal. A busca do terminal usa cache por sessão e o idioma disponível no servidor. O teste de 10, 100 e 500 provedores mede reutilização de dados. Faltam medições de tempo de quadro e dois jogadores simultâneos.
- A faca usa uma seleção virtual e uma transação para o metal, o desgaste e a saída. O canhão aceita ejetores. O plano conserva encantamentos por face. A TNT cai em passos de bloco. Os pilares distinguem pontas e centro nos três eixos. O cartão, o aplicador e as fachadas usam modelos dinâmicos. As fachadas têm 346 materiais previstos e usam pedra nos demais.
- Armazenamento espacial com até 8.192 posições e 4.096 pares diferentes. Preserve a recuperação. Não libere entidades ou escrita quântica entre dimensões até confirmar persistência e reversão. Ticks agendados seguem sem transferência. A exploração espacial exige a entrada real na dimensão e permanece inacessível pelo fluxo atual. A recursão verifica barramento de armazenamento junto à interface.

### Verificação da prévia 13

- Os dois arquivos foram instalados em `%APPDATA%/horizon/horizon-mods` e estão habilitados. Hashes e vínculo conferidos após a cópia. Jade e JEI preservados. Se precisar voltar, restaure os dois pacotes do backup juntos, com o jogo fechado.
- Passaram 115 testes Rust do AE2 e três do ME Requester Lite. No Windows o teste nativo do addon usou manifestos temporários só com `rlib` para evitar o limite de símbolos da DLL. Os pacotes do jogo foram compilados em conjunto para WebAssembly. Os verificadores cobriram 1.440 modelos, 42 referências de interface, 542 texturas, 27 avanços, 381 desbloqueios, 25 capítulos bilíngues, 68 regras de munição e seis receitas na água.
- Resultados locais em `work/p13`. Veja `requester.log` com Jade e JEI, dois troncos, oito tábuas e meta intacta após reabrir, sem pedido duplicado. Também passaram `smoke.log`, `bridge.log` e `recovery.log`. A recuperação simulou a reapresentação do registro de transição e recusou o registro obsoleto. Não houve corte de energia real.
- `blank.log` e `named.log` são os testes finais da faca. O controle usa slots 0 a 8 na barra e 300 em diante para o recipiente. O nome em branco preservou o ouro. O teste enviou “Teste 13” pela mensagem da tela e mediu uma barra consumida e um ponto de desgaste. A digitação física continua para teste manual. O leitor independente contou sete diamantes e o ejetor pintou uma ovelha com uma bola e 1.600 AE, sem dano. Não instale os dois mods de teste.
- Abra `work/p13/gallery/index.html` para as 180 capturas de 45 interfaces nas escalas 1 a 4 e os 196 blocos em português a 1280 × 960. O roteiro concluiu sem falha de comando. Houve inspeção visual por amostragem. Nem todas as combinações de faces, estados, temas e resoluções foram verificadas. Para repetir, use `python scripts/visual-audit.py <pasta-da-nightly> <ae2.hmod> <nova-pasta>`.

## Prévia 12.1 · 25/12/2026

A [prévia 12.1](https://github.com/gtlux34/ae2-horizon/releases/tag/v0.8.7-preview.12.1) substitui a 12 no [pedido #4083](https://github.com/horizon-rust/horizon-mods/pull/4083). O [revisor](https://github.com/horizon-rust/horizon-mods/pull/4083#issuecomment-8065340014) sinalizou três arquivos com a silhueta da pólvora. Removidos os três PNGs. Os modelos usam referências a pólvora e açúcar do jogo com cores constantes. A camada adicional do pó de pedra do céu contém apenas cinco pontos de cor. Não recoloque as texturas antigas. Aguardar o Horizon. Não monitorar o PR sem novo pedido.

- A CPU segue `screens/crafting_cpu.json` do AE2 NeoForge 26.4.1-alpha, com 238 × 185 e seis linhas. O Condensador ganhou o registro ausente do menu de três slots e cinco campos. Corrigidos rótulos, cortes em terminais, bancada e barramentos, e oclusão sob os dois baús de pedra do céu, a TNT pequena e os dois blocos quânticos. Nenhuma receita, custo, capacidade ou regra de fabricação alterada.
- Com `AE2_TEST_RESOURCES` configurado, execute `python scripts/visual-audit.py <pasta-da-nightly> <pacote.hmod> <nova-pasta>`. A Nightly 0342a42 abriu 43 cenários de interface em português, em cada escala de 1 a 4 a 1280 × 960, e exibiu os 196 blocos. O teste verifica a abertura e salva as imagens para inspeção. Não cobre toda combinação de faces, carga, modos ou resolução. Após mudar a escala com o menu aberto, feche e reabra a bancada ou o barramento se o Horizon conservar o layout anterior.
- Passaram 109 testes Rust, três do ME Requester Lite e a fabricação com reabertura sem duplicação, Jade e JEI. As mudanças finais dos pós foram testadas no jogo nas quatro escalas com o mesmo WebAssembly. Passaram as verificações de pacotes, vínculo, progressão e recursos, com 1.086 modelos, 34 referências de interface e 524 texturas. Scanner do SDK com 2.301 usos no AE2 e 200 no Requester.
- Diretório local em `Documents/Codex/2026-12-22/c`. Galeria em `work/visual12/post/index.html`, capturas dos pós em `work/visual12/powders/view4.png`, logs em `work/visual12/final` e `work/visual12/powders`. Backup em `work/installed-before-preview12.1`. Os pacotes em `outputs/preview12.1` foram instalados juntos, mantendo o perfil. O mundo pessoal não foi aberto.
- SHA-256 do AE2 `4f4b10fa6c335d0215e5762290925ea1a586043296df9eb23e2126560e7ff952` e do Requester `e5b8a58d441ec9d6b4f624d3558f01906d86ff381e24f95aebf31c169737587d`. Só o AE2 vai no catálogo. O histórico abaixo descreve o pacote anterior.

## Prévia 12 · 25/12/2026

Execute `git pull --ff-only origin main`. Projeto na versão `0.8.7-preview.12`. A [Nightly 0342a42](https://github.com/horizon-rust/horizon/commit/0342a42bd8279d6d5ba4b06ef6f3271b797f5667) de 25/12 continua no Minecraft 26.4.1. A referência é o [AE2 para NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7). O 26.1.16-beta é mais recente por data e serve ao Minecraft 26.1.2. A [prévia 12](https://github.com/gtlux34/ae2-horizon/releases/tag/v0.8.7-preview.12) inclui a revisão de desempenho, recuperação e texturas. O [pedido de atualização #4083](https://github.com/horizon-rust/horizon-mods/pull/4083) foi enviado ao catálogo do Horizon. A revisão local apontou uma única nova versão. O verificador do catálogo aprovou o pacote baixado do GitHub com o mesmo SHA-256 do instalado. Não monitore o pedido após o envio. A publicação no catálogo depende do aceite pelo Horizon.

### Revisão final

- O terminal usa a mesma contagem local nas linhas remotas. A rede compartilha a lista de unidades ativas entre pontes. Em cinco execuções nativas de depuração com 2.000 variantes locais e 36 linhas remotas, a mediana da etapa de contagem passou de 3,79 ms para 0,073 ms. Não é uma medição de FPS.
- A recuperação confere a célula e a tabela de áreas antes de desfazer uma gravação. Um registro incompatível bloqueia a troca. O teste de reabertura confirmou que um registro antigo não sobrescreve a área restaurada.
- Os PNGs, a geometria, os dados e as receitas da prévia 12 foram preservados. Metadados originais de animação da Pérola de Fluix e das bolas de tinta luminosas recuperados do AE2 NeoForge 26.4.1-alpha. Referências de face corrigidas no modelo dos dois planos. Com `AE2_TEST_RESOURCES` configurado, execute `python scripts/check-assets.py`. Passaram 1.086 modelos, 34 referências diretas de interface e 526 texturas. Três capturas no jogo com 18 itens em `work/p12-review/view1.png` a `view3.png` confirmaram os planos e a animação da pérola e de seis cores. Falta uma inspeção visual de todos os blocos e escalas.

### O que mudou

- A ponte quântica pareia duas câmaras pela frequência e pela combinação de dimensão e posição. Uma terceira ponta impede a conexão. Na mesma dimensão continua unindo redes. Entre dimensões, apenas consulta de unidades e baús ME ativos. O terminal indica `R` e o detalhe remoto aparece na descrição. Uma transferência de teste entre níveis não gravou a célula remota. Os mesmos cliques no armazenamento local funcionaram. Não inclua os itens remotos na rede gravável nem nos planos de fabricação até haver uma transação segura.
- Painel da âncora com mapa 11×11, nós, chunks e AE/t. Use a mão vazia, ou agache-se ao usar para ver os cantos. O menu da câmara indica o estado das pontas. Traduções em inglês e português brasileiro.
- Registro de recuperação por mundo em `horizon-mod-data/ae2_horizon/spatial-transition.nbt`, até 8 MiB. O destino recebe até 128 mudanças por tick. A origem continua em uma etapa com revalidação da célula, da energia e das áreas. A recuperação confirma uma operação concluída ou tenta desfazer a preparação quando a origem segue intacta. Conflitos bloqueiam novas trocas. Preserve o registro. Não há garantia contra gravações parciais do mundo. Continuam o limite de 4.096 posições e as recusas de entidades e blocos protegidos.
- [API 0.4](docs/API_04.md) com a extensão `ae2:grid_status` na Interface ME inteira. Contrato independente em [status.rs](src/api/status.rs). Energia, capacidade, canais e quantidade de itens simples. A API de escrita e fabricação permanece vinculada. O exemplo independente compilou só com o SDK. Ainda falta verificar a comunicação com um addon nativo em execução.

### Ambiente e instalação local

- SDK `0342a42bd8279d6d5ba4b06ef6f3271b797f5667`, Rust 1.99.1, API de pacotes Horizon 0.2. Veja [BUILD.md](BUILD.md). ME Requester Lite 0.1.0 de Thomas Tse, fonte `6535c29` com dependência local da prévia 12. Recompile ambos juntos a cada alteração do módulo. O verificador de hash não basta. Foi necessário eliminar uma referência cruzada a uma função interna de Vec entre os módulos. Teste o carregamento real do par.
- O empacotador de grupos omite `uses.json`. Usamos o scanner do Horizon com `surface.json` do SDK de 25/12 e incluímos as tabelas de cada projeto, com 2.298 e 200 entradas. O script confere os arquivos de origem e preserva os módulos. Não use a saída intermediária do empacotador para instalar.
- Diretório local a partir de Documents/Codex em `2026-12-22/c`. Pacotes finais em `outputs/preview12`. SHA-256 do AE2 de 7.043.359 bytes `56d69abd0d6efe83b0ae78d39c103026296c9a234c545600f25f94c9ff3ecc93` e do Requester de 4.091.914 bytes `5e62bac1e6e3e8e5ca10c913e9587492723dc888d8e6b5bac59537906be5825b`. Instalação em `%APPDATA%/horizon/horizon-mods`, preservando os registros do catálogo e as escolhas de ativação.
- Conferência em 25/12/2026 antes da revisão final. O launcher 0.2.128 indica que o jogo de 25/12 está atualizado, com Minecraft 26.4.1 selecionado. AE2, ME Requester Lite 0.1.0, Jade 0.1.4 e JEI 0.4.9 estão ativados e aparecem como **Pronto**. O aviso de exclusão dos dois mods visto antes da troca dos pacotes não apareceu nesta conferência.
- **Não use “Atualizar tudo” para este perfil enquanto o catálogo oferecer a prévia 10.** A lista ainda mostra o AE2 como prévia 9. O manifesto e o SHA-256 do arquivo instalado confirmam a prévia 12. A oferta do catálogo substituiria a compilação local por uma versão anterior e poderia quebrar o vínculo com o Requester. Para confirmar o par no Windows, execute `python scripts/check-addons.py "$env:APPDATA/horizon/horizon-mods/ae2_horizon.hmod" "$env:APPDATA/horizon/horizon-mods/me_requester_lite.hmod"` no PowerShell, na raiz do repositório.
- Os testes usaram `horizon-prepare` com a cópia local e `AE2_TEST_RESOURCES` apontando para `work/p12/official-resources/26.4.1`. Cópias locais em `work/installed-before-preview12` e `work/world-before-preview12`. O par anterior à revisão final está em `work/installed-before-preview12-review`. O mundo pessoal não foi aberto.

### Testes e próximos passos

- 109 testes da biblioteca e três testes do ME Requester Lite. No Windows, use um manifesto temporário com `rlib` para os testes Rust do Requester. O limite de símbolos da DLL do Windows impede testar com o `cdylib` de depuração. Os módulos do jogo foram compilados pelo empacotador de grupo para WebAssembly. Passaram a checagem de dados, a de cada pacote e a verificação do vínculo.
- Em mundos de teste da Nightly 0342a42, `scripts/bridge.ps1` confirmou terminais e unidades nas mesmas coordenadas em dimensões diferentes, consulta sem retirar as sete esmeraldas remotas, depósito de três diamantes na unidade local, desconexão, menu da câmara e painel da âncora. A abertura do painel foi automatizada. Falta revisão visual em escalas diferentes.
- `scripts/requester.ps1 -WithInstalled` carregou os quatro módulos com Jade e JEI. O Requester consumiu dois dos três troncos, atingiu oito tábuas e reabriu com a meta mantida sem novo pedido.
- `scripts/smoke.ps1` verificou baús, TNT em queda, recusa de bloco protegido, troca espacial, CPU, avanço, bancada e reações na água. `scripts/recovery.ps1` reapresentou um registro real após fechar o cliente, confirmou a conclusão e devolveu uma vez o bloco de diamante e o baú com 17 esmeraldas. Logs em `work/p12-review/*-final.log`, `native.log`, `addon.log` e `visual.log`. Os testes funcionais precederam os três ajustes de recursos. Os módulos WebAssembly permaneceram idênticos e o teste visual usou o pacote final. O vínculo dos dois mods instalados foi reconferido.
- A seguir, simule interrupção no meio de um lote de escrita e conflitos de edição antes de ampliar a região. Teste duas pessoas simultâneas, um consumidor nativo de `MeGridStatus` e queda da TNT com recarga. A física contínua da TNT, transporte de entidades, integração de químicos e categorias especiais do JEI permanecem pendentes. Não prometa uma rede quântica completa entre dimensões.

## Histórico da prévia 11 · 24/12/2026

A versão era `0.8.7-preview.11` para o Horizon Nightly `ee172b7`, Minecraft 26.4.1. A referência continua sendo [AE2 NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7). A versão 26.1.16-beta é mais recente por data e atende outra linha do Minecraft. O pedido de atualização do catálogo da prévia 11 ainda não foi enviado. Aguarde o pedido do usuário para enviá-lo. Ele não quer acompanhamento de PRs do catálogo após o envio.

### O que mudou

- Acesso a padrões usa os slots reais e linhas de nove. O catálogo deixou de cortar em 256 definições. Índice por saída, decodificação por tick e orçamento compartilhado de cálculo. Limites em [API_GAPS.md](docs/API_GAPS.md).
- Quatro reações de Certus, melhorias de CPU no mundo, receitas de cartão e capacidade com sobras na bancada e na grade ME. A CPU recusa trocas com pedidos ativos. O controle de jobs reconfirma a rede após separações.
- API 0.3 em [API_03.md](docs/API_03.md). Revisar literais de Snapshot e correspondências de Change ao migrar addons. Tipos personalizados têm ícone de consulta, unidade e busca. Modelos de partes e editores de processamento são extensíveis.
- Guia com 20 capítulos PT/EN, 25 avanços principais, 381 desbloqueios, canais configuráveis, 68 regras de munição, TNT com queda por blocos e indicadores da âncora. Em mundos existentes, escolher backup ao abrir após a mudança de versão.

### Compilação e instalação

- Siga [BUILD.md](BUILD.md) com o mesmo SDK e Rust da prévia 10. Compile AE2 e [ME Requester Lite](https://github.com/thomasxd24/ae2-horizon-me-requester-lite) 0.1.0 juntos. Código do Requester em `6535c29`, com a dependência local da prévia 11. O pacote final do Requester depende só do AE2. O grupo com AE2 Lab destina-se a testes.
- Pasta local relativa a Documents/Codex em `2026-12-22/c/outputs/preview11`. Hash SHA-256 do AE2 de 6.980.474 bytes `aa859c462eba55ce92f305f939714124fd957595cf85102bec445e2046849e81`. Requester de 4.113.546 bytes `6b1c002f03a817187e59a3b201fd4b3381c00d058dfcfe46f08cbe7bcf804210`.
- Instalação local em `%APPDATA%/horizon/horizon-mods` com Jade 0.1.4 e JEI 0.4.9. O histórico do catálogo em `mod-browser.json` foi preservado. A listagem pode mostrar uma versão anterior. Backup da dupla anterior e dos registros em `2026-12-22/c/work/installed-before-preview11`. Nenhum mundo pessoal foi editado.

### Testes e pendências

- 103 testes Rust, `python scripts/check-preview11.py`, verificação de ambos os pacotes e `scripts/check-addons.py`. Índice nativo testado com 255/256/257/512 padrões e limites 4.095/4.096/4.097. A medição nativa não representa o tempo de um tick WASM com a rede cheia.
- `scripts/smoke.ps1` usa um mundo descartável. Cenários de baús, TNT, operação espacial e recusa de bloco protegido, avanço em sobrevivência, troca e devolução da melhoria da CPU, bancada, quatro reações de Certus e pó de Fluix. O servidor envia as sobras da bancada separadamente. O teste aguarda a atualização.
- `scripts/requester.ps1 -WithInstalled` confirmou oito tábuas e um tronco, com nova abertura sem duplicar o pedido. Uma compilação adicional com `-Lab` exercitou monitor, cartão e célula de 25 pedregulhos com os dois addons. Logs em `2026-12-22/c/work/p11`.
- Em uma cópia de um mundo de teste da prévia 10, estoque preservado e avanço de Certus persistente. Também conferidos ingredientes fora da água e receita de Fluix com redstone e quartzo. Trocar o nome do anfitrião em modo local herdou o progresso no teste. Validar avanços com dois jogadores simultâneos em servidor dedicado. Testar cancelamento após reconstrução e perda do addon em mundo real, provedores esparsos de terceiros e carga de 512 padrões no cliente.
- JEI 0.4.9 lista categorias fixas. O Horizon sincroniza os dados de munição e das seis receitas de água, mas as telas de categorias especiais ainda precisam de suporte do JEI. Faltam os dois gatilhos especiais de recursão e exploração espacial, tela completa da âncora, física contínua da TNT, testes da queda com recarga e mais capítulos. Próxima fase para ponte entre dimensões e recuperação espacial persistente. Preservar as recusas atuais até validar falhas e duplicação. A integração de químicos continua dependente de addon compatível.

## Prévia 10 instalada · 24/12/2026

Atualize a `main` antes de continuar. O [código 21624b4](https://github.com/gtlux34/ae2-horizon/commit/21624b457fa54042a82cd54a44af8b9b0d7a6bbb) é a prévia `0.8.7-preview.10` com API de addons `0.2.0`, SDK `ee172b7`, Rust 1.99.1, Minecraft 26.4.1. O launcher local foi atualizado para 0.2.127 e a instância continua no Nightly de 24/12. A referência é [AE2 NeoForge 26.4.1-alpha](https://github.com/AppliedEnergistics/Applied-Energistics-2/tree/v26.4.1-alpha/src/main/java/appeng/api). A beta 26.1.16 pertence a outra linha do Minecraft.

### Como retomar

1. Leia [API 0.2.0](docs/API_02.md), [compilação e testes](BUILD.md) e [limites do Horizon](docs/API_GAPS.md). O contrato público inclui os módulos reexportados em `src/api.rs`. Em `src/api/monitoring.rs` estão amostras compartilhadas por rede e tick, eventos, busca, consultas em lote e transferências de AE. Em `jobs.rs` estão as opções de CPU, simulação com faltas e controle dos pedidos ativos por dimensão, posição e sequência. Em `extensions.rs` estão os registros de recursos, armazenamento, faces, padrões, cartões, componentes de cabo, células, acesso sem fio e eventos espaciais.
2. A descoberta de capacidades WebAssembly funciona nesta compilação para Inscritora e Carregador. As partes de cabos com resposta variável usam aquisição por face. O acesso ME personalizado funciona dentro do grupo Rust. A restrição a dependências mistas continua relevante para a integração com Mekanism.
3. Para outro build, gere os dois pacotes usando a mesma cópia do SDK e valide com `scripts/check-addons.py`. O launcher pode rejeitar um addon ligado a outro hash mesmo com o mesmo número de versão. [ME Requester Lite de Thomas Tse](https://github.com/thomasxd24/ae2-horizon-me-requester-lite/tree/6535c291eb9552d5c41d3c98ca24ec09f4455062) foi recompilado sem alterar o Rust do autor. Use `scripts/prepare-requester.py` em um checkout limpo. Em Windows foi usado o empacotador local já presente em `2026-12-14/vej/work/tool-target/debug` com `wasm` apontando à raiz do Requester, seguido de `verify` e `cargo horizon-mod check`.
4. Para criar o addon de demonstração, use `python scripts/new-addon.py`. O modelo fica em `examples/ae2_lab` com sufixos `.in` porque o empacotador rejeita projetos Rust soltos dentro do AE2. Não distribua o Requester da compilação de teste com dependência adicional do Lab.

### Instalação e validação

- Os pacotes locais do teste final estão em `2026-12-22/c/outputs/preview10`. `ae2_horizon.hmod` tem 6.735.281 bytes e SHA-256 `7f62fc77cd228f45e5da3e6889875946137574dd29b15c109741f3b3800abad5`. `me_requester_lite.hmod` 0.1.0 tem 4.113.545 bytes e SHA-256 `ddca4e083cab6da7a38cd11094f5cebf6724438fe85a94fccc525bf90302ed83`.
- Os dois foram instalados e habilitados no perfil local ao lado do Jade 0.1.4 e JEI 0.4.9. O arquivo instalado é a prévia 10. O registro de catálogo em `mod-browser.json` foi preservado com os dados da 9 e pode exibir a versão antiga. Se o launcher substituir o arquivo por uma cópia do catálogo, confira os hashes e restaure a dupla compatível de `outputs/preview10`. A cópia anterior do mod, da lista e do registro está em `2026-12-22/c/work/installed-before-preview10`. Os mundos do jogador não foram usados.
- 95 testes Rust passaram. O script `smoke.ps1` passou com o AE2 sozinho, incluindo inventários, TNT, recusa de bloco protegido e ida e volta espacial com bateria finita. Em outro mundo foram testados os dois addons simultaneamente. O cartão do Lab gravou o estado online e a célula manteve 25 pedregulhos após recarregar. O teste com a dupla final e Jade e JEI confirmou que o Requester manteve oito tábuas a partir de três troncos, restou um tronco e não houve pedido duplicado após reabrir o mundo. O verificador rejeitou um par incompatível. Logs em `2026-12-22/c/work/p10`.
- A prévia 10 foi enviada à main. Em 24/12/2026 publicamos o [pré-lançamento](https://github.com/gtlux34/ae2-horizon/releases/tag/v0.8.7-preview.10) e enviamos o [pedido de atualização #3959](https://github.com/horizon-rust/horizon-mods/pull/3959) apenas para o AE2. O SHA-256 do download público confere com o pacote testado. O usuário pediu que não se acompanhem pedidos de atualização após o envio.

### Próximos testes

Priorize rede dividida e reunida durante uma assinatura, múltiplos jogadores e descarregamento de chunks, controle de pedidos após reconstruir uma CPU, perda de energia em inventário externo e simulação de transferência usando uma célula personalizada. Faltam testes no jogo para toda a superfície da API. Um recurso químico registrado precisa de implementação de armazenamento e visualização do addon. Os componentes de cabo reutilizam o modelo de importação. O provedor trabalha com padrões codificados convencionais. A API sem fio oferece acesso com alcance e o addon controla a tela, o vínculo e a bateria. Os limites espaciais descritos abaixo continuam em vigor.

## Prévia 9 instalada · 24/12/2026

**Comece aqui.** Atualize a `main` antes de trabalhar. Versão `0.8.7-preview.9` para Horizon Nightly `ee172b7`, Minecraft 26.4.1, SDK e Rust iguais aos da prévia 8. Leia [README.md](README.md), [BUILD.md](BUILD.md), [docs/API_GAPS.md](docs/API_GAPS.md) e [docs/ADDON_API.md](docs/ADDON_API.md).

O [código 3989a7c](https://github.com/gtlux34/ae2-horizon/commit/3989a7c6d158dcee0641c11fbbe34775b4a8e71b) gerou `ae2_horizon-0.8.7-preview.9.hmod`, 6.685.165 bytes, SHA-256 `65b8db0bb8c8f250467df1580925214b617277b4cd9cd56707778b353769e3db`. O instalado e a cópia em `outputs` conferem com o arquivo testado. Backup da prévia 8 e da lista de mods em `2026-12-22/c/work/installed-before-preview9`. A lista de mods estava vazia na instalação. Foi habilitado apenas o AE2, preservando Jade e JEI desativados.

### Integração

- Merge com histórico de [#7](https://github.com/gtlux34/ae2-horizon/pull/7) e [#9](https://github.com/gtlux34/ae2-horizon/pull/9), de @thomasxd24, em `c459d3a` e `3b36a99`. O [#8 foi encerrado com agradecimento](https://github.com/gtlux34/ae2-horizon/pull/8#issuecomment-8039690658) porque a correção já estava em `dcf935d`. A [issue #1](https://github.com/gtlux34/ae2-horizon/issues/1) acompanha as contribuições. A API abre caminho para add-ons separados. Nenhum add-on novo foi instalado.
- A dimensão registrada pelo Horizon é `ae2_horizon:spatial_storage`. O prefixo é o ID do pacote. A Porta precisava também de `data/ae2/horizon/menu/spatial_io_port.json`. A Âncora usa tickets próprios por posição. As operações espaciais usam tickets temporários e podem acordar a dimensão com comando fixo. O carregamento manual do jogador deve sobreviver à remoção da Âncora.
- O Horizon só aceita gravações de blocos, consultas de entidades e acesso a capacidades na dimensão em processamento. A troca usa duas etapas, uma por dimensão. Valida os dois lados, registra o estado anterior e prepara o lote. Confere novamente o conteúdo, a célula, os limites e a energia na origem antes de concluir. A energia e os dois slots entram na mesma transação. Em falha, restaura os blocos modificados e o registro do lote. O campo `ae2_spatial_status` no NBT da Porta ajuda a localizar a etapa.
- Na API 0.1.0, os métodos de rede e de interface `insert` e `extract` agora retornam `TransferResult` em vez do inteiro da proposta original. Uma transação interna reverte a cobrança e gravações parciais em erro. A consulta `amount` usa o total em 64 bits. O add-on deve propagar o erro e cancelar operações externas que exijam a quantidade exata.

### Validação

- 92 testes Rust passaram, incluindo falha de persistência com confirmação da transação externa, contagem de 6.442.450.941 itens, limites da área e dados de células inválidas. Os 60 JSON desta etapa são válidos. As 12 receitas espaciais são iguais às do [AE2 NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7). O pacote passou em `horizon-local-pack verify` e `cargo horizon-mod check`.
- Um consumidor Rust separado compilou contra a API e passou no teste de registro de melhoria. No Windows, o linker do perfil de teste da DLL encontrou 128.778 símbolos para um limite de 65.535. O ensaio usou o mesmo código como biblioteca Rust (rlib) num manifesto temporário. Falta validar um add-on WebAssembly completo no jogo.
- O teste em mundo isolado com JEI 0.4.9 e Jade 0.1.3 preservou uma célula formatada durante o reinício. A troca de volta recuperou o bloco de diamante e as 17 esmeraldas no slot 6 do baú. A presença do jogador impediu a captura. Uma reserva manual de chunk permaneceu após a remoção da Âncora.

- O roteiro `scripts/smoke.ps1` com o AE2 sozinho verificou o último slot dos dois baús, o pavio da TNT, a recusa de rocha-mãe sem pagamento e duas transferências com bateria finita. Cada troca da área de 2×2×2 exigiu 33.750 AE, além do consumo em repouso. Com 18.000 AE a operação foi recusada e o inventário preservado. Não houve erro do AE2 nos logs finais.

### Próxima sessão

1. O limite de 4.096 posições por operação inclui ar, mesmo na célula 128³. Antes de ampliá-lo, medir CPU e memória em regiões densas e implementar cópia em lotes com registro de recuperação persistente. A restauração atual fica em memória durante a sessão. Saída abrupta entre as fases ainda é um risco. Teste em cópias de mundos.
2. A prévia recusa áreas com entidades. O SDK pode informar sucesso mesmo que outro mod cancele o teleporte, e a dimensão inativa não resolve os identificadores. Implementar e testar confirmação na dimensão de chegada antes de habilitar. Faltam ticks agendados, texturas conectadas dos pilares, painel da Âncora e testes multiplayer.
3. Em 24/12/2026 publicamos o [pré-lançamento da 9](https://github.com/gtlux34/ae2-horizon/releases/tag/v0.8.7-preview.9) e abrimos o [pedido de atualização #3920](https://github.com/horizon-rust/horizon-mods/pull/3920) no catálogo. O download público tem o mesmo SHA-256 do pacote testado. O pedido preserva a versão 6.1 para Minecraft 26.3 e acrescenta a 9 para 26.4.1. Confira a revisão e a publicação no catálogo antes de abrir outro pedido. As anotações a seguir são históricas.

## Prévia 8 instalada · 24/12/2026

O alvo é `0.8.7-preview.8`, [Horizon ee172b7](https://github.com/horizon-rust/horizon/commit/ee172b7b26ebc080a62d0914363e5e3c4de68c84), Minecraft 26.4.1. Launcher local 0.2.124. Use o [SDK correspondente](https://github.com/horizon-rust/horizon/releases/tag/sdk-ee172b7b26ebc080a62d0914363e5e3c4de68c84) e Rust 1.99.1. A referência é o [AE2 NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7). A publicação 26.1.16-beta é mais recente por data, mas pertence à linha 26.1.

O [README](README.md) descreve o Guia de dez capítulos, as ferramentas, cartões, 32 tintas, Prensa de Nomes, Célula Criativa, baús e TNT pequena. A migração trocou o campo de orientação dos buffers por `block_energy_facing`, adaptou as posições dos slots, usou `slot_highlight_draw` e `compute_hand_fov` e incluiu o ícone da célula criativa na lista de mods. Leia [BUILD.md](BUILD.md) antes de compilar. Rode o teste no cliente além dos testes Rust.

### Pacote e testes

O [código dcf935d](https://github.com/gtlux34/ae2-horizon/commit/dcf935d6cca7bd27c73c33e692dbcf771a4d298c) gerou `ae2_horizon-0.8.7-preview.8.hmod` (6.573.640 bytes, SHA-256 `c0b0f09c09ed8b6e45ac4144c8235ef77d5f10506eda86c893bb1abd0ea87ed0`). O perfil do Horizon ficou com uma única versão do AE2 habilitada. A cópia em `outputs` e o pacote instalado têm o mesmo hash do teste. O backup da 7 está em `2026-12-22/c/work/installed-before-preview8` no workspace local. A atualização foi enviada à main, sem nova release ou pedido ao catálogo.

- Passaram 80 testes Rust, a leitura do pacote, `cargo horizon-mod check` e `scripts/smoke.ps1` com o AE2 sozinho. Os 164 JSON alterados na primeira etapa da prévia são válidos. Das 39 receitas, 37 têm o mesmo caminho na referência e correspondem após substituir tags de ferro, corantes e pó de pedra luminosa pelos ingredientes vanilla. Há duas receitas adaptadas da prensa, uma por faca.
- Em um mundo descartável PT-BR na Nightly ee172b7, o Jade 0.1.3 original identificou o Baú de Pedra do Céu e a tinta luminosa. O botão + do JEI 0.4.9 original transferiu duas tábuas para o Terminal de Fabricação ME e a saída mostrou quatro gravetos. Nenhum desses mods foi substituído. O teste também abriu os dois baús e o capítulo Pintura do Manual e mostrou o novo destaque no primeiro slot do baú.
- A célula criativa forneceu 64 esmeraldas e manteve a oferta. Duas prensas deram o nome “Rede Azul” a um diamante. O Aplicador pintou lã de vermelho por 100 AE. O Canhão quebrou vidro e aplicou tinta luminosa ciano em disparos separados de 1.600 AE. A TNT ativada por redstone destruiu o vidro vizinho.
- Após fechar e reabrir o mundo, continuaram presentes as três maçãs no último slot do baú, o filtro da célula, a oferta de esmeraldas, o diamante renomeado, a lã, a tinta e o Canhão com dois cartões de Energia, dois de Aceleração, quatro bolas e 198.400 AE. O Carregador transformou um livro em Manual. Os logs não mostraram erros do mod. Houve um aviso de desconexão do Horizon ao encerrar o segundo cliente.

### Revisão de contribuições de @thomasxd24

Obrigado a @thomasxd24 pelo diagnóstico da inicialização e pelas propostas. Os PRs abaixo foram lidos sem merge. A revisão de código não substitui testes das branches na nova Nightly.

- [#8](https://github.com/gtlux34/ae2-horizon/pull/8) — registro duplicado dos dois baús e da TNT. Na main a lógica de colocação/interação ficou em tipos separados da entidade de bloco. O PR elimina o registro explícito. Evite aplicar as duas estratégias juntas.
- [#7](https://github.com/gtlux34/ae2-horizon/pull/7) — base para o armazenamento espacial da prévia 9. Em `src/spatial.rs` a cobrança e a passagem da célula à saída são confirmadas antes da gravação de PLOTS e da troca. Há falhas ignoradas na alteração de blocos, dados e teleporte. Antes de integrar, validar origem e destino, implementar recuperação de troca parcial e testar interrupção e recarga com inventários e entidades. Medir a duração da operação de 128³ blocos.
- [#9](https://github.com/gtlux34/ae2-horizon/pull/9) e [issue #1](https://github.com/gtlux34/ae2-horizon/issues/1) — API para ME Requester, ExtendedAE e Applied Mekanistics. Em `src/api.rs`, separar falha de gravação de quantidade zero em `finish`. Testar reversão da cobrança se o add-on falhar ao persistir a célula. A consulta `amount` usa extração simulada limitada a `u32::MAX` apesar do retorno `i64`. Conferir a contagem numa rede maior e testar o add-on de exemplo no SDK atual.

### Próxima sessão

Atualize a main antes de continuar. Em dcf935d a simulação de merge dos PRs #7 e #9 indicou conflito em `docs/API_GAPS.md`, e a do #8 em `src/guide.rs` e `src/tiny_tnt.rs`. Revise as mudanças de SDK ao atualizar as branches. Seguem pendentes o teste em multiplayer, o guia completo, a animação das tampas, a TNT móvel e o disparo por ejetores. A API nova inclui `general_entity_tick`. As instruções das versões anteriores abaixo são históricas.

## Prévia 7 instalada · 23/12/2026

Versão `0.8.7-preview.7` do port, para Minecraft 26.3, Horizon Nightly `nightly-2026-12-20-c666da0`. Referência de comportamento e receitas em [AE2 NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7). O [README](README.md) explica como usar as novidades.

- Código na `main` até [8994e7d](https://github.com/gtlux34/ae2-horizon/commit/8994e7d). O pacote local `ae2_horizon-0.8.7-preview.7.hmod` tem SHA-256 `20f513a34b6e6351e5076ed101b78357acee47bb39ca8d5bda7f779db23bfa45`. O perfil ficou com uma única versão do AE2 habilitada e cópia de segurança da 6.1 fora de `horizon-mods`. O [pedido #3755](https://github.com/horizon-rust/horizon-mods/pull/3755) da 6.1 foi integrado ao catálogo em 23/12 sem falhas nos checks. A 7 ainda não foi publicada como release nem enviada ao catálogo.
- `cargo test --lib --locked --offline` passou nos 76 testes. As 13 receitas JSON alteradas coincidem com a referência. O pacote passou em `horizon-local-pack verify` e `cargo horizon-mod check`.
- No mundo isolado com AE2 e interface em português, a Célula de Visualização mostrou só os diamantes. Ao desligar o filtro, reapareceram os cinco lingotes. O P2P transferiu os oito diamantes sem duplicá-los. O modo escuro persistiu entre reinicializações. O Cartão de Memória copiou prioridade 37 entre Gabinetes. A grade ME melhorou uma portátil de 1k para 4k mantendo 15.321 AE e devolveu o componente de 1k. Também foram testados o Gabinete com portátil de fluidos e a fabricação, montagem e retirada da fachada de carvalho. A desmontagem de uma portátil vazia devolveu 15.321 AE na célula de energia. A Unidade de Fabricação com o Monitor de Armazenamento produziu o Monitor de Fabricação. O cartão ligou dois túneis de itens e foi limpo com Shift + usar no ar. As quatro cores da frequência apareceram iguais na entrada e na saída.

### Para a próxima sessão

1. Atualize a `main` e consulte o [README](README.md) antes de continuar. As fachadas e melhorias de células usam receitas dinâmicas na grade ME. As fachadas têm ícone genérico e não alteram a colisão. As cinco Células de Visualização ativas ficam no inventário do jogador. As preferências de tema são locais.
2. Repita os testes após reabrir um mundo com células cheias, filtros, fachadas e túneis montados. Confira o Baú ME e a Porta de E/S com portáteis de todos os níveis e teste em multiplayer. O ensaio da prévia 7 foi em um mundo descartável com apenas o AE2.
3. Armazenamento espacial e cartões do Aplicador de Cores e do Canhão de Matéria continuam pendentes. Para a próxima publicação no catálogo, use a versão e o hash do pacote que passar pela validação final.

## Prévia 6 instalada em 23 de dezembro de 2026

A [0.8.7-preview.6.1](https://github.com/gtlux34/ae2-horizon/releases/tag/v0.8.7-preview.6.1) foi instalada no Horizon Nightly de 20/12, com Minecraft 26.3 e SDK `c666da0`. Foram integrados, em ordem, os cinco PRs de [@thomasxd24](https://github.com/thomasxd24) para a [issue #1](https://github.com/gtlux34/ae2-horizon/issues/1).

| PR | Recursos |
| --- | --- |
| [#2](https://github.com/gtlux34/ae2-horizon/pull/2) | Células portáteis de itens e fluidos |
| [#3](https://github.com/gtlux34/ae2-horizon/pull/3) | Túneis P2P e Cartão de Memória |
| [#4](https://github.com/gtlux34/ae2-horizon/pull/4) | Painéis, barramentos de alternância, planos, monitores e âncora de cabo |
| [#5](https://github.com/gtlux34/ae2-horizon/pull/5) | Condensador, ponte quântica e peças de quartzo |
| [#6](https://github.com/gtlux34/ae2-horizon/pull/6) | Ferramentas de Fluix, facas de corte, bastão carregado e manipulador de entropia |

As células portáteis têm título e ajuda próprios em português e inglês, sem instruções de pareamento ou botão de pedidos de fabricação. Em `src/p2p.rs`, a taxa de transporte acompanha a transação. O teste `only_committed_transfers_are_billed_once` passou e cobre consultas simuladas, cancelamento e cobrança única. Os demais testes do colaborador não foram repetidos nesta integração.

A revisão 6.1 corrige a receita do Condensador. O Horizon não reconhecia as referências a vidro comum e pó de Fluix. Com os identificadores dos itens, a fabricação em sobrevivência funcionou. O [pedido de atualização do catálogo](https://github.com/horizon-rust/horizon-mods/pull/3755) reúne as novidades da prévia 6.

O pacote da prévia 6.1 compilou e passou na verificação do Horizon. Em um mundo isolado, conferimos em português o título e a ajuda das células de itens e fluidos e a troca para a grade compacta. A consulta pelo túnel P2P manteve os oito diamantes no barril. Após a retirada, os oito estavam no inventário e o barril ficou vazio. Ainda falta validar os demais recursos dos PRs em sobrevivência e depois de reabrir o mundo.

## Prévia instalada em 22 de dezembro

A versão anterior era a **0.8.7-preview.5**, no commit [444322d](https://github.com/gtlux34/ae2-horizon/commit/444322de74f1396e89a94e8cd346c896ee7c1c96). O alvo desta prévia é o Minecraft 26.3 no Horizon Nightly de 20/12, com o SDK `c666da0`.

### O que foi validado na prévia

- Os dois terminais sem fio guardam referências a blocos da rede ME. É possível remover a antena original e instalar outra na mesma rede sem refazer o vínculo. Para migrar um terminal antigo, abra-o uma vez com a antena original conectada. Se todos os blocos de referência forem substituídos, será preciso vincular o terminal de novo.
- Os terminais têm configurações de busca, ordenação e filtros, ajuda e acompanhamento dos pedidos de fabricação. A grade destaca o slot sob o cursor e mantém a quantidade de itens ou fluidos legível.
- Os 43 testes em Rust passaram. No Horizon, foram testados a migração do vínculo, a troca de antena com a tela aberta, a reabertura do mundo, o isolamento de uma rede vizinha e a fabricação em sobrevivência com dois cartões de energia.
- No teste de fabricação automática, a CPU selecionada produziu 12 tábuas e o plano com ingredientes faltantes impediu o início do pedido. No teste de fluidos, a célula conservou 500 mB após reabrir o mundo e o Provedor de Padrões enviou 250 mB ao tanque.

## Por onde continuar

1. Abra esta pasta no Codex e confira `git status`. No mesmo perfil do Windows, o projeto fica em `%USERPROFILE%\Documents\Codex\Projetos\ae2-horizon`. Para compilar a partir daqui, siga o [guia de build](BUILD.md). Com o SDK disponível, rode `cargo test --locked --lib`.
2. Confira as versões do NeoForge antes de escolher a próxima mudança. Nesta prévia, a referência para o Minecraft 26.3 foi o AE2 26.3.3-alpha. A 26.4.1-alpha introduziu o modo escuro e o destaque de slots, e a 26.1.16-beta levou o destaque à linha 26.1. O modo escuro dos terminais é um candidato para a próxima atualização. A interface está em `src/terminal_ui.rs` e o vínculo sem fio em `src/wireless.rs`. [Versões oficiais do AE2](https://modrinth.com/mod/ae2/versions)
3. A integração com Jade e JEI continua pendente. A Nightly recusou o Jade 0.1.3 e o JEI 0.4.9 instalados porque foram compilados para outra versão da API de transporte. Quando houver pacotes compatíveis, valide a exibição de informações no Jade e a transferência de receitas pelo botão **+** do JEI para o terminal de fabricação.

## Arquivos de teste neste PC

Dentro de `%USERPROFILE%\Documents\Codex\2026-12-22\c`, a prévia atual está em `outputs\ae2_horizon-0.8.7-preview.6.1.hmod` e os registros em `work\preview61-check.log` e `work\preview61-game.log`. A cópia de segurança está em `outputs\ae2_horizon-0.8.7-preview.5.hmod`. Os resultados da prévia 5 estão em `work\wireless-checked.log`, `work\final-crafting.log` e `work\final-fluids.log`. Esses registros são locais. Para repetir os testes dos atalhos, configure **Pegar bloco** na tecla **R** no perfil de teste.
