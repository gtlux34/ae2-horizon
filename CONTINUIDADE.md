# Onde paramos no AE2 Horizon

## Prévia 7 em desenvolvimento · 23/12/2026

Base de comportamento e receitas em [AE2 NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7). O jogo continua no Minecraft 26.3, SDK `c666da0`. A prévia 6.1 continua instalada até a validação final.

- Etapa 1 concluída em código. Os 72 testes Rust passaram. As portáteis entram no Gabinete, no Baú e na Porta de E/S. A grade ME reconhece 40 melhorias de células. Shift + usar desmonta uma célula vazia se houver espaço. A Célula de Visualização usa a Bancada de Células e fica no inventário, com até cinco filtros ativos por jogador. Use a célula na mão ou Shift + clique no inventário de um terminal ME para alternar.
- Etapa 2 implementada. Cartão de Memória para configurações de máquinas, correções de P2P, fachadas e modo escuro nos terminais. Os 75 testes Rust passaram, assim como a verificação do pacote. Já testados em mundo isolado o P2P de itens, a melhoria de uma portátil preservando os 15.321 AE, a fabricação e montagem de fachadas de carvalho, o modo escuro entre reinicializações e a cópia de prioridade 37 entre dois Gabinetes. Corrigidos o segundo clique que limpava o cartão e a troca de itens no criativo. Aguardando a verificação do pacote final. O armazenamento espacial fica para outra atualização.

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
