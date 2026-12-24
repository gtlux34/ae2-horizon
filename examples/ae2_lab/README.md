# AE2 Lab

Gere o projeto com `python scripts/new-addon.py` na raiz do AE2. O código e os manifestos usam o sufixo `.in` para o Horizon empacotar cada mod separadamente. O projeto gerado em `target/ae2_lab` usa o SDK do port. Compile nele com `cargo horizon-mod build --wasm`.

- Conecte `ae2_lab:monitor` à rede. Clique para consultar energia, pedregulho e pedidos ativos.
- Instale `ae2_lab:stone_cell` no Drive. Ela guarda até 4.096 pedregulhos e consome 0,1 AE/t.
- Coloque `ae2_lab:probe_card` em uma Inscritora. Consulte `lab_online` com o comando de dados da máquina.

Generate this example from the AE2 checkout with `python scripts/new-addon.py`. Run `cargo horizon-mod build --wasm` in the generated directory. The monitor shows energy, cobblestone stock and active jobs. The cell holds 4,096 cobblestone. The diagnostic card writes the Inscriber’s current online state to `lab_online` while installed.

[API 0.2.0](../../docs/API_02.md) · [Tests](../../BUILD.md) · [Source](src/lib.rs.in)
