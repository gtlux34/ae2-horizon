# Auditoria da Preview 14 · 30/12/2026

A referência para Minecraft 26.4.1 é o [AE2 NeoForge 26.4.1-alpha](https://modrinth.com/mod/ae2/version/4pgZQmq7). A [26.1.16-beta](https://github.com/AppliedEnergistics/Applied-Energistics-2/releases/tag/v26.1.16-beta) saiu depois para 26.1.2 e trouxe de volta o realce de slots já presente na referência. A conferência usa o [código da versão](https://github.com/AppliedEnergistics/Applied-Energistics-2/tree/v26.4.1-alpha) e um JAR conferido pelo SHA-512. A compilação usa o SDK 050b304. A rodada inicial usou o Horizon a397cae no Windows. A rodada de cabos usa o [fbf1ec3](https://github.com/horizon-rust/horizon/commit/fbf1ec3bd1fa6b7749fb4e9c66f58f94a2e6c5b6), ainda no Minecraft 26.4.1.

## Cobertura

A [planilha CSV](AUDITORIA_14.csv) cobre 3.044 entradas de dez grupos de arquivos da referência. Para reproduzir a comparação na raiz do port, rode `python scripts/audit-neoforge.py caminho/ae2.jar docs/AUDITORIA_14.csv`. O script verifica a versão, compara os campos JSON e os bytes das texturas e aponta os módulos Rust relacionados às receitas especiais. Para conferir nomes, referências e modelos locais, use também `scripts/check-preview11.py` e `scripts/check-assets.py`.

| Grupo | Resultado | Como interpretar |
| --- | --- | --- |
| Itens | 353 de 364 com definição | Oito de depuração e três identificadores internos ficam separados. Blocos com item próprio contam aqui. |
| Blocos | 97 de 102 com definição | Quatro blocos de depuração e o contêiner interno de cabos ficam separados. O port representa cabos e algumas partes com blocos adicionais. |
| Receitas | 216 iguais, 240 adaptadas, 100 para revisão em Rust | Entre as 456 com arquivo direto, nenhuma divergência em formato da grade ou resultado declarado. Tags, tipos de ingrediente e condições podem mudar a aceitação. |
| Telas | 54 arquivos originais, 31 associados diretamente | Os demais incluem esquemas, elementos compartilhados, diálogos e modos. A lista de arquivos é diferente da lista de telas jogáveis. |
| Modelos e texturas | 551 modelos e 862 PNG da referência | Alguns usam outra composição, variantes, desenhos dinâmicos ou recursos do jogo. Ausência do mesmo caminho exige inspeção visual. |
| Demais dados | 101 tabelas de saque, 407 avanços, 44 tags e 3 recursos de geração | Conferência por arquivo. A recompensa de aldeão pesquisador de Fluix não tem tabela direta no port. |

Uma definição indica que o identificador existe. Ela não garante comportamento idêntico em cada orientação, estado, rede ou ambiente multijogador. As telas foram verificadas no cliente Horizon. A comparação com o NeoForge usou dados e código, sem uma segunda sessão jogável lado a lado.

## Correções verificáveis

- **Terminal com Shift.** O port conservava as chaves visíveis e descartava todas as novas. A lógica de `Repo.updateView` do original conserva as posições e permite novas entradas. A página agora atualiza os totais e ocupa espaços livres sem deslocar o alvo de outro clique. A identificação inclui componentes. Uma página cheia só volta a ordenar quando Shift é solto. Busca, filtros e rolagem continuam valendo.
- **Pedidos.** O terminal, barramentos e a API compartilham o intervalo de 1 a 65.535 unidades por pedido. Esse teto decorre do campo de 16 bits do port. O cálculo continua limitado a 20.000 etapas por plano e 40.000 por tick. Uma CPU pequena pode recusar um pedido válido.
- **Energia.** O controlador passou de 6 para 3 AE/t e a unidade ME de 1 para 2 AE/t mais as células. Barramentos de armazenamento, importação, exportação e o emissor de energia usam 1 AE/t. Blocos de CPU usam 1 AE/t. Os terminais montados mantêm 0,5 AE/t. Valores conferidos em GridNode, ControllerBlockEntity, DriveBlockEntity e AbstractReportingPart. A carga do acelerador de crescimento já era contabilizada na máquina.
- **Receitas.** Foram ajustados 94 arquivos. Os três painéis servem nas receitas de terminal, monitor de armazenamento e ferramenta de rede. O terminal de acesso a padrões aceita as duas formas do provedor. Remover a cor aceita neve ou água. O tingimento em lote usa cabos Fluix sem cor. Vários ingredientes voltaram a usar as tags do AE2.
- **Blocos.** Foram revistas 31 definições. Entre os ajustes estão dureza, resistência a explosões, sons e exigência de ferramenta. Os três brotos e o aglomerado de Certus têm luz 1, 2, 4 e 5. A TNT pequena emite luz 2.
- **Interfaces.** As cores de fundo e borda do slot seguem AESlotWidget. Os terminais de fabricação e codificação usam os mesmos limites para desenhar e acionar o botão de tarefas, inclusive quando falta espaço acima da tela.
- **Terminais e cabos.** O [CableBusContainer](https://github.com/AppliedEnergistics/Applied-Energistics-2/blob/v26.4.1-alpha/src/main/java/appeng/parts/CableBusContainer.java) liga o terminal à parte central. As quatro versões avulsas do port aceitam a rede apenas pelo cabo de vidro, revestido ou inteligente atrás do painel. Encostar no Drive não abre caminho para a rede. O terminal montado conserva a conexão interna. Os braços dos cabos são atualizados com as conexões físicas do cálculo de canais. Os modelos montados de terminal e receptor de energia já trazem o conector, por isso removemos a segunda peça e separamos os indicadores laterais da carcaça.

## Como testar

Para os testes de jogo, use mundos descartáveis e desligue outras cópias do AE2. Os scripts aceitam o argumento `-Runtime` para apontar para o jogo instalado. Os testes de integração verificam o vínculo exato dos módulos Wasm.

| Roteiro | O que verificar |
| --- | --- |
| `scripts/cable-check.ps1` | Cinco famílias de cabos entre a célula e o Drive, remoção e recolocação do Drive, terminal montado, cabo denso e quatro painéis com orientação correta ou invertida, inclusive em contato direto com o Drive. |
| `scripts/smoke.ps1` | TNT e baús, transferência e recusa espacial, CPU, avanços, devolução de componentes, limpeza com neve, painéis e quatro reações de Certus. |
| `scripts/requester.ps1 -WithInstalled -Chemicals` | Manter Shift, depositar pedra, terra e maçã e conferir 17, 9 e 5 na célula antes de soltar. Depois fabricar oito tábuas com dois de três troncos e reabrir sem pedido duplicado. Usa Jade e JEI. |
| `scripts/chemicals.ps1` | Leitura de células comuns e recusa de escrita direta. Conferir as operações químicas de importação, exportação, reversão e recarga com 750 mB. A sonda é exclusiva deste teste. |
| `scripts/bridge.ps1` | Estoque remoto só para leitura, depósito local, desconexão, Câmara Quântica e painel da Âncora. |
| `scripts/visual-audit.py` | Conferir 196 blocos e 45 telas nas escalas 1, 2, 3 e 4. O parâmetro `--terminals-only` repete as duas telas com ajuste do botão de tarefas. |

## Atualização do Horizon

O SDK fbf1ec3 também oferece `menu_quick_move_v2`, que permite marcar uma pilha como completamente transferida, e `remesh_section` e `remesh_sections`, que permitem reconstruir trechos da geometria do cliente. O terminal do port já trata o clique pelo menu virtual. A correção do Shift mantém a ordenação e preenche as posições livres. Os braços do cabo são estados enviados aos clientes. Esta versão conserva o SDK 050b304.

## O que ainda depende de trabalho

| Área | Situação e próximo teste |
| --- | --- |
| Células e addons | O [pedido #30663](https://github.com/horizon-rust/horizon/issues/30663) recebeu a [correção #30681](https://github.com/horizon-rust/horizon/pull/30681). O SDK fbf1ec3 já expõe `ItemStorage::page` ao consumidor Wasm. Migrar os dois módulos e testar duas páginas entre módulos Wasm, troca da célula e recusa de escrita. Até lá use apenas a consulta por chave. |
| Porta espacial | O [pedido #30664](https://github.com/horizon-rust/horizon/issues/30664) recebeu a [mudança #31016](https://github.com/horizon-rust/horizon/pull/31016). O SDK fbf1ec3 oferece `region_occupied` e `exchange_region` para regiões carregadas. A Preview 14 mantém o diário, 8.192 posições e 4.096 pares distintos. Não move entidades nem ticks agendados. Validar energia, falha, recuperação e passageiros antes de migrar. |
| Ponte quântica | Na mesma dimensão, as redes se unem. Entre dimensões a leitura foi confirmada. As escritas continuam desligadas. Solicitamos [transferências atômicas entre níveis](https://github.com/horizon-rust/horizon/issues/31148). |
| Químicos | A sonda usa uma porta de teste. Falta comparar tanques, recipientes e máquinas reais do Mekanism. A fabricação química segue bloqueada até existir entrega exata e cancelamento seguro. Thomas cuida do Applied Mekanistics em separado. |
| Limites da auditoria | Faltam ensaios extensos com servidores multijogador, redes grandes, cada variante de modelo e estados intermediários das telas. O roteiro de capturas cobre um estado por bloco, além de 45 telas em quatro escalas. Os testes automatizados de abertura e cor não avaliam sozinhos a legibilidade. |
