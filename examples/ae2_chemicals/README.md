# ME Chemical Cells

Na raiz do AE2, execute `python scripts/new-addon.py --example ae2_chemicals`. Entre em `target/ae2_chemicals` e execute `cargo horizon-mod build --wasm`. O exemplo usa a API pública 0.6 do AE2 e os modelos das células de fluidos com outra cor. Ele registra cinco itens sem receitas. Em um mundo de teste com os dois pacotes do mesmo grupo, use `/give @s ae2_chemicals:chemical_storage_cell_1k` e coloque a célula em uma unidade ME.

Com o Mekanism: Horizon Edition 0.7.0 ou superior, os barramentos também alcançam os tanques, as máquinas e as portas dos multiblocos. O adaptador está em [mekanism.rs.in](src/mekanism.rs.in) e não cria dependência: sem o Mekanism, só as células funcionam.

O [guia de integração](../../docs/API_05.md) explica como ligar reservatórios, acessar a Interface ME e testar o addon com um consumidor independente.
