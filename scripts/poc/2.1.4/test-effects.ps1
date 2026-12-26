<#
.SYNOPSIS
  PoC 2.1.4 - as 8 combinacoes de tonalizacao, borda e sombra sobre o Acrylic, comprovadas por pixels.

.DESCRIPTION
  Abre o app UMA vez com --glass-lab-effects e alterna os efeitos pelos botoes da propria pagina
  (UI Automation: nenhuma tecla ou clique e simulado). Em cada combinacao mede, sobre fundo claro,
  escuro e em bandas: tonalizacao, borda, sombra, contraste do texto, desfoque (limites da 2.1.3,
  sem alteracao) e a ordem Z de toda a area antes e depois de cada quadro. Um efeito LIGADO que nao
  aparece e um efeito DESLIGADO que aparece reprovam igualmente. As regras estao em EffectsChecks.ps1.

  -Controles: em vez disso, estraga uma coisa de cada vez e exige que o teste REPROVE pelo motivo certo
  (efeito ausente, efeito a mais, sem desfoque, janelas estranhas, referencia ou ordem Z invalida).

  -Expect SemTransparencia: com os efeitos de transparencia do Windows DESLIGADOS pelo desenvolvedor
  (este script nunca altera configuracoes), exige texto legivel e que NAO haja desfoque.

  Codigos de saida: 0 = Aprovado; 1 = Reprovado; 2 = Inconclusivo (ambiente nao permite o teste).
  Leva cerca de um minuto. Deixe a area (20, 20)-(840, 440) livre e nao use o computador.
#>
param(
  [string]$Exe = '',
  [string]$OutDir = '',
  [ValidateSet('Acrylic', 'SemTransparencia')] [string]$Expect = 'Acrylic',
  [switch]$Controles
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3.0
$poc = Split-Path $PSScriptRoot -Parent
Import-Module (Join-Path $poc '2.1.2\PocNative.psm1') -Force
Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
. (Join-Path $poc '2.1.3\PocPixels.ps1')
. (Join-Path $poc '2.1.3\BlurSignature.ps1')
. (Join-Path $poc '2.1.3\EvidenceJson.ps1')
. (Join-Path $PSScriptRoot 'EffectsChecks.ps1')

if (-not $Exe) { $Exe = Join-Path $PSScriptRoot '..\..\..\src-tauri\target\release\liquid-glass-windows.exe' }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
if (-not $OutDir) { $OutDir = Join-Path ([IO.Path]::GetTempPath()) ('poc214-' + (Get-Date -Format 'yyyyMMdd-HHmmss')) }
if (Test-Path -LiteralPath $OutDir) { Write-Host "a pasta de saida ja existe: $OutDir"; exit 1 }   # evidencia nunca e sobrescrita
$OutDir = (New-Item -ItemType Directory $OutDir).FullName
Set-PocLog (Join-Path $OutDir 'test.log')

$MainTitle = 'Dark Liquid Glass Windows'
$LabTitle = 'Glass Lab ' + [char]0x2014 + ' PoC 2.1.2 (experimental)'
$ShadowTitle = 'Glass Lab ' + [char]0x2014 + ' sombra (experimental)'
$PowerShellExe = Join-Path $PSHOME 'powershell.exe'
$ModeFile = Join-Path $OutDir 'modo-fundo.txt'

# Lab em (96, 96)-(736, 336). Area verificada: a da janela da sombra.
$Area = @{ X = 42; Y = 56; W = 748; H = 348 }
$RegionX = 120; $RegionW = 126; $BandY = 146, 196, 246; $BandH = 40; $StepX = 183
$EdgesN = @(Get-BackdropEdges -RegionW $RegionW -RegionX $RegionX -StepX $StepX)
$EdgesI = @(Get-BackdropEdges -RegionW $RegionW -RegionX $RegionX -StepX $StepX -Inverted)
$BorderAt = [ordered]@{
  cima = 130, 96, 300, 1; esquerda = 96, 150, 1, 100; direita = 735, 150, 1, 100; baixo = 130, 335, 300, 1
}
$ShadowAt = @(
  foreach ($d in 1, 10, 30, 50) { , @('baixo', $d, 300, (335 + $d), 200, 1) }
  foreach ($d in 1, 10, 30) { , @('esquerda', $d, (96 - $d), 200, 1, 40); , @('direita', $d, (735 + $d), 200, 1, 40) }
  foreach ($d in 1, 10) { , @('cima', $d, 300, (96 - $d), 200, 1) }
)
$TextAt = [ordered]@{ titulo = 482, 122, 75, 22; intensidade = 482, 188, 66, 18; estado = 632, 156, 40, 18; rodape = 482, 296, 85, 18 }
$Backgrounds = [ordered]@{ claro = 245.0; escuro = 24.0 }

$results = [ordered]@{
  startedAt = (Get-Date).ToString('o'); mode = $(if ($Controles) { 'Controles' } else { $Expect }); exe = $Exe
  exeSha256 = (Get-FileHash -LiteralPath $Exe -Algorithm SHA256).Hash; limits = $FxLimits; blurLimits = $SigLimits; checks = @()
}
$owned = New-Object System.Collections.Generic.List[object]
$inconclusive = $false
$script:Failures = New-Object System.Collections.Generic.List[object]   # falhas da combinacao em curso
$script:Untinted = @{}      # nivel do vidro sem efeitos, por fundo
$script:OrderFault = $false # so -Controles liga: a leitura ANTES de cada quadro acontece com o fundo acima da lab
$script:Lab = $null; $script:AppPid = [uint32]0; $script:BdHwnd = [int64]0

function Add-Check([string]$Name, [bool]$Ok, [string]$Detail) {
  $script:results.checks += [ordered]@{ name = $Name; ok = $Ok; detail = $Detail }
  Write-Host ('  [{0}] {1} - {2}' -f $(if ($Ok) { 'OK ' } else { 'ERRO' }), $Name, $Detail)
}
function Stop-Inconclusive([string]$Reason) { $script:inconclusive = $true; $script:results.inconclusiveReason = $Reason; throw "INCONCLUSIVO: $Reason" }
function Add-Failure([string]$Code, [string]$Detail, [int64]$Hwnd = 0) { $script:Failures.Add([pscustomobject]@{ Code = $Code; Detail = $Detail; Hwnd = $Hwnd }) }
function Read-RegNumber([string]$Path, [string]$Name) { try { [int64]"$((Get-ItemProperty -LiteralPath $Path -Name $Name -ErrorAction Stop).$Name)" } catch { $null } }

function Set-Backdrop([string]$Mode) {
  for ($try = 1; ; $try++) {
    try {
      $fs = [IO.File]::Open($ModeFile, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]::ReadWrite)
      try { $b = [Text.Encoding]::ASCII.GetBytes($Mode); $fs.Write($b, 0, $b.Length) } finally { $fs.Dispose() }
      break
    } catch { if ($try -ge 20) { throw }; Start-Sleep -Milliseconds 25 }
  }
  Start-Sleep -Milliseconds 500
}

function Read-Stack {
  $z = @([Px213]::SampleZ($Area.X, $Area.Y, $Area.X + $Area.W, $Area.Y + $Area.H) | ForEach-Object {
      [pscustomobject]@{ Hwnd = $_.Hwnd; Pid = $_.Pid; Cls = $_.Cls; Title = [Px213]::TitleOf([IntPtr]$_.Hwnd); Owner = [Win214]::OwnerOf($_.Hwnd) } })
  Test-EffectsStack $z ([int64]$script:Lab.Hwnd) $script:BdHwnd $script:AppPid $ShadowTitle
}
# Um quadro so vale com a ordem Z conferida antes E depois dele.
function Get-Frame([string]$Moment, [bool]$WantShadow) {
  foreach ($when in 'antes', 'depois') {
    if ($when -eq 'depois') { [void][Px213]::DwmFlush(); $f = New-Object Frame214 $Area.X, $Area.Y, $Area.W, $Area.H }
    $fault = $script:OrderFault -and $when -eq 'antes'
    if ($fault) { [void][Px213]::SetWindowPos([IntPtr]$script:Lab.Hwnd, [IntPtr]$script:BdHwnd, 0, 0, 0, 0, 0x13) }
    $s = Read-Stack
    # Desfeito antes da captura: os pixels ficam certos e so a ordem Z acusa o defeito.
    if ($fault) { [void][Px213]::SetWindowPos([IntPtr]$script:BdHwnd, [IntPtr]$script:Lab.Hwnd, 0, 0, 0, 0, 0x13); Start-Sleep -Milliseconds 300 }
    foreach ($e in $s.Foreign) { Add-Failure 'JANELA-ESTRANHA' ("{0}, {1}: HWND 0x{2:X}, PID {3}, classe {4}, titulo '{5}', dona 0x{6:X}" -f $Moment, $when, $e.Hwnd, $e.Pid, $e.Cls, $e.Title, $e.Owner) $e.Hwnd }
    if (-not $s.Order) { Add-Failure 'ORDEM-Z' "$Moment, ${when}: a lab nao esta acima do fundo de teste" }
    if (($s.Shadow -ne 0) -ne $WantShadow) { Add-Failure 'SOMBRA' ("$Moment, ${when}: janela da sombra " + $(if ($WantShadow) { 'ausente' } else { 'presente com a sombra desligada' })) }
  }
  $f
}
function Test-Level([string]$Code, [string]$What, [double]$Got, [double]$Want, [double]$Tol) {
  if ([math]::Abs($Got - $Want) -gt $Tol) { Add-Failure $Code ('{0}: medido {1:N0}, esperado {2:N1} (+-{3})' -f $What, $Got, $Want, $Tol) }
}

# Mede a combinacao que esta na tela contra a combinacao ESPERADA. Devolve os numeros; as falhas vao para $Failures.
function Measure-Combination($Want, [double]$TintStrength = 0.65, [switch]$LevelsOnly, [string]$ShotName = '') {
  $data = [ordered]@{}; $seen = @{ TONALIZACAO = $false; BORDA = $false; SOMBRA = $false }
  foreach ($bg in $Backgrounds.Keys) {
    $u = $Backgrounds[$bg]
    Set-Backdrop $bg
    $f = Get-Frame "fundo $bg" $Want.shadow
    if ($ShotName) { $f.Save((Join-Path $OutDir "$ShotName-$bg.png")) }
    $glass = $f.Median(120, 150, 100, 100)[0]
    $row = [ordered]@{ vidro = $glass; borda = [ordered]@{}; sombra = [ordered]@{}; texto = [ordered]@{} }

    # Tonalizacao: contra o vidro medido sem efeitos, no mesmo fundo.
    if ($script:Untinted.ContainsKey($bg)) {
      $base = $script:Untinted[$bg]
      $tinted = $base * (1 - $TintStrength) + $FxLimits.TintColor * $TintStrength
      Test-Level 'TONALIZACAO' "vidro no fundo $bg" $glass $(if ($Want.tint) { $tinted } else { $base }) $FxLimits.LevelTol
      if ([math]::Abs($base - $tinted) -ge $FxLimits.MinDelta) { $seen.TONALIZACAO = $true }
    }
    # Borda: contra o vidro ao lado.
    foreach ($side in $BorderAt.Keys) {
      $r = $BorderAt[$side]; $got = $f.Median($r[0], $r[1], $r[2], $r[3])[0]; $row.borda[$side] = $got
      $lit = Get-BorderLevel $glass $side
      Test-Level 'BORDA' "$side, fundo $bg" $got $(if ($Want.border) { $lit } else { $glass }) $FxLimits.LevelTol
      if ($lit - $glass -ge $FxLimits.MinDelta) { $seen.BORDA = $true }
    }
    # Sombra: perfil de 0 14px 36px, preto a 45%.
    foreach ($p in $ShadowAt) {
      $side, $d, $x, $y, $w, $h = $p; $got = $f.Median($x, $y, $w, $h)[0]; $row.sombra["$side $d"] = $got
      $dark = Get-ShadowLevel $u $side $d
      if ($Want.shadow) { Test-Level 'SOMBRA' "$side a $d px, fundo $bg" $got $dark $(if ($bg -eq 'claro') { $FxLimits.ShadowTolLight } else { $FxLimits.ShadowTolDark }) }
      else { Test-Level 'SOMBRA' "$side a $d px, fundo $bg" $got $u $FxLimits.ShadowOffTol }
      if ($u - $dark -ge $FxLimits.MinDelta) { $seen.SOMBRA = $true }
    }
    foreach ($t in $TextAt.Keys) {
      $r = $TextAt[$t]; $c = $f.TextContrast($r[0], $r[1], $r[2], $r[3]); $row.texto[$t] = [math]::Round($c, 1)
      if ($c -lt $FxLimits.TextMin) { Add-Failure 'TEXTO' ("$t, fundo ${bg}: contraste {0:N1} (minimo {1})" -f $c, $FxLimits.TextMin) }
    }
    $data[$bg] = $row
  }
  # Guarda do instrumento: cada efeito precisa ser distinguivel em ao menos uma medida, senao "OK" nao prova nada.
  foreach ($k in @($seen.Keys)) { if (-not $seen[$k] -and -not ($k -eq 'TONALIZACAO' -and $script:Untinted.Count -eq 0)) { Add-Failure $k 'nenhuma medida distingue ligado de desligado' } }
  if ($LevelsOnly) { return $data }

  # Desfoque: medidas e limites da 2.1.3.
  Set-Backdrop 'normal'
  $f = Get-Frame 'bandas' $Want.shadow
  $ratios = [double[]]@(0..2 | ForEach-Object { $f.Contrast($RegionX, $BandY[$_], $RegionW, $BandH) / $script:RefContrast[$_] })
  $prof = @{}
  foreach ($m in 'step', 'step-inverted') { Set-Backdrop $m; $prof[$m] = [double[]](Get-Frame "degrau ($m)" $Want.shadow).Columns($RegionX, $BandY[2], $RegionW, $BandH) }
  $sig = Test-BlurSignature -Ratios $ratios -LumRatio 1 -EdgesNormal @(Get-EdgeMetrics $prof['step'] $EdgesN) -EdgesInverted @(Get-EdgeMetrics $prof['step-inverted'] $EdgesI) -ProfileNormal $prof['step'] -ProfileInverted $prof['step-inverted']
  $worst = ($ratios | Measure-Object -Maximum).Maximum
  $data.desfoque = [ordered]@{ razoes = @($ratios | ForEach-Object { [math]::Round($_, 4) }); assinatura = $sig.Pass; diferencial = $sig.Differential.Detail }
  if ($Expect -eq 'Acrylic') {
    if ($worst -gt $FxLimits.BlurContrastMax) { Add-Failure 'DESFOQUE' ('contraste {0:P0} do original (maximo {1:P0})' -f $worst, $FxLimits.BlurContrastMax) }
    if (-not $sig.Pass) { Add-Failure 'DESFOQUE' $sig.Reason }
  } elseif ($ratios[2] -le 0 -or $ratios[0] / $ratios[2] -lt 0.8) {
    # Sem transparencia o fundo aparece nitido: tinta reduz fina e grossa na MESMA proporcao.
    Add-Failure 'DESFOQUE' ('ha desfoque com a transparencia desligada: fina/grossa {0:N2}' -f $(if ($ratios[2] -gt 0) { $ratios[0] / $ratios[2] } else { 0 }))
  }
  $data
}

# Referencia das bandas, com o fundo sozinho. Esperado: 255/2, 255/6 e 255/16 (+-25%, como na 2.1.3).
# Devolve o motivo de ela nao valer, ou ''.
function Measure-BandReference {
  $top = @(foreach ($when in 'antes', 'depois') {
      if ($when -eq 'depois') { [void][Px213]::DwmFlush(); $f = New-Object Frame214 $Area.X, $Area.Y, $Area.W, $Area.H }
      $z = @([Px213]::SampleZ($Area.X, $Area.Y, $Area.X + $Area.W, $Area.Y + $Area.H)); if ($z.Count) { $z[0].Hwnd } else { 0 }
    })
  $script:RefContrast = @(0..2 | ForEach-Object { $f.Contrast($RegionX, $BandY[$_], $RegionW, $BandH) })
  if (@($top | Where-Object { $_ -ne $script:BdHwnd }).Count) { return 'ORDEM-Z: o fundo de teste nao esta por cima (antes 0x{0:X}, depois 0x{1:X})' -f $top[0], $top[1] }
  for ($i = 0; $i -lt 3; $i++) { $q = $script:RefContrast[$i] / (127.5, 42.5, 15.9)[$i]; if ($q -lt 0.75 -or $q -gt 1.25) { return "bandas fora do esperado: $($script:RefContrast -join ' / ')" } }
  ''
}
# Nivel do vidro sem efeitos: base da tonalizacao em todas as combinacoes. Devolve $false, com as causas em
# $Failures, se QUALQUER verificacao da medicao falhar: nesse caso nao ha base para medir o resto.
function Measure-UntintedReference {
  $script:Failures.Clear(); $script:Untinted = @{}
  $base = Measure-Combination (New-Combo $false $false $false) -LevelsOnly
  if ($script:Failures.Count) { return $false }
  foreach ($bg in $Backgrounds.Keys) { $script:Untinted[$bg] = [double]$base[$bg].vidro }
  $true
}
# Intensidade: so a tonalizacao ligada, com o controle deslizante em $Percent.
function Measure-Strength([int]$Percent) {
  $script:Ui.slider.SetValue($Percent); Start-Sleep -Milliseconds 300; $script:Failures.Clear()
  $data = Measure-Combination (New-Combo $true $false $false) -TintStrength ($Percent / 100) -LevelsOnly
  [pscustomobject]@{ Data = $data; Bad = @(Select-StrengthFailures $script:Failures $Percent) }
}

function Get-Name($c) { $n = @(foreach ($k in 'tint', 'border', 'shadow') { if ($c.$k) { @{ tint = 'tonalizacao'; border = 'borda'; shadow = 'sombra' }[$k] } }); if ($n.Count) { $n -join '+' } else { 'nenhum' } }
function New-Combo([bool]$t, [bool]$b, [bool]$s) { [pscustomobject]@{ tint = $t; border = $b; shadow = $s } }

# --- controles reais da pagina, por UI Automation ---
$script:Ui = @{}
function Connect-Controls {
  $root = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]$script:Lab.Hwnd)
  $find = @{ tint = '^Tonaliza'; border = '^Borda$'; shadow = '^Sombra$' }; $sw = [Diagnostics.Stopwatch]::StartNew()
  while ($true) {
    $all = @($root.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition)); $script:Ui = @{}
    foreach ($e in $all) {
      if ($e.Current.ControlType -eq [Windows.Automation.ControlType]::Slider) { $script:Ui.slider = $e.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern) }
      elseif ($e.Current.ControlType -eq [Windows.Automation.ControlType]::Button) { foreach ($k in $find.Keys) { if ($e.Current.Name -match $find[$k]) { $script:Ui[$k] = $e.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern) } } }
    }
    if ($script:Ui.Count -eq 4) { return }
    if ($sw.Elapsed.TotalSeconds -gt 15) { throw 'controles da pagina nao encontrados por UI Automation' }
    Start-Sleep -Milliseconds 200
  }
}
function Get-Toggle([string]$k) { $script:Ui[$k].Current.ToggleState -eq [Windows.Automation.ToggleState]::On }
function Set-Combination($Want) {
  foreach ($k in 'tint', 'border', 'shadow') {
    if ((Get-Toggle $k) -ne $Want.$k) {
      $script:Ui[$k].Toggle(); $sw = [Diagnostics.Stopwatch]::StartNew()
      while ((Get-Toggle $k) -ne $Want.$k) { if ($sw.Elapsed.TotalSeconds -gt 10) { throw "o controle '$k' nao mudou para $($Want.$k)" }; Start-Sleep -Milliseconds 50 }
    }
  }
  # A janela da sombra ainda precisa carregar a pagina dela.
  if ($Want.shadow) { $sw = [Diagnostics.Stopwatch]::StartNew(); while ((Read-Stack).Shadow -eq 0 -and $sw.Elapsed.TotalSeconds -lt 5) { Start-Sleep -Milliseconds 100 }; if ($sw.ElapsedMilliseconds -gt 50) { Start-Sleep -Milliseconds 900 } }
}

# Aciona o botao da sombra e devolve o HWND da sombra (ou 0) lido assim que a pagina mostra o novo estado.
function Switch-Shadow([bool]$On) {
  $script:Ui.shadow.Toggle(); $sw = [Diagnostics.Stopwatch]::StartNew()
  while ((Get-Toggle 'shadow') -ne $On) { if ($sw.Elapsed.TotalSeconds -gt 10) { throw "a sombra nao mudou para $On" } }
  [int64][Px213]::FindTitle($ShadowTitle)
}

function Start-Lab([string[]]$AppArgs, [string]$Effects, [string]$LogName) {
  if ($Effects) { $env:GLASS_LAB_EFFECTS = $Effects }
  try { $app = Start-OwnedProcess -FilePath $Exe -ArgumentList $AppArgs -Label 'app' -OutputPath (Join-Path $OutDir $LogName) } finally { Remove-Item Env:\GLASS_LAB_EFFECTS -ErrorAction SilentlyContinue }
  $owned.Add($app); $script:AppPid = [uint32]$app.Pid
  $push = New-Object MainPusher213 $script:AppPid, $MainTitle; $push.Start()   # a principal nasce por cima da lab
  $script:Lab = Find-OwnedWindow -Owner $app -Title $LabTitle -TimeoutSec 20
  foreach ($h in $script:BdHwnd, $script:Lab.Hwnd) { [void][Px213]::SetWindowPos([IntPtr]$h, [IntPtr]::Zero, 0, 0, 0, 0, 0x13) }
  [void][Px213]::Activate([IntPtr]$script:Lab.Hwnd)
  Start-Sleep -Milliseconds 2000
  $push.Stop()
  $app
}
function Read-AppLog([string]$LogName) {
  $fs = [IO.File]::Open((Join-Path $OutDir $LogName), [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
  try { (New-Object IO.StreamReader($fs, [Text.Encoding]::UTF8)).ReadToEnd() } finally { $fs.Dispose() }
}

# Controle negativo: a medicao DEVE falhar com $Code (e acusar $Hwnd, se dado). Sem outras falhas quando $Only.
function Assert-Rejected([string]$Name, $Want, [string]$Code, [int64]$Hwnd = 0, [switch]$Only) {
  $script:Failures.Clear()
  $null = Measure-Combination $Want
  $codes = @($script:Failures | ForEach-Object { $_.Code } | Sort-Object -Unique)
  $ok = (Test-RejectionCodes $codes $Code -Only:$Only) -and ($Hwnd -eq 0 -or @($script:Failures | Where-Object { $_.Code -eq $Code -and $_.Hwnd -eq $Hwnd }).Count -gt 0)
  $first = @($script:Failures | Where-Object { $_.Code -eq $Code -and ($Hwnd -eq 0 -or $_.Hwnd -eq $Hwnd) } | Select-Object -First 1 | ForEach-Object { $_.Detail })
  Add-Check "controle reprovado: $Name" $ok ("esperado $Code; causas: $($codes -join ', '); " + ($first -join ''))
}
# O mesmo para as medicoes que devolvem as causas: exige EXATAMENTE $Code.
function Assert-Causes([string]$Name, $Causes, [string]$Code) {
  $codes = @($Causes | Where-Object { $null -ne $_ } | ForEach-Object { $_.Code } | Sort-Object -Unique)
  Add-Check "controle reprovado: $Name" (Test-RejectionCodes $codes $Code -Only) ("esperado $Code; causas: $($codes -join ', ')")
}
function Start-Intruder([string]$Script, [string[]]$Extra) {
  $ready = Join-Path $OutDir ([IO.Path]::GetFileNameWithoutExtension($Script) + '.hwnd')
  $p = Start-OwnedProcess -FilePath $PowerShellExe -Label 'intrusa' -NoWindow -ArgumentList (@('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $Script, '-ReadyFile', $ready) + $Extra)
  $owned.Add($p); $sw = [Diagnostics.Stopwatch]::StartNew()
  while (-not (Test-Path -LiteralPath $ready)) { if ($sw.Elapsed.TotalSeconds -gt 20) { throw "a janela intrusa nao apareceu: $Script" }; Start-Sleep -Milliseconds 50 }
  Start-Sleep -Milliseconds 200
  [pscustomobject]@{ Process = $p; Hwnd = [Convert]::ToInt64((Get-Content -LiteralPath $ready -Raw).Trim(), 16) }
}

try {
  Write-Host "PoC 2.1.4 - $($results.mode); saida em $OutDir"
  if (@(Get-Process liquid-glass-windows -ErrorAction SilentlyContinue).Count) { Stop-Inconclusive 'ha uma instancia do app aberta; o teste nao encerra processos que nao iniciou' }
  $results.build = Read-RegNumber 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' 'CurrentBuildNumber'
  $results.enableTransparency = Read-RegNumber 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' 'EnableTransparency'
  $results.translucentTB = [bool]@(Get-Process TranslucentTB -ErrorAction SilentlyContinue).Count
  Write-Host "  build=$($results.build) EnableTransparency=$($results.enableTransparency) TranslucentTB=$($results.translucentTB)"
  if ($results.build -ne 19045) { Stop-Inconclusive "o teste vale para o Windows 10 22H2 (19045); build atual: $($results.build)" }
  $needed = [int]($Expect -eq 'Acrylic')
  if ($results.enableTransparency -ne $needed) { Stop-Inconclusive "EnableTransparency precisa ser $needed (Configuracoes > Personalizacao > Cores > Efeitos de transparencia); atual: $($results.enableTransparency)" }

  Set-Backdrop 'normal'
  $bd = Start-OwnedProcess -FilePath $PowerShellExe -Label 'fundo' -NoWindow -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'backdrop-effects.ps1'), '-ModeFile', $ModeFile)
  $owned.Add($bd)
  $script:BdHwnd = [int64](Find-OwnedWindow -Owner $bd -Title 'PoC 2.1.4 - fundo de teste' -TimeoutSec 20).Hwnd
  [void][Px213]::SetWindowPos([IntPtr]$script:BdHwnd, [IntPtr]::Zero, 0, 0, 0, 0, 0x13); [void][Px213]::Activate([IntPtr]$script:BdHwnd); Start-Sleep -Milliseconds 600
  $why = Measure-BandReference; $results.reference = $script:RefContrast
  if ($why) { Stop-Inconclusive "referencia das bandas invalida: $why" }

  $none = New-Combo $false $false $false; $all = New-Combo $true $true $true
  $app = Start-Lab @('--glass-lab-effects') 'none' 'app.log'
  Connect-Controls

  if (-not (Measure-UntintedReference)) { throw 'referencia sem efeitos invalida: ' + (@($script:Failures | Select-Object -First 6 | ForEach-Object { "$($_.Code): $($_.Detail)" }) -join ' | ') }
  $results.untinted = $script:Untinted
  Add-Check 'sem efeitos, o vidro quase nao escurece (claro >= 85% do fundo)' ($script:Untinted.claro -ge 0.85 * $Backgrounds.claro) ('vidro {0} sobre {1}' -f $script:Untinted.claro, $Backgrounds.claro)

  if (-not $Controles) {
    $results.combinations = [ordered]@{}
    # Um controle muda por vez, passando por todas as 8.
    foreach ($c in @((0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (0, 1, 1), (1, 1, 1), (1, 0, 1), (0, 0, 1))) {
      $want = New-Combo $c[0] $c[1] $c[2]; $name = Get-Name $want
      Set-Combination $want; $script:Failures.Clear()
      $results.combinations[$name] = Measure-Combination $want -ShotName ($name -replace '\+', '_')
      $d = $results.combinations[$name]
      Add-Check "combinacao $name" ($script:Failures.Count -eq 0) $(if ($script:Failures.Count) { (@($script:Failures | Select-Object -First 6 | ForEach-Object { "$($_.Code): $($_.Detail)" }) -join ' | ') + $(if ($script:Failures.Count -gt 6) { " (+$($script:Failures.Count - 6))" }) } else {
          'vidro {0}/{1}, borda no topo {2}/{3}, sombra 1 px abaixo {4}/{5} (claro/escuro); desfoque {6}' -f $d.claro.vidro, $d.escuro.vidro, $d.claro.borda.cima, $d.escuro.borda.cima, $d.claro.sombra['baixo 1'], $d.escuro.sombra['baixo 1'], (($d.desfoque.razoes | ForEach-Object { '{0:P0}' -f $_ }) -join ' ') })
    }
    # Intensidade: o controle deslizante muda o vidro na proporcao pedida.
    Set-Combination (New-Combo $true $false $false)
    foreach ($p in 0, 30, 100) {
      $m = Measure-Strength $p
      Add-Check "intensidade $p%" ($m.Bad.Count -eq 0) $(if ($m.Bad.Count) { @($m.Bad | ForEach-Object { "$($_.Code): $($_.Detail)" }) -join ' | ' } else { 'vidro {0}/{1} (claro/escuro)' -f $m.Data.claro.vidro, $m.Data.escuro.vidro })
    }
    # Desligar e religar rapido: 'Desligada' na pagina exige a janela ja destruida; 'Ligada', uma janela nova que fica.
    Set-Combination (New-Combo $false $false $true); $bad = @()
    foreach ($i in 1..10) {
      $old = [int64][Px213]::FindTitle($ShadowTitle); $seenOff = Switch-Shadow $false; $new = Switch-Shadow $true
      if ($old -eq 0 -or $seenOff -ne 0 -or $new -eq 0) { $bad += 'ciclo {0}: antes 0x{1:X}, desligada 0x{2:X}, religada 0x{3:X}' -f $i, $old, $seenOff, $new }
    }
    Start-Sleep -Milliseconds 500; if ([Px213]::FindTitle($ShadowTitle) -eq [IntPtr]::Zero) { $bad += 'a sombra religada sumiu' }
    Add-Check 'desligar e religar a sombra rapido, 10 vezes' ($bad.Count -eq 0) $(if ($bad.Count) { $bad -join ' | ' } else { 'desligada: janela ausente; religada: janela presente' })
    $log = Read-AppLog 'app.log'
    if ($Expect -eq 'Acrylic') { Add-Check 'log: Acrylic aplicado, sem fallback nem falha' ($log -match 'acrylic solicitado ao Tauri \(set_effects\)' -and $log -notmatch ('N' + [char]0xC3 + 'O aplicado|falha')) 'linha do app' }
    else { Add-Check 'log: Acrylic recusado por causa da transparencia' ($log -match ('acrylic N' + [char]0xC3 + 'O aplicado \(fallback')) 'linha do app' }
    # A sombra nao pode sobreviver a lab (WM_CLOSE: o mesmo pedido do Alt+F4). A principal continua.
    Set-Combination $all
    $z = Read-Stack; $shadow = $z.Shadow; $closed = Close-OwnedWindow -Window $script:Lab -TimeoutSec 10; Start-Sleep -Milliseconds 500
    Add-Check 'fechar so a lab fecha a sombra e mantem a principal' ($closed -and $z.Order -and $shadow -ne 0 -and [Px213]::FindTitle($ShadowTitle) -eq [IntPtr]::Zero -and [Px213]::TitleVisible($MainTitle)) ('sombra era 0x{0:X}' -f $shadow)
    [void](Stop-OwnedProcess $app -MainTitle $MainTitle)
  } else {
    # 1. Cada efeito ausente, com os outros dois ligados: so a causa certa pode aparecer.
    Set-Combination (New-Combo $false $true $true); Assert-Rejected 'tonalizacao ausente' $all 'TONALIZACAO' -Only
    Set-Combination (New-Combo $true $false $true); Assert-Rejected 'borda ausente' $all 'BORDA' -Only
    Set-Combination (New-Combo $true $true $false); Assert-Rejected 'sombra ausente' $all 'SOMBRA' -Only
    # 2. Efeito a mais.
    Set-Combination $all; Assert-Rejected 'sombra presente quando deveria estar desligada' (New-Combo $true $true $false) 'SOMBRA' -Only
    # 3. Ordem Z invalida em cada tipo de medicao, com os pixels certos: so ORDEM-Z pode aparecer.
    $script:OrderFault = $true
    Set-Combination $none; Assert-Rejected 'ordem Z invalida em uma combinacao' $none 'ORDEM-Z' -Only
    $saved = $script:Untinted
    $valid = Measure-UntintedReference; Assert-Causes 'ordem Z invalida na referencia sem efeitos' $(if (-not $valid) { $script:Failures }) 'ORDEM-Z'
    $script:Untinted = $saved
    Set-Combination (New-Combo $true $false $false); Assert-Causes 'ordem Z invalida na intensidade' (Measure-Strength 65).Bad 'ORDEM-Z'
    $script:OrderFault = $false
    # 4. Referencia invalida: um efeito ligado na referencia sem efeitos; a lab na frente da referencia das bandas.
    Set-Combination (New-Combo $false $true $false)
    $valid = Measure-UntintedReference; Assert-Causes 'referencia sem efeitos com a borda ligada' $(if (-not $valid) { $script:Failures }) 'BORDA'
    $script:Untinted = $saved
    $savedRef = $script:RefContrast; Set-Backdrop 'normal'; $why = Measure-BandReference; $script:RefContrast = $savedRef
    Add-Check 'controle reprovado: referencia das bandas com a lab na frente' ($why -like 'ORDEM-Z*') "causa: $why"
    Set-Combination $all
    # 5. Janelas estranhas, com tudo ligado (a sombra legitima tambem esta la).
    $w = Start-Intruder (Join-Path $poc '2.1.3\cover-window.ps1') @('-ClickThrough', '-Solid', 'Black', '-Opacity', '0.01', '-ShowMs', '60000')
    Assert-Rejected 'janela estranha que ignora o mouse' $all 'JANELA-ESTRANHA' $w.Hwnd; [void](Stop-OwnedProcess $w.Process)
    $w = Start-Intruder (Join-Path $PSScriptRoot 'shadow-impostor.ps1') @()
    Assert-Rejected 'impostora com o titulo e o lugar da sombra' $all 'JANELA-ESTRANHA' $w.Hwnd; [void](Stop-OwnedProcess $w.Process)
    $main = Find-OwnedWindow -Owner $app -Title $MainTitle -TimeoutSec 5
    [void][Px213]::SetWindowPos([IntPtr]$main.Hwnd, [IntPtr](-1), 0, 0, 0, 0, 0x13)
    Assert-Rejected 'janela principal do proprio app por cima' $all 'JANELA-ESTRANHA' ([int64]$main.Hwnd)
    [void][Px213]::SetWindowPos([IntPtr]$main.Hwnd, [IntPtr](-2), 0, 0, 0, 0, 0x13)
    $z = Read-Stack; $shadow = $z.Shadow; [void](Stop-OwnedProcess $app -MainTitle $MainTitle)
    Add-Check 'fechar a principal fecha a lab e a sombra' ($z.Order -and $shadow -ne 0 -and [Px213]::FindTitle($ShadowTitle) -eq [IntPtr]::Zero -and [Px213]::FindTitle($LabTitle) -eq [IntPtr]::Zero) ('sombra era 0x{0:X}' -f $shadow)
    # 6. Sem Acrylic: a janela so transparente (--glass-lab) nao pode passar por vidro.
    $app = Start-Lab @('--glass-lab') '' 'app-sem-acrylic.log'
    Assert-Rejected 'Acrylic ausente' $none 'DESFOQUE'
  }
} catch {
  if (-not $inconclusive) { Add-Check 'execucao do teste' $false "$($_.Exception.Message) (linha $($_.InvocationInfo.ScriptLineNumber))" } else { Write-Host "  $($_.Exception.Message)" }
} finally {
  foreach ($o in $owned) { try { [void](Stop-OwnedProcess $o -MainTitle $MainTitle) } catch { Add-Check 'limpeza' $false $_.Exception.Message } }
  $results.appProcessesLeft = @(Get-Process liquid-glass-windows -ErrorAction SilentlyContinue).Count
  $failed = @($results.checks | Where-Object { -not $_.ok }).Count
  $results.status = if ($inconclusive) { 'Inconclusivo' } elseif ($failed -or $results.appProcessesLeft) { 'Reprovado' } else { 'Aprovado' }
  $results.finishedAt = (Get-Date).ToString('o')
  ConvertTo-ResultJson $results | Set-Content -LiteralPath (Join-Path $OutDir 'result.json') -Encoding UTF8
  Write-Host "$($results.status): $(@($results.checks).Count - $failed) de $(@($results.checks).Count) verificacoes; $OutDir\result.json"
}
exit @{ Aprovado = 0; Reprovado = 1; Inconclusivo = 2 }[$results.status]
