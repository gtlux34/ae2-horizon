# Applied Energistics 2 para Horizon

Prévia `0.8.7-preview.15` para Horizon Nightly de 01/01/2027, Minecraft 26.4.1, com o [SDK 0632bb9](https://github.com/horizon-rust/horizon/releases/tag/sdk-0632bb989214233e82dcd837950a521c15d97d02). A referência para esta linha do jogo é o [AE2 NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7). Atualize o jogo antes de substituir o pacote antigo. Deixe apenas uma versão do AE2 em `horizon-mods`.

## Preview 15

- Recompilamos o AE2 e os addons vinculados com o novo SDK e o linker Wasm do Horizon. Atualize cliente, servidor e addons juntos. A Preview 14 pode aparecer instalada mesmo após o Horizon ter interrompido o mod durante o carregamento.
- O ME Drive aceita uma célula por vez com Shift. O terminal transfere itens entre células comuns por uma ponte quântica energizada. Veja os controles abaixo.
- O armazenamento espacial no Overworld usa a troca de regiões do Horizon. Baús, entidades compatíveis e atualizações agendadas de blocos e fluidos acompanham a região. Faça backup antes de testar em um mundo importante.
- A [API 0.7](docs/API_07.md) oferece um serviço para consultar redes e solicitar fabricação por uma Interface ME. Outros módulos Wasm podem consultar páginas de uma célula de itens.
- Reduzimos as cópias de componentes e as alocações no terminal, o trabalho para simular inserções e as atualizações visuais de cabos e Drives vazios.

## Preview 14

- **Redes existentes** — Se o terminal estiver encostado diretamente no ME Drive, monte-o em um cabo ME de vidro, revestido ou inteligente. Nos terminais avulsos, deixe esse cabo atrás da tela. Cabos densos não recebem painéis.
- Corrigimos a sobreposição do conector dos terminais montados e a atualização dos braços do cabo ao ligar ou retirar o Drive.
- Com Shift pressionado, as pilhas novas aparecem nos espaços disponíveis do terminal sem deslocar as que você está usando. Soltar Shift reordena a lista. Uma página cheia continua estável.
- A fabricação aceita pedidos de 1 a 65.535 unidades. A CPU, o estoque e o orçamento de cálculo ainda podem limitar o pedido.
- Ajustamos o consumo de energia em repouso, a resistência de blocos e a iluminação de cristais e da TNT pequena. Os slots usam as cores de destaque do AE2 e o botão de tarefas respeita o topo da tela.
- As receitas de terminais aceitam os três painéis. A limpeza dos cinco tipos de cabo aceita bola de neve ou balde de água. Para tingir cabos em lote, use cabos Fluix sem cor.
- Confira a [auditoria da Preview 14](docs/AUDITORIA_14.md) e as limitações atuais. Recompile os addons vinculados e atualize os dois lados juntos.

## Revisão 13.2

O terminal agora lista os resultados dos padrões sem preparar as rotas de cada máquina. A leitura das células evita copiar os componentes para consultar conteúdo e configuração. As prioridades, a seleção de destinos e os custos de fabricação continuam nas operações de rede.

Mods que usam a nova capacidade `ITEM_STORAGE` do Horizon podem consultar quantidades nas cinco células comuns de itens. No SDK 050b304, módulos Wasm devem usar `amount` e evitar `page`, que interrompe o módulo. A consulta é somente leitura. Células portáteis, criativas, químicas e de fluidos ficam fora desse contrato. Atualize cliente, servidor e addons vinculados juntos.

## Correções de CPU e terminais na revisão 13.1

Obrigado a [allenplay7](https://github.com/allenplay7) pelas contribuições [#10](https://github.com/gtlux34/ae2-horizon/pull/10) e [#11](https://github.com/gtlux34/ae2-horizon/pull/11). A CPU conserva os dados de tela ao salvar um trabalho. Pausar e retomar têm comandos distintos. Atualize cliente e servidor juntos. Os terminais carregam nomes, ícones e o índice de receitas em lotes. Durante a primeira indexação, a ordem dos itens pode mudar e uma transferência de receita pode precisar de outra tentativa.

## API 0.6 e células químicas

Obrigado a [Thomas](https://github.com/thomasxd24) pelos PRs [#12](https://github.com/gtlux34/ae2-horizon/pull/12) e [#13](https://github.com/gtlux34/ae2-horizon/pull/13). A [API 0.6](docs/API_06.md) permite ligar portas de outros mods e verifica quanto pode sair pela face conectada. O [exemplo de cinco células químicas](examples/ae2_chemicals) inclui um adaptador para o Mekanism 0.7.0. Sem o Mekanism, as células continuam disponíveis. Recompile os addons vinculados junto com o AE2.

Padrões com recursos personalizados ficam bloqueados até existir entrega exata. Padrões antigos desse tipo ficam inativos. Para recuperar ingredientes de uma tarefa que já estava em andamento, use o cancelamento normal da CPU.

## Novidades da prévia 13

- **Provedor de Padrões** — o bloqueio por ingredientes e a trava de fabricação são independentes. Alterne entre sem trava, novo pulso, sinal alto, sinal baixo e retorno do resultado principal. Devolva o produto pelo provedor que enviou os ingredientes. A trava aguarda a quantidade inteira. Clique direito para voltar um modo.
- **Acesso a Padrões** — alterne entre visíveis, com espaço ou todos. O provedor que recebe o último padrão permanece na sessão. A busca inclui nomes traduzidos conforme o idioma disponível ao servidor. O cache pertence à sessão e distingue os componentes do padrão.
- **Ferramentas** — use uma faca de quartzo, digite um nome, selecione uma barra do inventário e retire a prensa. O Plano de Aniquilação conserva encantamentos por face. O Canhão de Matéria também funciona em ejetores. A tinta colore ovelhas sem causar dano. A munição comum pode atravessar vários blocos conforme a resistência.
- **Aparência** — os pilares espaciais distinguem eixos, pontas e centro. As tampas dos baús de pedra do céu se movem. O aplicador mostra a tinta e o cartão de memória mostra a frequência P2P. O ícone da fachada reconhece 346 materiais e usa pedra nos demais. A bancada e os barramentos reposicionam os slots ao mudar a escala.
- **Mundos** — No Overworld a região espacial pode ter até 32.768 posições e 4.096 pares diferentes, sujeita aos limites do SDK e do registro de recuperação. A troca recusa jogadores, recipientes abertos e ocupantes incompatíveis. Em outras dimensões o limite continua em 8.192 posições e as áreas devem estar livres. Preserve o registro de recuperação.
- **Compatibilidade** — Instale o ME Requester Lite compilado junto com o AE2.

## Correções da prévia 12.1

A tela da CPU segue a grade de seis linhas do AE2. Os terminais de fabricação e de padrões usam a altura compacta quando necessário. Esta revisão também habilita a tela do Condensador e corrige o piso sob os baús de pedra do céu, a ponte quântica e a TNT pequena.

O jogo fornece a textura de base dos três pós. O pacote define as cores e os pontos coloridos do pó de pedra do céu. Recompile os addons vinculados para esta revisão.

## Como usar a ponte quântica

- **Ponte quântica** — monte dois anéis de 3×3, com oito blocos e uma câmara no centro de cada um. Coloque uma singularidade do mesmo par em cada câmara. Mantenha as duas pontas carregadas e energizadas. Uma terceira ponta com a mesma frequência impede o pareamento.
- **Itens entre dimensões** — O indicador **R** marca um tipo disponível apenas na rede remota. Use Shift + clique esquerdo nesse item para trazê-lo a uma célula local. Use Shift + clique direito em uma linha local para enviá-lo. Cada clique move até uma pilha entre células comuns de itens em Drives ou baús ME. Passe o mouse para ver o estoque remoto. Quando há itens nas duas redes, o número do ícone é local. Retire os itens da rede local antes de usá-los no inventário. A fabricação usa o estoque local. Na mesma dimensão, a ponte continua unindo as redes.
- **Âncora espacial** — use a mão vazia para abrir o mapa de 11×11 chunks. O centro dourado marca a âncora e os quadrados verdes mostram os chunks mantidos carregados ao redor. O painel informa o total de chunks, os nós e o consumo. Agache-se ao usar para destacar os cantos no mundo.

## Outros recursos

- **CPU de fabricação** — com a CPU ociosa, use um componente de célula de 1k a 256k, um processador de engenharia ou um monitor de armazenamento. Troque a peça com outro componente. Agache e clique com a mão vazia para retirar a melhoria. Reserve espaço no inventário.
- **Certus** — jogue um cristal carregado na água com pó de Certus para obter dois cristais. Com um bloco de quartzo do AE2, faça um bloco germinante danificado. Repita com o bloco danificado e depois com o lascado até chegar ao imperfeito.
- **Cartões e células** — na grade, combine o item e cartões compatíveis. Use o item sozinho para retirar o primeiro cartão. A carga pode cair ao retirar um cartão de energia. Para ampliar uma célula, combine-a com um componente maior e recolha o anterior.
- **Padrões** — o terminal respeita os slots dos provedores de addons e divide listas longas em linhas de nove. A rede pode indexar mais de 256 padrões. O máximo por pedido na Preview 15 é 65.535 unidades. O limite de 256 linhas do plano aparece como aviso.
- **Canais** — edite `config/ae2_horizon/channels.txt` no servidor ou na pasta de jogo local antes de abrir o mundo. Use `DEFAULT`, `X2`, `X3`, `X4` ou `INFINITE`. Valores inválidos usam o padrão.
- **Progresso** — as metas de 8, 128 e 2.048 canais são verificadas ao abrir o terminal ou consultar a ferramenta de rede. Há 25 avanços principais e 381 desbloqueios de receitas.
- **Âncora e TNT** — use a mão vazia na âncora para ver chunks e gasto por tick. A TNT acesa desce um bloco a cada quatro ticks se houver ar embaixo.

Ao atualizar um mundo, escolha a opção de backup quando o Horizon avisar da mudança de versão. Para extensões, consulte as mudanças da [API 0.4](docs/API_04.md).

A [API 0.7.0](docs/API_07.md) adiciona o serviço de rede. A [API 0.6.0](docs/API_06.md) liga aos barramentos e terminais os recursos que outros mods já expõem. A [API 0.5.0](docs/API_05.md) oferece células e portas de recursos personalizados. A [API 0.4.0](docs/API_04.md) acrescenta uma consulta de energia, canais e estoque de itens simples pela Interface ME para addons independentes. A API vinculada permite acompanhar estoque, energia e pedidos de fabricação, escolher uma CPU e criar células, cartões e barramentos. Há um [exemplo completo](examples/ae2_lab) e um [guia em português e inglês](docs/ADDON_API.md).

**Se usar o ME Requester Lite**, instale o pacote compilado junto com esta versão do AE2. Um pacote de outra compilação pode ser recusado mesmo com a versão correta no nome. Coloque o bloco `me_requester_lite:requester` na rede ME com energia e um canal disponível. Clique com o botão direito segurando a quantidade desejada de um item. Com a mão vazia, clique de novo para consultar o estado. Para testar, configure oito tábuas de carvalho e guarde três troncos na rede. Com o padrão, provedor, montador e CPU disponíveis, devem sobrar um tronco e oito tábuas. O exemplo é um mod separado de [Thomas Tse](https://github.com/thomasxd24/ae2-horizon-me-requester-lite).

### Armazenamento espacial

1. Monte três linhas de Pilares Espaciais partindo do mesmo canto em direções perpendiculares. Para um interior de 2×2×2, faça cada linha com quatro pilares contando o canto compartilhado. O total é de dez pilares. Deixe a Porta de E/S Espacial e a fonte de energia do lado de fora.
2. Conecte a Porta e os pilares à rede ME. Verifique o tamanho, a eficiência e a energia necessária na tela da Porta. Cada linha de pilares compartilha um canal.
3. Coloque uma Célula de Armazenamento Espacial de capacidade suficiente na entrada. Deixe a saída livre e aplique um pulso de redstone. Aguarde o carregamento dos chunks. A célula formatada sai com o número de série e as dimensões.
4. Para recuperar a construção, use a célula na entrada de uma estrutura com as mesmas dimensões internas e aplique outro pulso. **A operação troca os dois volumes**. O que estiver na área de destino passa para a célula.

As células 2³, 16³ e 128³ limitam o comprimento de cada eixo. No Overworld, a operação aceita até **32.768 posições**, incluindo ar, com até 4.096 pares diferentes, 64 colunas de chunks, 1.024 entidades de bloco e 128 entidades por região. O limite de 8 MiB do registro de recuperação e o orçamento de trabalho do servidor também se aplicam. Itens soltos e animais compatíveis, como porcos, podem viajar com os blocos. Os ticks agendados de blocos e fluidos acompanham a troca nativa. Saia da região, feche os recipientes e mantenha a alimentação fora da área. Blocos indestrutíveis, jogadores e entidades incompatíveis impedem a troca.

Em outras dimensões, o caminho anterior admite até **8.192 posições** sem entidades e não transfere ticks agendados. Faça backup antes de testar em construções importantes.

Antes de alterar os blocos, o mod grava um registro por mundo em `spatial-transition.nbt`. Ao reabrir o mundo, mantenha a porta carregada e a célula no lugar. O mod pode reconhecer uma troca já concluída ou desfazer a preparação do destino quando a origem continua intacta. Se os blocos ou a célula divergirem, novas operações ficam bloqueadas para evitar sobrescrever dados. Preserve o registro e faça uma cópia do mundo antes de investigar. O registro não garante recuperação de uma gravação parcial do mundo.

A **Âncora Espacial** mantém carregados os chunks da rede enquanto estiver ativa. Ela gasta energia de acordo com o número de chunks e solta os que reservou quando fica offline ou é removida.

### Add-ons

A [API de add-ons](docs/ADDON_API.md) permite registrar dispositivos, cartões e células, consultar o estoque ME, mover recursos e solicitar fabricação. Os add-ons são pacotes separados. Esta versão inclui a API, sem instalar ME Requester, ExtendedAE ou Applied Mekanistics.

## Como usar a prévia 8

- **Manual do AE2** — coloque um livro no Carregador e use o guia na mão. Digite para pesquisar nos 20 capítulos em português ou inglês. Navegue com as setas ou PgUp e PgDn. Esc limpa a busca.
- **Aplicador de Cor e Canhão de Matéria** — carregue com energia e use Shift + botão direito para inserir munição do inventário. A Porta de E/S ME também pode abastecer as ferramentas. O Aplicador alterna a tinta ao usar no ar. Use no bloco para pintar por 100 AE. Há 16 cores comuns e 16 luminosas. O Canhão aceita bolas de matéria, pepitas de ferro, ouro ou cobre e bolas de tinta. Cada disparo custa 1.600 AE. As 68 regras em `data/ae2/recipe/matter_cannon` incluem 67 por tags de materiais. Só os materiais disponíveis no jogo podem ser carregados.
- **Bancada de Células** — coloque a ferramenta para escolher os filtros e instalar os cartões. O Aplicador tem dois espaços e o Canhão tem quatro. A bancada destaca apenas os espaços disponíveis ao passar o mouse. As duas ferramentas ocupam menos espaço em primeira pessoa sem alterar o campo de visão do mundo.
- **Célula de Armazenamento Criativa** — configure os recursos na Bancada de Células, depois coloque a célula no Gabinete ou Baú ME. As retiradas não esgotam os tipos selecionados. A Porta de E/S ignora a célula criativa para evitar transferências infinitas.
- **Prensa Inscritora de Nome** — use a tela da faca de quartzo ou a receita anterior com ferro e bigorna. Use uma ou duas prensas nas entradas externas do Inscritor e o item no centro. Uma prensa em branco remove o nome.
- **Baús de Pedra do Céu** — as versões comum e lisa guardam 36 pilhas cada. A **TNT Minúscula** aceita redstone, pederneira e carga de fogo. O pavio dura 80 ticks quando a ativação é direta.

O guia é um resumo próprio do port. A prévia 13 amplia o guia para 25 capítulos em português e inglês.

## Como usar as novidades da prévia 7

- **Células comuns e portáteis**. Combine a célula com um componente de capacidade maior na grade de fabricação ME. A melhoria mantém os dados e devolve o componente anterior. Se a nova célula não comportar os tipos ou filtros configurados, a receita fica indisponível. Para desmontar, esvazie a célula e use Shift + botão direito no ar com espaço no inventário. A Célula de Energia recupera a carga da portátil até sua capacidade de 200 mil AE. O Gabinete, o Baú ME e a Porta de E/S aceitam as portáteis.
- **Célula de Visualização**. Configure os filtros na Bancada de Células. Use a célula na mão ou Shift + clique nela no inventário do terminal de rede para ativar ou desativar. Até cinco células ativas ficam no inventário do jogador e acompanham a troca de terminal. Os filtros positivos se somam e os invertidos excluem os respectivos recursos. O filtro só muda o que aparece na lista.
- **Cartão de Memória**. Use Shift + botão direito em uma máquina para salvar e botão direito em outra compatível para aplicar. Funciona com a prioridade do Gabinete e do Baú, barramentos, Plano de Formação, Interface, Provedor de Padrões, emissores e Porta de E/S. Os estoques e cartões instalados ficam na máquina. Em túneis P2P, salve a entrada e aplique na saída. As cores representam os quatro dígitos da frequência. Shift + botão direito no ar limpa o cartão.
- **Fachadas**. Na grade ME, coloque um bloco sólido simples ou vidro no centro e quatro âncoras de cabo em cruz. A receita produz quatro fachadas. Use uma na face de um cabo de Fluix compatível. Shift + botão direito com uma chave de quartzo retira a cobertura. A textura acompanha o bloco no mundo. O ícone no inventário é genérico e a cobertura não altera a colisão do cabo.
- **Modo escuro**. Abra a engrenagem do terminal e marque Modo escuro. A preferência fica em `config/ae2_horizon/terminal-theme.txt` no perfil local.

O Monitor de Fabricação agora combina a Unidade de Fabricação com o Monitor de Armazenamento. Também foram recuperadas as seis receitas de desmontagem de blocos de Certus, o cabo inteligente denso, a fundição da poeira de Pedra do Céu e uma receita alternativa de painel.

As receitas que dependem dos dados da célula ou do material da fachada usam a grade de fabricação ME. A bancada comum e o JEI não oferecem essas receitas dinâmicas.

## Terminais e automação

O Gabinete ME tem dez slots e aceita as células de itens e fluidos de 1k, 4k, 16k, 64k e 256k. O Terminal de Fabricação ME tem uma grade 3×3 que se reabastece pelas células. O botão + funciona no JEI oficial a partir da versão 0.4.9. Os barramentos ME podem ser instalados no Cabo de Vidro ME ou no Cabo Inteligente ME de Fluix e transferem itens e fluidos entre a rede e os inventários ou tanques da face. O botão direito com um recipiente de fluido no terminal deposita seu conteúdo. O botão esquerdo sobre um fluido enche um recipiente compatível. A Interface plana pode ser montada no próprio cabo. Configure sua quantidade de estoque ou prioridade pela janela numérica. Use Shift + clique direito na face de um barramento com uma chave de quartzo ou a Ferramenta de Rede para soltar a peça e conservar o cabo. Para limpar um filtro, clique no slot com o cursor vazio. Os itens do mod estão na aba Applied Energistics 2 do inventário criativo. Os recursos visuais e as telas vêm das versões NeoForge 26.3.3-alpha e 26.4.1-alpha do AE2, com adaptações para o renderizador do Horizon.

O Terminal ME de Padrões compartilha a busca, a ordenação e a rolagem do estoque dos outros terminais. Use a lista de itens para guardar ou retirar itens da rede. Coloque um padrão em branco, monte a receita na grade fantasma e clique na seta para gravar. O JEI também pode preencher a grade. Coloque o padrão gravado em um Provedor de Padrões encostado em um Montador Molecular. Na mesma rede, faça uma CPU na forma de uma caixa preenchida com pelo menos um Armazenamento de Fabricação. Cada CPU usa um canal e executa um pedido por vez. Coprocessadores permitem enviar etapas em paralelo a vários Montadores. Clique com o botão esquerdo em um item fabricável sem estoque ou na lista de fabricáveis para escolher a quantidade. Use Escolher bloco (botão do meio por padrão) em um item fabricável que já tem estoque. O campo aceita expressões como 3*64/2 e =32 para atingir um total no estoque. Segure Shift para manter a posição dos itens durante atualizações. O botão lateral de altura alterna entre os tamanhos de tela disponíveis. Instale um Cartão de Fabricação no Barramento de Exportação e defina seu filtro para pedir itens em falta. O botão do cartão também permite pedir fabricação sempre.

As abas laterais do Terminal de Padrões alternam entre fabricação, processamento, ferraria e corte de pedra. Para ferraria, preencha os espaços de molde, item base e adição. No corte de pedra, use as setas para escolher o resultado. As receitas dos dois modos rodam no Montador Molecular.

Antes de gravar um padrão, ative a substituição de ingredientes para permitir alternativas da mesma receita que mantenham o resultado e os resíduos. Na grade de fabricação, o segundo botão permite usar 1.000 mB de fluido da rede no lugar de um balde cheio. Só o uso de um balde físico devolve o recipiente. No Provedor de Padrões, o bloqueio impede o envio de outra leva quando a máquina ainda contém um ingrediente da receita. Clique com a chave de quartzo em uma face do Provedor para direcionar a saída. Clique na mesma face para voltar a usar todas.

## Armazenamento e acesso à rede

- No Gabinete e no Baú ME, use o botão superior direito para definir a prioridade. A rede deposita primeiro nos destinos de maior prioridade e retira primeiro dos de menor prioridade. Passe o mouse sobre uma célula para ver os bytes, os tipos ocupados e o consumo em AE/t.
- Clique na lateral do Baú ME para instalar uma célula. Clique no topo para acessar somente o conteúdo dela.
- Na Porta de E/S, selecione o sentido antes de inserir uma célula à esquerda. O modo de esvaziar envia dados para a rede. O de preencher traz dados da rede. Os controles de ejeção definem quando a célula passa para a direita.
- No Emissor de Nível, clique com uma pilha sobre o filtro para selecionar o item. Use o botão direito com um balde cheio para selecionar o fluido. Clique com o cursor vazio para limpar o filtro. O Emissor de Energia usa a energia armazenada em AE. A saída de redstone fica no lado oposto à conexão ME.
- Para montar um terminal, clique na face livre de um cabo de vidro, coberto ou inteligente de espessura normal. Para montar o Provedor ou o Aceitador de Energia, primeiro converta o bloco em peça plana na bancada. Cada um dos novos tipos de peça ocupa uma face e pode aparecer uma vez por cabo. Use Shift e a chave de quartzo para remover a peça.
- No modo sobrevivência, carregue o Terminal Sem Fio ou o Terminal de Fabricação Sem Fio no Carregador. Coloque o terminal no encaixe superior direito do Ponto de Acesso Sem Fio energizado e retire-o no inferior. Use o terminal na mão principal. A ligação vale para esse ponto de acesso, na mesma dimensão. O alcance inicial é de 16 blocos. Quatro amplificadores aumentam o alcance para 24 blocos. A grade de fabricação acompanha o item.

No processamento, indique os ingredientes à esquerda e coloque o resultado principal no primeiro espaço da direita. O clique esquerdo copia a quantidade da pilha e o botão direito acrescenta uma unidade ou retira uma unidade com o cursor vazio. Use os controles de página para preencher até 81 entradas e 27 saídas de itens por padrão. Encoste o Provedor em uma máquina que aceite os ingredientes pela face de contato. Devolva os resultados pelo Provedor, por um Barramento de Importação ou pelo Terminal ME. A CPU espera os itens do padrão voltarem à rede. [Padrões no NeoForge](https://guide.appliedenergistics.org/26.3/items-blocks-machines/patterns/)

Quando integra uma CPU válida, o Monitor de Fabricação mostra o item solicitado e quanto falta produzir. Clique na CPU para ver os itens armazenados, em fabricação e agendados, com quantidades ao passar o mouse. Use a barra lateral para trocar de página e os botões para pausar, retomar ou cancelar o pedido. Um Montador Molecular com padrão próprio envia o resultado a um inventário adjacente que o aceite. A receita do Monitor de Fabricação combina uma Unidade de Fabricação com um Terminal ME. [Monitor no NeoForge](https://guide.appliedenergistics.org/26.3/items-blocks-machines/crafting_cpu_multiblock/)

O Barramento de Armazenamento ME disponibiliza os inventários adjacentes para os terminais, a fabricação automática e os demais barramentos. Configure filtros, prioridade, leitura e escrita, visibilidade e extração. A Interface ME e sua versão plana têm nove slots de configuração e nove de estoque, com os cartões de Imprecisão e Fabricação. O Terminal de Acesso a Padrões permite consultar e editar os padrões dos provedores ativos da rede, com pesquisa e rolagem. As cinco famílias de cabos têm as 16 cores adicionais e mantêm as redes de cores diferentes isoladas. O Fluix conecta-se a todas as cores. Os cabos normais preservam a cor ao instalar e remover barramentos.

Uma rede sem Controlador ME funciona com até oito dispositivos que usam canal. O Controlador ME disponibiliza até 32 canais por face. Cabos normais conduzem até oito canais e cabos densos conduzem até 32. Os cabos inteligentes indicam a carga de cada ramificação, na escala de um canal por marca ou quatro canais por marca no cabo denso. Use a Ferramenta de Rede para ver a contagem de canais da rede. Controladores válidos se tocam e cabem em um volume de até 7 × 7 × 7. Controladores separados na mesma rede entram em conflito. O controlador armazena 8.000 AE por bloco e aceita FE a 2 FE por AE.

Clique no Controlador ME ou use a Ferramenta de Rede em um dispositivo para abrir os detalhes da rede. A tela mostra os canais em uso, a energia armazenada, a capacidade e as taxas de entrada e consumo. Use o botão lateral para alternar entre AE e FE. A lista agrupa dispositivos iguais e destaca os que ficaram sem canal. Passe o mouse sobre um dispositivo para ver a quantidade instalada, o consumo em repouso e a capacidade de geração.

Use a Ferramenta de Rede apontando para o ar para abrir os nove slots de cartões. Ao carregar a ferramenta, esses cartões também ficam acessíveis na lateral das telas de upgrade. Os cartões viajam com a ferramenta quando ela sai do inventário. Clique no painel lateral para instalar ou retirar um cartão. Shift + clique devolve cartões instalados ao inventário. Os painéis usam o layout vertical original do AE2.

| Dispositivo | Cartões aceitos |
| --- | --- |
| Inscriber | Até quatro de Aceleração. A taxa de trabalho e o consumo por tick sobem juntos. |
| Câmara de Vibração | Três encaixes para Aceleração e Energia. Aceleração aumenta a geração máxima e Energia aumenta o rendimento por combustível. |
| Barramento de Importação | Cinco encaixes para Capacidade, Aceleração, Redstone, Imprecisão e Inversão. |
| Barramento de Exportação | Cinco encaixes para Capacidade, Aceleração, Redstone, Imprecisão e Fabricação. O cartão de Fabricação permite pedir itens à CPU. |
| Montador Molecular | Até cinco cartões de Aceleração. |
| Porta de E/S | Três encaixes para Aceleração e Redstone, com até um cartão de Redstone. |
| Emissor de Nível | Um cartão de Imprecisão ou de Fabricação. |
| Células de itens de 1k a 256k | Quatro encaixes para Imprecisão, Inversão, Distribuição Igual e Destruição de Excedentes. |

A Bancada de Células guarda as configurações na própria célula. Use o botão **P** para copiar os tipos armazenados para o filtro e o botão direito no mesmo botão para limpar a partição. **F** muda o modo de comparação com um cartão de Imprecisão instalado. O botão do cartão de Redstone nos barramentos alterna ignorar o sinal, operar com sinal baixo, operar com sinal alto e operar por pulso.

Os dois Terminais Sem Fio aceitam até dois Cartões de Energia. Cada cartão acrescenta 1,6 milhão de AE à bateria. Ao retirar um cartão, a carga fica limitada à nova capacidade. Para vincular o terminal, use o painel direito de uma antena ligada. Depois do vínculo, pode retirar ou substituir a antena, mantendo o caminho entre a nova antena e a rede. O vínculo usa blocos da rede presentes no pareamento, priorizando o Controlador, o Gabinete ou o Baú ME. Se substituir todos os blocos de referência, refaça o vínculo. Para migrar um terminal antigo, abra-o uma vez com a antena original conectada. O terminal procura a antena ativa mais próxima da mesma rede dentro do alcance e permite trocar os cartões mesmo sem sinal.

A grade do terminal destaca o slot sob o cursor com um contorno, inclusive ao exibir fluidos.

Nos terminais sem fio, abra a engrenagem para ajustar a busca, a ordenação e os filtros. O botão de ajuda explica os atalhos. O martelo mostra as CPUs e os pedidos em andamento. As preferências de busca valem durante a sessão do jogo.

Use a célula portátil na mão para acessar os itens ou fluidos que ela guarda. A bateria começa com capacidade de 20 mil AE e aceita até dois Cartões de Energia, que acrescentam 160 mil AE cada. O Plano de Formação aceita cartões de Capacidade, Imprecisão e Inversão.

O Aplicador aceita Energia (até 2), Distribuição Igualitária e Destruição de Sobras. O Canhão aceita Energia (até 2), Aceleração (até 4), Imprecisão, Inversor e Destruição de Sobras. Os limites de cada cartão respeitam o total de espaços da ferramenta. [Compatibilidade no NeoForge](https://github.com/AppliedEnergistics/Applied-Energistics-2/blob/v26.4.1-alpha/src/main/java/appeng/init/internal/InitUpgrades.java)

O Terminal ME e o Terminal de Fabricação ME iluminam o ambiente quando estão energizados. O vidro de quartzo e o vidro de quartzo vibrante conectam as bordas entre si. O vidro vibrante emite luz de nível 15 e produz partículas estacionárias. As famílias decorativas de Certus, Fluix e Pedra do Céu incluem lajes, escadas e muros. As ferramentas de quartzo de Certus e do Nether usam o nível de mineração e a durabilidade do ferro.

Os meteoritos geram em chunks novos do Overworld, com Pedra do Céu, drusas e cristais de Certus e um Cubo Misterioso no centro. As drusas geram brotos de Certus que crescem com o tempo. A Bússola de Meteoritos aponta para o Cubo Misterioso existente mais próximo dentro de 2.784 blocos no Overworld. A receita provisória usa uma bússola comum e um cristal de Certus. Com comandos ativados, `/locate structure ae2:meteorite` também ajuda a encontrar um ponto de geração em uma área inexplorada. A prévia inclui crateras em terra e meteoritos submersos.

Coloque o Terminal ME encostado no Gabinete ME, ou ligue os dois com Cabo de Vidro ME de Fluix. Insira uma célula no gabinete. Busque pelo nome exibido, pelo identificador do item ou pelo namespace com `@mod`. Use os botões à esquerda para alternar entre nome, quantidade e mod e inverter a ordem. A roda do mouse e a barra lateral rolam os resultados por linha. Use Shift + clique para depositar itens do seu inventário ou retirar os itens exibidos. Também é possível depositar a pilha no cursor clicando na área de armazenamento e retirar uma pilha clicando com o cursor vazio. Os itens ficam gravados dentro da própria célula, inclusive ao removê-la do gabinete.

Coloque a Câmara de Vibração ou o Gerador de Ressonância de Cristal junto à rede ME, diretamente ou por cabos. Abra a câmara e insira combustível de fornalha no slot. Ela gera até 40 AE por tick e reduz a queima quando a rede não precisa de energia. Um gerador de ressonância por rede produz 20 AE por tick sem combustível.

As células de energia normal e densa armazenam 200.000 e 1.600.000 AE. A célula criativa fornece energia ilimitada. O Terminal ME precisa de uma rede alimentada para exibir, receber ou entregar itens. O gabinete e o terminal consomem energia em repouso, e a rede gasta 1 AE por item transferido. As células de itens mantêm o conteúdo quando acaba a energia.

O Energy Acceptor e sua versão plana recebem energia de outros mods por `horizon:energy` e convertem 2 FE em 1 AE. O buffer de entrada comporta até 3.200.000 FE. Conecte a saída de energia de um mod compatível a uma face do receptor e ligue-o à rede ME.

O Gabinete ME exibe as células nos encaixes do bloco e acende os indicadores de estado quando a rede está alimentada. O Inscritor mostra as prensas e o material em processamento na abertura, com movimento das placas ao terminar uma operação. O Cabo de Vidro ME de Fluix se estende até o Inscritor, inclusive em instalações salvas na 0.8.0. A busca do terminal exibe uma mensagem quando nenhum item corresponde e destaca em vermelho o aviso de falta de energia.

As receitas de sobrevivência incluem o Terminal ME, o Gabinete ME, as cinco células de itens, o receptor, as duas células de energia recarregáveis, os dois geradores, o Inscritor e os cabos de vidro de Fluix. As células de itens podem ser montadas com a carcaça e seu componente de armazenamento ou pela receita completa da mesma capacidade. A bancada alterna as duas formas do receptor. Use o cortador de pedras para moer Certus, Fluix ou Pedra do Céu e uma fornalha para obter silício do pó de Certus. A célula de energia criativa permanece exclusiva do modo criativo.

Clique com um cristal de Certus no Carregador e retire o cristal depois de carregado. O Carregador também transforma uma bússola comum em Bússola de Meteoritos. Alimente os contatos da máquina com AE, FE ou uma Manivela de Madeira. Jogue um Certus carregado, uma redstone e um quartzo do Nether perto uns dos outros na água para obter dois cristais de Fluix. Certus carregado com pó de Fluix produz um cristal de Fluix. As receitas provisórias de bancada foram substituídas por esses processos.

Coloque o Acelerador de Crescimento ao lado de uma drusa de Certus, de uma drusa de ametista ou de uma planta compatível. A máquina acelera os blocos vizinhos enquanto recebe energia pelo eixo superior e inferior da carcaça, inclusive com uma Manivela de Madeira.

No Inscritor, coloque uma prensa em uma das ranhuras externas e o material de impressão na entrada central. Use ouro para lógica, Certus para cálculo, diamante para engenharia e silício para o circuito de silício. As quatro prensas vêm dos meteoritos, permanecem na máquina após o uso e podem ser copiadas com um bloco de ferro. Para montar um processador, coloque o circuito impresso e o silício impresso nas ranhuras externas e redstone no centro. Conecte o Inscritor a uma rede ME alimentada ou forneça FE direto. Os botões laterais controlam a separação por face, a exportação do resultado e o limite de itens por entrada.

O `.hmod` contém o mod WebAssembly, os recursos e o código-fonte. Use a build indicada, coloque o pacote na pasta `horizon-mods` da instância e ative `mod.ae2_horizon:true` no arquivo `horizon-mods.txt` da instância. A aba Applied Energistics 2 do modo criativo oferece o gabinete e as células.

Para compilar a partir do código-fonte, use o SDK da build `050b30414bdb49c022cc73e0bcdee6af25f6ea6a` com o Rust 1.99.1 e execute `cargo horizon-mod build --wasm`. `cargo test --locked` executa os testes unitários. Os avisos e créditos estão em `NOTICE`.
