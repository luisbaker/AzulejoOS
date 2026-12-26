# AzulejoOS: o sistema completo

O que um sistema de telemóvel precisa de ter, o que já existe e o que falta. Atualizado a 26/12/2026. A lista ao pormenor, sempre a mais atual, está no [road map](ROADMAP.md), em inglês.

- **telemóvel**: visto a funcionar num Pixel 7 Pro verdadeiro
- **escrito**: feito e testado no computador, por provar no telemóvel
- **falta**: por fazer
- **não**: não depende de nós

> [!WARNING]
> As **chamadas de emergência (112) não funcionam** e os dados não estão encriptados. Anda sempre com outro telemóvel.

## 1. Um telemóvel que se pode trazer no bolso

| Função | Estado |
| --- | --- |
| Ecrã inicial, toque, arranque da nossa imagem, recovery | telemóvel |
| SIM e eSIM na rede, internet em 4G, com o nosso serviço | telemóvel |
| PIN do SIM, com ecrã | escrito |
| SMS, chamadas em 4G | escrito, por provar com um SIM de voz |
| **Chamadas de emergência** | falta |
| Som, toque | escrito; toca no telemóvel com a proteção das colunas |
| Microfone, som nas chamadas, vibração | falta |
| Bloqueio com PIN | escrito |
| Alarmes que acordam o telemóvel | escrito, por provar |
| Bateria para o dia todo (suspensão) | escrito, por medir |
| Primeira configuração: língua, Wi-Fi, PIN | falta |

## 2. O dia a dia

| Função | Estado |
| --- | --- |
| Definições, painel rápido, notificações, barra de estado | escrito |
| Trocar de app | escrito |
| Copiar e colar, rotação, captura de ecrã | falta |
| Fotos, ficheiros, música | escrito |
| Câmara | app escrita; as câmaras do telemóvel ainda não funcionam |
| Vídeo | falta |
| Calendário, contactos, relógio, calculadora, meteorologia, tarefas, gravador, mapas | escrito |
| Browser | escrito, com motor web completo; aberto no telemóvel com um site a sério |
| Email | falta |
| Bluetooth | ligado no telemóvel, encontra aparelhos |
| Hotspot, VPN, NFC | falta |
| Teclado que corrige e sugere, com emojis | falta |
| Gestão do eSIM | falta |

## 3. O que tornava o Windows Phone especial

| Função | Estado |
| --- | --- |
| Tiles em três tamanhos, live tiles, cores, tema claro e escuro | escrito |
| Pastas de tiles, imagem de fundo, relógio com o ecrã apagado | escrito |
| Pessoas num só sítio | falta |
| Escrever a deslizar, horas de silêncio | falta |
| Canto das crianças, modo de condução, ligar a um monitor | falta |

## 4. Os serviços por baixo das apps (APIs internas)

É aqui que falta mais. As nossas apps têm de usar exatamente as mesmas portas que as dos outros.

| Serviço | Estado | O que faz |
| --- | --- | --- |
| **Um serviço do sistema, em Rust** | falta | A única porta entre as apps e o telemóvel |
| **Permissões** | falta | Pergunta ao dono, lembra-se, mostra o que cada app usou |
| **Vida das apps** | falta | Abrir, pausar, guardar o estado, fechar quando falta memória |
| Trabalho em segundo plano, alarmes | falta | Com limites para cada app |
| Notificações | escrito | Faltam grupos, botões e respostas |
| Mensagens push | falta | Uma só ligação para todas as apps |
| Contas e palavras-passe | falta | Cofre, preenchimento, passkeys |
| Contactos, calendário, mensagens, chamadas | falta | Um só sítio privado para cada, com sincronização |
| Fotos e ficheiros | falta | A app recebe só o que escolheres |
| Partilhar entre apps, apps predefinidas | falta | |
| Localização | escrita, por satélite, para as nossas apps |
| Câmara, microfone, sensores | falta |
| Rede por app | falta | Só Wi-Fi, dados gastos, sem internet |
| Línguas e formatos | escrito | Inglês e português |

## 5. O SDK, para quem faz apps

| Parte | Estado |
| --- | --- |
| Componentes, tema, live tiles, línguas, comando `azulejo` | escrito |
| Chamadas e SMS | escrito, ainda pelo serviço antigo |
| **Uma API para cada serviço acima** | falta |
| **Cada app isolada das outras** | falta |
| **Pacotes assinados** | falta |
| Simulador do telemóvel inteiro | falta |
| Registos, velocidade, memória e bateria de uma app | falta |
| Versões do SDK, com o que se promete não mudar | falta |
| Referência completa, guias e exemplos | falta |
| Outras linguagens além de Rust | falta |
| **Loja** | falta |

## 6. Segurança e privacidade

| Função | Estado |
| --- | --- |
| **Dados encriptados**, abertos pelo PIN | falta |
| Arranque verificado com chaves nossas | falta |
| Sistema em que nada se escreve, só por atualização assinada | falta |
| Serviços só com os direitos de que precisam | falta |
| Atualizações de segurança com data | falta |
| Tirar a entrada de testes por cabo da versão normal | falta |
| Impressão digital, apps com PIN, apagar à distância | falta |
| Revisão por alguém de fora | falta |

## 7. Manter o sistema vivo

| Função | Estado |
| --- | --- |
| **Atualizações pela internet**, que voltam atrás sozinhas se falharem | só as verificações; faltam assinaturas e descarga |
| Passar os dados de uma versão para a outra | falta |
| Relatórios de falhas, só com autorização | falta |
| Saúde da bateria, calor, pouca memória, disco cheio | falta |
| Testes num telemóvel verdadeiro a cada mudança | falta |
| Cópia de segurança e mudança de outro telemóvel | falta |
| Kernel nosso na imagem, [tudo o que ainda não é nosso](OURS.md) | falta |
| [Mais telemóveis](PORTING.md) | falta |

## 8. O que a lei e as redes exigem

| Matéria | Estado |
| --- | --- |
| Emergência sem SIM e com o telemóvel bloqueado, com localização | falta |
| Avisos à população (EU-Alert) | falta |
| Acessibilidade: leitor de ecrã, legendas, aparelhos auditivos | falta |
| Licenças e política de privacidade | falta |

## 9. O que não depende de nós

Pagamentos por NFC, Google Play e as apps que recusam um bootloader desbloqueado, como muitas de bancos.

## Ordem de trabalho

1. 5G, som e chamadas provadas; ecrã do PIN; suspensão.
2. O serviço do sistema com permissões, com o Telefone e as Mensagens a passar por ele.
3. Apps isoladas e pacotes assinados.
4. Alarmes, vida das apps e som.
5. Contactos, calendário, fotos e ficheiros, cada um com a sua API no SDK.
6. Encriptação e atualizações pela internet, **antes da primeira versão para o dia a dia**.
7. Push, contas, simulador e loja, para programadores de fora.
