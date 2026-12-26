# Roadmap — Dark Liquid Glass Windows

## 1. Objetivo do projeto

Desenvolver uma aplicação desktop capaz de modernizar progressivamente a interface do Windows 10, utilizando uma identidade visual Dark Liquid Glass, inspirada no Liquid Glass da Apple e na organização funcional do Windows 11.

O desenvolvimento deverá priorizar:

- Desempenho.
- Segurança.
- Estabilidade.
- Reversibilidade.
- Manutenibilidade.
- Qualidade visual.
- Aprendizado em engenharia de software.

## 2. Responsabilidades gerais

| Agente | Responsabilidade principal |
|---|---|
| ChatGPT | Arquitetura, planejamento, pesquisa, documentação e aprendizado |
| Claude Chat | Consultoria técnica e revisão arquitetural independente |
| Claude Code | Backend, Rust e integração nativa com Windows |
| Codex | Frontend, Design System, testes e revisão independente |
| Antigravity / Gemini | Prototipagem, experimentação visual e suporte auxiliar |
| Desenvolvedor | Decisões, testes, aprendizado e aprovação final |

A distribuição poderá ser ajustada conforme os resultados apresentados durante o desenvolvimento.

## 3. Status das tarefas

Cada tarefa deverá possuir um dos seguintes status:

- [ ] Pendente.
- Em andamento.
- Em revisão.
- Bloqueada.
- [x] Concluída.

Uma tarefa somente deverá ser considerada concluída após atender aos seus critérios de aprovação.

---

## Etapa 1 — Fundação do projeto

**Objetivo:** estabelecer uma base funcional, organizada e documentada.

### 1.1. Preparação do ambiente

**Responsável:** desenvolvedor.

- [x] Instalar Rust.
- [x] Instalar Cargo.
- [x] Instalar Rustup.
- [x] Configurar a toolchain MSVC.
- [x] Instalar Microsoft C++ Build Tools.
- [x] Disponibilizar Node.js e NPM.
- [x] Disponibilizar Git.

### 1.2. Definição arquitetural

**Responsável:** ChatGPT.

- [x] Definir a stack tecnológica inicial.
- [x] Definir os princípios arquiteturais.
- [x] Definir os módulos principais.
- [x] Definir a distribuição dos agentes.

### 1.3. Revisão arquitetural

**Responsável:** Claude Chat.

- [x] Avaliar a arquitetura proposta.
- [x] Identificar limitações do Tauri.
- [x] Identificar riscos das integrações nativas.
- [x] Avaliar composição gráfica e desempenho.
- [x] Propor melhorias arquiteturais.

### 1.4. Consolidação da arquitetura

**Responsáveis:** ChatGPT e desenvolvedor.

- [x] Adotar organização por funcionalidades.
- [x] Definir Rust como fonte do estado compartilhado.
- [x] Definir comunicação orientada a eventos.
- [x] Definir modelo simplificado de atores.
- [x] Adotar processo Guardian.
- [x] Definir desenvolvimento progressivo do Liquid Glass.
- [x] Definir substituição reversível da barra original.

### 1.5. Documentação

**Responsável:** ChatGPT.

- [x] AGENTS.md.
- [x] ARCHITECTURE.md.
- [x] DECISIONS.md.
- [x] DESIGN_SYSTEM.md.
- [ ] ROADMAP.md.
- [ ] CLAUDE.md.
- [ ] Adicionar os documentos aprovados ao repositório.

### 1.6. Inicialização do projeto

**Responsável principal:** Claude Code.

**Revisor:** Codex.

- [ ] Inicializar o projeto Tauri 2.
- [ ] Configurar o backend Rust.
- [ ] Configurar os arquivos fundamentais.
- [ ] Verificar a compatibilidade do ambiente.
- [ ] Configurar permissões iniciais.
- [ ] Preservar uma estrutura mínima.
- [ ] Evitar dependências desnecessárias.

### 1.7. Configuração do frontend

**Responsável principal:** Codex.

**Revisor:** Claude Code.

- [ ] Configurar React.
- [ ] Configurar TypeScript.
- [ ] Configurar Vite.
- [ ] Configurar Tailwind CSS.
- [ ] Remover conteúdos demonstrativos desnecessários.
- [ ] Criar uma interface inicial mínima.
- [ ] Validar a comunicação básica com Rust.

### 1.8. Primeira compilação

**Responsáveis:** desenvolvedor, Claude Code e Codex.

- [ ] Compilar o backend.
- [ ] Verificar os tipos TypeScript.
- [ ] Executar a aplicação desktop.
- [ ] Validar a comunicação IPC.
- [ ] Verificar erros e avisos relevantes.
- [ ] Revisar o código inicial.

### 1.9. Primeiro commit

**Responsável:** desenvolvedor.

- [ ] Revisar os arquivos modificados.
- [ ] Aprovar a implementação.
- [ ] Registrar limitações conhecidas.
- [ ] Realizar o primeiro commit.

### Critérios de conclusão

- Aplicação desktop executando corretamente.
- Comunicação básica entre React e Rust funcionando.
- Documentação disponível no repositório.
- Ambiente de desenvolvimento funcional.
- Nenhuma alteração na barra original do Windows.

---

## Etapa 2 — Provas de conceito

**Objetivo:** validar os principais riscos técnicos antes do desenvolvimento das funcionalidades completas.

### 2.1. Composição gráfica e Liquid Glass

**Backend:** Claude Code.

**Frontend:** Codex.

**Planejamento:** ChatGPT.

**Revisão:** Claude (chat).

- [x] Criar uma janela transparente experimental. Evidência: `docs/poc/2.1.2-transparencia.md`, seções 3 e 4.
- [x] Avaliar transparência real sobre o desktop. Evidência: `docs/poc/2.1.2-transparencia.md`, seções 4 e 7.
- [x] Investigar desfoque nativo. Evidência: `docs/poc/2.1.3-acrylic.md`, seções 3 e 5.
- [x] Investigar acrílico no Windows 10. Evidência: `docs/poc/2.1.3-acrylic.md`, seções 3 a 5 e 19.
- [ ] Avaliar reflexos e iluminação de bordas.
- [x] Investigar simulação de refração. Evidência: `docs/poc/refracao.md`, seções 5.1, 5.2 e 7.1; adiada pelo ADR-020.
- [x] Investigar a viabilidade da refração real. Evidência: `docs/poc/refracao.md`, seções 5.3 a 5.8 e 7.2; não adotada pelo ADR-020.
- [x] Implementar fallback visual. Evidência: `docs/poc/2.1.3-acrylic.md`, seções 4, 8 e 19.8.
- [x] Medir consumo de CPU, GPU e RAM. Evidência: `docs/poc/2.1.2-transparencia.md`, seção 6; `docs/poc/2.1.3-acrylic.md`, seção 7; `docs/poc/2.1.4-efeitos.md`, seção 4.
- [x] Testar sobre fundos claros e escuros. Evidência: `docs/poc/2.1.4-efeitos.md`, seção 3.1.

O experimento não deverá modificar a barra original do Windows.

**Critério de aprovação:** existência de uma solução visual funcional, legível e estável, com limitações e resultados devidamente registrados.

A refração real não constitui requisito obrigatório.

### 2.2. Guardian e recuperação

**Responsável principal:** Claude Code.

**Revisor:** Codex.

- [ ] Criar processo guardião independente.
- [ ] Monitorar o processo principal.
- [ ] Registrar o estado original antes de alterações.
- [ ] Implementar mecanismos de restauração.
- [ ] Avaliar modo de recuperação segura.
- [ ] Testar encerramentos inesperados.
- [ ] Testar encerramentos forçados.
- [ ] Testar falhas durante a inicialização.
- [ ] Testar prevenção de ciclos repetidos de falha.

**Critério de aprovação:** o mecanismo de recuperação deverá funcionar mesmo quando o processo principal estiver indisponível.

### 2.3. Integração AppBar e desktop

**Responsável principal:** Claude Code.

**Revisor:** Codex.

- [ ] Investigar SHAppBarMessage.
- [ ] Registrar uma barra experimental.
- [ ] Reservar área útil do desktop.
- [ ] Validar o comportamento de janelas maximizadas.
- [ ] Avaliar posicionamento.
- [ ] Avaliar múltiplos monitores.
- [ ] Avaliar alterações de DPI.
- [ ] Testar reinicializações do Explorer.
- [ ] Investigar ocultação automática da barra original.
- [ ] Validar a restauração do estado original.

**Dependência obrigatória:** Guardian validado antes de qualquer alteração na barra original.

### 2.4. Aplicações em tela cheia

**Backend:** Claude Code.

**Testes e revisão:** Codex.

- [ ] Identificar aplicações em tela cheia.
- [ ] Definir política de sobreposição.
- [ ] Avaliar comportamento topmost.
- [ ] Evitar roubo de foco.
- [ ] Testar jogos em tela cheia exclusiva.
- [ ] Testar jogos em janela sem bordas.
- [ ] Medir possíveis impactos no desempenho.

**Critério de aprovação:** a aplicação não deverá interferir indevidamente no foco, nas entradas ou na apresentação gráfica dos jogos.

### 2.5. Gerenciamento de janelas

**Responsável principal:** Claude Code.

**Revisor:** Codex.

- [ ] Enumerar janelas abertas.
- [ ] Identificar janelas relevantes.
- [ ] Filtrar janelas auxiliares e ocultas.
- [ ] Identificar a janela ativa.
- [ ] Ativar janelas.
- [ ] Minimizar janelas.
- [ ] Restaurar janelas.
- [ ] Investigar agrupamento de aplicativos.
- [ ] Avaliar extração de ícones.
- [ ] Investigar eventos nativos de janelas.
- [ ] Tratar processos indisponíveis ou travados.

**Critério de aprovação:** obtenção de uma lista confiável de janelas sem bloquear a interface.

### 2.6. Avaliação do Tauri e WebView2

**Responsável principal:** Codex.

**Suporte nativo:** Claude Code.

**Avaliação arquitetural:** ChatGPT e Claude Chat.

- [ ] Medir consumo de memória.
- [ ] Medir CPU em repouso.
- [ ] Medir GPU em repouso.
- [ ] Avaliar tempo de inicialização.
- [ ] Avaliar latência de interação.
- [ ] Avaliar custo de múltiplas janelas.
- [ ] Investigar comportamento de foco.
- [ ] Comparar alternativas quando necessário.

### Critérios de conclusão

- Riscos técnicos principais identificados.
- Solução visual inicial validada.
- Recuperação após falhas validada.
- Integração básica com Windows validada.
- Resultados de desempenho registrados.
- Decisão fundamentada sobre a continuidade do Tauri.

Caso uma prova de conceito falhe, sua implementação definitiva deverá ser bloqueada até que exista uma alternativa aprovada.

---

## Etapa 3 — Design System

**Objetivo:** estabelecer a base visual compartilhada da aplicação.

**Responsável principal:** Codex.

**Suporte nativo:** Claude Code.

**Experimentação auxiliar:** Antigravity / Gemini.

**Revisão:** ChatGPT.

### 3.1. Fundação visual

- [ ] Implementar Design Tokens.
- [ ] Configurar paleta Dark-first.
- [ ] Configurar tipografia.
- [ ] Configurar espaçamentos.
- [ ] Configurar arredondamentos.
- [ ] Definir estados de interação.
- [ ] Definir padrões de animação.

### 3.2. Material Liquid Glass

- [ ] Implementar superfície de vidro reutilizável.
- [ ] Implementar tonalidade escura.
- [ ] Implementar reflexos.
- [ ] Implementar iluminação de bordas.
- [ ] Integrar composição gráfica validada.
- [ ] Implementar fallback sólido.
- [ ] Avaliar consistência em diferentes fundos.

### 3.3. Componentes compartilhados

Implementar somente quando houver utilização concreta.

- [ ] GlassSurface.
- [ ] GlassButton.
- [ ] IconButton.
- [ ] AppIcon.
- [ ] ActivityIndicator.
- [ ] Tooltip.
- [ ] Demais componentes necessários.

### 3.4. Acessibilidade e desempenho

- [ ] Validar navegação por teclado.
- [ ] Validar contraste.
- [ ] Validar escalas de DPI.
- [ ] Respeitar redução de movimento.
- [ ] Avaliar renderizações.
- [ ] Avaliar custo das animações.

### Critérios de conclusão

- Identidade visual consistente.
- Componentes compartilhados funcionais.
- Material Liquid Glass validado no desktop.
- Ausência de animações decorativas contínuas.
- Aparência aprovada pelo desenvolvedor.

---

## Etapa 4 — Barra de tarefas

**Objetivo:** desenvolver a primeira funcionalidade principal do projeto.

### 4.1. Interface visual

**Responsável:** Codex.

- [ ] Criar barra flutuante.
- [ ] Centralizar elementos.
- [ ] Integrar o material Dark Liquid Glass.
- [ ] Implementar ícones.
- [ ] Implementar estados de interação.
- [ ] Implementar indicadores de atividade.
- [ ] Implementar animações discretas.
- [ ] Implementar relógio.
- [ ] Implementar botão Iniciar.

### 4.2. Integração nativa

**Responsável:** Claude Code.

- [ ] Integrar gerenciamento de janelas.
- [ ] Implementar listagem de aplicativos.
- [ ] Implementar ativação de janelas.
- [ ] Implementar minimização.
- [ ] Implementar restauração.
- [ ] Implementar agrupamento.
- [ ] Implementar extração e cache de ícones.
- [ ] Implementar aplicativos fixados.

### 4.3. Estado e comunicação

**Backend:** Claude Code.

**Frontend:** Codex.

- [ ] Definir contratos IPC.
- [ ] Implementar snapshot inicial.
- [ ] Implementar atualizações por eventos.
- [ ] Implementar sincronização de estado.
- [ ] Tratar eventos duplicados ou perdidos.
- [ ] Implementar ressincronização quando necessária.
- [ ] Evitar polling excessivo.

### 4.4. Persistência

**Responsável:** Claude Code.

- [ ] Persistir aplicativos fixados.
- [ ] Persistir ordenação.
- [ ] Persistir preferências da barra.
- [ ] Validar configurações.
- [ ] Implementar escrita atômica.
- [ ] Implementar recuperação de arquivos inválidos.

### 4.5. Integração com desktop

**Responsável:** Claude Code.

**Revisor:** Codex.

- [ ] Integrar AppBar.
- [ ] Integrar política de tela cheia.
- [ ] Integrar Guardian.
- [ ] Avaliar ocultação automática da barra original.
- [ ] Validar restauração.
- [ ] Avaliar comportamento após reinicialização do Explorer.

### 4.6. Validação

**Responsáveis:** ChatGPT, Codex e desenvolvedor.

- [ ] Testar aplicativos reais.
- [ ] Testar operações de janela.
- [ ] Testar encerramentos inesperados.
- [ ] Testar jogos.
- [ ] Medir consumo de recursos.
- [ ] Revisar segurança.
- [ ] Revisar arquitetura.
- [ ] Aprovar a interface visual.

### Critérios de conclusão

- Barra funcional e visualmente consistente.
- Aplicativos abertos e fixados corretamente representados.
- Gerenciamento de janelas funcional.
- Integração segura com o desktop.
- Recuperação após falhas validada.
- Desempenho aceitável para utilização cotidiana.

A substituição completa da bandeja do sistema dependerá de uma investigação específica.

---

## Etapa 5 — Menu Iniciar

**Objetivo:** desenvolver um menu personalizado integrado à barra de tarefas.

### 5.1. Catálogo de aplicativos

**Responsável:** Claude Code.

- [ ] Investigar mecanismos nativos de descoberta.
- [ ] Identificar aplicativos instalados.
- [ ] Obter nomes e ícones.
- [ ] Implementar catálogo.
- [ ] Implementar execução por identificadores validados.
- [ ] Implementar pesquisa.

### 5.2. Interface

**Responsável:** Codex.

- [ ] Criar painel Dark Liquid Glass.
- [ ] Implementar campo de pesquisa.
- [ ] Implementar aplicativos fixados.
- [ ] Implementar catálogo visual.
- [ ] Implementar navegação por teclado.
- [ ] Implementar animação de abertura.
- [ ] Implementar estados de carregamento.

### 5.3. Funcionalidades adicionais

**Backend:** Claude Code.

**Frontend:** Codex.

- [ ] Implementar favoritos.
- [ ] Implementar atalhos do sistema.
- [ ] Implementar opções de energia.
- [ ] Integrar configurações.

### 5.4. Integração com Windows

**Responsável:** Claude Code.

- [ ] Integrar abertura pela barra personalizada.
- [ ] Avaliar atalho registrado.
- [ ] Investigar interceptação da tecla Windows.
- [ ] Validar comportamento de foco.
- [ ] Preservar mecanismos de recuperação.

A interceptação da tecla Windows dependerá de aprovação específica.

### Critérios de conclusão

- Pesquisa funcional.
- Catálogo consistente.
- Execução segura de aplicativos.
- Integração visual com a barra.
- Navegação por teclado.
- Abertura responsiva.

---

## Etapa 6 — Central de controle

**Objetivo:** disponibilizar controles rápidos dos principais recursos do Windows.

### 6.1. Interface visual

**Responsável:** Codex.

- [ ] Criar painel flutuante.
- [ ] Implementar botões.
- [ ] Implementar controles deslizantes.
- [ ] Implementar indicadores de estado.
- [ ] Implementar painéis expansíveis.
- [ ] Integrar o Design System.

### 6.2. Áudio

**Responsável:** Claude Code.

- [ ] Investigar Windows Core Audio.
- [ ] Consultar volume.
- [ ] Alterar volume.
- [ ] Consultar estado de mudo.
- [ ] Alterar estado de mudo.
- [ ] Receber eventos de alteração.
- [ ] Investigar dispositivos de áudio.
- [ ] Avaliar troca do dispositivo padrão.

### 6.3. Wi-Fi

**Responsável:** Claude Code.

- [ ] Investigar WLAN API.
- [ ] Consultar estado da conexão.
- [ ] Listar redes disponíveis.
- [ ] Identificar rede conectada.
- [ ] Avaliar conexão e desconexão.
- [ ] Receber notificações de alterações.

### 6.4. Bluetooth

**Responsável:** Claude Code.

- [ ] Consultar disponibilidade.
- [ ] Consultar estado.
- [ ] Avaliar ativação e desativação.
- [ ] Investigar dispositivos pareados.
- [ ] Avaliar limitações das operações de conexão.

### 6.5. Brilho

**Responsável:** Claude Code.

- [ ] Identificar monitores compatíveis.
- [ ] Investigar WMI.
- [ ] Investigar DDC/CI.
- [ ] Consultar brilho.
- [ ] Alterar brilho quando suportado.
- [ ] Evitar operações bloqueantes.

### 6.6. Controles de mídia

**Responsável:** Claude Code.

- [ ] Investigar APIs de sessões de mídia.
- [ ] Consultar informações da reprodução.
- [ ] Avaliar reprodução e pausa.
- [ ] Avaliar avanço e retorno.
- [ ] Integrar eventos disponíveis.

### 6.7. Integração e validação

**Responsáveis:** Claude Code, Codex e desenvolvedor.

- [ ] Integrar contratos IPC.
- [ ] Sincronizar estados reais do Windows.
- [ ] Tratar operações indisponíveis.
- [ ] Tratar erros de permissão.
- [ ] Revisar segurança.
- [ ] Avaliar desempenho.
- [ ] Validar em hardware real.

### Critérios de conclusão

- Controles disponíveis funcionando corretamente.
- Estados visuais representando informações reais.
- Operações incompatíveis devidamente identificadas.
- Ausência de bloqueios na interface.
- Integração consistente com a barra de tarefas.

---

## Etapa 7 — Central de notificações

**Classificação:** expansão futura.

**Backend:** Claude Code.

**Frontend:** Codex.

**Pesquisa e arquitetura:** ChatGPT e Claude Chat.

- [ ] Investigar APIs de notificações.
- [ ] Investigar requisitos de identidade de pacote.
- [ ] Avaliar permissões.
- [ ] Implementar calendário.
- [ ] Implementar painel de informações.
- [ ] Avaliar acesso às notificações do Windows.
- [ ] Avaliar histórico de notificações.

O escopo definitivo dependerá dos resultados da investigação técnica.

---

## Etapa 8 — Central de personalização

**Classificação:** expansão futura.

**Backend:** Claude Code.

**Frontend:** Codex.

**Arquitetura:** ChatGPT.

- [ ] Implementar gerenciamento de temas.
- [ ] Implementar configuração de opacidade.
- [ ] Implementar configuração de arredondamento.
- [ ] Implementar configuração de tamanho dos ícones.
- [ ] Implementar modos de qualidade gráfica.
- [ ] Implementar ajustes de animação.
- [ ] Implementar preferências de posicionamento.
- [ ] Implementar gerenciamento de módulos.
- [ ] Implementar restauração de valores padrão.
- [ ] Implementar migração de configurações.

---

## Etapa 9 — Otimização e distribuição

**Objetivo:** preparar a aplicação para utilização cotidiana.

### 9.1. Otimização

**Responsáveis:** Claude Code e Codex.

- [ ] Medir CPU.
- [ ] Medir GPU.
- [ ] Medir RAM.
- [ ] Avaliar tempo de inicialização.
- [ ] Avaliar latência de interação.
- [ ] Investigar vazamentos de recursos.
- [ ] Avaliar tráfego IPC.
- [ ] Avaliar tempestades de eventos.
- [ ] Avaliar comportamento em repouso.
- [ ] Avaliar compatibilidade com jogos.

### 9.2. Estabilidade

**Responsável principal:** Claude Code.

- [ ] Testar reinicialização do Explorer.
- [ ] Testar suspensão e retomada.
- [ ] Testar mudanças de DPI.
- [ ] Testar múltiplos monitores.
- [ ] Testar encerramentos inesperados.
- [ ] Testar configurações corrompidas.
- [ ] Testar recuperação automática.

### 9.3. Segurança

**Responsáveis:** Claude Code e Codex.

- [ ] Revisar permissões.
- [ ] Revisar contratos IPC.
- [ ] Revisar blocos unsafe.
- [ ] Revisar execução de aplicativos.
- [ ] Revisar dependências.
- [ ] Revisar políticas CSP.
- [ ] Avaliar assinatura de código.

### 9.4. Distribuição

**Responsável:** Claude Code.

- [ ] Avaliar formato de distribuição.
- [ ] Criar instalador.
- [ ] Criar desinstalador.
- [ ] Avaliar inicialização automática.
- [ ] Garantir restauração da interface original.
- [ ] Documentar requisitos do sistema.
- [ ] Documentar limitações conhecidas.

### 9.5. Revisão final

**Responsáveis:** todos os agentes e desenvolvedor.

- [ ] Auditoria arquitetural.
- [ ] Revisão de código.
- [ ] Revisão de segurança.
- [ ] Revisão visual.
- [ ] Revisão de desempenho.
- [ ] Atualização da documentação.
- [ ] Aprovação final.

---

## 4. Marcos de desenvolvimento

| Versão | Objetivo |
|---|---|
| v0.0.1 | Fundação do projeto |
| v0.1.0 | Provas de conceito validadas |
| v0.2.0 | Design System e barra visual |
| v0.3.0 | Barra de tarefas funcional |
| v0.4.0 | Integração segura com desktop |
| v0.5.0 | Menu Iniciar personalizado |
| v0.6.0 | Central de controle |
| v0.7.0 | Expansões e personalização |
| v0.9.0 | Otimização e preparação para distribuição |
| v1.0.0 | Primeira versão estável dentro do escopo validado |

As versões representam metas de desenvolvimento e poderão ser ajustadas.

## 5. Fluxo de implementação

Cada tarefa deverá seguir o seguinte processo:

1. Definição do objetivo pelo desenvolvedor.
2. Planejamento técnico com ChatGPT.
3. Consulta ao Claude Chat quando houver decisões arquiteturais complexas.
4. Elaboração de uma tarefa com escopo delimitado.
5. Implementação pelo agente responsável.
6. Execução dos testes disponíveis.
7. Revisão independente quando necessária.
8. Explicação do código e das decisões técnicas.
9. Testes manuais pelo desenvolvedor.
10. Aprovação.
11. Commit autorizado.
12. Atualização da documentação e do roadmap.

## 6. Revisão cruzada

Funcionalidades críticas não deverão ser aprovadas exclusivamente pelo agente que as implementou.

### Backend

Implementação: Claude Code.

Revisão independente: Codex.

### Frontend

Implementação: Codex.

Revisão independente: Claude Code, quando houver complexidade ou integração relevante.

### Arquitetura

Proposta: ChatGPT.

Revisão independente: Claude Chat, quando necessária.

### Aprovação final

Responsabilidade exclusiva do desenvolvedor.

Tarefas simples não exigem a participação de todos os agentes.

## 7. Critérios gerais de conclusão

Uma tarefa deverá atender aos seguintes requisitos:

- Escopo solicitado implementado.
- Código revisado proporcionalmente aos riscos.
- Testes relevantes executados.
- Limitações documentadas.
- Ausência de alterações não autorizadas.
- Compatibilidade com a arquitetura.
- Compatibilidade com a identidade visual, quando aplicável.
- Decisões técnicas compreendidas pelo desenvolvedor.
- Aprovação explícita.

## 8. Gerenciamento de bloqueios

Quando uma tarefa apresentar um impedimento técnico:

1. Registrar o problema.
2. Identificar sua causa.
3. Avaliar alternativas.
4. Identificar impactos arquiteturais.
5. Realizar uma prova de conceito quando necessária.
6. Registrar a decisão.
7. Solicitar aprovação antes de modificar o planejamento.

Nenhum agente deverá ocultar um bloqueio por meio de implementações simuladas apresentadas como funcionais.

## 9. Manutenção do roadmap

O roadmap deverá ser atualizado conforme o desenvolvimento.

Novas funcionalidades não deverão ser adicionadas automaticamente.

Mudanças relevantes de escopo, arquitetura ou prioridade exigem aprovação do desenvolvedor.

Funcionalidades experimentais não deverão impedir a conclusão de uma versão estável quando existirem alternativas funcionais aprovadas.

O roadmap representa um planejamento evolutivo, não um compromisso de implementar funcionalidades cuja viabilidade ainda não foi comprovada.