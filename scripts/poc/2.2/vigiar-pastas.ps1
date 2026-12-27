<#
.SYNOPSIS
  2.2, parte 1 - acusa gravacoes fora das pastas "dados" dos testes, mesmo as desfeitas depois.

.DESCRIPTION
  Roda em volta dos testes do Guardian, com um FileSystemWatcher em cada local vigiado:

  - a pasta das cenas (src-tauri\target\tmp\cenas): cada teste traz a sua pasta pronta, com um
    rename. Depois disso, so uma pasta "dados", com esse nome exato, pode aparecer e mudar dentro
    dela. Um arquivo solto entre as cenas, ou um arquivo chamado "dados", e violacao;
  - a pasta real do produto: nada pode mudar. Se ela nao existir, vigia so o aparecimento dela.

  Nao cria, altera nem apaga nada nesses locais, e nao inicia o app nem o Guardian.

  Com -Comando, roda o comando e encerra junto com ele. Sem -Comando, escreve "pronto" e vigia ate
  receber uma linha na entrada: e assim que os proprios testes o usam.

  Codigos de saida: 0 = limpo; 1 = houve violacao; 2 = invalido (o Windows perdeu eventos: repetir);
  3 = os locais ficaram limpos, mas o comando falhou.

.EXAMPLE
  .\vigiar-pastas.ps1 -Comando 'cargo test --workspace'
#>
param(
  [string]$Cenas = '',
  [string]$Real = '',
  [string]$Comando = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3.0
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false

$tauri = Join-Path $PSScriptRoot '..\..\..\src-tauri'
if (-not $Cenas) { $Cenas = Join-Path $tauri 'target\tmp\cenas' }
if (-not $Real) {
  $Real = Join-Path $env:USERPROFILE 'AppData\Local\com.darkliquidglass.windows\guardian-lab'
}
# So a pasta das cenas, que fica em target, pode ser criada aqui.
if (-not (Test-Path -LiteralPath $Cenas)) { New-Item -ItemType Directory -Path $Cenas | Out-Null }
$Cenas = (Resolve-Path -LiteralPath $Cenas).ProviderPath

$watchers = @()
function Start-Watcher([string]$Id, [string]$Path, [string]$Filter, [bool]$Subfolders) {
  $watcher = New-Object System.IO.FileSystemWatcher $Path, $Filter
  $watcher.IncludeSubdirectories = $Subfolders
  $watcher.InternalBufferSize = 65536
  foreach ($name in 'Created', 'Changed', 'Deleted', 'Renamed', 'Error') {
    Register-ObjectEvent -InputObject $watcher -EventName $name -SourceIdentifier "$Id.$name"
  }
  $watcher.EnableRaisingEvents = $true
  $script:watchers += $watcher
}

Start-Watcher 'cenas' $Cenas '*' $true
if (Test-Path -LiteralPath $Real) { Start-Watcher 'real' $Real '*' $true }
# A propria pasta real, vista de cima: aparecer, sumir ou mudar de nome. Se nem a de cima existir,
# vale o aparecimento da primeira que faltar.
$missing = $Real
while (-not (Test-Path -LiteralPath (Split-Path $missing -Parent))) {
  $missing = Split-Path $missing -Parent
}
Start-Watcher 'acima' (Split-Path $missing -Parent) (Split-Path $missing -Leaf) $false

# Em uma cena, pode mudar a pasta "dados" e o que ha dentro dela. A cena e "dados" podem aparecer, mas
# so se forem pastas. O evento nao diz o que apareceu, e a conferencia e no fim: se ja tiver sumido,
# ou se algo com esse nome foi apagado ou renomeado, nao da para saber o que era, e e violacao.
function Test-Allowed([string]$Name, [string]$Change) {
  $parts = $Name -split '\\'
  if ($parts.Count -gt 1 -and $parts[1] -cne 'dados') { return $false }
  # So uma pasta tem algo dentro.
  if ($parts.Count -gt 2) { return $true }
  return $Change -eq 'Created' -and
    (Test-Path -LiteralPath (Join-Path $Cenas $Name) -PathType Container)
}

$commandCode = 0
if ($Comando) {
  Push-Location $tauri
  try { cmd.exe /c $Comando; $commandCode = $LASTEXITCODE } finally { Pop-Location }
} else {
  [Console]::Out.WriteLine('pronto')
  [Console]::In.ReadLine() | Out-Null
}

# So conclui depois de 1 s sem eventos novos.
$quiet = [Diagnostics.Stopwatch]::StartNew()
$count = @(Get-Event).Count
while ($quiet.ElapsedMilliseconds -lt 1000) {
  Start-Sleep -Milliseconds 100
  $now = @(Get-Event).Count
  if ($now -ne $count) { $count = $now; $quiet.Restart() }
}

$violations = 0
$lost = $false
foreach ($event in Get-Event) {
  $id, $change = $event.SourceIdentifier -split '\.'
  $data = $event.SourceEventArgs
  if ($change -eq 'Error') { $lost = $true; continue }
  $names = @($data.Name)
  if ($change -eq 'Renamed') { $names += $data.OldName }
  if ($id -eq 'cenas') {
    # A data de uma pasta e gravada com atraso, as vezes ja depois da montagem. Sozinha nao diz nada:
    # o que for criado, apagado ou renomeado dentro dela tem o seu proprio evento.
    if ($change -eq 'Changed' -and (Test-Path -LiteralPath $data.FullPath -PathType Container)) {
      continue
    }
    $names = @($names | Where-Object { -not (Test-Allowed $_ $change) })
    if ($names.Count -eq 0) { continue }
  }
  $violations++
  $detail = $data.FullPath
  if ($change -eq 'Renamed') { $detail = "$($data.OldFullPath) -> $detail" }
  [Console]::Out.WriteLine("violação $change`: $detail")
}
foreach ($watcher in $watchers) { $watcher.Dispose() }

if ($lost) { [Console]::Out.WriteLine('resultado: inválido, o Windows perdeu eventos'); exit 2 }
if ($violations) { [Console]::Out.WriteLine("resultado: violado ($violations)"); exit 1 }
if ($commandCode) {
  [Console]::Out.WriteLine("resultado: limpo, mas o comando falhou ($commandCode)"); exit 3
}
[Console]::Out.WriteLine('resultado: limpo')
exit 0
