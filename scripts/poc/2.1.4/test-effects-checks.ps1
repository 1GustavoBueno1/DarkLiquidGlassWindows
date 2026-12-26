<#
.SYNOPSIS
  PoC 2.1.4 - testes das regras de EffectsChecks.ps1, sem abrir janelas. Codigo de saida: 0 ou 1.
#>
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
. (Join-Path $PSScriptRoot 'EffectsChecks.ps1')
$script:failed = 0; $script:total = 0
function Assert([string]$Name, [bool]$Ok) { $script:total++; if (-not $Ok) { $script:failed++ }; Write-Host ('[{0}] {1}' -f $(if ($Ok) { 'OK ' } else { 'ERRO' }), $Name) }

$title = 'sombra'; $app = [uint32]100
function E([int64]$h, [uint32]$p, [string]$t = '', [int64]$o = 0) { [pscustomobject]@{ Hwnd = $h; Pid = $p; Title = $t; Owner = $o } }
$lab = E 1 100 'lab'; $bd = E 2 200 'fundo'; $shadow = E 3 100 'sombra' 1
function Stack([object[]]$z) { Test-EffectsStack $z 1 2 $app $title }

$s = Stack @($lab, $bd); Assert 'sem sombra: aceita' ($s.Order -and -not $s.Foreign.Count -and $s.Shadow -eq 0)
$s = Stack @($shadow, $lab, $bd); Assert 'sombra do app acima da lab: aceita' ($s.Order -and -not $s.Foreign.Count -and $s.Shadow -eq 3)
$s = Stack @($lab, $bd, (E 9 300)); Assert 'janela abaixo do fundo nao importa' ($s.Order -and -not $s.Foreign.Count)
foreach ($c in @(
    @('titulo certo, outro processo', (E 3 300 'sombra' 1)), @('titulo certo, sem dona', (E 3 100 'sombra' 0)),
    @('titulo certo, outra dona', (E 3 100 'sombra' 7)), @('mesmo app, outro titulo', (E 3 100 'principal' 1)),
    @('titulo com outra caixa', (E 3 100 'Sombra' 1)), @('janela qualquer', (E 9 300 'x')))) {
  $s = Stack @($c[1], $lab, $bd); Assert ('estranha acima: ' + $c[0]) ($s.Foreign.Count -eq 1 -and $s.Shadow -eq 0)
}
$s = Stack @($shadow, (E 4 100 'sombra' 1), $lab, $bd); Assert 'segunda sombra e estranha' ($s.Foreign.Count -eq 1)
$s = Stack @($lab, $shadow, $bd); Assert 'sombra ENTRE a lab e o fundo e estranha' ($s.Foreign.Count -eq 1)
$s = Stack @($bd, $lab); Assert 'fundo acima da lab: ordem invalida' (-not $s.Order)
$s = Stack @($bd); Assert 'lab ausente: ordem invalida' (-not $s.Order)
$s = Stack @($lab); Assert 'fundo ausente: ordem invalida' (-not $s.Order)

Assert 'normal acumulada: 0 e 1,96' ([math]::Abs((Get-NormalCdf 0) - 0.5) -lt 1e-6 -and [math]::Abs((Get-NormalCdf 1.96) - 0.9750021) -lt 1e-6 -and [math]::Abs((Get-NormalCdf -1.96) - 0.0249979) -lt 1e-6)
Assert 'sombra some longe da lab' ((Get-ShadowLevel 245 'esquerda' 60) -gt 244.9)
Assert 'sombra mais forte embaixo que em cima' ((Get-ShadowLevel 245 'baixo' 1) -lt (Get-ShadowLevel 245 'cima' 1) - 40)
Assert 'tonalizacao de 65% sobre branco' ([math]::Abs((Get-TintedLevel 255) - 95.1) -lt 0.01)
Assert 'borda: 10% nos lados e 25% no topo' ([math]::Abs((Get-BorderLevel 0 'esquerda') - 25.5) -lt 0.01 -and [math]::Abs((Get-BorderLevel 0 'cima') - 63.75) -lt 0.01)

function F([string]$c, [string]$d = 'x') { [pscustomobject]@{ Code = $c; Detail = $d } }
$guard = F 'TONALIZACAO' 'nenhuma medida distingue ligado de desligado'
foreach ($p in 0, 30, 100) { foreach ($c in 'ORDEM-Z', 'JANELA-ESTRANHA', 'TEXTO', 'TONALIZACAO', 'BORDA', 'SOMBRA') {
    Assert "intensidade ${p}%: $c reprova" (@(Select-StrengthFailures @((F $c), $guard) $p | Where-Object { $_.Detail -eq 'x' }).Count -eq 1) } }
Assert 'intensidade 0%: a guarda da tonalizacao nao se aplica' (@(Select-StrengthFailures @($guard) 0).Count -eq 0)
Assert 'intensidade 30%: a guarda da tonalizacao reprova' (@(Select-StrengthFailures @($guard) 30).Count -eq 1)
Assert 'controle: causa certa, com outra ao lado' (Test-RejectionCodes @('BORDA', 'SOMBRA') 'BORDA')
Assert 'controle: -Only recusa outra causa' (-not (Test-RejectionCodes @('BORDA', 'SOMBRA') 'BORDA' -Only))
Assert 'controle: causa esperada ausente' (-not (Test-RejectionCodes @('SOMBRA') 'BORDA') -and -not (Test-RejectionCodes @() 'BORDA'))
Assert 'controle: ordem Z invalida nunca e aceita junto' (-not (Test-RejectionCodes @('JANELA-ESTRANHA', 'ORDEM-Z') 'JANELA-ESTRANHA'))
Assert 'controle: ordem Z invalida e a causa esperada' (Test-RejectionCodes @('ORDEM-Z') 'ORDEM-Z' -Only)
Write-Host "$($script:total) verificacoes, $($script:failed) falhas"
exit [int]($script:failed -gt 0)
