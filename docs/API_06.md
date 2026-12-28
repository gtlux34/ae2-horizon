# API 0.6 · Adaptadores de recursos

A 0.6 só acrescenta: tudo da [API 0.5](API_05.md) continua igual, inclusive o contrato `ResourcePort` e suas chaves `_v1`. Use `api::compatible(0, 6)`.

## Ligar a capacidade de outro mod

`register_resource_adapter(nome, adaptador)` liga ao AE2 uma capacidade que outro mod já expõe, sem que o AE2 dependa desse mod. O adaptador recebe um bloco com o lado, ou um `ItemPlace`, e devolve um `ResourcePort`:

```rust
impl ResourceAdapter for MyTanks {
    fn block(&self, h: &mut dyn ServerHost, at: BlockSide) -> Option<Box<dyn ResourcePort>> {
        Some(Box::new(Wrapper(at.level.capability(h, &FOREIGN_TANK, at.pos, at.side)?)))
    }
    // Opcional: recipientes no cursor ou em um slot.
    fn item(&self, h: &mut dyn ServerHost, place: &ItemPlace) -> Option<Box<dyn ResourcePort>> {
        Some(Box::new(Wrapper(place.capability(h, &FOREIGN_ITEM)?)))
    }
}
api::register_resource_adapter("my_addon:tanks", MyTanks); // em Hooks::register
```

- Um `RESOURCE_PORT` ou `ITEM_RESOURCE_PORT` do próprio bloco ou item vem primeiro. Depois vale o primeiro adaptador que responder, na ordem de registro.
- O nome precisa de namespace. Registrar o mesmo nome outra vez substitui o adaptador.
- A consulta acontece várias vezes por tick. Devolva `None` cedo.
- O bloco sempre vem com um lado. Respeite-o: é a face que o barramento toca.

O [exemplo químico](../examples/ae2_chemicals/src/mekanism.rs.in) liga assim o [Mekanism: Horizon Edition 0.7.0](https://github.com/thomasxd24/horizon-mekanism/blob/v0.7.0/docs/CHEMICAL_API_V1.md), inclusive as portas dos multiblocos. O [adaptador para a 0.6.0](../examples/mekanism_adapter) só é necessário com aquela versão.

## O que conta como estoque

Um tanque de entrada mostra o conteúdo, mas não o entrega. O AE2 agora pergunta à porta quanto ela entrega por aquele lado, em uma transação que sempre é cancelada, como já fazia com itens e fluidos. O barramento de armazenamento só oferece essa parte. A opção de mostrar o conteúdo inacessível continua mostrando tudo. O barramento de importação ignora o que não sai.

`extract` pode esvaziar um tanque por chamada: o barramento de armazenamento repete a chamada até obter o total. Por isso `extract` e `insert` precisam gravar dentro da transação recebida.

Em cada consulta, a quantidade extraível confirmada por chave fica limitada a `u32::MAX`, o teto da transação. Um tanque de entrada com o mesmo conteúdo não aumenta o resultado. A opção de mostrar conteúdo inacessível permite ver o total físico.

Padrões com recursos personalizados nas entradas ou saídas ficam inativos. O terminal recusa a codificação até existir entrega exata com cancelamento.

## Recipientes

Cada clique faz uma transferência, limitada pela taxa do próprio item. Alguns equipamentos só podem ser enchidos, como o jetpack do Mekanism: mostram o conteúdo e `extract` devolve 0, então depositar a partir deles não muda nada. Em uma pilha, a porta altera um recipiente por vez ou não move nada.

## Radioativos

A porta decide o que mostrar. O exemplo pergunta `radioactivity(id)` ao Mekanism e só aceita `Some(0.0)`. Um químico desconhecido fica de fora. A lista fixa continua nas células, porque `accepts` é uma função pura, usada também para reabrir uma célula salva sem o Mekanism instalado.

## English

0.6 only adds to [0.5](API_05.md); the `ResourcePort` contract and its `_v1` keys are unchanged. `register_resource_adapter(name, adapter)` connects a capability another mod already offers to AE2's buses, terminals and cell workbench, with no dependency on that mod. A port of the block or item itself comes first, then the first adapter that answers, in registration order.

Storage and import buses now ask the port how much it gives through that side, in a transaction that always aborts, so an input tank is no longer counted as extractable stock. "Show inaccessible" still lists it. `extract` may empty one tank per call; the storage bus asks again until it has the total.

Each container click is one transfer, capped by the item's own rate. Fill-only gear shows its contents and gives nothing. The chemical example accepts what Mekanism reports as `radioactivity(id) == Some(0.0)`; its cells keep the fixed list, because `accepts` is pure and must also reopen a saved cell without Mekanism.
