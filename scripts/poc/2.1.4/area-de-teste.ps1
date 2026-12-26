<#
.SYNOPSIS
  PoC 2.1.4 - area de teste manual: abre a Glass Lab com os efeitos sobre um fundo que voce escolhe.

.DESCRIPTION
  Neste terminal: 1 = fundo claro, 2 = fundo escuro, 3 = listras (mostram o desfoque), Q = fechar tudo.
  Os efeitos sao ligados e desligados na propria janela. Fecha sozinho se voce fechar a lab ou o app.
  Nao altera configuracoes do Windows.
#>
param([string]$Exe = '')
$ErrorActionPreference = 'Stop'
$poc = Split-Path $PSScriptRoot -Parent
Import-Module (Join-Path $poc '2.1.2\PocNative.psm1') -Force
Add-Type -AssemblyName System.Drawing
. (Join-Path $poc '2.1.3\PocPixels.ps1')
if (-not $Exe) { $Exe = Join-Path $PSScriptRoot '..\..\..\src-tauri\target\release\liquid-glass-windows.exe' }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
if (@(Get-Process liquid-glass-windows -ErrorAction SilentlyContinue).Count) { Write-Host 'O app ja esta aberto. Feche-o e tente de novo.'; exit 1 }
$MainTitle = 'Dark Liquid Glass Windows'
$modeFile = Join-Path ([IO.Path]::GetTempPath()) ("poc214-area-$PID.txt")
$owned = @(); $push = $null
try {
  [IO.File]::WriteAllText($modeFile, 'claro')
  $bd = Start-OwnedProcess -FilePath (Join-Path $PSHOME 'powershell.exe') -Label 'fundo' -NoWindow -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'backdrop-effects.ps1'), '-ModeFile', $modeFile); $owned += $bd
  $back = [IntPtr](Find-OwnedWindow -Owner $bd -Title 'PoC 2.1.4 - fundo de teste' -TimeoutSec 20).Hwnd
  $app = Start-OwnedProcess -FilePath $Exe -ArgumentList @('--glass-lab-effects') -Label 'app'; $owned += $app
  $push = New-Object MainPusher213 ([uint32]$app.Pid), $MainTitle; $push.Start()
  $lab = [IntPtr](Find-OwnedWindow -Owner $app -Title ('Glass Lab ' + [char]0x2014 + ' PoC 2.1.2 (experimental)') -TimeoutSec 20).Hwnd
  [void][Px213]::Activate($lab); Start-Sleep -Milliseconds 1500; $push.Stop()
  Write-Host "`nArea de teste aberta no canto superior esquerdo da tela.`n  1 = fundo claro   2 = fundo escuro   3 = listras   Q = fechar tudo`n"
  while ([Px213]::IsVisible($lab)) {
    [void][Px213]::SetWindowPos($back, $lab, 0, 0, 0, 0, 0x13)   # fundo sempre logo abaixo da lab, sem tomar o foco
    if ([Console]::KeyAvailable) {
      $mode = switch ([Console]::ReadKey($true).KeyChar) { '1' { 'claro' } '2' { 'escuro' } '3' { 'normal' } 'q' { 'fim' } default { '' } }
      if ($mode -eq 'fim') { break }
      if ($mode) { [IO.File]::WriteAllText($modeFile, $mode) }
    }
    Start-Sleep -Milliseconds 100
  }
} finally {
  if ($push) { $push.Stop() }
  foreach ($o in $owned) { try { [void](Stop-OwnedProcess $o -MainTitle $MainTitle) } catch { Write-Host "limpeza: $($_.Exception.Message)" } }
  Remove-Item -LiteralPath $modeFile -ErrorAction SilentlyContinue
}
