# AE2 Horizon API 0.2.0

[Basic setup / Instalação básica](ADDON_API.md) · [Rust](../src/api.rs) · [NeoForge reference](https://github.com/AppliedEnergistics/Applied-Energistics-2/tree/v26.4.1-alpha/src/main/java/appeng/api)

## Guia em português

O jogo precisa carregar o mesmo módulo WebAssembly contra o qual o addon foi compilado. Use um único checkout do SDK e declare o AE2 nas dependências do Cargo e do Horizon. Para começar com o exemplo, execute os comandos abaixo na raiz do AE2. O gerador requer Python 3.11 ou superior e uma pasta de destino nova.

```powershell
python scripts/new-addon.py
Set-Location target/ae2_lab
cargo horizon-mod build --wasm
python ../../scripts/check-addons.py target/horizon-mod/ae2_horizon.hmod target/horizon-mod/ae2_lab.hmod
```

Instale os arquivos juntos. Se já tiver outros addons, confira a lista completa com o verificador antes de substituir o AE2. Ele valida os hashes dos módulos e seus vínculos. Para validação do formato use também `cargo horizon-mod check`. A versão da API em Rust é independente da versão do mod e do campo `api` do Horizon.

### Ciclo de vida

Registre os tipos e callbacks em `Hooks::register`. Use identificadores com namespace próprio. No servidor, faça as operações de rede em `level_tick_post`, quando a entidade de bloco já voltou ao mundo. Renove o acesso a cada operação. A lógica da interface deve validar jogador, distância, dimensão e permissão antes de executar comandos. O acesso por posição é destinado a código de mods confiáveis.

### Estoque e energia

- `network_at` exige uma conexão ativa. `node_state` distingue falta de energia e estado online. `snapshot` cria uma leitura ordenada. Consulte várias chaves com `amounts` ou filtre por identificador com `search`, com até 256 resultados por página.
- `watch_network` registra um serviço por ID, nível e posição. Informe o intervalo em ticks. Observadores da mesma rede compartilham a amostra naquele tick. A primeira leitura envia o estoque inicial. As seguintes informam alterações líquidas, inclusive quantidade zero quando um recurso desaparece. O serviço também recebe intervalos sem mudança. Use `unwatch_network` ao descarregar o bloco. Reinstale a assinatura ao recarregar.
- `insert` e `extract` cobram energia. `inject_energy` e `extract_energy` trabalham em AE inteiros. Sempre confira o total retornado. A simulação não grava. Cancele a transação externa se o destino recusar parte do movimento. Nem toda bateria aceita energia. Uma rede criativa não absorve energia.
- `wireless_network` retorna rede, ponto de acesso e distância se houver cobertura. O addon precisa verificar o vínculo do jogador e cobrar a bateria do dispositivo. Combine a busca com o menu próprio do addon.

### Fabricação

`plan` devolve bytes, insumos usados, faltantes, emissões, etapas e CPUs livres compatíveis. A simulação não reserva recursos. `submit` recalcula, escolhe a menor CPU livre adequada ou recebe a posição de uma CPU. O limite é 65.535 unidades e um pedido ativo por solicitante. Guarde o `JobId` retornado. Consulte `jobs` e use `control_job` para pausar, retomar ou cancelar. O identificador inclui dimensão, posição e sequência persistente da CPU. A lista é de pedidos ativos, sem histórico de resultados.

### Extensões disponíveis

| Função | Uso |
|---|---|
| `register_grid_node`, `register_connections` | Defina consumo, canal e faces conectáveis. Use uma regra de leitura sem efeitos colaterais. |
| `register_pattern_provider` | Informe índices de slots com padrões codificados do AE2. O processamento usa a máquina adjacente. |
| `register_storage_provider` | Retorne prioridade e uma cópia privada do armazenamento. Salve alterações somente em `ExternalStorage::commit`, na transação recebida. |
| `register_me_access`, `me_storage_on` | Exponha armazenamento via API Rust com seleção por face. |
| `register_resource_type` | Registre ID, símbolo e unidades por unidade visual, AE e byte. Use `AeKey::custom`, `encode_key` e `decode_key`. Mantenha o ID estável e instale o addon antes de abrir os dados. |
| `register_cell_handler` | Implemente leitura, gravação, capacidade, indicador, consumo e tipo aceito na Porta de E/S. Para a bancada ative `configurable` e aplique `cell_filters` e `cell_cards` no próprio addon. |
| `register_card_item`, `register_upgrade_effect` | Registre a chave do cartão, o aparelho, a faixa de slots, o limite e o efeito. A rede avalia os efeitos no ciclo de energia de quatro ticks. |
| `register_cable_part` | Informe o item e os callbacks de uso e execução. O componente usa o modelo físico do Barramento de Importação e ocupa um canal. |
| `on_spatial_stage` | Observe as etapas da operação por dimensão, porta e identificador. O observador não cancela nem modifica a transferência. |

Recursos personalizados precisam de células ou armazenamento e de apresentação próprios. A integração nativa do Mekanism, os modelos de cabo arbitrários e um editor universal de padrões personalizados continuam fora desta API. Não há carregamento de arquivos Java do NeoForge.

## English guide

Generate a fresh project using the commands above. Build all packages against one SDK checkout and verify the module hashes with `check-addons.py` before installation. Use `compatible(0, 2)` to check the Rust features. The package version alone cannot establish binary compatibility.

Register callbacks in `Hooks::register`. Run network work on the server after the level tick. Reacquire the network for each operation. Validate player authorization, distance and dimension before forwarding UI commands.

- **Read and subscribe.** `snapshot` exposes sorted stock, energy, capacity, batched amounts and search pages of up to 256 results. `watch_network` samples at the requested interval. Observers of the same network share a sample during that tick. The first sample reports initial state. Later samples report net changes including removals at zero. Unsubscribe with `unwatch_network` on unload. Restore subscriptions on reload.
- **Transfer.** Use `insert`, `extract`, `inject_energy` and `extract_energy` within a host transaction. Energy uses whole AE. Check returned amounts and abort the parent transaction for short moves if exact quantities matter. Simulation leaves the world unchanged.
- **Craft.** `plan` reports missing and used resources, steps, emissions, bytes and available CPUs without reserving inputs. `submit` rechecks availability, takes an optional CPU position and returns a persistent job identifier. One requester can hold one active job of up to 65,535 units. Read `jobs` and pass a `JobAction` to `control_job` to pause, resume or cancel. Completed jobs leave the active list.
- **Extend.** Register a node and a per-face rule, standard encoded pattern slots, or priority storage. Only write an external inventory in `commit` using the supplied transaction. Expose sided access with `register_me_access`. Custom resource kinds require positive unit, energy and byte ratios, a stable ID and a compatible store. Implement your own display for custom resources.
- **Devices.** Cell handlers can report status, capacity, idle draw and IO kind. Opt into workbench settings and apply the filters and cards yourself. Upgrade callbacks run on the grid power cycle. A cable part occupies a channel and uses the import bus housing. Wireless access checks coverage and returns the access point and distance. The caller manages authorization and device power. Spatial callbacks observe stages without overriding the transfer.

See [the template](../examples/ae2_lab) for a diagnostic card, a cobblestone cell and an interactive network monitor. Native/wasm linkage, arbitrary multipart models and custom pattern editors remain outside this version.
