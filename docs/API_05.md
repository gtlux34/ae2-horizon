# API 0.5 · Recursos personalizados e integração química

A revisão 13.1 mantém as APIs 0.1 a 0.4. A biblioteca vinculada cadastra tipos e células. O [contrato do SDK](../src/api/ports.rs) permite que outro grupo WebAssembly ou um mod nativo mova esses recursos sem compartilhar o código da rede.

## Consultar células comuns com o SDK 050b304

A partir da prévia 13.2, use `place.capability(host, &ITEM_STORAGE)` para as células de itens de 1k, 4k, 16k, 64k e 256k. `amount` recebe um `ItemResource` com seus componentes. No SDK 050b304, **não chame `ItemStorage::page` em Wasm**. A ponte do Horizon interrompe o módulo nessa chamada. Use `amount` com chaves conhecidas. A paginação e a troca de pilha têm cobertura no [teste nativo](../src/storage/item_view.rs).

As operações `space_for`, `insert` e `extract` retornam zero. Use o caminho transacional da rede para transferências. O [teste entre dois módulos separados](../scripts/chemical-probe.rs.in) verifica dois tipos de item e a recusa de escrita.

A partir da prévia 13.2, o exemplo requer a [API 0.6](API_06.md) e já inclui a ponte para o Mekanism 0.7.0. As instruções de adaptação nativa abaixo são específicas da versão 0.6.0 do Mekanism.

## Criar o addon

Use Python 3.11 ou superior, o SDK 050b304 e o projeto compilado conforme [BUILD.md](../BUILD.md). A partir da raiz do AE2, execute os comandos abaixo uma vez por pasta de destino.

```powershell
python scripts/new-addon.py --example ae2_chemicals
Push-Location target/ae2_chemicals
cargo horizon-mod build --wasm
Pop-Location
$packages = 'target/ae2_chemicals/target/horizon-mod'
python scripts/check-addons.py "$packages/ae2_horizon.hmod" "$packages/ae2_chemicals.hmod"
```

Confira os dados de compatibilidade `uses.json` descritos em [BUILD.md](../BUILD.md). Mantenha o AE2 e todos os addons vinculados com hashes compatíveis. Nunca combine o novo addon com um AE2 de outra compilação sem verificar o vínculo.

O [exemplo](../examples/ae2_chemicals/src/lib.rs.in) registra `appmek:chemical`, uma unidade de 1.000 mB, 125 mB por operação de energia e 8.000 mB por byte. Cada célula admite cinco tipos e gasta 1/128 dos bytes por tipo armazenado. A 1k comporta 8.128.000 mB de um único tipo. Os outros tamanhos são 4k, 16k, 64k e 256k. A lista de admissão abrange 63 identificadores da versão 0.6.0. Recusa valores desconhecidos, componentes adicionais, o marcador vazio, polônio, plutônio e os dois resíduos nucleares. Ao atualizar o Mekanism, confira a [tabela de químicos](https://github.com/thomasxd24/horizon-mekanism/blob/v0.6.0/src/generated/chemicals.json) e os [atributos de radiação](https://github.com/thomasxd24/horizon-mekanism/blob/v0.6.0/src/radiation.rs).

Outros addons podem usar `register_resource_type`, `register_resource_icon` e `register_resource_cell` durante o registro. Use um nome exclusivo por item, com namespace. O campo `accepts` deve ser uma função pura. A regra também vale na simulação e ao reabrir uma célula. A célula padrão preserva os dados no item e usa as mesmas regras de partição e custo do AE2. As quantidades usam inteiros. A chave associada a um valor salvo deve permanecer estável.

## Falar com a Interface ME

Copie [ports.rs](../src/api/ports.rs) para o mod independente e declare `mod ports;`. Preserve os nomes, a ordem e as assinaturas. O exemplo pede até 250 mB da rede. A operação completa deve caber na transação do consumidor.

```rust
use mod_api::*;
fn withdraw(h: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3],
            tank: &Capability<dyn ports::ResourcePort>) -> Result<(), ()> {
    let grid = level.capability(h, &ports::ME_RESOURCE_GRID, pos, None).ok_or(())?;
    let kind = "appmek:chemical";
    let id = "mekanism:oxygen";
    if tank.kind(h) != kind { return Err(()); }
    h.transaction(|h, tx| {
        let n = grid.transfer(h, tx, kind, id, 250, false, false).ok_or(())?;
        if n == 0 || tank.insert(h, tx, id, n) != n { return Err(()); }
        Ok(())
    })
}
```

Adquira as capacidades no servidor, na dimensão e no tick corretos. `count` e `transfer` operam em recursos personalizados sem componentes. Use `into_grid=true` para inserir e `simulate=true` para calcular sem debitar. Uma resposta `None` indica indisponibilidade ou falha. `Some(0)` significa que nada foi movido. O limite por chamada é `u32::MAX`. Consulte estoques em `i64`. Cancele a transação externa se a outra ponta não conseguir acompanhar o valor devolvido. Evite ligar uma porta de volta à mesma rede.

## Expor um tanque ou recipiente

Implemente `ResourcePort` e publique `RESOURCE_PORT` no bloco ou `ITEM_RESOURCE_PORT` no item. A mesma porta atende um tipo de recurso por vez. Use até 256 posições, identificadores com namespace, quantidade em unidades mínimas e string vazia para um slot vazio. Valide o lado da máquina e o recurso solicitado. Grave pelo host dentro da transação recebida. Uma sondagem do barramento de armazenamento pode abortar de propósito. Efeitos externos que ignorem a transação causam perda ou duplicação.

- **Importação** respeita o filtro, o inversor e o limite de velocidade. **Exportação** exige um filtro com a chave química. O botão direito sobre o filtro usa o conteúdo do recipiente.
- **Armazenamento** monta o estoque externo, aplica prioridade e acesso e confere a quantidade no momento da gravação. Se o tanque aceitar ou devolver menos que o previsto, a operação é cancelada.
- **Terminal** usa o botão direito com o recipiente para depositar. Clique na entrada do recurso com um recipiente compatível para retirar. A bancada usa o conteúdo do recipiente para particionar as células. O ícone de exibição não representa um item para retirada.

## Compatibilidade com Mekanism

A referência é o [Applied Mekanistics](https://github.com/AppliedEnergistics/Applied-Mekanistics). O [Mekanism: Horizon Edition 0.6.0](https://github.com/thomasxd24/horizon-mekanism/blob/v0.6.0/src/transfer.rs) registra `mekanism:chemical` com `CapabilityKey::new`. O SDK exige uma extensão compartilhada para a chamada entre módulos. O [adaptador opcional](../examples/mekanism_adapter/ae2_adapter.rs.in) delega a leitura e as transferências aos manipuladores nativos do Mekanism. Assim os limites, o lado e os filtros do mod continuam na origem.

Para preparar uma cópia de desenvolvimento a partir do código completo da versão 0.6.0, execute `python scripts/prepare-mekanism.py <fonte-do-mekanism> <nova-pasta>`. O script confere os três arquivos modificados, preserva a origem, inclui o contrato e não instala nem executa o mod. Revise a cópia e compile pelo fluxo nativo do Horizon. A versão já publicada do Mekanism precisa dessa alteração para que barramentos e recipientes químicos conversem com o AE2. Não substitua arquivos dentro da instalação assinada do launcher.

A integração ainda não inclui túneis P2P químicos, QIO, receitas de sobrevivência, fabricação com ingredientes químicos ou conexão automática de tubos à Interface ME. O exemplo não declara equivalência completa ao addon Java.

## English

Generate the linked cells example with `python scripts/new-addon.py --example ae2_chemicals`. Build both mods as one dependency group. Independent consumers copy the SDK contract in `src/api/ports.rs`. Acquire the full ME Interface’s `ME_RESOURCE_GRID` each time. Use the current host transaction and abort if the peer cannot match the transferred amount. Quantities use raw units. The native Mekanism 0.6.0 build requires the optional adapter for its tanks and containers. The example provides five chemical cells for creative testing. Chemical crafting, QIO and chemical P2P remain open.
