# Registro de decisões arquiteturais — Dark Liquid Glass Windows

## 1. Finalidade

Este documento registra as principais decisões técnicas e arquiteturais do projeto, incluindo seus respectivos contextos, justificativas, alternativas e consequências.

Seu objetivo é preservar o histórico de desenvolvimento e evitar que decisões importantes sejam modificadas sem compreensão dos motivos originais.

Nenhum agente deverá substituir uma decisão arquitetural aprovada sem apresentar justificativa técnica e receber autorização do desenvolvedor responsável.

## 2. Status das decisões

Cada decisão deverá possuir um dos seguintes status:

- **Proposta:** apresentada, mas ainda não aprovada.
- **Aceita:** aprovada pelo desenvolvedor responsável.
- **Experimental:** dependente de validação técnica.
- **Rejeitada:** analisada, mas não adotada.
- **Substituída:** anteriormente aceita, mas substituída por uma nova decisão.

Decisões substituídas devem permanecer registradas para preservar o histórico do projeto.

---

## ADR-001 — Utilização de Rust como linguagem principal do backend

**Status:** Aceita.

### Contexto

O projeto exige integração direta com o sistema operacional Windows, gerenciamento de recursos nativos, concorrência e baixo consumo de recursos.

### Decisão

Utilizar Rust como linguagem principal do backend.

### Justificativa

- Segurança de memória por meio de Ownership e Borrowing.
- Ausência de um Garbage Collector tradicional.
- Controle sobre alocação e gerenciamento de recursos.
- Integração com APIs nativas.
- Suporte a concorrência.
- Possibilidade de produzir executáveis nativos.
- Compatibilidade com Tauri.

### Alternativas consideradas

- C++.
- C#.
- Go.

### Consequências positivas

- Maior controle sobre recursos do sistema.
- Possibilidade de isolamento de operações nativas.
- Prevenção de diversas categorias de erros de memória em código seguro.

### Consequências negativas

- Curva de aprendizado.
- Maior complexidade em determinadas integrações Win32.
- Necessidade de utilizar código unsafe em algumas operações nativas.
- Necessidade de compreender Ownership, Borrowing, Lifetimes e concorrência.

Rust não elimina automaticamente todos os problemas de segurança, desempenho ou concorrência.

---

## ADR-002 — Utilização do Tauri 2

**Status:** Experimental.

### Contexto

O projeto precisa combinar uma interface moderna desenvolvida com tecnologias web e um backend capaz de acessar recursos nativos do Windows.

### Decisão

Utilizar inicialmente o Tauri 2 como framework desktop.

### Justificativa

- Integração com Rust.
- Suporte a React e TypeScript.
- Comunicação IPC entre frontend e backend.
- Utilização do WebView2 disponível no Windows.
- Sistema de permissões por janela.
- Possibilidade de criar múltiplas janelas independentes.

### Alternativas consideradas

- Electron.
- WinUI 3.
- Qt.
- Interface inteiramente nativa utilizando Direct2D ou DirectComposition.

### Riscos

- Consumo de memória do WebView2.
- Limitações de composição gráfica.
- Restrições de transparência e desfoque.
- Necessidade de integração direta com HWND e Win32.
- Possível interferência em aplicações de tela cheia.

### Critérios de validação

- Desempenho em repouso.
- Consumo de CPU, GPU e memória.
- Tempo de resposta da interface.
- Composição gráfica.
- Gerenciamento de foco.
- Compatibilidade com jogos.

Caso o Tauri não satisfaça os requisitos da barra de tarefas, uma interface nativa poderá ser considerada para esse componente.

---

## ADR-003 — Utilização de React e TypeScript

**Status:** Aceita.

### Contexto

A interface exige componentes reutilizáveis, interações dinâmicas, animações e uma identidade visual consistente.

### Decisão

Utilizar React, TypeScript, Vite e Tailwind CSS.

### Justificativa

- Familiaridade do desenvolvedor com tecnologias web.
- Ecossistema de componentes.
- Tipagem estática.
- Facilidade de prototipagem.
- Possibilidade de reutilização do Design System.
- Compatibilidade com Tauri.

### Consequências

A interface será responsável pela apresentação e pelas interações visuais.

Operações nativas e gerenciamento do estado compartilhado permanecerão no Rust.

Dependências adicionais de interface e animação somente serão introduzidas quando necessárias.

---

## ADR-004 — Utilização de um monólito modular

**Status:** Aceita.

### Contexto

O projeto será composto por diferentes funcionalidades que precisam compartilhar configurações, informações e recursos do sistema operacional.

### Decisão

Organizar a aplicação principal como um monólito modular.

### Justificativa

- Menor complexidade operacional.
- Comunicação interna simplificada.
- Facilidade de distribuição.
- Separação de responsabilidades.
- Ausência de necessidade de escalabilidade distribuída.

### Alternativas consideradas

- Monólito tradicional sem divisão explícita de módulos.
- Microsserviços.
- Aplicações independentes para cada funcionalidade.

### Consequências

Os módulos deverão possuir limites bem definidos.

A existência de um processo Guardian independente não caracteriza uma arquitetura de microsserviços.

---

## ADR-005 — Organização por funcionalidades

**Status:** Aceita.

### Contexto

A organização exclusivamente por camadas técnicas pode espalhar arquivos relacionados à mesma funcionalidade por diversos diretórios.

### Decisão

Utilizar uma organização baseada em funcionalidades, seguindo princípios da Vertical Slice Architecture.

### Justificativa

- Facilitar a localização de código.
- Melhorar a coesão.
- Reduzir dependências entre funcionalidades.
- Facilitar o desenvolvimento incremental.
- Permitir que diferentes agentes atuem em módulos distintos.

### Consequências

Cada módulo deverá concentrar seus arquivos relacionados.

Componentes compartilhados somente deverão ser extraídos quando houver necessidade concreta de reutilização.

---

## ADR-006 — Aplicação seletiva de princípios da Clean Architecture e arquitetura hexagonal

**Status:** Aceita.

### Contexto

A aplicação dependerá intensamente de APIs nativas do Windows.

Misturar detalhes dessas APIs com regras da aplicação dificultaria testes, manutenção e substituição de implementações.

### Decisão

Isolar integrações externas e preservar a independência da lógica pura da aplicação, utilizando abstrações somente quando justificadas.

### Justificativa

- Facilitar testes unitários.
- Isolar operações unsafe.
- Reduzir acoplamento com APIs externas.
- Permitir implementações alternativas.
- Facilitar a manutenção de integrações nativas.

### Consequências

Não será exigida uma implementação formal e completa da Clean Architecture ou da arquitetura hexagonal.

Traits e adaptadores deverão resolver problemas concretos.

---

## ADR-007 — Rust como fonte única da verdade

**Status:** Aceita.

### Contexto

O projeto poderá possuir múltiplas janelas Tauri, cada uma com seu próprio contexto JavaScript.

Manter estados compartilhados independentes em cada interface pode gerar inconsistências.

### Decisão

Manter o estado compartilhado da aplicação no backend Rust.

### Justificativa

- Consistência entre interfaces.
- Centralização das operações nativas.
- Maior controle sobre concorrência.
- Independência da implementação visual.

### Consequências

Cada interface deverá consultar o estado necessário e receber atualizações por mecanismos IPC.

Estados exclusivamente visuais poderão permanecer no React.

O Windows continuará sendo a fonte original das informações referentes ao próprio sistema operacional. O Rust será responsável por representar e sincronizar essas informações dentro da aplicação.

---

## ADR-008 — Comunicação orientada a eventos

**Status:** Aceita.

### Contexto

Consultar repetidamente o sistema operacional pode causar consumo desnecessário de recursos.

### Decisão

Priorizar eventos nativos e mecanismos de notificação quando forem confiáveis e adequados.

### Justificativa

- Redução de polling.
- Atualizações reativas.
- Menor acoplamento entre componentes.
- Potencial redução do consumo de recursos em repouso.

### Consequências

Será necessário considerar:

- Eventos duplicados.
- Eventos perdidos.
- Ordenação.
- Sobrecarga de eventos.
- Ressincronização.
- Encerramento de listeners e hooks.

Polling poderá ser utilizado quando não existir uma alternativa confiável baseada em eventos.

---

## ADR-009 — Modelo simplificado de atores

**Status:** Aceita.

### Contexto

Múltiplas operações e eventos poderão solicitar alterações no estado compartilhado simultaneamente.

### Decisão

Utilizar um modelo simplificado de atores para centralizar alterações relevantes do estado.

### Justificativa

- Redução de alterações concorrentes diretas.
- Maior previsibilidade.
- Organização do processamento de mensagens.
- Facilitação de testes.

### Consequências

A capacidade dos canais, o tratamento de sobrecarga e a sincronização deverão ser considerados durante a implementação.

Não será adotado um framework de atores inicialmente.

Os detalhes da implementação permanecerão sujeitos às necessidades reais do projeto.

---

## ADR-010 — Processo Guardian independente

**Status:** Aceita.

### Contexto

Uma falha da aplicação após alterar o estado da barra original pode deixar o usuário sem acesso adequado à interface do Windows.

### Decisão

Desenvolver um processo independente em Rust responsável pela recuperação das alterações realizadas pela aplicação principal.

### Justificativa

O processo responsável pela recuperação não pode depender exclusivamente do processo que sofreu uma falha.

### Consequências

- Existência de um executável auxiliar.
- Necessidade de sincronização do ciclo de vida dos processos.
- Necessidade de registrar o estado original antes de modificá-lo.
- Necessidade de testes de encerramento forçado.
- Necessidade de mecanismos de recuperação após falhas.

A barra original não deverá ser modificada antes da validação do Guardian.

---

## ADR-011 — Substituição progressiva da barra de tarefas

**Status:** Aceita.

### Contexto

A barra original possui funcionalidades cuja reprodução depende de integrações complexas ou APIs não documentadas.

### Decisão

Manter a barra original durante as primeiras etapas do desenvolvimento.

Após a validação do Guardian, avaliar inicialmente a ocultação automática por mecanismos documentados.

### Justificativa

- Preservação das funcionalidades originais.
- Redução de riscos.
- Facilidade de recuperação.
- Desenvolvimento incremental.

### Consequências

A primeira versão poderá funcionar como complemento da interface original.

A substituição completa dependerá de provas de conceito adicionais.

---

## ADR-012 — Desenvolvimento progressivo do Liquid Glass

**Status:** Aceita.

### Contexto

A reprodução completa do Liquid Glass sobre o desktop real apresenta desafios relacionados à composição gráfica, acesso ao conteúdo de outras janelas e desempenho.

### Decisão

Dividir os efeitos visuais em quatro níveis:

1. Transparência, tonalidade, bordas e reflexos.
2. Desfoque e acrílico nativos.
3. Simulação visual de refração.
4. Refração e distorção reais, em caráter experimental.

### Justificativa

- Reduzir riscos técnicos.
- Permitir entregas incrementais.
- Evitar dependência de uma única implementação gráfica.
- Preservar alternativas visuais funcionais.

### Consequências

A refração real não será um requisito obrigatório da primeira versão.

Cada nível deverá ser avaliado considerando qualidade visual, estabilidade e consumo de recursos.

---

## ADR-013 — Utilização excepcional de APIs não documentadas

**Status:** Experimental.

### Contexto

Determinadas funcionalidades de composição gráfica e integração com a interface do Windows podem não possuir APIs públicas adequadas.

### Decisão

Priorizar APIs documentadas.

A utilização de uma API não documentada dependerá de aprovação específica.

### Requisitos para aprovação

- Justificativa técnica.
- Avaliação das alternativas documentadas.
- Isolamento em um adaptador.
- Avaliação dos riscos.
- Identificação das versões compatíveis.
- Estratégia de fallback.
- Testes de estabilidade.

### API candidata à investigação

SetWindowCompositionAttribute, para efeitos de composição gráfica no Windows 10.

Sua inclusão neste documento não representa autorização automática de uso.

### Aprovação específica — Etapa 2.1.3 (2026-12-15)

**Decisão do desenvolvedor responsável:** uso aprovado do `SetWindowCompositionAttribute` (SWCA) com `ACCENT_ENABLE_ACRYLICBLURBEHIND`, **restrito à Glass Lab experimental** (janela `glass-lab`), no Windows 10 19045. Qualquer outro uso (janela principal, barra definitiva, Windows 11) continua dependendo de nova aprovação.

**Como será usado (decidido):**

- Pelo `windowEffects`/`set_effects` do Tauri 2.13, que delega ao `window-vibrancy` 0.8.1 (já presente no `Cargo.lock`). Sem adaptador próprio, sem `unsafe` novo, sem dependência nova.
- Ativação explícita (`--glass-lab-acrylic`, ou `--glass-lab` com `GLASS_LAB_ACRYLIC=1`); a Glass Lab sem Acrylic (`--glass-lab`) permanece disponível para comparação.
- Leitura somente leitura do build do Windows e de `EnableTransparency` antes de aplicar; se indisponível, a janela abre com a translucidez CSS da 2.1.2 e o motivo é registrado. Nenhuma configuração global é alterada.

**Requisitos do ADR-013 (situação):**

| Requisito | Situação |
|---|---|
| Justificativa técnica | Não há API documentada que desfoque o conteúdo atrás da janela no Windows 10: `DwmEnableBlurBehindWindow` não produz o desfoque desde o Windows 8 e `DWMWA_SYSTEMBACKDROP_TYPE` exige o Windows 11 (22621+). Fase 1 da 2.1.3. |
| Alternativas documentadas | Avaliadas e insuficientes (acima). O fallback é a translucidez CSS. |
| Isolamento em adaptador | Parcial, por decisão: o `unsafe` fica **dentro do `window-vibrancy`** (dependência existente), não no projeto. O código do projeto (`experiments/acrylic.rs`, `glass_lab.rs`) não tem `unsafe`. |
| Riscos | A Microsoft declara o SWCA "não recomendado"; os atributos e o `ACCENT_STATE` não são documentados; o Tauri descarta o resultado da aplicação no Windows (falha silenciosa), por isso a comprovação é por pixels; relatos e o README do `window-vibrancy` apontam lentidão ao arrastar/redimensionar no Windows 10 1903+. |
| Versões compatíveis | Windows 10 19045 (22H2) verificado. O mínimo adotado pela política é o build 17763; builds 22000+ caem no fallback até haver validação (ADR-015). |
| Estratégia de fallback | Translucidez CSS (já validada na 2.1.2); política em `experiments/acrylic.rs::decide`. |
| Testes de estabilidade | Parcial (2.1.3): pixels, flash e custo em repouso. Arrasto e redimensionamento **fora do escopo** (abaixo). |

**Limitação aceita:** o desempenho ao **arrastar e redimensionar** a janela com Acrylic não é avaliado nesta etapa. Motivo: a barra definitiva é fixa (não é arrastada nem redimensionada pelo usuário). A limitação fica registrada; ela deve ser reavaliada se algum painel com Acrylic puder ser movido ou redimensionado.

---

## ADR-014 — Persistência local em JSON

**Status:** Aceita.

### Contexto

Inicialmente, a aplicação precisará armazenar configurações locais e preferências do usuário.

### Decisão

Utilizar arquivos JSON locais.

### Justificativa

- Simplicidade.
- Facilidade de inspeção.
- Ausência de necessidade inicial de banco de dados.
- Baixo custo operacional.

### Consequências

A persistência deverá considerar:

- Validação de dados.
- Versionamento do esquema.
- Escrita atômica.
- Recuperação de arquivos inválidos.
- Migração de configurações.
- Restauração de valores padrão.

Um banco de dados somente será considerado quando houver necessidade concreta.

---

## ADR-015 — Compatibilidade prioritária com Windows 10

**Status:** Aceita.

### Contexto

O ambiente principal do desenvolvedor utiliza Windows 10.

### Decisão

Priorizar o Windows 10, mantendo as integrações nativas organizadas de maneira que permitam futuras adaptações ao Windows 11.

### Consequências

- APIs exclusivas do Windows 11 não deverão ser utilizadas sem alternativas compatíveis.
- Diferenças de comportamento deverão ser documentadas.
- O ciclo de suporte do Windows e do WebView2 deverá ser acompanhado.
- Compatibilidade com Windows 11 somente deverá ser declarada após testes específicos.

---

## ADR-016 — Execução com privilégios mínimos

**Status:** Aceita.

### Contexto

A aplicação realizará operações relacionadas ao sistema operacional e poderá expor comandos nativos por meio do IPC.

### Decisão

Executar sem privilégios administrativos por padrão e restringir as permissões de cada janela.

### Justificativa

- Redução da superfície de ataque.
- Limitação das consequências de vulnerabilidades.
- Preservação das proteções do Windows.

### Consequências

Determinadas operações sobre processos elevados poderão ser limitadas.

Essas limitações deverão ser tratadas explicitamente, sem elevar automaticamente a aplicação.

---

## ADR-017 — Política de aplicações em tela cheia

**Status:** Aceita.

### Contexto

Uma barra personalizada poderá interferir no foco, na renderização e no desempenho de jogos ou aplicações em tela cheia.

### Decisão

Estabelecer uma política explícita de comportamento em tela cheia antes da integração permanente com o desktop.

### Justificativa

- Evitar sobreposições indevidas.
- Preservar o foco.
- Reduzir interferências no desempenho gráfico.
- Melhorar a compatibilidade com jogos.

### Consequências

A política deverá ser validada utilizando aplicações reais, incluindo jogos em tela cheia exclusiva e em janela sem bordas.

---

## ADR-018 — Desenvolvimento assistido por múltiplos agentes

**Status:** Aceita.

### Contexto

O projeto será desenvolvido com auxílio de diferentes ferramentas de inteligência artificial.

### Decisão

Distribuir responsabilidades conforme as especialidades definidas em AGENTS.md.

### Distribuição

- ChatGPT: arquitetura, planejamento, documentação e aprendizado.
- Claude Chat: consultoria e revisão arquitetural.
- Claude Code: backend e integração nativa.
- Codex: frontend, qualidade de software e revisão independente.
- Antigravity / Gemini: suporte auxiliar e experimentação.

### Consequências

- Necessidade de documentação compartilhada.
- Necessidade de delimitação do escopo das tarefas.
- Revisão cruzada de funcionalidades críticas.
- Proibição de alterações simultâneas conflitantes.
- Aprovação final pelo desenvolvedor responsável.

---

## ADR-019 — Validação por provas de conceito

**Status:** Aceita.

### Contexto

Determinadas funcionalidades dependem de comportamentos do Windows que não podem ser garantidos exclusivamente por análise teórica.

### Decisão

Validar os principais riscos técnicos antes do desenvolvimento completo das funcionalidades.

### Áreas prioritárias

- Composição gráfica e Liquid Glass.
- Recuperação após falhas.
- Integração AppBar.
- Gerenciamento de foco.
- Compatibilidade com jogos.
- Fidelidade da listagem de janelas.
- Consumo do WebView2.
- Integração com APIs da central de controle.
- Viabilidade de substituição da bandeja do sistema.

### Consequências

Resultados experimentais poderão modificar decisões arquiteturais anteriormente aceitas.

Nenhuma prova de conceito deverá ser considerada bem-sucedida sem validação prática.

---

## ADR-020 — Refração real não adotada e simulação de refração adiada

**Status:** Aceita.

**Data:** 2026-12-26.

### Contexto

O ADR-012 prevê a simulação de refração (nível 3) e a refração real, em caráter experimental (nível 4). As duas foram investigadas na etapa 2.1, só por pesquisa, sem protótipo nem medição. O resultado está em `docs/poc/refracao.md`.

O relatório recomendou uma prova de conceito pequena da simulação e a não adoção da refração real. O desenvolvedor responsável não autorizou a prova de conceito neste momento.

### Decisão

1. **Refração real:** não adotada.
2. **Simulação de refração:** adiada. Será reavaliada na etapa 3.2 (Material Liquid Glass). Até lá, nenhuma prova de conceito de refração está autorizada.

### Alternativas consideradas

| Alternativa | Resultado da investigação |
|---|---|
| Distorcer uma cópia do papel de parede na página (simulação) | Viável, a validar. Adiada. |
| Windows.Graphics.Capture com shader | No Windows 10, a borda amarela em volta do monitor não pode ser removida: a propriedade que a desliga só existe a partir do build 20348. |
| Desktop Duplication com shader | Caminho mais provável para a refração real no Windows 10 19045, não validado. Não adotado, pelos motivos abaixo. |
| Magnification API | Só amplia de maneira uniforme. |
| Miniaturas do DWM em fatias | Só uma aproximação em degraus, com alta complexidade. |
| Windows.UI.Composition | Não oferece deslocamento por pixel. |

### Justificativa

**Refração real:**

- **Privacidade:** exigiria ler a tela inteira continuamente, inclusive mensagens, documentos e senhas visíveis.
- **Uso diário:** a janela precisaria ser excluída da captura e sumiria das capturas e dos compartilhamentos de tela do usuário.
- **Custo:** haveria trabalho sempre que algo mudasse na tela, inclusive em jogos (ADR-017). O custo não foi medido.
- **Ganho visual pequeno:** com a tonalização de 65%, resta cerca de 35% do contraste do fundo, pelas medições da 2.1.4.
- **Não é requisito:** o ADR-012 e o ROADMAP dizem isso expressamente.

**Simulação:**

- Mostra só o papel de parede. Com outra janela atrás, a borda exibiria algo que não está ali. Por isso serviria para a barra, mas não para os painéis.
- A barra depende da AppBar (etapa 2.3), que ainda não existe.
- O alinhamento da cópia com o desktop real e o custo em repouso são hipóteses não testadas.
- Exigiria a crate `windows` como dependência direta.

### Consequências positivas

- Nenhuma captura de tela no produto.
- Nenhuma dependência ou código nativo novo por causa da refração.
- A etapa 2.1 deixa de depender de um efeito opcional.

### Consequências negativas

- O material fica sem o deslocamento de luz que caracteriza o Liquid Glass. O vidro continua com transparência, desfoque, tonalização, borda e sombra.
- As hipóteses do relatório continuam sem resposta.

### Critérios de validação

Na etapa 3.2, a reavaliação da simulação deverá considerar:

- Se a barra já usa a AppBar e com que frequência aparecem janelas atrás dela.
- Os critérios propostos na seção 7.1 do relatório, a começar pelo alinhamento.
- Nova autorização do desenvolvedor antes de qualquer prova de conceito.

A refração real só deverá ser reconsiderada por meio de um novo ADR.

### Histórico

- 2026-12-26: decisão registrada. Complementa o ADR-012, que permanece válido, e se apoia no ADR-017.

---

## 3. Modelo para novas decisões

Utilize o seguinte formato para registrar novas decisões:

### ADR-XXX — Título da decisão

**Status:** Proposta.

**Data:** AAAA-MM-DD.

### Contexto

Descreva o problema que motivou a decisão.

### Decisão

Descreva a solução escolhida ou proposta.

### Alternativas consideradas

Apresente as alternativas relevantes.

### Justificativa

Explique por que a solução foi escolhida.

### Consequências positivas

Registre os benefícios esperados.

### Consequências negativas

Registre desvantagens, limitações e novos riscos.

### Critérios de validação

Defina como a decisão será avaliada, quando aplicável.

### Histórico

Registre alterações de status e referências a decisões anteriores ou posteriores.

---

## 4. Manutenção deste documento

Ao modificar uma decisão existente:

1. Preserve seu registro original.
2. Explique a necessidade da mudança.
3. Crie um novo ADR quando a alteração for significativa.
4. Relacione a nova decisão à anterior.
5. Atualize o status da decisão substituída.
6. Solicite aprovação do desenvolvedor responsável.

Este documento não substitui a documentação arquitetural. Sua finalidade é registrar as razões que fundamentam a arquitetura e sua evolução.