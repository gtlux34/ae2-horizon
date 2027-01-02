# API 0.7.0 · Serviço de rede ME

A Preview 15 oferece o serviço `ae2_horizon:network_v1` para mods Wasm independentes. O servidor resolve a rede ao receber cada chamada. A chave e os métodos estão em [service.rs](../src/api/service.rs). Copie esse arquivo como `src/service.rs` no consumidor e declare `mod service;`. O AE2 declara e fornece o serviço. O consumidor só solicita a chave.

```rust
mod service;

fn available(host: &mut dyn mod_api::ServerHost, pos: [i32; 3]) -> Option<i64> {
    let api = service::ME_NETWORK.get(host)?;
    api.count(host, pos, "minecraft:iron_ingot")
}
```

Passe a posição do bloco Interface ME na dimensão atual. Um painel de interface montado no cabo não é um ponto de acesso deste serviço. Não guarde o identificador da rede nem o serviço entre ticks.

| Método | Resultado |
| --- | --- |
| `status` | Energia armazenada, capacidade e canais da rede, nessa ordem |
| `count` | Quantidade da variante simples de um item registrado |
| `crafting` | Há uma tarefa em andamento para esse item |
| `request` | A CPU aceitou um novo pedido de 1 a 65.535 unidades |

Uma consulta sem rede disponível devolve `None`. Uma rede válida sem o item devolve `Some(0)`. Solicitações dentro de uma transação, duplicadas ou sem recursos suficientes devolvem `false`. A aceitação do pedido não garante entrega imediata. O serviço não permite retirar itens da rede. Para variantes com componentes, seleção de CPU, escrita e operações personalizadas, use a API vinculada.

## Células de itens

No SDK 0632bb9, `ITEM_STORAGE` oferece `amount` e `page` para as cinco células de itens comuns. Comece em zero e use o cursor devolvido. Pare quando não houver próximo cursor. A célula é relida a cada chamada e pode mudar entre páginas. Inserção e extração por essa capacidade devolvem zero. Células portáteis, criativas, químicas e de fluidos usam caminhos próprios.

O [teste de um módulo separado](../scripts/chemical-probe.rs.in) resolve a Interface ME, rejeita uma posição inválida, percorre duas páginas de uma entrada e verifica que a consulta preserva o conteúdo.
