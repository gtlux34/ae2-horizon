# API 0.4 · ME Grid Status

A partir da prévia 12 com o SDK [0342a42](https://github.com/horizon-rust/horizon/commit/0342a42bd8279d6d5ba4b06ef6f3271b797f5667), a Interface ME em bloco inteiro oferece a capacidade de consulta `ae2:grid_status`. O SDK permite que um mod nativo ou de outro grupo WebAssembly use o contrato. Não é necessário vincular a biblioteca do AE2 para essas leituras. A [API 0.3](API_03.md) continua disponível no mesmo grupo WebAssembly.

Copie [status.rs](../src/api/status.rs) para o diretório `src` do addon e mantenha os tipos e a ordem dos métodos. Para um addon já vinculado, importe `ae2_horizon::api::ME_GRID_STATUS` diretamente.

```rust
mod status;
use mod_api::*;

fn inspect(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<i64> {
    let port = level.capability(host, &status::ME_GRID_STATUS, pos, None)?;
    let [stored_ae, capacity_ae, channels] = port.grid(host)?;
    port.item_count(host, "minecraft:diamond")
}
```

Faça a consulta no servidor, no tick da dimensão da interface. O resultado `None` indica indisponibilidade, inclusive se o bloco for removido ou o identificador for inválido. Um item válido ausente retorna `Some(0)`. Consulte sob demanda. A contagem lê a rede local e pode percorrer muitas células. Itens com propriedades específicas, fluidos, transferências, observadores e fabricação continuam na API vinculada. O ME Requester Lite usa essa API vinculada.

## English

The full ME Interface publishes the read-only `ae2:grid_status` block capability. On SDK 0342a42, independent add-ons can copy the standalone contract above. Keep the trait name, methods, types and order unchanged. Linked consumers can import the constant from `ae2_horizon::api`. Query on the server during the level tick. The grid returns stored AE, capacity in AE and channels in use. Plain item counts exclude the read-only quantum display. A missing grid or invalid item returns `None`. A valid absent item returns `Some(0)`. Reacquire the handler as needed and avoid scanning every tick. Use the shared WebAssembly group for transfers and jobs.
