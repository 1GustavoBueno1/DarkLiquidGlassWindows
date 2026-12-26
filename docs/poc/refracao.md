# Investigação — Refração simulada e refração real (Windows 10 22H2)

**Itens do ROADMAP (2.1):** "Investigar simulação de refração" e "Investigar a viabilidade da refração real". São os níveis 3 e 4 do ADR-012.

**Responsável:** Claude Code. **Data:** 2026-12-26. **Alvo:** Windows 10 22H2 (19045), Tauri 2.13, `wry` 0.58.2, WebView2.

**Natureza:** só pesquisa. Nenhum código foi alterado, nada foi instalado, a tela não foi capturada e nenhum protótipo foi executado. As fontes foram consultadas em 2026-12-26.

## 1. Resposta curta

- **Simulação: viável.** A melhor opção é distorcer, dentro da página, uma **cópia do papel de parede**, só em uma faixa junto à borda do vidro. Não captura a tela. Mostra o papel de parede mesmo quando há outra janela atrás.
- **Refração real: viável no papel, mas não recomendada agora.** Não encontrei API documentada no Windows 10 que distorça livremente o que está atrás da janela sem entregar os pixels da tela ao aplicativo. O caminho possível é capturar a tela continuamente e redesenhá-la com um shader.
- **Recomendação:** fazer uma prova de conceito pequena da simulação, só para a barra, e encerrar a refração real como "investigada, não adotada" (seção 7).

## 2. Como ler este documento

Cada afirmação técnica tem uma marca:

| Marca | Significado |
|---|---|
| **[D]** | Documentado: está na fonte indicada (documentação oficial ou especificação). |
| **[T]** | Terceiros: código ou relato público de outro projeto. Prova que alguém fez, não que funcionará aqui. |
| **[P]** | Verificado neste projeto: medição anterior ou leitura do código e das dependências. |
| **[H]** | Hipótese: dedução minha, **não testada**. |

Os números (F1, F2…) remetem à seção 9.

## 3. O problema

**Refração não é desfoque.** Desfocar mistura pixels vizinhos. Refratar **desloca** pixels: o que aparece em um ponto vem de outro. A Apple chama o efeito de *lensing*, que curva e concentra a luz, e o trata como a principal característica visual do Liquid Glass [D: F1].

Para deslocar pixels, é preciso ter acesso a eles. Três fatos limitam isso:

1. **A página não enxerga o desktop.** `backdrop-filter` age sobre o que foi pintado atrás do elemento, **dentro da página**. O limite é o elemento raiz: "There is nothing above the root element" [D: F2]. Com fundo transparente, o WebView2 mostra o conteúdo do aplicativo hospedeiro por baixo [D: F3], mas nada na documentação diz que o entrega ao CSS.
2. **O Acrylic atual só desfoca.** O SWCA aprovado no ADR-013 não oferece deslocamento [P: 2.1.3].
3. **A tonalização esconde boa parte do efeito.** Na 2.1.4, a diferença entre fundo claro e escuro vista pelo vidro caiu de 183 níveis (209 − 26) para 64 (79 − 15) com a tinta de 65% [P]. Sobram cerca de **35%** do contraste. Somado ao desfoque, que apaga os detalhes, refratar o centro do vidro seria pouco visível [H].

**Consequência para o projeto:** a refração só compensa em uma **faixa estreita na borda**, com menos tinta e sem desfoque [H].

## 4. Comparação

| Opção | Viável no 19045? | O que distorce | Custo de execução | Privacidade | Complexidade |
|---|---|---|---|---|---|
| **S1.** Só luz e gradientes (CSS) | Sim | Nada; sugere espessura | Mínimo [H] | Sem impacto | Baixa |
| **S2.** Cópia do papel de parede distorcida na página | Sim, a validar | Papel de parede | Baixo em repouso [H] | Lê um arquivo do usuário | Média |
| **R1.** Windows.Graphics.Capture + shader | Sim, com **borda amarela obrigatória** | Tudo o que está atrás | Alto com a tela em movimento [H] | **Ruim:** recebe a tela inteira | Alta |
| **R2.** Desktop Duplication + shader | Provável; exclusão da própria janela a validar | Tudo o que está atrás | Alto com a tela em movimento [H] | **Ruim:** recebe a tela inteira | **Muito alta** |
| **R3.** Magnification API | Só ampliação uniforme | Tudo, mas só escala | Médio; exige atualização periódica | Boa na API atual [H] | Alta |
| **R4.** Miniaturas do DWM em fatias | Só aproximação em degraus | Janelas escolhidas | Baixo a médio [H] | **Boa:** a API só devolve um identificador | Alta |
| **R5.** Windows.UI.Composition | **Não**, para refração | — | — | Boa: leitura dos pixels é impossível | — |

Descartadas sem comparação detalhada: `getDisplayMedia` na WebView e modificação do DWM (seção 5.8).

## 5. As opções em detalhe

### 5.1 S1 — Só luz e gradientes

Reflexos, borda interna clara e escurecimento gradual sugerem um vidro espesso. Nada se desloca. A 2.1.4 já faz uma parte: borda de 1 px com o topo mais claro [P].

- **A favor:** sem API nativa, sem permissão, sem dado do usuário. É o fallback natural de todas as outras.
- **Contra:** não é refração, e o resultado depende do gosto [H].

### 5.2 S2 — Cópia do papel de parede, distorcida na página

O Rust descobre qual é o papel de parede e o entrega à página. A página o desenha alinhado com o desktop real e o distorce na faixa da borda.

**Documentado**

- `IDesktopWallpaper::GetWallpaper` devolve o caminho da imagem por monitor, desde o Windows 8. O texto vem vazio com cor sólida. Sem indicar o monitor, devolve `S_FALSE` se houver imagens diferentes ou apresentação de slides [D: F4].
- `GetPosition` informa o ajuste: centralizar, lado a lado, esticar, ajustar, preencher ou estender [D: F5]. `GetMonitorRECT` informa o retângulo do monitor [D: F6].
- Mudanças feitas por `SystemParametersInfo` avisam todas as janelas de topo com `WM_SETTINGCHANGE` [D: F7]. Isso evita consultas repetidas.
- `feDisplacementMap` é o filtro SVG que desloca os pixels de uma imagem conforme os valores de outra [D: F8].
- O mapa de deslocamento tem uma armadilha. Se vier de um `feImage` carregado sem CORS, ele fica "tainted" e o filtro **não faz nada** [D: F9].
- O Tauri permite servir um arquivo por protocolo próprio (`register_uri_scheme_protocol`) [D: F10].

**Terceiros**

- `backdrop-filter: url(#filtro)` com `feDisplacementMap` funciona no Chromium, segundo o relato de falha do WebKit [T: F11]. Aqui basta o `filter` comum sobre a cópia, que não depende disso.

**Hipóteses**

- O alinhamento fica exato (1 px) nos seis modos de ajuste. O Windows pode redimensionar com outro algoritmo.
- Com a imagem parada, o Chromium reutiliza o resultado e o custo em repouso é desprezível.
- Um mapa em `data:` não é tratado como "tainted" no WebView2 159. Se for, a alternativa é WebGL.
- `WM_SETTINGCHANGE` também chega a cada troca da apresentação de slides.

**Limites**

- **Só mostra o papel de parede.** Com uma janela atrás, a borda exibe algo que não está ali.
- Na **barra**, isso deve ser raro: o sistema impede outros aplicativos de usar a área de uma AppBar [D: F12]. Uma janela arrastada até lá ainda pode aparecer [H]. A AppBar é a etapa 2.3 e ainda não existe no projeto.
- Em **painéis** (menu, central de controle), que abrem sobre janelas, o erro seria frequente. S2 não serve para eles.
- Papéis de parede animados por outros programas não são cobertos [H].

**Custo.** Uma imagem de 1920×1080 decodificada ocupa cerca de 7,9 MiB (1920 × 1080 × 4 bytes). É conta, não medição.

**Complexidade.** COM em Rust (`unsafe` em um adaptador), um protocolo restrito a esse arquivo, ajuste da CSP e o filtro na página. A crate `windows` já está no `Cargo.lock`, mas passaria a ser dependência direta, o que exige aprovação.

### 5.3 R1 — Windows.Graphics.Capture (WGC)

**Documentado**

- Captura um monitor a partir do identificador, sem o seletor do sistema, desde o Windows 10 1903 (18362) [D: F13].
- O sistema desenha uma **borda amarela** em volta do que está sendo capturado [D: F14].
- `IsBorderRequired`, que remove a borda, só existe a partir do build **20348**. O 19045 é anterior [D: F15].
- `DirtyRegionMode` e `MinUpdateInterval`, úteis para reduzir custo, só aparecem na documentação a partir do SDK 26100 [D: F16].
- `WDA_EXCLUDEFROMCAPTURE` retira uma janela das capturas desde o Windows 10 2004 [D: F17].

**Terceiros**

- O ShaderGlass faz isso: aplica um shader ao que está atrás da janela, a partir do Windows 10 2004, com WGC e `WDA_EXCLUDEFROMCAPTURE` [T: F18, F19]. **É a prova mais próxima de que a refração real é possível.**
- O manual dele afirma que a borda amarela é obrigatória no Windows 10 e que não há como removê-la [T: F20].

**Conclusão.** Uma barra permanente deixaria uma moldura amarela permanente em volta do monitor. **Isso elimina a opção no Windows 10.**

### 5.4 R2 — Desktop Duplication (DXGI)

A tela chega como textura na GPU. Um shader distorce a região da barra, e o resultado aparece em uma janela nativa **abaixo** da WebView transparente.

**Documentado**

- Existe desde o Windows 8 e entrega a imagem do desktop em uma superfície DXGI, com a lista das regiões alteradas [D: F21].
- Só **quatro processos** por sessão podem usá-la ao mesmo tempo, por padrão. Cada processo tem uma duplicação por monitor [D: F22].
- O acesso é perdido em troca de desktop, mudança de modo e troca para outra aplicação em tela cheia. É preciso recriar tudo [D: F23].
- A espera por um quadro **não pode ser cancelada**. A documentação recomenda prazo finito [D: F23].
- Um novo quadro chega também quando só o mouse se move [D: F23].
- Conteúdo protegido pode vir apagado em preto [D: F24].

**Hipóteses**

- `WDA_EXCLUDEFROMCAPTURE` vale para esta API no 19045. A documentação diz que fora do monitor a janela "does not appear at all" [D: F17], sem citar a Desktop Duplication. Sem a exclusão, a barra capturaria a si mesma em ciclo.
- Não há borda amarela. Nenhuma página consultada menciona borda para esta API, mas ausência de menção não é garantia.
- O redesenho da barra não gera quadros novos em ciclo.
- A imagem fica pelo menos um quadro atrasada, porque só é obtida depois de composta. Ao arrastar uma janela, a borda ficaria visivelmente defasada.
- A captura contínua pode prejudicar o caminho direto dos jogos até a tela (*Independent Flip*). Não encontrei medição a favor nem contra.

**Efeitos colaterais da exclusão**

- A barra **some de capturas e compartilhamentos de tela** do próprio usuário, consequência direta de F17.
- Os testes do projeto por leitura de pixels (GDI) provavelmente deixariam de ver a janela [H]. Isso atinge o método de validação da 2.1.2 à 2.1.4.
- O Tauri oferece `content_protected`, que chama essa API, mas **descarta o resultado** (`tao` 0.38.0, `window.rs:1068`) [P]. Uma falha seria silenciosa.

**Custo.** No pior caso, copiar a tela inteira a 180 Hz move cerca de 1,5 GB/s na GPU. Copiar só uma faixa de 1920×56 move cerca de 77 MB/s. São contas, não medições. O custo ocorre quando **qualquer coisa** na tela muda, inclusive vídeos e jogos.

**Complexidade.** Direct3D 11, shader, janela nativa extra, thread dedicada, recriação após perda de acesso, vários monitores e placas. O `wry` 0.58.2 cria a WebView no modo com janela e não usa a hospedagem por composição [P], então as duas camadas precisam ser janelas separadas. No desenho da 2.1.4, a janela auxiliar fica **acima** da lab [P]. Aqui precisaria ficar abaixo.

**Um ponto a favor.** O shader também faria o desfoque. Nesse desenho, o SWCA não documentado deixaria de ser necessário.

### 5.5 R3 — Magnification API

**Documentado**

- O controle de lupa copia uma área da tela, aplica **escala** e cor e mostra o resultado. Fatores menores que 1,0 são inválidos [D: F25].
- Aceita uma lista de janelas a excluir; a da lupa é excluída automaticamente [D: F26].
- A função que daria acesso aos pixels para um filtro próprio está obsoleta e **só funciona com o DWM desligado** [D: F27]. Desde o Windows 8, o DWM não pode ser desligado por programa [D: F28].
- O exemplo oficial atualiza a imagem por temporizador [D: F25].

**Conclusão.** Serve para uma lente de aumento, não para uma borda curva. A atualização por temporizador contraria a regra de evitar polling (AGENTS.md, seção 12).

### 5.6 R4 — Miniaturas do DWM em fatias

O DWM desenha ao vivo, na nossa janela, um recorte de outra janela. Muitas fatias finas, cada uma com um deslocamento, imitariam a curvatura.

**Documentado**

- A miniatura é uma ligação dinâmica, não uma foto. O exemplo oficial usa a **área de trabalho** (`Progman`) como origem [D: F29].
- É possível escolher o recorte da origem, o destino e a opacidade [D: F30].
- Origem e destino precisam ser janelas de topo, e o destino precisa ser do próprio processo [D: F31].

**Hipóteses**

- A área de trabalho aparece corretamente nesta máquina. O exemplo é da época do Vista.
- O DWM aceita dezenas de fatias por janela com custo aceitável. Não encontrei limite documentado.
- As emendas entre fatias não ficam visíveis.

**Conclusão.** É a alternativa mais interessante em privacidade: a API só devolve um identificador, e os pixels não passam pelo aplicativo. Só com a área de trabalho, porém, mostra pouco mais que S2, com muito mais trabalho. Para incluir janelas, seria preciso reconstruir a pilha de janelas do Windows.

### 5.7 R5 — Windows.UI.Composition

**Documentado**

- `CreateHostBackdropBrush` amostra o que está atrás da janela, e "the app cannot read the pixel data back" [D: F32]. Seria o ideal em privacidade.
- Shaders próprios não são aceitos [D: F33], e o efeito de deslocamento está marcado como `[NoComposition]`, isto é, não suportado [D: F34].
- O atributo que habilita esse pincel em janelas Win32 só existe a partir do **Windows 11** (22000) [D: F35].

- A transformação afim (mover, escalar, inclinar) é aceita pela composição [D: F41]. Ela age na imagem inteira, sem curvatura.

**Conclusão.** Não há deslocamento por pixel, então não há refração curva. No Windows 10, nem o acesso ao fundo é documentado para o nosso tipo de janela.

### 5.8 Descartadas

- **`getDisplayMedia` na WebView.** O usuário precisa escolher a tela **a cada vez**, e a permissão não pode ser guardada [D: F36]. Além disso, entregaria a tela ao JavaScript.
- **Modificar o DWM.** Projetos como o OpenGlass usam *hooks* no compositor e dependem do build exato do Windows [T: F37]. O próprio projeto documenta um atalho para encerrar o DWM se o sistema travar [T: F38]. Contraria o AGENTS.md (integridade do sistema) e o ADR-016.

## 6. Privacidade

| Opção | O que o aplicativo recebe | Risco |
|---|---|---|
| S1 | Nada | Nenhum |
| S2 | O arquivo do papel de parede | Baixo. O caminho pode conter o nome do usuário; o Rust não deve enviá-lo à página nem aos logs |
| R1, R2 | **A tela inteira, continuamente**: mensagens, documentos, senhas visíveis | Alto. Uma falha ou dependência comprometida teria acesso a tudo |
| R3, R4 | Uma imagem desenhada pelo sistema | Baixo [H para R3] |

Na R2, não encontrei pedido de consentimento nem indicador visível na documentação consultada. O usuário não teria como saber que a barra lê a tela. O aplicativo teria a obrigação de avisar.

## 7. Recomendação

### 7.1 Simulação: fazer uma prova de conceito pequena da S2

- **Onde:** Glass Lab, em um modo novo. Destino futuro: só a barra. Painéis ficam com S1.
- **Como:** faixa de borda com a cópia distorcida, transição gradual para o centro, que continua com Acrylic e tinta.
- **Quando:** só no modo gráfico "Liquid Glass" do Design System.
- **Fallback:** S1, sempre que não houver imagem, ela não puder ser lida ou o alto contraste estiver ativo.

**Critérios de aprovação propostos** (a fixar antes de medir):

| Critério | Limite proposto |
|---|---|
| Alinhamento da cópia, com distorção zero, contra o desktop real | até 1 px nos seis modos de ajuste |
| Contraste do texto | no mínimo 4,5:1, como na 2.1.4 |
| Custo em repouso | não distinguível da variação entre coletas, medido como na 2.1.4 |
| Troca do papel de parede | refletida sem reiniciar o aplicativo e sem polling |
| Avaliação visual do desenvolvedor | prefere S2 a S1 lado a lado |

**Se a última linha falhar, fica S1.** O alinhamento deve ser testado primeiro: é a hipótese que, se falsa, derruba a opção.

### 7.2 Refração real: não adotar agora

O caminho tecnicamente possível é a R2. Os motivos para não segui-lo:

1. **Privacidade:** ler a tela inteira o tempo todo para enfeitar uma borda é desproporcional.
2. **Uso diário:** a barra sumiria de capturas e compartilhamentos.
3. **Custo:** há trabalho sempre que algo se move na tela, inclusive em jogos (ADR-017).
4. **Ganho pequeno:** com tinta de 65%, sobra cerca de um terço do contraste.
5. **Não é requisito:** o ROADMAP e o ADR-012 dizem isso expressamente.

**Quando reavaliar:** se o projeto passar a priorizar o Windows 11, onde a borda da WGC pode ser removida com consentimento, ou se a S2 for aprovada e o erro com janelas atrás incomodar.

**Se for reavaliada**, a primeira prova deve responder só a três perguntas, nesta ordem: a exclusão funciona com a Desktop Duplication no 19045? O redesenho gera ciclo? Qual é o efeito em um jogo em tela cheia? Um "não" na primeira encerra o assunto.

### 7.3 Decisões que cabem ao desenvolvedor

1. Autorizar ou não a prova de conceito da S2.
2. Aprovar a crate `windows` como dependência direta, se a S2 for autorizada.
3. Quem faz a parte visual: pelo CLAUDE.md, é o Codex. O Claude Code entregaria a leitura do papel de parede e o contrato IPC.
4. Marcar os dois itens do ROADMAP. **Não alterei o ROADMAP.**

## 8. Limites desta pesquisa

- **Nada foi executado.** Toda linha [H] continua em aberto, inclusive as da opção recomendada.
- **Custos não medidos.** As classificações "baixo", "médio" e "alto" são estimativas. Os números de banda e memória são contas.
- **ShaderGlass:** li trechos do código e o manual, mas não o executei.
- **Prazo da plataforma:** o suporte do Windows 10 22H2 terminou em outubro de 2025 [D: F39]. O WebView2 continua recebendo atualizações nele até pelo menos outubro de 2028 [D: F40]. Como o WebView2 se atualiza sozinho, o comportamento de filtros pode mudar.
- **Não avaliado:** HDR, várias placas de vídeo, escalas diferentes de 100% e ARM64.

## 9. Fontes

| Nº | Fonte |
|---|---|
| F1 | Apple, WWDC25, [Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) |
| F2 | CSSWG, [Filter Effects Level 2, Backdrop Root](https://drafts.csswg.org/filter-effects-2/#BackdropRoot). Rascunho, sem consenso final sobre essa definição |
| F3 | Microsoft, [ICoreWebView2Controller2, DefaultBackgroundColor](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller2) |
| F4 | Microsoft, [IDesktopWallpaper::GetWallpaper](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getwallpaper) |
| F5 | Microsoft, [GetPosition](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getposition) e [DESKTOP_WALLPAPER_POSITION](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/ne-shobjidl_core-desktop_wallpaper_position) |
| F6 | Microsoft, [IDesktopWallpaper::GetMonitorRECT](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getmonitorrect) |
| F7 | Microsoft, [WM_SETTINGCHANGE](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-settingchange) |
| F8 | W3C/CSSWG, [Filter Effects Level 1, feDisplacementMap](https://drafts.csswg.org/filter-effects-1/#feDisplacementMapElement) |
| F9 | W3C/CSSWG, [Filter Effects Level 1, seções 15.1 e 15.2](https://drafts.csswg.org/filter-effects-1/#tainted-filter-primitives) |
| F10 | Tauri, [Builder::register_uri_scheme_protocol](https://docs.rs/tauri/latest/tauri/struct.Builder.html#method.register_uri_scheme_protocol) |
| F11 | WebKit, [Bug 245510](https://bugs.webkit.org/show_bug.cgi?id=245510) |
| F12 | Microsoft, [Application Desktop Toolbars](https://learn.microsoft.com/en-us/windows/win32/shell/application-desktop-toolbars) |
| F13 | Microsoft, [IGraphicsCaptureItemInterop::CreateForMonitor](https://learn.microsoft.com/en-us/windows/win32/api/windows.graphics.capture.interop/nf-windows-graphics-capture-interop-igraphicscaptureiteminterop-createformonitor) e [New Ways to do Screen Capture](https://blogs.windows.com/windowsdeveloper/2019/09/16/new-ways-to-do-screen-capture/) |
| F14 | Microsoft, [Screen capture](https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture) |
| F15 | Microsoft, [GraphicsCaptureSession.IsBorderRequired](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.isborderrequired) |
| F16 | Microsoft, [DirtyRegionMode](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.dirtyregionmode) e [MinUpdateInterval](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.minupdateinterval) |
| F17 | Microsoft, [SetWindowDisplayAffinity](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity) |
| F18 | ShaderGlass, [README](https://github.com/mausimus/ShaderGlass) |
| F19 | ShaderGlass, código: [ShaderWindow.cpp](https://github.com/mausimus/ShaderGlass/blob/master/ShaderGlass/ShaderWindow.cpp) (exclusão da captura) e [CaptureSession.cpp](https://github.com/mausimus/ShaderGlass/blob/master/ShaderGlass/CaptureSession.cpp) (WGC) |
| F20 | ShaderGlass, [manual e perguntas frequentes](https://mausimus.github.io/ShaderGlass/MANUAL.html) |
| F21 | Microsoft, [Desktop Duplication API](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api) |
| F22 | Microsoft, [IDXGIOutput1::DuplicateOutput](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput) |
| F23 | Microsoft, [IDXGIOutputDuplication::AcquireNextFrame](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-acquirenextframe) |
| F24 | Microsoft, [DXGI_OUTDUPL_FRAME_INFO](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_frame_info) |
| F25 | Microsoft, [Magnification API Overview](https://learn.microsoft.com/en-us/windows/win32/winauto/magapi/magapi-intro) |
| F26 | Microsoft, [MagSetWindowFilterList](https://learn.microsoft.com/en-us/windows/win32/api/magnification/nf-magnification-magsetwindowfilterlist) |
| F27 | Microsoft, [MagSetImageScalingCallback](https://learn.microsoft.com/en-us/windows/win32/api/magnification/nf-magnification-magsetimagescalingcallback) |
| F28 | Microsoft, [DwmEnableComposition](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmenablecomposition) |
| F29 | Microsoft, [DWM Thumbnail Overview](https://learn.microsoft.com/en-us/windows/win32/dwm/thumbnail-ovw) |
| F30 | Microsoft, [DWM_THUMBNAIL_PROPERTIES](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ns-dwmapi-dwm_thumbnail_properties) |
| F31 | Microsoft, [DwmRegisterThumbnail](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmregisterthumbnail) |
| F32 | Microsoft, [Compositor.CreateHostBackdropBrush](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.compositor.createhostbackdropbrush) |
| F33 | Microsoft, [CompositionEffectBrush](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.compositioneffectbrush) |
| F34 | Win2D, [DisplacementMapEffect](https://microsoft.github.io/Win2D/WinUI2/html/T_Microsoft_Graphics_Canvas_Effects_DisplacementMapEffect.htm) |
| F35 | Microsoft, [DWMWINDOWATTRIBUTE, DWMWA_USE_HOSTBACKDROPBRUSH](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute) |
| F36 | W3C, [Screen Capture, getDisplayMedia](https://www.w3.org/TR/screen-capture/) |
| F37 | OpenGlass, [Compatibility and DWM architectures](https://github.com/ALTaleX531/OpenGlass/wiki/Compatibility-and-DWM-architectures) |
| F38 | OpenGlass, [README](https://github.com/ALTaleX531/OpenGlass) |
| F39 | Microsoft, [Windows 10 Home and Pro, ciclo de vida](https://learn.microsoft.com/en-us/lifecycle/products/windows-10-home-and-pro) |
| F40 | Microsoft, [Microsoft Edge, sistemas suportados](https://learn.microsoft.com/en-us/deployedge/microsoft-edge-supported-operating-systems) |
| F41 | Microsoft, [Composition effects](https://learn.microsoft.com/en-us/windows/apps/develop/composition/composition-effects). A página atual descreve a versão do Windows App SDK |

**Fontes internas [P]:** `docs/poc/2.1.3-acrylic.md` (desfoque), `docs/poc/2.1.4-efeitos.md`, seção 3.1 (níveis do vidro) e seção 2 (janela auxiliar), `src-tauri/Cargo.lock` e `src-tauri/src/experiments/glass_lab.rs`, e o código de `wry` 0.58.2 e `tao` 0.38.0 no cache local do Cargo.
