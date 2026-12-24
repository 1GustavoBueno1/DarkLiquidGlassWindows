# Dark Liquid Glass Windows

> Uma experiência desktop moderna, minimalista e personalizada para Windows.

## Sobre o projeto

O Dark Liquid Glass Windows é um projeto de modernização visual e funcional da interface do Windows, tendo o Windows 10 como plataforma prioritária.

A proposta combina a organização funcional do Windows 11 com uma identidade visual inspirada no Liquid Glass da Apple, utilizando transparência, reflexos, profundidade e uma estética Dark-first.

O projeto busca oferecer uma experiência visual própria, sem comprometer a estabilidade, a segurança e o desempenho do sistema operacional.

## Objetivos

- Desenvolver uma barra de tarefas personalizada.
- Desenvolver um Menu Iniciar personalizado.
- Desenvolver uma central de controle.
- Criar uma identidade visual consistente.
- Priorizar baixo consumo de recursos.
- Garantir a recuperação da interface original após falhas.
- Explorar integrações nativas com o Windows.
- Desenvolver conhecimentos em Rust e engenharia de software.

## Funcionalidades planejadas

### Barra de tarefas

- Aparência flutuante.
- Aplicativos centralizados.
- Aplicativos fixados.
- Gerenciamento de janelas.
- Indicadores de atividade.
- Material Dark Liquid Glass.

### Menu Iniciar

- Catálogo de aplicativos.
- Pesquisa.
- Favoritos.
- Atalhos do sistema.
- Opções de energia.

### Central de controle

- Wi-Fi.
- Bluetooth.
- Volume.
- Brilho.
- Dispositivos de áudio.
- Controles de mídia.

### Expansões futuras

- Central de notificações.
- Central de personalização.
- Temas.
- Modos de qualidade gráfica.

## Tecnologias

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

### Ferramentas

- Git.
- Cargo.
- Rustup.
- Node.js.
- NPM.
- Microsoft C++ Build Tools.

## Arquitetura

O projeto utiliza um monólito modular, organizado por funcionalidades, aplicando seletivamente princípios de:

- Vertical Slice Architecture.
- Clean Architecture.
- Ports and Adapters.
- Event-Driven Architecture.
- Actor Model.

O backend Rust será responsável pelo estado compartilhado e pelas integrações nativas.

O frontend React será responsável pela apresentação e pelas interações visuais.

Um processo Guardian independente será responsável pela recuperação de alterações realizadas na interface original em caso de falhas.

## Princípios do projeto

- Segurança.
- Estabilidade.
- Desempenho.
- Reversibilidade.
- Baixo acoplamento.
- Alta coesão.
- Manutenibilidade.
- Acessibilidade.
- Simplicidade.

## Desenvolvimento assistido por IA

O desenvolvimento utiliza diferentes agentes de inteligência artificial com responsabilidades específicas.

| Agente | Responsabilidade |
|---|---|
| ChatGPT | Arquitetura, planejamento, documentação e orientação técnica |
| Claude Chat | Consultoria e revisão arquitetural |
| Claude Code | Backend Rust e integração nativa |
| Codex | Frontend, Design System e testes |
| Antigravity / Gemini | Prototipagem e suporte auxiliar |

Todas as implementações devem ser revisadas, testadas e aprovadas pelo desenvolvedor responsável.

## Documentação

- [Orientações dos agentes](AGENTS.md)
- [Orientações do Claude Code](CLAUDE.md)
- [Arquitetura](docs/ARCHITECTURE.md)
- [Decisões arquiteturais](docs/DECISIONS.md)
- [Design System](docs/DESIGN_SYSTEM.md)
- [Roadmap](docs/ROADMAP.md)

## Requisitos de desenvolvimento

- Windows 10.
- Rust e Cargo.
- Rustup com toolchain MSVC.
- Microsoft C++ Build Tools.
- Node.js e NPM.
- Git.
- WebView2 Runtime.

## Instalação e execução

As instruções de instalação e execução serão adicionadas após a inicialização e validação do ambiente Tauri.

## Estado atual

O projeto encontra-se na etapa inicial de desenvolvimento.

A arquitetura, os requisitos e a identidade visual foram definidos.

A viabilidade do Tauri e dos efeitos avançados de composição gráfica ainda será avaliada por meio de provas de conceito.

Nenhuma funcionalidade de substituição da interface original do Windows foi implementada ou validada nesta etapa.

## Segurança

O projeto não deverá modificar arquivos internos do Windows.

Alterações na interface original deverão ser reversíveis.

A aplicação deverá operar com privilégios mínimos e possuir mecanismos de recuperação antes de modificar a barra de tarefas original.

## Teste limite (24/12/2026)

Executável SHA-256 e195be3c…b08c. Saídas brutas fora do repositório
(liquid-glass-evidencias/2026-12-24-teste-limite).

- Injeções (cobertura, roubo de foco, janela entre lab e fundo): as três
  deram Inconclusivo, como esperado.
- Repetições normais: 29/30 aprovadas; mediana 266 ms, máximo 823 ms
  (limite 500 ms).
- Repetições com CPU em 100%: 4/30 aprovadas; mediana 845 ms,
  máximo 1.573 ms (n=29).
- Abre e fecha: aprovado em 100 ciclos, nenhum pedido do efeito após o
  fechamento. Intervalo crítico da principal: 22 de 50.

Pendências:
- Normal-20: possível interferência manual, não confirmada.
- Carga-08: janela de referência não apareceu em 30 s.
- Injeção entre lab e fundo (Taskbar): 38 quadros com o fundo acima da
  lab antes da janela injetada; causa não investigada.
- Processos filhos não verificados no abre e fecha.



## Licença

A licença do projeto ainda não foi definida.
