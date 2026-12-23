# Onde paramos no AE2 Horizon

## Prévia 8 em validação · 23/12/2026

Base NeoForge 26.4.1-alpha no Horizon Nightly c666da0. Os 80 testes Rust passaram. Esta etapa inclui Célula Criativa, baús, Prensa de Nomes, Guia, TNT pequena, Aplicador de Cores, Canhão de Matéria e 32 tintas. A validação no jogo inclui versões locais do Jade 0.1.3 e JEI 0.4.9 recompiladas para o SDK do perfil. A instalação anterior continua intacta durante os testes.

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
