# AE2 Horizon · API 0.3.0

[Instalação e exemplo / Setup and example](ADDON_API.md) · [API 0.2](API_02.md) · [Rust](../src/api/extensions.rs)

## Português

Compile o addon e o AE2 juntos. Use `api::compatible(0, 3)` ao registrar as extensões novas. A versão da API de mods do Horizon permanece `0.2`. O campo `api` no manifesto do Horizon e `api::API_VERSION` do AE2 são independentes.

| Função | Contrato |
| --- | --- |
| `register_resource_icon(tipo, função)` | Registre o tipo antes de usá-lo. A função recebe o host e a chave. Devolva um item para o ícone ou `None` para usar o monitor. A busca inclui o ID, tipo e unidade. O ícone é somente para consulta. Mova recursos com a API de armazenamento do addon. |
| `register_part_model(item, função)` | A função recebe o estado ligado e fornece o identificador de um modelo orientado ao norte. O cabo aplica a rotação da face. Sem o modelo, a parte usa o visual padrão. |
| `register_pattern_editor(item, ler, gravar)` | O leitor e o gravador trabalham com `ProcessingPattern`. Use até 81 entradas e 27 saídas, com a primeira saída preenchida. Ao regravar, devolva uma unidade do mesmo item. A interface usa o editor de processamento do AE2. |
| `register_pattern_provider(bloco, função)` | Devolva os índices reais em ordem, inclusive se forem esparsos. O terminal agrupa nove por linha, remove repetições e revalida os índices no clique. Reserve os índices exclusivamente para padrões. |
| `Snapshot::topology` e `Snapshot::channels` | Compare a assinatura apenas dentro da sessão. `Change::Topology` sinaliza mudança de nós, atividade, canais, âncora ou capacidade entre amostras. `Online` e `Offline` continuam indicando conexão e desconexão. |

Ao migrar da 0.2, atualize correspondências exaustivas de `Change` e literais de `Snapshot`. Consulte `network_at` novamente a cada tick. O controle de pedidos revalida a rede e confere dimensão, posição e sequência. Guarde o `JobId` devolvido pela submissão. Um pedido cancelado pode permanecer visível até a CPU devolver os materiais.

## English

Build all linked WASM modules together. Check `api::compatible(0, 3)`. The Horizon manifest still uses its own API version 0.2. Update exhaustive matches on `Change` and explicit `Snapshot` literals before rebuilding.

- `register_resource_icon` maps a custom key to a read-only terminal icon. The tooltip shows its registered unit and raw amount. Use the storage API for transfers.
- `register_part_model` selects a north-facing model by power state. The cable rotates it to the installed face.
- `register_pattern_editor` supplies a processing pattern reader and writer. Provide at least one input and a primary output. Keep the original item ID and count one. Limits are 81 inputs and 27 outputs.
- `register_pattern_provider` returns ordered pattern-only indices. Search, pages, clicks and the crafting index use this list.
- `Change::Topology` covers sampled changes to the network signature, anchor, channels or capacity. Treat the signature as session-local. Refresh the network before each tick. Job control checks the live network and persisted job identity.
