# AzulejoOS: o sistema completo

Um sistema de telemóvel ao estilo Windows Phone para o Pixel 7 Pro, com as funções que se esperam de um telemóvel. Este ficheiro é o mapa: o que existe, quem o fornece e o que falta.

Atualizado a 25/12/2026. Os estados do hardware vêm da documentação do Omamobile (versão 2026.11.24). Num Pixel 7 Pro verdadeiro já testámos o recovery e o arranque da nossa imagem, com ecrã e toque. O estado mais recente está no [README](../README.md), em inglês.

O projeto é para **vários telemóveis**. Como [testar no teu](TESTING.md), como [juntar outro](PORTING.md) e como [deixamos de depender do Omamobile](OURS.md), em inglês.

## Como está montado

| Camada | O que é | Quem faz |
| --- | --- | --- |
| Apps | Telefone, Mensagens, Notas e as que fizeres | **AzulejoOS** |
| SDK | Pivot, barra de aplicação, live tiles, chamadas e SMS, pacotes `.azl` | **AzulejoOS** |
| Interface | Ecrã inicial, lista de apps | **AzulejoOS** |
| Interface | Barra de estado, definições rápidas, bloqueio, teclado, multitarefa | Omamobile (por redesenhar) |
| Serviços | Modem, SIM, Wi-Fi, som, câmara, GPS, impressão digital | Omamobile |
| Sistema | Arch Linux ARM, Hyprland, kernel 7.3 | Omamobile |
| Arranque | Bootloader da Google, desbloqueado | Google |

Não fazemos um bootloader. O da Google é assinado e não se substitui; desbloqueado, arranca o nosso sistema.

## Legenda

- ✅ funciona na base (Omamobile)
- 🟦 feito no AzulejoOS, testado só no PC
- 🟨 parcial: funciona com limites
- ⬜ falta fazer
- ⛔ não depende de nós

## 1. Telefone e SIM

| Função | Estado | Notas |
| --- | --- | --- |
| Fazer e receber chamadas | 🟨 | Só testado numa rede (Verizon, EUA). **Redes europeias por testar** |
| **Chamadas de emergência (112, 911)** | ⬜ | **Não funcionam. Anda sempre com outro telemóvel** |
| App Telefone: teclado, histórico, contactos | 🟦 | Usa o serviço de chamadas do Omamobile |
| Ecrã de chamada: silenciar, altifalante, tons | 🟦 | O altifalante em chamada ainda está em aberto na base |
| Chamadas por auricular Bluetooth | ⬜ | Falta na base |
| SMS | 🟨 | Mesma limitação de rede |
| App Mensagens: conversas | 🟦 | |
| MMS e grupos | 🟨 | Existe na app da base; falta na nossa |
| Ícone de rede, tecnologia (4G/5G) e estado do SIM | ✅ | Na barra de estado |
| Dados móveis | 🟨 | Mesma limitação de rede; APN ajustável |
| PIN do SIM | ⬜ | Desativar o PIN noutro telemóvel antes de usar |
| Bloquear números, chamadas não atendidas | ✅ | |
| Chamada em espera, conferência, voicemail visual | ⬜ | |
| eSIM | ⬜ | A ferramenta `lpac` está incluída; falta validar e criar o ecrã |
| Editar contactos, sincronizar (CardDAV) | 🟨 | Editar na app da base; sincronizar falta |

## 2. Ecrã inicial e interface

| Função | Estado | Notas |
| --- | --- | --- |
| Tiles: três tamanhos, mover, fixar, remover | 🟦 | |
| Live tiles: relógio, bateria, tempo, música, SMS, chamadas | 🟦 | |
| Live tiles de qualquer app | 🟦 | Pelo SDK |
| 12 cores de destaque | 🟦 | |
| Lista de apps com salto por letra | 🟦 | |
| Pastas de tiles, imagem de fundo nos tiles | ⬜ | |
| Tema claro | ⬜ | |
| Barra de estado e centro de ações ao estilo WP | ⬜ | Os da base funcionam, com outro aspeto |
| Ecrã de bloqueio ao estilo WP | ⬜ | O da base tem PIN e impressão digital |
| Multitarefa, gestos, voltar | ✅ | |
| Rotação automática | ✅ | Falta afinar o ecrã inicial deitado |
| Notificações com resposta rápida | ✅ | |
| Pesquisa | ✅ | Na doca |

## 3. Ligações

| Função | Estado | Notas |
| --- | --- | --- |
| Wi-Fi | ✅ | |
| Bluetooth: emparelhar, música | ✅ | |
| Hotspot, modo de avião | 🟨 | Existem; a base pede mais testes |
| NFC: ler e escrever etiquetas | ✅ | |
| Pagamentos por NFC | ⛔ | Exigem Google/Apple e certificação bancária |
| VPN | 🟨 | NetworkManager suporta; falta o ecrã |
| USB: ligar pens e acessórios | ⬜ | A base só funciona como dispositivo USB |
| Espelhar o ecrã para o PC | ✅ | Por cabo USB |
| Transmitir para a TV | ⬜ | Em plano na base |
| Partilha próxima | ⬜ | Candidato: LocalSend |

## 4. Câmara, som e média

| Função | Estado | Notas |
| --- | --- | --- |
| Câmaras (principal, grande angular, tele, frontal) | 🟨 | Qualidade abaixo da Google; a tele não foca |
| Vídeo, noite, HDR | 🟨 | Na app Omacam |
| Galeria | ✅ | Loupe |
| Altifalantes e microfones | 🟨 | Volume mais baixo que no sistema original |
| App de Música | ⬜ | O tile já controla o que estiver a tocar |
| Rádio FM | ⛔ | Sem suporte no Pixel |

## 5. Apps do dia a dia

| Função | Estado | Plano |
| --- | --- | --- |
| Notas | 🟦 | App de exemplo do SDK |
| Internet | ✅ | Chromium |
| Mapas e GPS | 🟨 | GNOME Maps; navegação por voz falta |
| Ficheiros | ✅ | Nautilus |
| Calculadora, Relógio com alarmes, Calendário | ⬜ | Próximas apps SDK. Alarmes têm de acordar o telemóvel |
| Email | ⬜ | |
| Meteorologia | 🟨 | Tile feito; app falta |
| Gravador, lanterna | 🟨 | Lanterna já existe; gravador falta |
| Definições ao estilo WP | ⬜ | As da base funcionam |
| Loja de apps | ⬜ | Um catálogo de `.azl` assinados |
| Assistente e ditado | 🟨 | O ditado por voz existe na base |

## 6. Apps APK

| Função | Estado | Notas |
| --- | --- | --- |
| Instalar APK | 🟨 | Pelo Waydroid. No Pixel 7 Pro a base só confirmou o arranque |
| Câmara dentro das apps APK | ⬜ | Bloqueada de propósito |
| Google Play, notificações push da Google | ⛔ | Não incluídos; microG é a alternativa |
| Bancos e apps com Play Integrity | ⛔ | Muitas recusam bootloader desbloqueado |
| Apps antigas do Windows Phone (`.xap`) | ⛔ | Precisam do sistema da Microsoft. Reescrevem-se no SDK |

## 7. Segurança e manutenção

| Função | Estado | Notas |
| --- | --- | --- |
| PIN, palavra-passe, impressão digital | ✅ | |
| Desbloqueio facial | ⬜ | |
| **Dados encriptados** | ⬜ | **Se perderes o telemóvel, os dados podem ser lidos** |
| Arranque verificado | ⬜ | Em plano na base |
| Isolar apps e pedir permissões | ⬜ | Hoje uma app `.azl` corre com os teus acessos |
| Atualizações do sistema | ✅ | Por Wi-Fi, a partir do Omamobile |
| Atualizações do AzulejoOS | ⬜ | Hoje reinstala-se o pacote |
| Cópia de segurança, encontrar o telemóvel | ⬜ | |
| Controlo parental, vários utilizadores | ⬜ | |

## 8. Energia

| Função | Estado | Notas |
| --- | --- | --- |
| Carregar com controlo de temperatura | ✅ | |
| Poupança de bateria | ✅ | |
| Autonomia em repouso | 🟨 | Cerca de 21 h (medida com o modem desligado) |

## 9. Acessibilidade

| Função | Estado |
| --- | --- |
| Tamanho do texto, alto contraste | ⬜ |
| Leitor de ecrã por toque | ⬜ |

## Ordem de trabalho

1. **Arrancar no teu Pixel.** Instalar o Omamobile, confirmar Wi-Fi, toque e som, e instalar o AzulejoOS.
2. **Validar o teu SIM.** Registo na rede, chamada, SMS e dados. É o maior risco: se a tua operadora não funcionar, isto não serve de telemóvel.
3. **Imagem AzulejoOS.** Um só ficheiro com a base, a interface e as apps, com nome próprio no arranque e atualizações próprias.
4. **Interface completa.** Barra de estado, centro de ações, bloqueio e definições ao estilo WP.
5. **Apps essenciais.** Relógio com alarmes, Calculadora, Calendário, Música, Email.
6. **APK.** Waydroid com os APK a aparecer como tiles.
7. **Segurança.** Encriptação, permissões por app, cópias de segurança.
8. **Loja** e atualizações do AzulejoOS.

## O que preciso de ti

- Um Pixel 7 Pro com **OEM unlocking** ativável (os vendidos por operadoras podem não deixar).
- Um PC com Linux para instalar. O instalador não corre em Windows.
- Um segundo telemóvel, por causa das emergências.
- A tua operadora, para ver as definições da rede.
