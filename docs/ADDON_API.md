# Add-on API (`ae2_horizon::api`)

[Português](#api-para-add-ons-ae2_horizonapi) · [API 0.6.0](API_06.md) · [API 0.5.0](API_05.md) · [API 0.4.0](API_04.md) · [API 0.3.0](API_03.md) · [0.2.0 reference / Referência 0.2.0](API_02.md)

Use `python scripts/new-addon.py` from the AE2 checkout to generate a runnable example in `target/ae2_lab`. The template is in [examples/ae2_lab](../examples/ae2_lab).

A WebAssembly add-on ships as a separate mod and calls this port through
`ae2_horizon::api`. It is the only public module: everything else stays private, so only the public surface exported by
`src/api.rs` is a promise. API version `api::API_VERSION` (0.6.0) follows semver separately from the mod's
version. The names follow AE2's `appeng.api` (v26.4.1-alpha), without the inheritance.

| AE2 (`appeng.api`) | Here |
| --- | --- |
| `AEKey`, `AEItemKey.of`, `AEFluidKey.of`, `AEKeyType` | `AeKey`, `key_for_item`, `item_for_key`, `key_for_fluid`, `fluid_for_key`, `KeyType` |
| `Actionable`, `FuzzyMode` | the same |
| `IGridNode` with `GridFlags.REQUIRE_CHANNEL`, `setIdlePowerUsage` | `register_grid_node(block, GridNode::device(ae_per_tick))` / `GridNode::passive` |
| `IGridNode.isActive`, `isPowered` | `node_state(host, level, pos)` |
| `IGrid` from a node | `network_at(host, level, pos) -> Option<MeNetwork>` |
| `IStorageService.getInventory()` + `StorageHelper.poweredInsert/poweredExtraction` | `MeNetwork::insert`, `extract` (in your transaction, energy paid), `stacks`, `amount` |
| `IEnergyService.getStoredPower` | `MeNetwork::stored_energy` |
| `ICraftingService.isCraftable`, `getCraftables`, `isRequesting` | `MeNetwork::is_craftable`, `craftables`, `is_crafting` |
| `beginCraftingCalculation` + `submitJob` with an `ICraftingRequester` | `MeNetwork::request_crafting(host, key, amount, Some(pos))` |
| `level.getCapability(AECapabilities.ME_STORAGE, pos, side)` (answered by the ME Interface) | `me_storage_at(host, level, pos) -> Option<Box<dyn MeStorageAccess>>` (a function until Horizon answers a wasm mod's own capability type, see `API_GAPS.md`) |
| `Upgrades.add`, `getMaxInstallable` | `register_upgrade(card, device, max)`, `max_upgrades`, `upgrade_slot_rule` |
| `StorageCells.addCellHandler`, `ICellHandler`, `StorageCell` | `register_cell_handler(name, handler)`, `CellHandler`, `StorageCell` |

## Using it

`horizon-mod.toml`:

```toml
[dependencies]
ae2_horizon = { version = ">=0.8.7-preview.12", reason = "Uses the ae2_horizon add-on API" }
```

`Cargo.toml` (both crates must use the same SDK copy, so point `horizon-mod-api` at the AE2 checkout's):

```toml
[dependencies]
horizon-mod-api = { path = "../ae2-horizon/.horizon/sdk/api/crates/horizon-mod-api" }
ae2_horizon = { package = "ae2-horizon-drive", path = "../ae2-horizon" }
```

```rust
use ae2_horizon::api::{self, GridNode};

// Hooks::register
api::register_grid_node("myaddon:requester", GridNode::device(1.0));

// server side, after the level tick (never inside your own block entity tick)
let key = api::key_for_item(host, &stack)?;
let network = api::network_at(host, level, pos)?;   // None: offline, no energy or no channel
if network.amount(host, &key) < 64 && network.is_craftable(host, &key) && !network.is_crafting(host, &key) {
    let missing = 64 - network.amount(host, &key);
    let _ = network.request_crafting(host, &key, missing, Some(pos));
}
```

`cargo horizon-mod build --wasm` in the add-on builds both mods in one dependency group; install both .hmod files
from that build. A working example is
[thomasxd24/ae2-horizon-me-requester-lite](https://github.com/thomasxd24/ae2-horizon-me-requester-lite).

## Rules

- Server side only. Call it after the level tick (`Hooks::level_tick_post`), as the port's own buses do: a block
  entity is out of the world during its own tick.
- `MeNetwork` is a snapshot of the network's shape: take a new one each time you work.
- Moves happen in your `host.transaction`. The network and interface methods return `Result<i64, TransferError>`. `Ok(0)` means nothing moved. An energy or persistence failure rolls back the internal transaction before returning `Err`. Abort your outer transaction on a short move when you require the full amount. Each move is bounded by `u32::MAX`. The stock query uses the full `i64` count.
- WebAssembly add-ons only. Horizon refuses a native mod that depends on a WebAssembly one (and the other way round),
  so a native add-on can't link this crate yet; see `API_GAPS.md`.
- Registrations (`register_*`) belong in `Hooks::register`.

---

# API para add-ons (`ae2_horizon::api`)

Os add-ons WebAssembly são mods separados que chamam este port por
`ae2_horizon::api`. É o único módulo público: o resto continua privado, então só o que está em `src/api.rs` é
promessa. A versão da API (`api::API_VERSION`, 0.6.0) segue semver, separada da versão do mod. Os nomes seguem o
`appeng.api` do AE2 (v26.4.1-alpha), sem a herança. A tabela acima mostra a correspondência.

Para usar: declare `ae2_horizon` em `[dependencies]` do `horizon-mod.toml`, adicione o crate no `Cargo.toml`
(com o mesmo SDK do checkout do AE2) e rode `cargo horizon-mod build --wasm` no add-on; instale os dois .hmod
desse build. Regras: só no servidor, depois do tick do nível; pegue um `MeNetwork` novo a cada trabalho; mova
dentro da sua transação; só add-ons WebAssembly por enquanto (o Horizon recusa misturar nativo e WebAssembly).

### Transferências desde a prévia 9

A primeira versão pública da API difere da proposta do PR #9. Os métodos `insert` e `extract` da rede e das interfaces retornam `Result<i64, TransferError>`. Use `?` para propagar erros. `Ok(0)` significa que a operação não moveu recursos. Em caso de falha de energia ou persistência, a transação interna desfaz os débitos e as gravações. Se a operação exigir uma quantidade exata, aborte também a transação externa quando o total for insuficiente. A consulta `amount` preserva o total em 64 bits. Cada movimento continua limitado a `u32::MAX` unidades.

Exemplo de retirada com quantidade exata. O chamador deve inserir o recurso no destino dentro da mesma transação e propagar o erro se o destino recusar.

```rust
host.transaction(|h, tx| {
    let moved = network.extract(h, tx, &key, 64, api::Actionable::Modulate)
        .map_err(|_| ())?;
    if moved != 64 { return Err(()); }
    insert_into_destination(h, tx, &key, moved)?;
    Ok(())
})
```
