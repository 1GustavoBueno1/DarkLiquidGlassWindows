<#
.SYNOPSIS
  PoC 2.1.3 — teste automatizado: o Acrylic aplicado DE DENTRO do processo
  (flag --glass-lab-acrylic) desfoca o que está atrás da Glass Lab, comprovado
  por leitura de pixels, com um fundo de três frequências espaciais.

.DESCRIPTION
  Fases (todas com processos próprios, identidade validada pelo PocNative.psm1 da
  2.1.2, importado sem alterações):

    0. Regressão da janela principal e da variável de ambiente: o app sem flags,
       mesmo com GLASS_LAB_ACRYLIC=1, NÃO abre a Glass Lab; a janela principal abre.
    1. Referência: --glass-lab (sem Acrylic). Mede o contraste de cada faixa e valida o
       instrumento (bordas do fundo nítidas, nas duas polaridades).
    2. Acrylic: captura de quadros desde ANTES de iniciar o processo (flash e
       momento do efeito) e, depois de assentar, mede as mesmas faixas, o perfil das
       bordas e o perfil com o fundo INVERTIDO.

  Modo -Expect Acrylic (padrão): exige a ASSINATURA do desfoque (BlurSignature.ps1: razão
  fina/grossa, borda espalhada e inversão do fundo), além de desfoque comprovado, escurecimento
  pela tinta, nenhum quadro de flash e a linha de log "acrylic solicitado ao Tauri". Só a
  redução de contraste NÃO basta: uma tinta de 60% sem desfoque a produz (bloqueio B1).
  Pré-condição: Windows 10 19041-21999 com EnableTransparency = 1; senão INCONCLUSIVO (2).

  Modo -Expect Fallback (roteiro com efeitos de transparência desligados): exige que o app
  registre o motivo ("NÃO aplicado") e que NÃO haja desfoque, e nenhum flash.

  Controles negativos (-Control): SemEfeito (a lab abre SEM acrylic) e SoTinta (janela nativa
  com tinta de 60% e nenhum desfoque, control-window.ps1). DEVEM ser rejeitados pela assinatura:
  saída 0 = rejeitado como esperado; 1 = aprovado indevidamente (instrumento defeituoso).

  Critérios (documentação da 2.1.3, seções 6 e 14):
    - Referência válida: contraste de cada faixa dentro de 25% do esperado e bordas nítidas.
    - Desfoque: contraste com Acrylic <= 50% do da referência em CADA faixa.
    - Assinatura: ver BlurSignature.ps1: (a) frequência, (b) borda espalhada, (c) inversão do fundo e
      (d) perfil DIFERENCIAL (normal - invertido)/2, que cancela textura fixa/reflexo (limiares fixados antes da medição).
    - Tinta: luminância média com Acrylic <= 85% da referência.
    - Flash: nenhum quadro com verde > 100 ou azul < 60 na região amostrada.
    - Desfoque completo até 500 ms depois de visível e MANTIDO (BlurTimeline.ps1), medido POR QUADRO com
      fina <= 0,5 x grossa (uma tinta não satisfaz).

  Primeiro plano (-Foreground, só na fase 2; a fase 1 sempre usa Lab). O primeiro plano
  ESPERADO precisa ser CONFIRMADO (HWND) na ativação e DURANTE as medições; senão o resultado
  é INCONCLUSIVO, nunca Aprovado (bloqueio B2):
    Lab      ativa a lab (premissa: o usuário abriu o app e a janela recebeu o foco);
    Taskbar  ativa a barra de tarefas (Shell_TrayWnd); lab TOPMOST;
    OtherApp ativa o fundo de teste (outro processo); lab TOPMOST;
    None     não ativa nada: o primeiro plano fica com quem já estava (confirmado como o
             mesmo HWND de antes de abrir a lab; o app NÃO pode ser o primeiro plano em NENHUM quadro
             da captura inteira, nem antes da confirmação do foco); lab TOPMOST.

  Cobertura: antes e depois de cada captura, 27 pontos (3 por faixa, 3 faixas) são verificados
  pela identidade do HWND de topo (GetAncestor/GA_ROOT) da lab, não pelo título.
  Cobertura NA LINHA DO TEMPO (B1.2): o recorder lê esses mesmos 27 pontos ANTES e DEPOIS da captura de CADA
  quadro; um quadro com a lab visível só vale se todas as 54 leituras forem o HWND da lab. Qualquer outro HWND
  (ou nenhuma janela), em qualquer quadro usado para o início/estabilização do desfoque, torna o resultado
  INCONCLUSIVO [REGIAO-COBERTA-NA-LINHA-DO-TEMPO], com os quadros afetados, o HWND e o PID. O critério por quadro
  (razão fina/grossa, piso de 2%) NÃO distingue desfoque de uma imagem comum; só vale com a identidade confirmada.

  Códigos de saída: 0 = aprovado (ou controle rejeitado); 1 = reprovado; 2 = inconclusivo.
  Deixe a região (40, 40)-(800, 400) livre e não use o computador durante o teste.
#>
param(
  [string]$Exe = '',
  [ValidateSet('Acrylic', 'Fallback')] [string]$Expect = 'Acrylic',
  [string]$OutDir = '',
  [ValidateSet('Lab', 'None', 'Taskbar', 'OtherApp')] [string]$Foreground = 'Lab',
  [ValidateSet('Nenhum', 'SemEfeito', 'SoTinta')] [string]$Control = 'Nenhum',
  # SOMENTE para provar as guardas do B2 (o resultado deve ser Inconclusivo, com a causa certa):
  #   RecusarAtivacao  nao chama a ativacao na fase 2 (use com -Foreground OtherApp/Taskbar);
  #   CobrirRegiao     poe o fundo de teste TOPMOST sobre a lab;
  #   RoubarFoco       ativa o fundo de teste e NAO devolve o foco;
  #   RoubarFocoBreve  ativa o fundo de teste por ~200 ms e devolve o foco (so os quadros pegam);
  #   CoberturaNaLinhaDoTempo  janela propria OPACA (degrade suave, cover-window.ps1) cobre a regiao por ~1,5 s a
  #                    partir do instante em que a lab fica visivel, com a lab em primeiro plano (caso do Codex, B1.2);
  #   CoberturaAoMouseTransparente  igual, mas WS_EX_TRANSPARENT: o WindowFromPoint IGNORA a janela; so a ORDEM Z a ve
  #                    (resultado esperado: Inconclusivo, REGIAO-COBERTA-NA-LINHA-DO-TEMPO, origem ordem-Z);
  #   CoberturaPapelDeParedeTransparente  igual, mas desenha o recorte do papel de parede REAL (click-through);
  #   SobreposicaoNaAssinatura  (caso do Codex) janela click-through PRETA com 30% de opacidade, TOPMOST, exibida so DEPOIS de o
  #                    Recorder213 parar, acima da lab, durante as medicoes da assinatura (faixas e perfis);
  #   SobreposicaoNosPerfis  a mesma sobreposicao, exibida so DEPOIS das faixas da fase 2 (exercita a guarda dos perfis);
  #   SobreposicaoNaReferencia  a mesma sobreposicao, exibida antes das medicoes da REFERENCIA (exercita a guarda da fase 1);
  #   EntreLabEFundo   (caso do Codex) janela OPACA com o papel de parede, NAO topmost, exibida logo DEPOIS de o primeiro plano
  #                    ser confirmado (a lab ja e TOPMOST no modo Taskbar), ENTRE a lab e o fundo de teste, ate o fim;
  #   EntreLabEFundoNaAssinatura  a mesma janela com 30% de opacidade, so a partir de quando o Recorder213 para (so a assinatura).
  [ValidateSet('Nenhuma', 'RecusarAtivacao', 'CobrirRegiao', 'RoubarFoco', 'RoubarFocoBreve', 'CoberturaNaLinhaDoTempo', 'CoberturaAoMouseTransparente', 'CoberturaPapelDeParedeTransparente', 'SobreposicaoNaAssinatura', 'SobreposicaoNosPerfis', 'SobreposicaoNaReferencia', 'EntreLabEFundo', 'EntreLabEFundoNaAssinatura')] [string]$Falha = 'Nenhuma',
  [switch]$SkipMainRegression
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3.0
Import-Module (Join-Path $PSScriptRoot '..\2.1.2\PocNative.psm1') -Force
Add-Type -AssemblyName System.Drawing

if (-not $Exe) { $Exe = Join-Path $PSScriptRoot '..\..\..\src-tauri\target\release\liquid-glass-windows.exe' }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
if (-not $OutDir) { $OutDir = Join-Path ([IO.Path]::GetTempPath()) ('poc213-pixels-' + (Get-Date -Format 'yyyyMMdd-HHmmss')) }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
Set-PocLog (Join-Path $OutDir 'test.log')

$MainTitle = 'Dark Liquid Glass Windows'
$LabTitle = 'Glass Lab ' + [char]0x2014 + ' PoC 2.1.2 (experimental)'
$BackdropTitle = 'PoC 2.1.3 - fundo em bandas'
$PowerShellExe = Join-Path $PSHOME 'powershell.exe'
$Backdrop = Join-Path $PSScriptRoot 'backdrop-bands.ps1'
$ControlWindow = Join-Path $PSScriptRoot 'control-window.ps1'
$CoverWindow = Join-Path $PSScriptRoot 'cover-window.ps1'
$ModeFile = Join-Path $OutDir 'modo-fundo.txt'

# Código C# compartilhado (Px213, MainPusher213, Frame213, Recorder213).
. (Join-Path $PSScriptRoot 'PocPixels.ps1')
. (Join-Path $PSScriptRoot 'BlurTimeline.ps1')
. (Join-Path $PSScriptRoot 'BlurSignature.ps1')
. (Join-Path $PSScriptRoot 'EvidenceJson.ps1')

# Faixas (coordenadas relativas à janela da lab em (96, 96)); só o interior da
# região "1 · Transparente" (x 24..150), longe do texto e das bordas tracejadas.
$LabX = 96; $LabY = 96
$RegionX = $LabX + 24; $RegionW = 126
$Bands = @(
  [pscustomobject]@{ Name = 'periodo 4 px';  Y = $LabY + 50;  H = 40 },
  [pscustomobject]@{ Name = 'periodo 12 px'; Y = $LabY + 100; H = 40 },
  [pscustomobject]@{ Name = 'periodo 32 px'; Y = $LabY + 150; H = 40 }
)
$RegionY = $Bands[0].Y; $RegionH = ($Bands[2].Y + $Bands[2].H) - $RegionY
$StepX = $RegionX + [int]($RegionW / 2)
$EdgesNormal = @(Get-BackdropEdges -RegionW $RegionW -RegionX $RegionX -StepX $StepX)
$EdgesInverted = @(Get-BackdropEdges -RegionW $RegionW -RegionX $RegionX -StepX $StepX -Inverted)
# 27 pontos: 3 posições horizontais x 3 alturas em cada uma das 3 faixas.
$CoverPoints = @(foreach ($b in $Bands) { foreach ($px in 8, [int]($RegionW / 2), ($RegionW - 8)) { foreach ($py in 4, [int]($b.H / 2), ($b.H - 4)) { [pscustomobject]@{ X = $RegionX + $px; Y = $b.Y + $py } } } })

$results = [ordered]@{ startedAt = (Get-Date).ToString('o'); expect = $Expect; control = $Control; injectedFault = $Falha; exe = $Exe; checks = @() }
$owned = New-Object System.Collections.Generic.List[object]
$inconclusive = $false
$sig = $null
function Add-Check([string]$Name, [bool]$Ok, [string]$Detail) {
  $script:results.checks += [ordered]@{ name = $Name; ok = $Ok; detail = $Detail }
  Write-Host ('  [{0}] {1} - {2}' -f $(if ($Ok) { 'OK ' } else { 'ERRO' }), $Name, $Detail)
}
function Add-Criterion([string]$Name, [bool]$Ok, [string]$Detail) { Add-Check $Name $Ok $Detail }
# Cada causa de INCONCLUSIVO tem um código próprio na mensagem e em results.inconclusiveCause.
function Stop-Inconclusive([string]$Cause, [string]$Reason) {
  Write-Host "INCONCLUSIVO [$Cause]: $Reason"
  $script:results.inconclusiveCause = $Cause
  $script:results.inconclusiveReason = $Reason
  $script:inconclusive = $true
  throw [InvalidOperationException]::new("inconclusivo [$Cause]: $Reason")
}

function Read-RegNumber([string]$Path, [string]$Name) {
  try { $v = (Get-ItemProperty -LiteralPath $Path -Name $Name -ErrorAction Stop).$Name; [int64]"$v" } catch { $null }
}

function Format-Hwnd([int64]$H) {
  if ($H -eq 0) { return 'HWND 0x0 (nenhuma janela)' }
  $p = [IntPtr]$H
  "HWND 0x{0:X} (PID {1}, titulo '{2}')" -f $H, [Px213]::PidOf($p), [Px213]::TitleOf($p)
}

function Set-AboveBackdrop($LabWindow, $BackdropWindow) {
  # Posicionamento sem ativação (SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE) com identidade revalidada.
  foreach ($w in @($BackdropWindow, $LabWindow)) {
    Assert-WindowIdentity $w
    [void][Px213]::SetWindowPos([IntPtr]$w.Hwnd, [IntPtr]::Zero, 0, 0, 0, 0, 0x13)
  }
}

# Fase 3: dar o foco ao fundo de teste o traz para CIMA da lab (janela nao topmost), e o
# SetWindowPos de volta nao a recoloca; a regiao medida mostrava o fundo puro e o teste
# concluia, erradamente, "sem efeito". Com a lab TOPMOST (como uma barra) o fundo nao a cobre.
function Set-LabTopmost($LabWindow) {
  Assert-WindowIdentity $LabWindow
  [void][Px213]::SetWindowPos([IntPtr]$LabWindow.Hwnd, [IntPtr](-1), 0, 0, 0, 0, 0x13)
}

# --- B2: primeiro plano esperado e cobertura, por identidade de HWND ---------------------
$script:ExpectFg = [int64]0          # HWND que DEVE ser o primeiro plano durante as medições
$script:ExpectFgWhy = ''             # quem é ele (para a mensagem)
$script:AppPid = [uint32]0           # PID do app da fase 2
$script:Phase2 = $false
$script:NoneRule = $false            # modo None, só na fase 2: o app NÃO pode ser o primeiro plano

# Ativa e CONFIRMA (até 4 tentativas). Ativação recusada = INCONCLUSIVO, nunca segue adiante.
function Set-ConfirmedForeground([int64]$Hwnd, [string]$Why) {
  $got = [int64]0
  for ($try = 1; $try -le 4; $try++) {
    if (-not ($Falha -eq 'RecusarAtivacao' -and $script:Phase2)) { [void][Px213]::Activate([IntPtr]$Hwnd) }
    Start-Sleep -Milliseconds 300
    $got = [Px213]::ForegroundHwnd().ToInt64()
    if ($got -eq $Hwnd) {
      $script:ExpectFg = $Hwnd; $script:ExpectFgWhy = $Why
      Write-Host ("  primeiro plano confirmado ({0}): {1} [tentativa {2}]" -f $Why, (Format-Hwnd $Hwnd), $try)
      return
    }
  }
  Stop-Inconclusive 'FOCO-RECUSADO' ("a ativacao foi recusada apos 4 tentativas ({0}). Esperado: {1}. Obtido: {2}" -f $Why, (Format-Hwnd $Hwnd), (Format-Hwnd $got))
}

function Assert-Focus([string]$Moment) {
  $got = [Px213]::ForegroundHwnd().ToInt64()
  if ($got -ne $script:ExpectFg) {
    Stop-Inconclusive 'FOCO-PERDIDO-NA-MEDICAO' ("{0}: o primeiro plano mudou ({1}). Esperado: {2}. Obtido: {3}" -f $Moment, $script:ExpectFgWhy, (Format-Hwnd $script:ExpectFg), (Format-Hwnd $got))
  }
  if ($script:NoneRule -and $script:AppPid -ne 0 -and [Px213]::PidOf([IntPtr]$got) -eq $script:AppPid) {
    Stop-Inconclusive 'APP-NO-PRIMEIRO-PLANO' ("{0}: modo None exige o app FORA do primeiro plano, mas o primeiro plano e dele. Obtido: {1} (PID do app {2})" -f $Moment, (Format-Hwnd $got), $script:AppPid)
  }
}

function Assert-Cover($Window, [string]$Moment) {
  Assert-WindowIdentity $Window
  $want = ([IntPtr]$Window.Hwnd).ToInt64()
  $bad = @()
  foreach ($pt in $CoverPoints) {
    $h = [Px213]::RootHwndAt($pt.X, $pt.Y).ToInt64()
    if ($h -ne $want) { $bad += [pscustomobject]@{ X = $pt.X; Y = $pt.Y; H = $h } }
  }
  if ($bad.Count) {
    $by = $bad | Group-Object H | ForEach-Object { '{0} em {1} ponto(s)' -f (Format-Hwnd ([int64]$_.Name)), $_.Count }
    Stop-Inconclusive 'REGIAO-COBERTA' ("{0}: {1} de {2} pontos medidos nao pertencem a lab. Esperado: {3}. Obtido: {4}" -f $Moment, $bad.Count, $CoverPoints.Count, (Format-Hwnd $want), ($by -join '; '))
  }
}
function Assert-Stage($Window, [string]$Moment) { Assert-Focus $Moment; Assert-Cover $Window $Moment }

# Assinatura (faixas e perfis), revisao de reteste: a mesma regra de ordem Z da linha do tempo, IMEDIATAMENTE antes e depois de
# CADA captura individual. Uma leitura de Px213.SampleZ (janelas visiveis que cruzam a regiao, inclusive WS_EX_TRANSPARENT; cloaked
# so e excluida se a leitura do DWM deu certo): a lab aparece, o fundo de teste (HWND validado) aparece logo depois dela, e nada fica
# ACIMA da lab nem ENTRE a lab e o fundo. Senao INCONCLUSIVO [REGIAO-COBERTA-NA-ASSINATURA]. A lab nunca e identificada por pixels.
$script:SigZChecks = 0; $script:SigZByTag = @{}; $script:ShotZChecks = 0
# Leituras esperadas por fase: 3 faixas x (antes, depois) + 2 perfis x (antes, depois) = 10. A verificacao exige o numero EXATO.
$script:SigZExpectedPerPhase = 10
function Format-ZEntry($e) { 'HWND 0x{0:X} (PID {1}, classe {2}, ex 0x{3:X}{4})' -f $e.Hwnd, $e.Pid, $e.Cls, $e.Ex, $(if ($e.CloakUnknown) { ', cloaked desconhecido' } else { '' }) }
function Assert-ZStack($Window, [string]$Moment, [string]$Tag = '', [switch]$Shot) {
  $labH = ([IntPtr]$Window.Hwnd).ToInt64()
  $z = @([Px213]::SampleZ($RegionX, $RegionY, $RegionX + $RegionW, $RegionY + $RegionH))
  $s = Test-ZStack $z $labH $script:BdHwnd
  if ($Shot) { $script:ShotZChecks++ } else { $script:SigZChecks++; if ($Tag) { $script:SigZByTag[$Tag] = 1 + [int]$script:SigZByTag[$Tag] } }
  if ($s.Violation) {
    # HWNDs acusados (para a conferencia automatica da falha injetada no fim)
    $script:results.zViolation = [ordered]@{ moment = $Moment; above = @(@($s.Above) | ForEach-Object { '0x{0:X}' -f $_.Hwnd }); between = @(@($s.Between) | ForEach-Object { '0x{0:X}' -f $_.Hwnd }); labMissing = $s.LabMissing; backdropMissing = $s.BackdropMissing; backdropAboveLab = $s.BackdropAboveLab }
    $why = @()
    if ($s.LabMissing) { $why += 'lab ausente da ordem Z' }
    if ($s.BackdropMissing) { $why += $(if ($script:BdHwnd -eq 0) { 'HWND do fundo nao informado' } else { 'fundo de teste ausente da ordem Z' }) }
    if ($s.BackdropAboveLab) { $why += 'fundo de teste ACIMA da lab' }
    if (@($s.Above).Count) { $why += ('acima da lab: ' + ((@($s.Above) | ForEach-Object { Format-ZEntry $_ }) -join '; ')) }
    if (@($s.Between).Count) { $why += ('entre a lab e o fundo: ' + ((@($s.Between) | ForEach-Object { Format-ZEntry $_ }) -join '; ')) }
    Stop-Inconclusive 'REGIAO-COBERTA-NA-ASSINATURA' ('{0}: ordem Z invalida ({1}). Esperado: lab HWND 0x{2:X} e logo abaixo o fundo HWND 0x{3:X}, sem nada acima nem entre ({4} janelas cruzando a regiao)' -f $Moment, ($why -join ' | '), $labH, $script:BdHwnd, $s.Count)
  }
}

function Start-App([string]$Label, [string[]]$AppArgs, [string]$LogName) {
  $o = Start-OwnedProcess -FilePath $Exe -ArgumentList $AppArgs -Label $Label -OutputPath (Join-Path $OutDir $LogName)
  $owned.Add($o)
  $o
}
function Stop-App($App) {
  if ($null -ne $App) { [void](Stop-OwnedProcess $App -MainTitle $MainTitle) }
}
function Read-AppLog([string]$LogName) {
  $p = Join-Path $OutDir $LogName
  $fs = [IO.File]::Open($p, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
  try { (New-Object IO.StreamReader($fs, [Text.Encoding]::UTF8)).ReadToEnd() } finally { $fs.Dispose() }
}

# Escrita com compartilhamento total e novas tentativas (o fundo le o arquivo a cada 40 ms).
function Write-ModeFile([string]$Mode) {
  for ($try = 1; $try -le 20; $try++) {
    try {
      $fs = [IO.File]::Open($ModeFile, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]::ReadWrite)
      try { $b = [Text.Encoding]::ASCII.GetBytes($Mode); $fs.Write($b, 0, $b.Length) } finally { $fs.Dispose() }
      return
    } catch { Start-Sleep -Milliseconds 25 }
  }
  throw "nao foi possivel escrever o modo do fundo em $ModeFile"
}
# Modo do fundo (backdrop-bands.ps1 -ModeFile): normal | inverted | step | step-inverted.
function Set-BackdropMode([string]$Mode) {
  Write-ModeFile $Mode
  Start-Sleep -Milliseconds 900
}

# Faixas: assenta, confere foco e cobertura IMEDIATAMENTE antes e depois da captura.
function Measure-Bands($Window, [string]$Tag, [string]$ShotName) {
  Start-Sleep -Milliseconds 1200   # assenta a composição
  Assert-Stage $Window "$Tag, antes das faixas"
  if ($ShotName) { Assert-ZStack $Window "$Tag, antes do PNG $ShotName" -Shot; [Px213]::SaveShot($LabX, $LabY, 640, 240, (Join-Path $OutDir $ShotName)); Assert-ZStack $Window "$Tag, depois do PNG $ShotName" -Shot }
  $out = @()
  foreach ($b in $Bands) {
    Assert-ZStack $Window "$Tag, imediatamente antes da faixa $($b.Name)" $Tag
    [void][Px213]::DwmFlush()   # o quadro capturado ja reflete a ordem Z lida acima
    $a = [Px213]::Capture($RegionX, $b.Y, $RegionW, $b.H)
    Assert-ZStack $Window "$Tag, imediatamente depois da faixa $($b.Name)" $Tag
    $out += [pscustomobject]@{ Name = $b.Name; Contrast = $a[0]; R = $a[1]; G = $a[2]; B = $a[3]; Lum = $a[4] }
  }
  Assert-Stage $Window "$Tag, depois das faixas"
  $out
}
function Format-Bands($Bands) { ($Bands | ForEach-Object { '{0}: contraste {1:N2}, lum {2:N1}' -f $_.Name, $_.Contrast, $_.Lum }) -join ' | ' }

# Perfil horizontal (média de R por coluna) da faixa 3, que no modo "step" é UM degrau abrupto
# (azul | magenta), normal e com o fundo invertido.
function Measure-Edges($Window, [string]$Tag, [bool]$Inverted) {
  Set-BackdropMode $(if ($Inverted) { 'step-inverted' } else { 'step' })
  $name = if ($Inverted) { 'invertido' } else { 'normal' }
  Assert-Stage $Window "$Tag, antes do perfil de borda ($name)"
  Assert-ZStack $Window "$Tag, imediatamente antes do perfil de borda ($name)" $Tag
  [void][Px213]::DwmFlush()
  $col = [Px213]::ColumnProfile($RegionX, $Bands[2].Y, $RegionW, $Bands[2].H)
  Assert-ZStack $Window "$Tag, imediatamente depois do perfil de borda ($name)" $Tag
  Assert-Stage $Window "$Tag, depois do perfil de borda ($name)"
  , [double[]]$col
}
function Measure-Profiles($Window, [string]$Tag, [string]$ShotInverted) {
  $n = Measure-Edges $Window $Tag $false
  $i = Measure-Edges $Window $Tag $true
  if ($ShotInverted) { Assert-ZStack $Window "$Tag, antes do PNG $ShotInverted" -Shot; [Px213]::SaveShot($LabX, $LabY, 640, 240, (Join-Path $OutDir $ShotInverted)); Assert-ZStack $Window "$Tag, depois do PNG $ShotInverted" -Shot }
  Set-BackdropMode 'normal'
  [pscustomobject]@{ Normal = $n; Inverted = $i; EdgesN = @(Get-EdgeMetrics $n $EdgesNormal); EdgesI = @(Get-EdgeMetrics $i $EdgesInverted) }
}
function Format-Edges($E) { (@($E) | ForEach-Object { '{0}:{1:N0}/{2}' -f $_.Index, $_.Amp, $(if ($null -ne $_.Width) { '{0:N1}px' -f $_.Width } else { 'n/d' }) }) -join ' ' }
function ConvertTo-EdgeRecord($E) { @(@($E) | ForEach-Object { [ordered]@{ index = $_.Index; sign = $_.Sign; amp = [math]::Round($_.Amp, 2); width = $_.Width } }) }

try {
  Write-Host "PoC 2.1.3 - teste de pixels (modo $Expect, primeiro plano $Foreground, controle $Control); saida em $OutDir"
  # Os casos 'entre a lab e o fundo' exigem a lab TOPMOST (Taskbar/OtherApp/None). No modo Lab a janela injetada ficaria ACIMA da lab
  # e o caso nunca seria exercitado: erro de uso (Reprovado), nunca um Inconclusivo que pareceria a prova.
  if ($Falha -like 'EntreLabEFundo*' -and $Foreground -eq 'Lab') { throw "-Falha $Falha exige -Foreground Taskbar, OtherApp ou None (a lab precisa ser TOPMOST); no modo Lab a janela ficaria acima da lab" }
  if (@(Get-Process liquid-glass-windows -ErrorAction SilentlyContinue).Count) { Stop-Inconclusive 'AMBIENTE' 'ha uma instancia do app aberta; o teste nao encerra processos que nao iniciou' }
  if (@(Get-Process TranslucentTB -ErrorAction SilentlyContinue).Count) { Stop-Inconclusive 'AMBIENTE' 'o TranslucentTB esta aberto; feche-o antes (ele reaplica efeitos na barra e pode alterar a medicao)' }
  $build = Read-RegNumber 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' 'CurrentBuildNumber'
  $transp = Read-RegNumber 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' 'EnableTransparency'
  $results.build = $build; $results.enableTransparency = $transp
  Write-Host "  build=$build EnableTransparency=$transp"
  if ($null -eq $build -or $build -lt 17763 -or $build -ge 22000) { Stop-Inconclusive 'AMBIENTE' "build $build fora de 17763-21999 (Windows 10)" }
  if ($Expect -eq 'Acrylic' -and $transp -ne 1) { Stop-Inconclusive 'AMBIENTE' "modo Acrylic exige EnableTransparency = 1 (atual: $transp)" }
  if ($Expect -eq 'Fallback' -and $transp -ne 0) { Stop-Inconclusive 'AMBIENTE' "modo Fallback exige EnableTransparency = 0 (atual: $transp); desligue em Configuracoes > Personalizacao > Cores" }

  # Fundo em bandas (com o gatilho de inversão por arquivo)
  Write-ModeFile 'normal'
  $bd = Start-OwnedProcess -FilePath $PowerShellExe -Label 'fundo-bandas' -NoWindow -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $Backdrop, '-ModeFile', $ModeFile, '-StepX', ($RegionX + [int]($RegionW / 2)))
  $owned.Add($bd)
  $bdWin = Find-OwnedWindow -Owner $bd -Title $BackdropTitle -TimeoutSec 30
  $script:BdHwnd = ([IntPtr]$bdWin.Hwnd).ToInt64()   # HWND VALIDADO do fundo: a lab tem de precede-lo na ordem Z
  $results.backdropHwnd = ('0x{0:X}' -f $script:BdHwnd)

  # Fase 0: regressão da janela principal e da variável de ambiente
  if (-not $SkipMainRegression) {
    Write-Host 'Fase 0: janela principal e variavel de ambiente'
    $env:GLASS_LAB_ACRYLIC = '1'
    try { $m = Start-App 'app-sem-flags' @() 'fase0.log' } finally { Remove-Item Env:\GLASS_LAB_ACRYLIC -ErrorAction SilentlyContinue }
    $mainWin = Find-OwnedWindow -Owner $m -Title $MainTitle -TimeoutSec 30
    Start-Sleep -Seconds 3
    Add-Check 'principal abre sem flags' ($null -ne $mainWin) "HWND 0x$('{0:X}' -f $mainWin.Hwnd)"
    Add-Check 'GLASS_LAB_ACRYLIC=1 sozinha nao abre a lab' (Test-NoOwnedWindow $m $LabTitle) 'nenhuma janela da lab no processo'
    $log0 = Read-AppLog 'fase0.log'
    Add-Check 'sem flags nao ha registro [glass-lab]' ($log0 -notmatch 'glass-lab') "saida: '$($log0.Trim())'"
    Stop-App $m
  }

  $InjReady = Join-Path $OutDir 'falha-injetada-exibida.txt'
  Remove-Item -LiteralPath $InjReady -ErrorAction SilentlyContinue
  function Start-InjectedWindow([string[]]$Extra, [int]$ShowMs = 120000) {
    $a = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $CoverWindow, '-ShowMs', "$ShowMs", '-ReadyFile', $InjReady) + $Extra
    $p = Start-OwnedProcess -FilePath $PowerShellExe -Label ('falha-' + $Falha) -NoWindow -ArgumentList $a
    $script:owned.Add($p); $p
  }
  # Prova de que a falha foi APLICADA: o arquivo so existe depois de a janela ser exibida. Sem ele, o resultado nao prova nada.
  function Confirm-InjectedWindow([string]$Moment, [int]$TimeoutSec) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (-not (Test-Path -LiteralPath $InjReady) -and $sw.Elapsed.TotalSeconds -lt $TimeoutSec) { Start-Sleep -Milliseconds 50 }
    $ok = Test-Path -LiteralPath $InjReady
    $h = ''
    while ($ok -and -not $h -and $sw.Elapsed.TotalSeconds -lt ($TimeoutSec + 2)) { $h = [string](Get-Content -LiteralPath $InjReady -Raw -ErrorAction SilentlyContinue); $h = $h.Trim(); if (-not $h) { Start-Sleep -Milliseconds 20 } }
    $ok = $ok -and [bool]$h
    $script:results.injectedWindow = [ordered]@{ shown = $ok; hwnd = $h; moment = $Moment }
    Add-Check ('falha injetada aplicada: janela exibida ' + $Moment) $ok ('HWND ' + $h)
  }
  # Prova de que a janela injetada esta onde o caso exige (ACIMA da lab ou ENTRE a lab e o fundo), lida na ordem Z real.
  # Sem isto, um Inconclusivo poderia vir de outra coisa e o caso nunca ter sido exercitado.
  function Confirm-InjectedPlacement([string]$Where) {
    $h = if ($script:results.Contains('injectedWindow')) { [string]$script:results.injectedWindow.hwnd } else { '' }
    $z = @([Px213]::SampleZ($RegionX, $RegionY, $RegionX + $RegionW, $RegionY + $RegionH))
    $s = Test-ZStack $z $script:InjLabHwnd $script:BdHwnd
    $set = if ($Where -eq 'acima') { @($s.Above) } else { @($s.Between) }
    $hit = @($set | Where-Object { ('0x{0:X}' -f $_.Hwnd) -eq $h }).Count -gt 0
    $script:results.injectedPlacement = [ordered]@{ expected = $Where; found = $hit; stack = @($z | ForEach-Object { '0x{0:X} {1}' -f $_.Hwnd, $_.Cls }) }
    Add-Check ("falha injetada esta $Where " + $(if ($Where -eq 'acima') { 'da lab' } else { 'da lab e do fundo' }) + ' (ordem Z lida)') $hit ('HWND ' + $h + '; pilha: ' + ((@($z) | ForEach-Object { '0x{0:X}' -f $_.Hwnd }) -join ' > '))
  }
  # Fase 1: referência (--glass-lab, sem Acrylic)
  Write-Host 'Fase 1: referencia (--glass-lab)'
  $ref = Start-App 'app-referencia' @('--glass-lab') 'fase1.log'
  $script:AppPid = [uint32]$ref.Pid
  $push1 = New-Object MainPusher213 ([uint32]$ref.Pid), $MainTitle; $push1.Start()
  $refLab = Find-OwnedWindow -Owner $ref -Title $LabTitle -TimeoutSec 30
  Set-AboveBackdrop $refLab $bdWin
  Set-ConfirmedForeground (([IntPtr]$refLab.Hwnd).ToInt64()) 'lab da referencia'
  $script:InjLabHwnd = ([IntPtr]$refLab.Hwnd).ToInt64()
  if ($Falha -eq 'SobreposicaoNaReferencia') { $inj = Start-InjectedWindow @('-ClickThrough', '-Solid', 'Black', '-Opacity', '0.3'); Confirm-InjectedWindow 'na fase 1, antes das medicoes da referencia' 20; Confirm-InjectedPlacement 'acima' }
  $refBands = Measure-Bands $refLab 'referencia' 'fase1-referencia.png'
  Write-Host ('  referencia: ' + (Format-Bands $refBands))
  $refProf = Measure-Profiles $refLab 'referencia' $null
  Write-Host ('  referencia, bordas normal: ' + (Format-Edges $refProf.EdgesN))
  Write-Host ('  referencia, bordas invertido: ' + (Format-Edges $refProf.EdgesI))
  $log1 = Read-AppLog 'fase1.log'
  Add-Check 'referencia nao menciona acrylic' ($log1 -notmatch 'acrylic') "saida: '$($log1.Trim())'"
  # Esperado analítico do padrão (listras de meio período a 255): 255/2, 255/6, 255/16.
  $expected = 127.5, 42.5, 15.9
  $refValid = $true
  for ($i = 0; $i -lt $Bands.Count; $i++) { $q = $refBands[$i].Contrast / $expected[$i]; if ($q -lt 0.75 -or $q -gt 1.25) { $refValid = $false } }
  $push1.Stop()
  Stop-App $ref
  $script:AppPid = [uint32]0
  if (-not $refValid) { Stop-Inconclusive 'REFERENCIA' ('referencia fora do esperado (127,5 / 42,5 / 15,9 +-25%): ' + (Format-Bands $refBands) + '; outra janela pode estar cobrindo a regiao (nao use o computador durante o teste)') }
  # O instrumento de bordas tambem precisa estar certo: bordas de 1 px (largura <= 2 px) e sinal acompanhando a inversao.
  $refVN = @(Get-ValidEdges $refProf.EdgesN); $refVI = @(Get-ValidEdges $refProf.EdgesI)
  $refEdgeOk = ($refVN.Count -ge $script:SigLimits.EdgeMinValid) -and ($refVI.Count -ge $script:SigLimits.EdgeMinValid) -and
    (@(@($refVN) + @($refVI) | Where-Object { $_.Width -gt 2.0 }).Count -eq 0) -and
    (@($refVN | Where-Object { [math]::Sign($_.Amp) -ne $_.Sign }).Count -eq 0) -and
    (@($refVI | Where-Object { [math]::Sign($_.Amp) -ne $_.Sign }).Count -eq 0)
  $refDiff = Get-DifferentialProfile $refProf.Normal $refProf.Inverted
  $refDiffEdges = @(if ($null -ne $refDiff) { Get-EdgeMetrics $refDiff $EdgesNormal })
  $refDiffOk = ($refDiffEdges.Count -ge 1) -and (@(Get-ValidEdges $refDiffEdges).Count -ge 1) -and (@(Get-ValidEdges $refDiffEdges | Where-Object { $_.Width -gt 2.0 -or [math]::Sign($_.Amp) -ne $_.Sign }).Count -eq 0)
  if (-not $refDiffOk) { Stop-Inconclusive 'REFERENCIA' ('o perfil diferencial da referencia nao e um degrau nitido com o sinal do fundo (esperado: largura 10-90% <= 2 px): [' + (Format-Edges $refDiffEdges) + ']') }
  $results.referenceDifferential = ConvertTo-EdgeRecord $refDiffEdges
  if (-not $refEdgeOk) { Stop-Inconclusive 'REFERENCIA' ('as bordas da referencia nao sao nitidas ou nao acompanham a inversao (esperado: degrau valido, largura 10-90% <= 2 px, sinal correto): normal [' + (Format-Edges $refProf.EdgesN) + '] invertido [' + (Format-Edges $refProf.EdgesI) + ']') }
  Add-Check 'referencia valida (contraste dentro de 25% do esperado pelo padrao)' $true (Format-Bands $refBands)
  Add-Check 'referencia: degrau nitido e acompanha a inversao do fundo' $true ('normal [' + (Format-Edges $refProf.EdgesN) + ']')
  $results.referenceEdgesNormal = ConvertTo-EdgeRecord $refProf.EdgesN
  $results.referenceEdgesInverted = ConvertTo-EdgeRecord $refProf.EdgesI
  Start-Sleep -Seconds 2

  # Fase 2: Acrílico (ou fallback, ou controle negativo)
  # Barra de tarefas (Shell_TrayWnd, TOPMOST): REGRA GEOMETRICA, igual a qualquer outra janela. No modo Taskbar ela e ativada e pode ficar
  # acima da lab na faixa TOPMOST, mas SO conta como cobertura se o retangulo real (DWMWA_EXTENDED_FRAME_BOUNDS) cruzar a regiao medida;
  # se nao cruza, SampleZ nem a lista. Aqui o retangulo e registrado e, se cruzar, o modo Taskbar e inconclusivo ANTES de medir (nao
  # existe "barra isenta": uma barra no topo ou na lateral que cobrisse a regiao e cobertura de verdade).
  $trayH = [Px213]::FindTop('Shell_TrayWnd'); $trayR = New-Object 'Px213+RECT'
  if ($trayH -ne [IntPtr]::Zero -and [Px213]::GetWindowRect($trayH, [ref]$trayR)) {
    $trayCross = [Px213]::CountsAsCover($true, 0, $trayR.L, $trayR.T, $trayR.R, $trayR.B, $RegionX, $RegionY, $RegionX + $RegionW, $RegionY + $RegionH)
    $results.taskbar = [ordered]@{ rect = ('({0},{1})-({2},{3})' -f $trayR.L, $trayR.T, $trayR.R, $trayR.B); crossesRegion = $trayCross }
    Write-Host ('  barra de tarefas: ({0},{1})-({2},{3}); cruza a regiao medida: {4}' -f $trayR.L, $trayR.T, $trayR.R, $trayR.B, $trayCross)
    if ($trayCross -and $Foreground -eq 'Taskbar') { Stop-Inconclusive 'AMBIENTE' 'a barra de tarefas cruza a regiao medida; mova a barra (o modo Taskbar mede a lab sob a barra ativa)' }
  } else { $results.taskbar = [ordered]@{ rect = $null; crossesRegion = $null } }
  Write-Host "Fase 2: --glass-lab-acrylic (esperado: $Expect; controle: $Control)"
  $script:NoneRule = ($Foreground -eq 'None'); $script:Phase2 = $true
  $fgBefore = [Px213]::ForegroundHwnd().ToInt64()
  # Pontos de cobertura por quadro (B1.2): os mesmos 27 de Assert-Cover, lidos antes e depois de cada captura.
  $rec = New-Object Recorder213 $RegionX, $RegionY, $RegionW, $RegionH, $LabTitle, ($Bands[0].Y - $RegionY), ($Bands[1].Y - $RegionY), ($Bands[2].Y - $RegionY), $Bands[0].H, ([int[]]@($CoverPoints | ForEach-Object { $_.X })), ([int[]]@($CoverPoints | ForEach-Object { $_.Y }))
  $rec.Start()
  if ($Falha -in 'CoberturaNaLinhaDoTempo', 'CoberturaAoMouseTransparente', 'CoberturaPapelDeParedeTransparente') {
    # Janela propria que cobre a regiao quando a lab fica visivel (WatchTitle) e some depois de 1,5 s.
    $coverArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $CoverWindow, '-ShowMs', '1500')
    if ($Falha -in 'CoberturaAoMouseTransparente', 'CoberturaPapelDeParedeTransparente') { $coverArgs += '-ClickThrough' }
    if ($Falha -eq 'CoberturaPapelDeParedeTransparente') { $coverArgs += '-Wallpaper' }
    $cv = Start-OwnedProcess -FilePath $PowerShellExe -Label 'cobertura-linha-do-tempo' -NoWindow -ArgumentList $coverArgs
    $owned.Add($cv)
  }
  Start-Sleep -Milliseconds 300   # quadros prévios (fundo sem a lab)
  switch ($Control) {
    'SoTinta' { $acr = Start-OwnedProcess -FilePath $PowerShellExe -Label 'controle-so-tinta' -NoWindow -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $ControlWindow); $owned.Add($acr) }
    'SemEfeito' { $acr = Start-App 'app-controle-sem-efeito' @('--glass-lab') 'fase2.log' }
    default { $acr = Start-App 'app-acrylic' @('--glass-lab-acrylic') 'fase2.log' }
  }
  $script:AppPid = [uint32]$acr.Pid
  $push2 = $null
  if ($Control -ne 'SoTinta') { $push2 = New-Object MainPusher213 ([uint32]$acr.Pid), $MainTitle; $push2.Start() }
  $acrLab = Find-OwnedWindow -Owner $acr -Title $LabTitle -TimeoutSec 30
  Set-AboveBackdrop $acrLab $bdWin
  $labHwnd = ([IntPtr]$acrLab.Hwnd).ToInt64(); $script:InjLabHwnd = $labHwnd
  switch ($Foreground) {
    'Lab'      { Set-ConfirmedForeground $labHwnd 'lab em primeiro plano (premissa: o usuario abriu o app)' }
    'Taskbar'  { $tb = [Px213]::FindTop('Shell_TrayWnd'); Set-LabTopmost $acrLab; Set-ConfirmedForeground $tb.ToInt64() 'barra de tarefas (Shell_TrayWnd)' }
    'OtherApp' { Set-LabTopmost $acrLab; Set-ConfirmedForeground (([IntPtr]$bdWin.Hwnd).ToInt64()) 'outro aplicativo (fundo de teste, outro processo)' }
    'None'     {
      # Documentacao: None nao ativa nada, o primeiro plano fica com quem ja estava, e a lab fica TOPMOST.
      Set-LabTopmost $acrLab
      Start-Sleep -Milliseconds 400
      $script:ExpectFg = $fgBefore; $script:ExpectFgWhy = 'quem ja estava em primeiro plano antes de abrir a lab (modo None)'
      Write-Host ("  modo None: nada foi ativado; primeiro plano esperado: {0}" -f (Format-Hwnd $fgBefore))
      Assert-Focus 'modo None, apos abrir a lab'
    }
  }
  $tFocus = [Px213]::Clock.Elapsed.TotalSeconds
  if ($Falha -eq 'EntreLabEFundo') { $inj = Start-InjectedWindow @('-Wallpaper', '-NotTopmost') 1500; Confirm-InjectedWindow 'depois da confirmacao do primeiro plano (lab ja TOPMOST), por 1,5 s na linha do tempo' 20; Confirm-InjectedPlacement 'entre' }
  if ($Falha -eq 'CobrirRegiao') { [void][Px213]::SetWindowPos(([IntPtr]$bdWin.Hwnd), [IntPtr](-1), 0, 0, 0, 0, 0x13) }
  if ($Falha -in 'RoubarFoco', 'RoubarFocoBreve') {
    Start-Sleep -Milliseconds 800
    [void][Px213]::Activate([IntPtr]$bdWin.Hwnd)
    if ($Falha -eq 'RoubarFocoBreve') { Start-Sleep -Milliseconds 200; [void][Px213]::Activate([IntPtr]$labHwnd); Start-Sleep -Milliseconds 300 }
  }
  Start-Sleep -Milliseconds 2500
  $results.foregroundExpected = Format-Hwnd $script:ExpectFg
  $results.foregroundDuringPhase2 = [Px213]::Foreground()
  Write-Host "  primeiro plano na fase 2: $($results.foregroundDuringPhase2); pid do app: $($acr.Pid)"
  Assert-Stage $acrLab 'durante a captura de quadros (antes de parar)'
  $topTitle = [Px213]::TopTitleAt($RegionX + 60, $RegionY + 60)
  $results.topWindowAtRegion = $topTitle
  $rec.Stop()
  # Falha injetada: so vale se foi APLICADA. O processo de cobertura termina sozinho depois de cobrir (exit 0); ainda vivo
  # ou com outro codigo = nunca cobriu, e um resultado "Aprovado" nao provaria nada sobre o caso.
  if ($Falha -in 'CoberturaNaLinhaDoTempo', 'CoberturaAoMouseTransparente', 'CoberturaPapelDeParedeTransparente') {
    $cvDone = $cv.Process.WaitForExit(3000)
    $cvCode = if ($cvDone) { $cv.Process.ExitCode } else { $null }
    $results.coverInjection = [ordered]@{ finishedByItself = $cvDone; exitCode = $cvCode }
    Add-Check 'falha injetada: a janela de cobertura foi exibida e encerrou sozinha' ($cvDone -and $cvCode -eq 0) ('terminou={0}, codigo={1}' -f $cvDone, $cvCode)
  }
  if ($null -ne $push2) { $push2.Stop() }
  if ($Falha -eq 'SobreposicaoNaAssinatura') { $inj = Start-InjectedWindow @('-ClickThrough', '-Solid', 'Black', '-Opacity', '0.3'); Confirm-InjectedWindow 'depois do Recorder213, antes da assinatura' 20; Confirm-InjectedPlacement 'acima' }
  if ($Falha -eq 'EntreLabEFundoNaAssinatura') { $inj = Start-InjectedWindow @('-Wallpaper', '-NotTopmost', '-Opacity', '0.3'); Confirm-InjectedWindow 'depois do Recorder213, antes da assinatura' 20; Confirm-InjectedPlacement 'entre' }
  $acrBands = Measure-Bands $acrLab 'fase 2' 'fase2-acrylic.png'
  Write-Host ('  fase 2: ' + (Format-Bands $acrBands))
  if ($Falha -eq 'SobreposicaoNosPerfis') { $inj = Start-InjectedWindow @('-ClickThrough', '-Solid', 'Black', '-Opacity', '0.3'); Confirm-InjectedWindow 'depois das faixas da fase 2, antes dos perfis' 20; Confirm-InjectedPlacement 'acima' }
  $acrProf = Measure-Profiles $acrLab 'fase 2' 'fase2-acrylic-invertido.png'
  Write-Host ('  fase 2, bordas normal: ' + (Format-Edges $acrProf.EdgesN))
  Write-Host ('  fase 2, bordas invertido: ' + (Format-Edges $acrProf.EdgesI))
  $log2 = if ($Control -eq 'SoTinta') { '' } else { Read-AppLog 'fase2.log' }
  $results.fase2Log = $log2.Trim()
  if ($log2) { Write-Host ($log2.TrimEnd() -split "`r?`n" | ForEach-Object { "    app> $_" }) -Separator "`n" }

  $results.signatureZChecks = $script:SigZChecks
  $results.signatureZByPhase = [ordered]@{ referencia = [int]$script:SigZByTag['referencia']; fase2 = [int]$script:SigZByTag['fase 2']; expectedPerPhase = $script:SigZExpectedPerPhase; pngChecks = $script:ShotZChecks }
  Add-Check 'ordem Z valida antes e depois de CADA captura da assinatura (referencia e fase 2)' ([int]$script:SigZByTag['referencia'] -eq $script:SigZExpectedPerPhase -and [int]$script:SigZByTag['fase 2'] -eq $script:SigZExpectedPerPhase -and $script:SigZChecks -eq 2 * $script:SigZExpectedPerPhase) ('{0} leituras (referencia {1}, fase 2 {2}; esperado {3} por fase) e {4} em volta dos PNGs: lab logo acima do fundo, nada acima nem entre' -f $script:SigZChecks, [int]$script:SigZByTag['referencia'], [int]$script:SigZByTag['fase 2'], $script:SigZExpectedPerPhase, $script:ShotZChecks)
  $ratios = @(); for ($i = 0; $i -lt $Bands.Count; $i++) { $ratios += $acrBands[$i].Contrast / $refBands[$i].Contrast }
  $lumRatio = (($acrBands | Measure-Object Lum -Average).Average) / (($refBands | Measure-Object Lum -Average).Average)
  $ratioText = ($ratios | ForEach-Object { '{0:P0}' -f $_ }) -join ' / '
  $results.ratios = $ratios; $results.lumRatio = $lumRatio
  $results.profileNormal = @($acrProf.Normal | ForEach-Object { [math]::Round($_, 2) })
  $results.profileInverted = @($acrProf.Inverted | ForEach-Object { [math]::Round($_, 2) })
  $results.edgesNormal = ConvertTo-EdgeRecord $acrProf.EdgesN
  $results.edgesInverted = ConvertTo-EdgeRecord $acrProf.EdgesI

  # Quadros
  # Só valem os quadros depois que a janela principal foi mandada para o fundo
  # (antes, ela cobre a região e a lab mostraria a principal, não o fundo).
  $ready = if ($null -ne $push2) { $push2.FirstPushT } else { 0.0 }
  if ($ready -lt 0) { throw 'a janela principal nao foi detectada para ser enviada ao fundo' }
  # Cada quadro leva a razao da faixa de 4 px e da de 32 px contra a referencia (B1.2): so assim o inicio do
  # desfoque distingue desfoque de tinta (BlurTimeline.ps1). Ate aqui $rec.Frames sao objetos C#.
  $allFrames = @($rec.Frames | ForEach-Object {
    [pscustomobject]@{ T = $_.T; Visible = $_.Visible; FgPid = $_.FgPid; FgHwnd = $_.FgHwnd; Contrast = $_.Contrast; Lum = $_.Lum; MaxG = $_.MaxG; MinB = $_.MinB; Roots = $_.Roots; RootPids = $_.RootPids; ZBefore = $_.ZBefore; ZAfter = $_.ZAfter; ZMs = $_.ZMs
      FineRatio = $_.Band0 / $refBands[0].Contrast; MidRatio = $_.Band1 / $refBands[1].Contrast; CoarseRatio = $_.Band2 / $refBands[2].Contrast }
  })
  $frames = @($allFrames | Where-Object { $_.T -ge ($ready + 0.05) })
  $visible = @($frames | Where-Object { $_.Visible })
  # None: o app nao pode ser o primeiro plano em NENHUM quadro da captura inteira (nao so depois da confirmacao do foco).
  $appFg = Test-AppNeverForeground $allFrames ([uint32]$acr.Pid)
  $results.appForegroundFrames = $appFg.BadFrames; $results.appWasForeground = $appFg.Violation; $results.framesTotal = $appFg.TotalFrames
  Write-Host ('  o processo do app esteve em primeiro plano em {0} de {1} quadros' -f $appFg.BadFrames, $appFg.TotalFrames)
  if ($Foreground -eq 'None' -and $appFg.Violation) { Stop-Inconclusive 'APP-NO-PRIMEIRO-PLANO' ('modo None: o app (PID {0}) esteve em primeiro plano em {1} de {2} quadros da captura (primeiro em T={3:N3} s); None exige 0' -f $acr.Pid, $appFg.BadFrames, $appFg.TotalFrames, $appFg.FirstT) }
  # B2: depois de o primeiro plano ser confirmado, TODOS os quadros devem ter o HWND esperado.
  $afterFocus = @($allFrames | Where-Object { $_.T -ge $tFocus })
  $wrongFg = @($afterFocus | Where-Object { $_.FgHwnd -ne $script:ExpectFg })
  $results.framesAfterFocus = $afterFocus.Count; $results.framesWithWrongForeground = $wrongFg.Count
  if ($wrongFg.Count) {
    Stop-Inconclusive 'FOCO-PERDIDO-NOS-QUADROS' ("{0} de {1} quadros depois da confirmacao do primeiro plano tinham outro HWND. Esperado: {2}. Primeiro obtido: {3} (T={4:N3} s)" -f $wrongFg.Count, $afterFocus.Count, (Format-Hwnd $script:ExpectFg), (Format-Hwnd $wrongFg[0].FgHwnd), $wrongFg[0].T)
  }
  # Cobertura por quadro: quantas das 54 leituras (27 pontos x antes/depois) NAO eram a lab, e o primeiro HWND/PID de fora.
  $labH = [int64]$labHwnd
  $allFrames | ForEach-Object { $foreignIdx = @(); if ($null -ne $_.Roots) { for ($k = 0; $k -lt $_.Roots.Count; $k++) { if ([int64]$_.Roots[$k] -ne $labH) { $foreignIdx += $k } } }
    $zi = Get-ZIntruders $_ $labH $script:BdHwnd; $z1 = if ($zi.Intruders.Count) { $zi.Intruders[0] } else { $null }; $zb1 = if ($zi.Between.Count) { $zi.Between[0] } else { $null }
    [pscustomobject]@{ t = [math]::Round($_.T, 4); lab_visivel = [int]$_.Visible; z_intrusos = $(if ($zi.HasZ) { $zi.Intruders.Count } else { -1 }); z_hwnd = $(if ($z1) { $z1.Hwnd } else { '' }); z_pid = $(if ($z1) { $z1.Pid } else { '' }); z_classe = $(if ($z1) { $z1.Cls } else { '' }); z_lab_ausente = [int]$zi.LabMissing; z_entre = $(if ($zi.HasZ) { $zi.Between.Count } else { -1 }); z_entre_hwnd = $(if ($zb1) { $zb1.Hwnd } else { '' }); z_entre_pid = $(if ($zb1) { $zb1.Pid } else { '' }); z_entre_classe = $(if ($zb1) { $zb1.Cls } else { '' }); z_fundo_ausente = [int]$zi.BackdropMissing; z_fundo_acima_da_lab = [int]$zi.BackdropAboveLab; z_custo_ms = [math]::Round($_.ZMs, 3); leituras_fora_da_lab = $(if ($null -eq $_.Roots) { -1 } else { $foreignIdx.Count }); hwnd_fora = $(if ($foreignIdx.Count) { $_.Roots[$foreignIdx[0]] } else { '' }); pid_fora = $(if ($foreignIdx.Count) { $_.RootPids[$foreignIdx[0]] } else { '' }); fg_pid = $_.FgPid; fg_hwnd = $_.FgHwnd; contraste = [math]::Round($_.Contrast, 2); razao_fina = [math]::Round($_.FineRatio, 4); razao_grossa = [math]::Round($_.CoarseRatio, 4); luminancia = [math]::Round($_.Lum, 1); max_g = $_.MaxG; min_b = $_.MinB } } | Export-Csv -LiteralPath (Join-Path $OutDir 'fase2-quadros.csv') -NoTypeInformation -Encoding UTF8
  $results.framesDiscardedBeforeMainPushed = $allFrames.Count - $frames.Count
  $results.frameCount = $frames.Count
  # B1.2: a identidade da lab (HWND) em CADA quadro visivel usado para o inicio e a estabilizacao do desfoque. Fora a lab, ou
  # sem a amostragem (dado antigo), o quadro nao e confiavel: INCONCLUSIVO, nunca Aprovado nem Reprovado por desfoque.
  $cov = Test-TimelineCoverage $frames $labHwnd -BackdropHwnd $script:BdHwnd
  # Custo por quadro das duas leituras da ordem Z (Px213.SampleZ antes e depois da captura), nos quadros usados.
  $zms = @($frames | ForEach-Object { [double]$_.ZMs } | Sort-Object)
  $zCost = if ($zms.Count) { [ordered]@{ frames = $zms.Count; meanMs = [math]::Round((($zms | Measure-Object -Average).Average), 3); p95Ms = [math]::Round($zms[[int][math]::Floor(0.95 * ($zms.Count - 1))], 3); maxMs = [math]::Round($zms[-1], 3) } } else { $null }
  $results.zOrderCost = $zCost
  $results.timelineCoverage = [ordered]@{ labHwnd = ('0x{0:X}' -f $labHwnd); visibleFramesChecked = $cov.Checked; affectedFrames = $cov.AffectedFrames; unidentifiedFrames = $cov.Unidentified
    zOrderUnidentifiedFrames = $cov.ZUnidentified; labMissingFromZOrderFrames = $cov.LabMissingFrames; zOrderIntruderFrames = $cov.ZOrderFrames
    backdropHwnd = ('0x{0:X}' -f $script:BdHwnd); betweenLabAndBackdropFrames = $cov.BetweenFrames; backdropMissingFrames = $cov.BackdropMissingFrames; backdropAboveLabFrames = $cov.BackdropAboveLabFrames
    foreign = @($cov.Foreign | ForEach-Object { [ordered]@{ hwnd = ('0x{0:X}' -f $_.Hwnd); pid = $_.Pid; class = $_.Class; sources = @($_.Sources); frames = $_.Frames; firstT = [math]::Round($_.FirstT, 3); lastT = [math]::Round($_.LastT, 3) } }) }
  if ($cov.Violation) {
    $who = @($cov.Foreign | ForEach-Object { 'HWND 0x{0:X} (PID {1}, classe {2}, via {3}) em {4} quadro(s), T={5:N3}..{6:N3} s' -f $_.Hwnd, $_.Pid, $_.Class, ($_.Sources -join '+'), $_.Frames, $_.FirstT, $_.LastT }) -join '; '
    if ($cov.ZUnidentified) { $who += ' | {0} quadro(s) sem amostragem da ordem Z' -f $cov.ZUnidentified }
    if ($cov.LabMissingFrames) { $who += ' | {0} quadro(s) com a lab ausente da ordem Z (nao confiavel)' -f $cov.LabMissingFrames }
    if ($cov.BetweenFrames) { $who += ' | {0} quadro(s) com janela ENTRE a lab e o fundo' -f $cov.BetweenFrames }
    if ($cov.BackdropMissingFrames) { $who += ' | {0} quadro(s) com o fundo ausente da ordem Z' -f $cov.BackdropMissingFrames }
    if ($cov.BackdropAboveLabFrames) { $who += ' | {0} quadro(s) com o fundo ACIMA da lab' -f $cov.BackdropAboveLabFrames }
    if (-not $who) { $who = 'sem amostragem de HWND nos quadros' }
    Stop-Inconclusive 'REGIAO-COBERTA-NA-LINHA-DO-TEMPO' ('{0} de {1} quadros visiveis usados na linha do tempo (T={2:N3}..{3:N3} s) nao tinham so a lab na regiao. Esperado: HWND 0x{4:X}. Obtido: {5}' -f $cov.AffectedFrames, $cov.Checked, $cov.FirstT, $cov.LastT, $labHwnd, $who)
  }
  Add-Check 'identidade da lab (HWND) confirmada em cada quadro visivel usado na linha do tempo' ($cov.Checked -gt 0) ('{0} quadros visiveis: 54 leituras de WindowFromPoint por quadro e a ordem Z (antes e depois): lab logo acima do fundo, nada acima nem entre; custo da ordem Z {1:N3} ms/quadro (media), {2:N3} ms (maximo)' -f $cov.Checked, $(if ($zCost) { $zCost.meanMs } else { 0 }), $(if ($zCost) { $zCost.maxMs } else { 0 }))
  # Flash: janela de analise = quadros de T >= (principal enviada ao fundo + 50 ms) ate o fim da gravacao; limiar fixo
  # (verde > 100 ou azul < 60); nao ha periodo de estabilizacao: os quadros da animacao de entrada (~100-250 ms) contam.
  $flash = @($frames | Where-Object { $_.MaxG -gt 100 -or $_.MinB -lt 60 })
  $rate = if ($frames.Count -gt 1) { $frames.Count / ($frames[-1].T - $frames[0].T) } else { 0 }
  $firstVisAll = @($allFrames | Where-Object { $_.Visible }) | Select-Object -First 1
  Add-Check 'principal enviada ao fundo antes de a lab ficar visivel' ($null -ne $firstVisAll -and $firstVisAll.T -ge $ready) ('principal em T={0:N3}s; lab visivel em T={1}' -f $ready, $(if ($firstVisAll) { '{0:N3}s' -f $firstVisAll.T } else { 'nunca' }))
  Add-Check 'capturou quadros suficientes' ($frames.Count -ge 100 -and $visible.Count -ge 20) ("{0} quadros (~{1:N0}/s), {2} com a lab visivel" -f $frames.Count, $rate, $visible.Count)
  if ($frames.Count -and ($flash.Count / $frames.Count) -ge 0.8) { Stop-Inconclusive 'REGIAO-COBERTA' ('{0} de {1} quadros fora do padrao do fundo: a regiao foi coberta por outra janela (nao use o computador durante o teste)' -f $flash.Count, $frames.Count) }
  Add-Check 'nenhum quadro de flash (G > 100 ou B < 60)' ($flash.Count -eq 0) ("{0} quadros de {1}" -f $flash.Count, $frames.Count)
  if ($flash.Count) { $results.flashSample = @($flash | Select-Object -First 5 | ForEach-Object { 'T={0:N3} G={1} B={2}' -f $_.T, $_.MaxG, $_.MinB }) }

  $results.foreground = $Foreground
  $results.blurObserved = (@($ratios | Where-Object { $_ -gt 0.5 }).Count -eq 0)
  if ($Expect -eq 'Acrylic') {
    $blurred = @($ratios | Where-Object { $_ -gt 0.5 }).Count -eq 0
    Add-Criterion 'desfoque comprovado em todas as faixas (contraste <= 50% da referencia)' $blurred $ratioText
    # B1: reduzir o contraste NAO prova desfoque (uma tinta tambem reduz). A assinatura exige o que a tinta nao tem.
    $sig = Test-BlurSignature -Ratios ([double[]]$ratios) -LumRatio $lumRatio -EdgesNormal $acrProf.EdgesN -EdgesInverted $acrProf.EdgesI -ProfileNormal $acrProf.Normal -ProfileInverted $acrProf.Inverted
    $results.signature = [ordered]@{ pass = $sig.Pass; frequency = $sig.Frequency.Detail; spread = $sig.Spread.Detail; inversion = $sig.Inversion.Detail; differential = $sig.Differential.Detail }
    Add-Criterion 'assinatura (a): reducao dependente da frequencia (fina << grossa)' $sig.Frequency.Ok $sig.Frequency.Detail
    Add-Criterion 'assinatura (b): degrau abrupto espalhado por varios pixels' $sig.Spread.Ok $sig.Spread.Detail
    Add-Criterion 'assinatura (c): acompanha a inversao do fundo' $sig.Inversion.Ok $sig.Inversion.Detail
    Add-Criterion 'assinatura (d): perfil diferencial (normal - invertido)/2 tem degrau espalhado' $sig.Differential.Ok $sig.Differential.Detail
    Add-Criterion 'tinta escurece (luminancia <= 85% da referencia)' ($lumRatio -le 0.85) ('{0:P0}' -f $lumRatio)
    Add-Check 'log: acrylic solicitado com a janela já visível' ($log2 -match 'acrylic solicitado ao Tauri \(set_effects\), com a janela já visível') 'linha do app'
    Add-Check 'log: sem fallback' ($log2 -notmatch 'NÃO aplicado|falha') 'sem "NÃO aplicado" nem "falha"'
    if ($visible.Count) {
      # Desfoque que COMEÇA e SE MANTÉM até o fim (BlurTimeline.ps1). Uma queda transitória
      # de contraste que volta ao valor da referência não conta (ver test-blur-timeline.ps1).
      $onset = Get-BlurOnset $frames
      # null (nunca Infinity) quando o desfoque nao se manteve, com indicador e motivo; o limite usa Test-OnsetWithinLimit
      # porque `$null -le 0.5` e True em PowerShell.
      foreach ($kv in (New-BlurOnsetFields $onset).GetEnumerator()) { $results[$kv.Key] = $kv.Value }
      $gapText = if ($null -ne $onset) { '{0:N0} ms entre visivel e desfocada (e mantido ate o fim)' -f ($onset * 1000) } else { 'o desfoque nunca se manteve' }
      Add-Criterion 'desfoque completo ate 500 ms depois de a janela ficar visivel, e mantido' (Test-OnsetWithinLimit $onset 0.5) $gapText
      $tail = @($visible | Select-Object -Last 20)
      $tailBad = @($tail | Where-Object { -not (Test-BlurFrame $_) }).Count
      Add-Criterion 'efeito mantido ate o fim da captura (ultimos 20 quadros)' ($tailBad -eq 0) ('{0} de {1} quadros finais sem desfoque (criterio por quadro: fina <= 0,5 x grossa)' -f $tailBad, $tail.Count)
    } else { Add-Check 'janela visivel observada' $false 'nenhum quadro com a lab visivel' }
  } else {
    $none = @($ratios | Where-Object { $_ -lt 0.8 }).Count -eq 0
    Add-Check 'sem desfoque (contraste >= 80% da referencia)' $none $ratioText
    Add-Check 'log registra o motivo do fallback' ($log2 -match 'acrylic NÃO aplicado \(fallback: translucidez CSS\): .*transparência desligados') 'linha do app'
  }
  Stop-App $acr
}
catch {
  if (-not $inconclusive) { Add-Check 'execucao do teste' $false ($_.Exception.Message) }
}
finally {
  Remove-Item -LiteralPath $ModeFile -ErrorAction SilentlyContinue
  foreach ($o in $owned) { try { [void](Stop-OwnedProcess $o -MainTitle $MainTitle) } catch { Write-Host "limpeza: $($_.Exception.Message)" } }
  $left = @(Get-Process liquid-glass-windows -ErrorAction SilentlyContinue).Count
  $results.appProcessesLeft = $left
  $failed = @($results.checks | Where-Object { -not $_.ok })
  $results.status = if ($inconclusive) { 'Inconclusivo' } elseif ($failed.Count -or $left) { 'Reprovado' } else { 'Aprovado' }
  # Falhas injetadas de ordem Z: o Inconclusivo so PROVA o caso se veio da causa esperada E acusou o HWND da janela injetada.
  # Senao a prova falhou: Reprovado (exit 1), nunca um Inconclusivo que pareceria o resultado esperado.
  $expectedCause = @{ 'SobreposicaoNosPerfis' = 'REGIAO-COBERTA-NA-ASSINATURA'; 'SobreposicaoNaReferencia' = 'REGIAO-COBERTA-NA-ASSINATURA'; 'SobreposicaoNaAssinatura' = 'REGIAO-COBERTA-NA-ASSINATURA'; 'EntreLabEFundoNaAssinatura' = 'REGIAO-COBERTA-NA-ASSINATURA'; 'EntreLabEFundo' = 'REGIAO-COBERTA-NA-LINHA-DO-TEMPO' }
  if ($expectedCause.ContainsKey($Falha)) {
    $injH = if ($results.Contains('injectedWindow')) { [string]$results.injectedWindow.hwnd } else { '' }
    $gotCause = if ($results.Contains('inconclusiveCause')) { [string]$results.inconclusiveCause } else { '' }
    $accused = @()
    if ($results.Contains('zViolation')) { $accused += @($results.zViolation.above) + @($results.zViolation.between) }
    if ($results.Contains('timelineCoverage') -and $results.timelineCoverage.Contains('foreign')) { $accused += @($results.timelineCoverage.foreign | ForEach-Object { $_.hwnd }) }
    $proofOk = $inconclusive -and ($gotCause -ceq $expectedCause[$Falha]) -and [bool]$injH -and (@($accused) -contains $injH)
    # Momento da deteccao: as variantes de perfil e de referencia so provam a guarda certa se ela foi a que disparou.
    $expectedMoment = @{ 'SobreposicaoNosPerfis' = 'fase 2, imediatamente antes do perfil de borda'; 'SobreposicaoNaReferencia' = 'referencia' }
    $gotMoment = if ($results.Contains('zViolation')) { [string]$results.zViolation.moment } else { '' }
    if ($expectedMoment.ContainsKey($Falha)) { $proofOk = $proofOk -and $gotMoment.StartsWith($expectedMoment[$Falha]) }
    $results.faultProof = [ordered]@{ expectedCause = $expectedCause[$Falha]; gotCause = $gotCause; detectedAt = $(if ($results.Contains('zViolation')) { [string]$results.zViolation.moment } else { '' }); injectedHwnd = $injH; accusedHwnds = @($accused); ok = $proofOk }
    Write-Host ('PROVA DA FALHA INJETADA ({0}): causa esperada {1}, obtida {2}; HWND injetado {3} acusado: {4}' -f $Falha, $expectedCause[$Falha], $gotCause, $injH, (@($accused) -contains $injH))
    if (-not $proofOk) { $results.status = 'Reprovado'; $inconclusive = $false }
  }
  if ($Control -ne 'Nenhum') {
    $results.controlVerdict = if ($inconclusive) { 'INCONCLUSIVO' } elseif ($null -ne $sig -and -not $sig.Pass) { 'REJEITADO pela assinatura (esperado)' } elseif ($null -ne $sig) { 'APROVADO INDEVIDAMENTE: instrumento defeituoso' } else { 'sem assinatura calculada' }
    Write-Host ("CONTROLE NEGATIVO ({0}): {1}" -f $Control, $results.controlVerdict)
  }
  $results.finishedAt = (Get-Date).ToString('o')
  (ConvertTo-ResultJson $results) | Set-Content -LiteralPath (Join-Path $OutDir 'result.json') -Encoding UTF8
  Write-Host ("Resultado: {0} ({1} verificacoes, {2} falhas; processos do app restantes: {3}). Detalhes: {4}" -f $results.status, $results.checks.Count, $failed.Count, $left, $OutDir)
}
if ($Control -ne 'Nenhum') {
  if ($results.status -eq 'Inconclusivo') { exit 2 } elseif ($null -ne $sig -and -not $sig.Pass -and $results.status -eq 'Reprovado') { exit 0 } else { exit 1 }
}
if ($results.status -eq 'Aprovado') { exit 0 } elseif ($results.status -eq 'Inconclusivo') { exit 2 } else { exit 1 }
