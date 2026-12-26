<#
.SYNOPSIS
  PoC 2.1.4 - CPU, RAM e GPU dos efeitos, com o executor APROVADO da 2.1.2 (run-baseline.ps1, cenario C) sem altera-lo.

.DESCRIPTION
  Tres condicoes, todas com o Acrylic ligado:
    nenhum      os tres efeitos desligados;
    sem-sombra  tonalizacao e borda;
    tudo        tonalizacao, borda e sombra.
  A diferenca entre "tudo" e "sem-sombra" isola a sombra (a segunda janela).
  Cada uma em repouso e com a CPU em 100% (cpu-load.ps1). As repeticoes seguem ordem espelhada
  (1 2 3 3 2 1), para que uma deriva da maquina nao pareca custo de um efeito.

  Durante cada coleta, a cada 3 s: a janela da sombra existe se, e so se, deveria; a lab esta na frente; e o
  uso total da CPU. Uma coleta que falha nisso e marcada invalida e nao entra na tabela.
  Nao ha limite de aprovacao: o script apresenta numeros. Nao use o computador durante a execucao.
  Codigos de saida: 0 = todas as coletas validas; 1 = alguma invalida.
#>
param([string]$OutDir = '', [int]$DurationSec = 60, [int]$WarmupSec = 25, [int]$Repeat = 2, [string[]]$Cpu = @('repouso', 'cheia'))
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3.0
$poc = Split-Path $PSScriptRoot -Parent
Import-Module (Join-Path $poc '2.1.2\PocNative.psm1') -Force
Add-Type -AssemblyName System.Drawing
. (Join-Path $poc '2.1.3\PocPixels.ps1')
. (Join-Path $PSScriptRoot 'EffectsChecks.ps1')
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class Cpu214 {
  [DllImport("kernel32.dll")] static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
  public static long[] Times() { long i, k, u; GetSystemTimes(out i, out k, out u); return new long[] { i, k + u }; }
}
'@
$Cpu = @($Cpu -split ',')   # com -File, "a,b" chega como uma string so
if (-not $OutDir) { $OutDir = Join-Path ([IO.Path]::GetTempPath()) ('poc214-custo-' + (Get-Date -Format 'yyyyMMdd-HHmmss')) }
if (Test-Path -LiteralPath $OutDir) { Write-Host "a pasta de saida ja existe: $OutDir"; exit 1 }
$OutDir = (New-Item -ItemType Directory $OutDir).FullName
$ps = Join-Path $PSHOME 'powershell.exe'
$LabTitle = 'Glass Lab ' + [char]0x2014 + ' PoC 2.1.2 (experimental)'
$ShadowTitle = 'Glass Lab ' + [char]0x2014 + ' sombra (experimental)'
$conditions = [ordered]@{ 'nenhum' = 'none'; 'sem-sombra' = 'tint,border'; 'tudo' = 'tint,border,shadow' }
$metrics = 'cpu_app', 'cpu_webview', 'cpu_dwm', 'priv_total_mib', 'gpu3d_webview', 'gpu3d_dwm', 'gpu3d_system'
if (@(Get-Process liquid-glass-windows -ErrorAction SilentlyContinue).Count) { Write-Host 'instancia do app aberta; abortando'; exit 1 }
if ((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize').EnableTransparency -ne 1) { Write-Host 'efeitos de transparencia desligados: o Acrylic nao seria medido; abortando'; exit 1 }

$runs = @()
foreach ($c in $Cpu) {
  for ($r = 1; $r -le $Repeat; $r++) {
    $names = @($conditions.Keys); if ($r % 2 -eq 0) { [array]::Reverse($names) }
    foreach ($name in $names) {
      $dir = Join-Path $OutDir "$c-$r-$name"
      Write-Host ("[{0:HH:mm:ss}] {1}, repeticao {2}, {3}" -f (Get-Date), $c, $r, $name)
      $load = $null; $env:GLASS_LAB_ACRYLIC = '1'; $env:GLASS_LAB_EFFECTS = $conditions[$name]
      try {
        if ($c -eq 'cheia') { $load = Start-OwnedProcess -FilePath $ps -Label 'carga' -NoWindow -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'cpu-load.ps1'), '-Seconds', "$($DurationSec + $WarmupSec + 120)") }
        $exec = Start-Process $ps -PassThru -WindowStyle Hidden -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$(Join-Path $poc '2.1.2\run-baseline.ps1')`"", '-OutDir', "`"$dir`"", '-Scenarios', 'C', '-DurationSec', $DurationSec, '-WarmupSec', $WarmupSec)
        $null = $exec.Handle   # sem isto, o PowerShell 5.1 perde o codigo de saida
        # Acompanhamento durante a coleta (arquivo de log do coletor criado = coleta em curso).
        $activated = $false; $checks = 0; $bad = @(); $t0 = $null; $t1 = $null
        while (-not $exec.WaitForExit(3000)) {
          $lab = [Px213]::FindTitle($LabTitle)
          if ($lab -eq [IntPtr]::Zero) { continue }
          if (-not $activated) { Start-Sleep -Milliseconds 1500; [void][Px213]::Activate($lab); $activated = $true; continue }
          if (-not (Test-Path (Join-Path $dir 'run-*\C.measure.log'))) { continue }
          $sh = [Px213]::FindTitle($ShadowTitle); $checks++
          if (($sh -ne [IntPtr]::Zero -and [Px213]::IsVisible($sh) -and [Win214]::OwnerOf($sh.ToInt64()) -eq $lab.ToInt64()) -ne ($name -eq 'tudo')) { $bad += 'sombra' }
          if ([Px213]::RootHwndAt(200, 200) -ne $lab) { $bad += 'lab coberta' }
          $t1 = [Cpu214]::Times(); if ($null -eq $t0) { $t0 = $t1 }
        }
        $code = $exec.ExitCode
      } finally {
        Remove-Item Env:\GLASS_LAB_ACRYLIC, Env:\GLASS_LAB_EFFECTS -ErrorAction SilentlyContinue
        if ($load) { [void](Stop-OwnedProcess $load) }
      }
      $total = if ($checks -gt 1) { [math]::Round(100 * (1 - ($t1[0] - $t0[0]) / ($t1[1] - $t0[1])), 1) } else { $null }
      $run = [ordered]@{ cpu = $c; repeticao = $r; condicao = $name; valida = ($code -eq 0 -and $checks -ge 5 -and $bad.Count -eq 0); codigo = $code; verificacoes = $checks; problemas = (@($bad | Sort-Object -Unique) -join ' '); cpu_total = $total }
      $csv = @(Get-ChildItem $dir -Recurse -Filter 'summary.csv' -ErrorAction SilentlyContinue | Select-Object -First 1)
      $rows = @(if ($csv.Count) { Import-Csv $csv[0].FullName })
      foreach ($m in $metrics) { $x = @($rows | Where-Object { $_.metric -eq $m }); $run[$m] = $(if ($x.Count) { [math]::Round([double]::Parse($x[0].median, [cultureinfo]::InvariantCulture), 2) } else { $null }) ; $run["${m}_p95"] = $(if ($x.Count) { [math]::Round([double]::Parse($x[0].p95, [cultureinfo]::InvariantCulture), 2) } else { $null }) }
      $runs += [pscustomobject]$run
      Write-Host ("    valida={0} verificacoes={1} {2} CPU total={3}% | cpu app/webview/dwm {4}/{5}/{6} | RAM {7} MiB | GPU webview/dwm {8}/{9}" -f $run.valida, $checks, $run.problemas, $total, $run.cpu_app, $run.cpu_webview, $run.cpu_dwm, $run.priv_total_mib, $run.gpu3d_webview, $run.gpu3d_dwm)
      $runs | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $OutDir 'custo.json') -Encoding UTF8
    }
  }
}
# Tabela: media das repeticoes validas (cada uma e a mediana da coleta) e a distancia entre elas (ruido).
Write-Host "`nMedia das repeticoes validas (+- metade da distancia entre elas). CPU: % de 1 nucleo; RAM: MiB; GPU: % do motor 3D"
foreach ($c in $Cpu) { foreach ($name in $conditions.Keys) {
    $v = @($runs | Where-Object { $_.valida -and $_.cpu -eq $c -and $_.condicao -eq $name }); if (-not $v.Count) { Write-Host "  $c / ${name}: sem coleta valida"; continue }
    $cells = foreach ($m in $metrics) { $s = $v | Measure-Object $m -Average -Minimum -Maximum; '{0} {1:N2} (+-{2:N2})' -f $m, $s.Average, (($s.Maximum - $s.Minimum) / 2) }
    Write-Host ("  {0,-8} {1,-11} n={2}  {3}" -f $c, $name, $v.Count, ($cells -join '  '))
  } }
Write-Host "dados: $OutDir\custo.json"
exit [int](@($runs | Where-Object { -not $_.valida }).Count -gt 0)
