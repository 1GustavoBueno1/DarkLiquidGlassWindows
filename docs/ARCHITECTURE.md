# Arquitetura — Dark Liquid Glass Windows

## 1. Visão geral

O Dark Liquid Glass Windows é uma aplicação desktop destinada à modernização visual e funcional da interface do Windows.

O projeto tem como plataforma prioritária o Windows 10, mantendo a possibilidade de compatibilidade futura com o Windows 11.

A aplicação será desenvolvida progressivamente, permitindo a substituição ou complementação de componentes da interface original sem comprometer a estabilidade do sistema operacional.

## 2. Objetivos arquiteturais

A arquitetura deve garantir:

- Baixo acoplamento.
- Alta coesão.
- Separação de responsabilidades.
- Facilidade de manutenção.
- Desempenho.
- Segurança.
- Testabilidade.
- Reversibilidade.
- Expansão progressiva.
- Isolamento das integrações nativas.
- Recuperação após falhas.

A simplicidade deve ser priorizada sempre que não comprometer esses objetivos.

## 3. Stack tecnológica

### Backend

- Rust.
- Tauri 2.
- windows-rs.
- Win32 API.
- APIs nativas do Windows.

### Frontend

- React.
- TypeScript.
- Vite.
- Tailwind CSS.

### Persistência

- Arquivos JSON locais.
- Configurações com esquema versionado.
- Escrita atômica.
- Migração entre versões quando necessário.

### Infraestrutura de desenvolvimento

- Git.
- Cargo.
- Rustup.
- MSVC.
- Node.js.
- NPM.

Bibliotecas adicionais deverão ser introduzidas conforme necessidades concretas.

O Tauri 2 permanece como escolha inicial, condicionada aos resultados das provas de conceito relacionadas à composição gráfica, desempenho e integração nativa.

## 4. Estilo arquitetural

### 4.1. Monólito modular

A aplicação principal será organizada como um monólito modular.

Cada módulo possuirá responsabilidades e limites claramente definidos.

Os módulos não devem acessar diretamente detalhes internos de outros módulos.

A comunicação deverá ocorrer por contratos explícitos, operações públicas, estado compartilhado ou eventos, conforme necessário.

Não serão utilizados microsserviços na arquitetura inicial.

O processo guardião constitui uma exceção à execução centralizada devido à necessidade de recuperação independente.

### 4.2. Vertical Slice Architecture

O código será organizado prioritariamente por funcionalidades.

Cada módulo deverá concentrar os arquivos relacionados à sua responsabilidade.

Exemplos:

- Taskbar.
- Start Menu.
- Control Center.
- Settings.
- Notifications.

Evite espalhar uma única funcionalidade por diversas camadas globais quando isso dificultar sua manutenção.

### 4.3. Princípios da Clean Architecture

A lógica da aplicação deve permanecer independente dos detalhes de implementação da infraestrutura sempre que possível.

Regras de filtragem, agrupamento, ordenação e gerenciamento de estado devem ser testáveis sem depender diretamente das APIs do Windows.

Não será exigida a implementação formal de todas as camadas da Clean Architecture.

### 4.4. Princípios da arquitetura hexagonal

Integrações externas devem ser isoladas por adaptadores quando houver necessidade concreta.

Contratos poderão ser representados por traits em Rust.

Uma abstração poderá ser introduzida quando:

- Existirem implementações alternativas.
- For necessário substituir uma implementação em testes.
- Uma integração externa apresentar risco de instabilidade.
- Houver diferenças relevantes entre versões do Windows.

Não deverão ser criadas abstrações apenas para seguir padrões arquiteturais.

### 4.5. Arquitetura orientada a eventos

A aplicação deverá reagir aos eventos do sistema operacional sempre que existirem mecanismos confiáveis para isso.

Exemplos de eventos conceituais:

- WindowOpened.
- WindowClosed.
- WindowFocused.
- VolumeChanged.
- NetworkChanged.
- SettingsChanged.
- MonitorConnected.
- FullscreenChanged.

O polling poderá ser utilizado quando eventos nativos não estiverem disponíveis ou não forem suficientemente confiáveis.

Nesse caso, sua frequência deverá ser justificada.

Os eventos internos não exigem a utilização de sistemas externos de mensageria.

## 5. Visão geral da arquitetura

    Frontend React
          ↕
    Comunicação IPC — Tauri
          ↕
    Backend Rust
          ↕
    Módulos da aplicação
          ↕
    Adaptadores de plataforma
          ↕
    APIs nativas do Windows

A interface gráfica não deve acessar diretamente as APIs nativas.

As operações relacionadas ao sistema operacional devem ser realizadas pelo backend Rust.

## 6. Módulos principais

### 6.1. Taskbar

Responsável por:

- Listagem de aplicativos e janelas.
- Aplicativos fixados.
- Agrupamento de janelas.
- Identificação da janela ativa.
- Minimização e restauração.
- Ativação de aplicativos.
- Indicadores de atividade.
- Extração de ícones.
- Integração com o desktop.

A substituição completa da bandeja do sistema não constitui um requisito obrigatório da primeira versão.

### 6.2. Start Menu

Responsável por:

- Catálogo de aplicativos.
- Pesquisa de aplicativos.
- Aplicativos favoritos.
- Execução de aplicativos.
- Atalhos do sistema.
- Opções de energia.

A interceptação da tecla Windows dependerá de uma prova de conceito específica.

Inicialmente, o menu poderá ser aberto pela barra personalizada ou por um atalho registrado.

### 6.3. Control Center

Responsável por:

- Controle de volume.
- Gerenciamento de dispositivos de áudio.
- Wi-Fi.
- Bluetooth.
- Brilho.
- Controles de mídia.

Cada integração deverá respeitar as limitações das APIs disponíveis e do hardware utilizado.

Funcionalidades dependentes de APIs não documentadas deverão passar por avaliação específica.

### 6.4. Settings

Responsável por:

- Persistência das configurações.
- Preferências visuais.
- Configuração dos módulos.
- Configuração de desempenho.
- Migração de configurações.
- Restauração de valores padrão.

### 6.5. Notifications

Módulo previsto para etapas futuras.

Responsável por funcionalidades relacionadas a notificações, calendário e informações do sistema.

O escopo definitivo dependerá das APIs e permissões disponíveis.

## 7. Camada de plataforma

A camada de plataforma concentra integrações nativas compartilhadas com o Windows.

Possíveis responsabilidades:

- Gerenciamento de janelas.
- Gerenciamento de processos.
- Registro de AppBars.
- Hooks de eventos.
- Detecção de aplicações em tela cheia.
- Composição gráfica.
- Integração com COM.
- Gerenciamento de monitores e DPI.
- Comunicação segura com outros processos.
- Gerenciamento de recursos nativos.

Integrações exclusivas de um módulo poderão permanecer dentro dele.

Código Win32, COM e operações unsafe devem permanecer isolados da lógica pura da aplicação.

## 8. Gerenciamento de estado

O Rust será a fonte única da verdade para o estado compartilhado da aplicação.

O estado central poderá conter informações como:

- Janelas abertas.
- Aplicativos fixados.
- Janela ativa.
- Configurações.
- Volume.
- Estado da rede.
- Estado de tela cheia.
- Informações relevantes dos monitores.

Cada janela React deverá possuir apenas o estado necessário para renderização e interações locais.

Estados visuais temporários, como hover, foco, expansão e animações, poderão permanecer no frontend.

### 8.1. Modelo simplificado de atores

O gerenciamento de estado compartilhado poderá utilizar um único responsável por processar mensagens e aplicar alterações.

    Eventos do Windows
              ↓
       Canal de mensagens
              ↓
        Ator de estado
              ↓
       Estado atualizado
              ↓
       Eventos para o React

O objetivo é reduzir alterações concorrentes e facilitar a previsibilidade do estado.

Não será introduzido um framework de atores sem necessidade comprovada.

Os canais deverão possuir estratégias adequadas para capacidade, sobrecarga e encerramento.

### 8.2. Sincronização das interfaces

Cada janela deverá obter um snapshot inicial do estado necessário.

Atualizações posteriores poderão ocorrer por eventos e diferenças incrementais (diffs).

Quando implementada, a sincronização deverá considerar:

- Ordenação das atualizações.
- Identificação de eventos perdidos.
- Ressincronização após recarregamento.
- Eventos duplicados.
- Alterações simultâneas.

A complexidade desse mecanismo deverá acompanhar as necessidades reais da aplicação.

## 9. Comunicação IPC

A comunicação entre frontend e backend deverá utilizar comandos e eventos do Tauri.

### Comandos

Representam solicitações de operações ou consultas.

Exemplos conceituais:

- get_taskbar_state.
- activate_window.
- minimize_window.
- launch_application.
- set_volume.
- update_settings.

### Eventos

Representam mudanças ocorridas no backend ou no sistema operacional.

Exemplos conceituais:

- taskbar_state_changed.
- volume_changed.
- settings_changed.
- fullscreen_changed.

Os nomes definitivos serão estabelecidos durante a implementação.

Os contratos deverão possuir tipagem explícita e validação de entradas.

A geração automática de tipos TypeScript a partir das estruturas Rust poderá ser adotada quando o número de contratos justificar essa dependência.

As permissões do Tauri deverão ser configuradas por janela, respeitando o princípio do menor privilégio.

## 10. Concorrência e threads

Operações lentas ou potencialmente bloqueantes não devem comprometer a interface gráfica.

A organização poderá incluir:

### Thread principal

Responsável pelo ciclo de eventos da aplicação, gerenciamento das janelas e operações de interface que exigem execução nessa thread.

Nunca deverá executar operações bloqueantes prolongadas.

### Thread de eventos do Windows

Responsável pelos mecanismos nativos de recebimento de eventos que necessitem de um loop de mensagens dedicado.

### Gerenciamento de estado

Responsável por processar mensagens e atualizar o estado compartilhado.

### Workers

Responsáveis por operações potencialmente lentas, como:

- Extração de ícones.
- Pesquisa de aplicativos.
- Varreduras de rede.
- Operações com dispositivos externos.

### Callbacks nativos

Callbacks de hooks e interfaces COM deverão realizar o mínimo de trabalho necessário.

Operações demoradas deverão ser encaminhadas para mecanismos apropriados de processamento.

As threads deverão ser introduzidas progressivamente, respeitando os requisitos das APIs utilizadas.

Não deverão existir threads ou pools sem necessidade concreta.

## 11. Processo guardião

O Guardian será um processo independente desenvolvido em Rust.

Sua responsabilidade será restaurar as alterações realizadas pela aplicação quando o processo principal encerrar inesperadamente.

O Guardian não deverá depender do Tauri ou do frontend.

Possíveis responsabilidades:

- Monitorar o ciclo de vida do processo principal.
- Restaurar o estado original da barra de tarefas.
- Recuperar configurações temporárias.
- Auxiliar na prevenção de ciclos repetidos de falha.

Antes de alterar o estado da barra original, a aplicação deverá registrar as informações necessárias para sua restauração.

O mecanismo de recuperação deverá ser testado em situações de:

- Encerramento inesperado.
- Encerramento forçado.
- Falha durante a inicialização.
- Reinicialização do Explorer.
- Falhas durante a restauração.

Nenhuma alteração da barra original será permitida antes da validação desse mecanismo.

## 12. Integração com o desktop

A aplicação deverá utilizar mecanismos documentados do Windows sempre que possível.

A integração com o desktop deverá considerar:

- Área útil da tela.
- Posicionamento das janelas.
- Aplicações maximizadas.
- Múltiplos monitores.
- Diferentes escalas de DPI.
- Reinicializações do Explorer.
- Suspensão e retomada.
- Desktops virtuais.

A primeira versão deverá funcionar de maneira complementar à barra original.

A ocultação automática poderá ser avaliada após a implementação do Guardian.

A substituição completa dependerá da viabilidade técnica das funcionalidades nativas.

## 13. Aplicações em tela cheia

A aplicação deverá possuir uma política explícita para aplicações e jogos em tela cheia.

Essa política deverá evitar:

- Sobreposição indevida.
- Roubo de foco.
- Interferência nas entradas do usuário.
- Redução desnecessária de desempenho.
- Alterações inesperadas no modo de apresentação gráfica.

O comportamento deverá ser validado em jogos e aplicações reais.

## 14. Composição gráfica e Liquid Glass

O efeito visual será desenvolvido progressivamente.

### Nível 1

- Transparência.
- Bordas arredondadas.
- Reflexos.
- Destaques especulares.
- Tonalidade escura.

### Nível 2

- Desfoque nativo.
- Acrílico.
- Composição com o desktop.

### Nível 3

- Simulação visual de refração.
- Efeitos avançados de vidro.

### Nível 4 — Experimental

- Distorção real do conteúdo atrás da janela.
- Refração dinâmica.

Os níveis experimentais não constituem requisitos obrigatórios da primeira versão.

O efeito deverá possuir alternativas de funcionamento quando:

- A API necessária estiver indisponível.
- O desempenho for insuficiente.
- Os efeitos de transparência estiverem desativados.
- O modo de economia de energia exigir redução de efeitos.
- Configurações de acessibilidade exigirem maior contraste.

APIs não documentadas somente poderão ser utilizadas mediante avaliação, aprovação e registro em docs/DECISIONS.md.

## 15. Segurança

A aplicação deverá operar com os menores privilégios possíveis.

Requisitos:

- Não executar como administrador por padrão.
- Validar todas as entradas IPC.
- Restringir permissões por janela.
- Evitar conteúdo remoto em WebViews privilegiadas.
- Utilizar CSP restritiva.
- Tratar informações externas como dados não confiáveis.
- Não permitir execução arbitrária de comandos pelo frontend.
- Resolver identificadores e destinos de aplicativos no Rust.
- Isolar operações unsafe.
- Não modificar arquivos internos do Windows.

## 16. Desempenho

A aplicação deverá priorizar baixo consumo de recursos, especialmente quando estiver ociosa.

Requisitos:

- Evitar polling excessivo.
- Evitar animações contínuas desnecessárias.
- Evitar renderizações sem alterações visuais.
- Reduzir transferências desnecessárias via IPC.
- Evitar operações bloqueantes na interface.
- Utilizar cache quando houver benefício comprovado.
- Avaliar o custo de cada WebView.
- Considerar o impacto sobre jogos.

As decisões de otimização deverão ser sustentadas por medições.

## 17. Estratégia de testes

A aplicação deverá utilizar testes proporcionais à complexidade das funcionalidades.

### Testes unitários

Priorizar:

- Filtragem de janelas.
- Agrupamento de aplicativos.
- Ordenação.
- Validação de configurações.
- Máquinas de estado.
- Processamento de eventos.

### Testes de integração

Priorizar:

- Comunicação IPC.
- Integrações nativas.
- Persistência.
- Recuperação após falhas.

### Testes manuais

Priorizar:

- Composição gráfica.
- Interações com o Windows.
- Aplicações em tela cheia.
- Múltiplos monitores.
- Estabilidade das janelas.

### Testes de desempenho

Monitorar:

- CPU.
- GPU.
- Memória RAM.
- Tempo de inicialização.
- Latência de interação.
- Consumo de recursos em repouso.

## 18. Estrutura prevista do projeto

    liquid-glass-windows/
    ├── src/
    │   ├── windows/
    │   │   ├── taskbar/
    │   │   ├── start-menu/
    │   │   └── control-center/
    │   └── shared/
    │       ├── ipc/
    │       ├── glass/
    │       └── hooks/
    │
    ├── src-tauri/
    │   ├── Cargo.toml        (aplicação e raiz do workspace)
    │   ├── capabilities/
    │   └── src/
    │       ├── app/
    │       ├── ipc/
    │       ├── taskbar/
    │       ├── start_menu/
    │       ├── control_center/
    │       ├── settings/
    │       ├── platform/
    │       ├── lib.rs
    │       └── main.rs
    │
    ├── crates/
    │   └── guardian/
    │       ├── Cargo.toml    (membro do workspace de src-tauri)
    │       └── src/
    │
    ├── docs/
    │   ├── ARCHITECTURE.md
    │   ├── DECISIONS.md
    │   ├── DESIGN_SYSTEM.md
    │   └── ROADMAP.md
    │
    ├── AGENTS.md
    ├── CLAUDE.md
    ├── README.md
    └── package.json

Essa estrutura representa a evolução prevista da aplicação.

O workspace do Cargo tem raiz em `src-tauri/Cargo.toml`. Os pacotes em `crates/` declaram essa raiz no campo `workspace` do próprio `Cargo.toml`. Assim, `Cargo.lock`, `target/` e os perfis de compilação permanecem em `src-tauri/`.

Diretórios, módulos e arquivos deverão ser criados somente quando necessários.

## 19. Evolução arquitetural

A arquitetura deverá evoluir conforme os resultados das implementações e provas de conceito.

Mudanças relevantes deverão:

1. Apresentar uma justificativa técnica.
2. Identificar vantagens e desvantagens.
3. Considerar impactos nas funcionalidades existentes.
4. Ser revisadas antes da implementação.
5. Receber aprovação do desenvolvedor responsável.
6. Ser registradas em docs/DECISIONS.md.

Não deverão ser realizadas alterações arquiteturais apenas por preferência de um agente de IA.

## 20. Princípio fundamental

A arquitetura existe para facilitar o desenvolvimento, a manutenção e a evolução do software.

Não deverá ser utilizada como justificativa para introduzir complexidade desnecessária.

Toda abstração deverá resolver um problema concreto.