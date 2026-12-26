<#
.SYNOPSIS
  PoC 2.1.4 - fundo de teste da Glass Lab com efeitos: liso (claro ou escuro) ou em bandas.

.DESCRIPTION
  Janela WinForms sem borda. O CONTEUDO de -ModeFile escolhe o modo, sem reiniciar a janela:

    claro | escuro                              cor lisa (245 ou 24 nos tres canais)
    normal | inverted | step | step-inverted    as mesmas bandas azul/magenta da 2.1.3
                                                (backdrop-bands.ps1), nas mesmas posicoes de tela

  E maior que o fundo da 2.1.3 para conter tambem a sombra, que passa 54 px da lab.
  Sem -ModeFile, usa -Mode fixo (area de teste manual). Nao altera configuracoes do sistema.
#>
param(
  [int]$X = 20, [int]$Y = 20, [int]$Width = 820, [int]$Height = 420,
  [ValidateSet('claro', 'escuro', 'normal', 'inverted', 'step', 'step-inverted')] [string]$Mode = 'claro',
  [string]$ModeFile = '',
  [int]$StepX = 183
)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

$form = New-Object System.Windows.Forms.Form
$form.Text = 'PoC 2.1.4 - fundo de teste'
$form.FormBorderStyle = 'None'
$form.StartPosition = 'Manual'
$form.ShowInTaskbar = $false
$form.Location = New-Object System.Drawing.Point($X, $Y)
$form.Size = New-Object System.Drawing.Size($Width, $Height)

$blue = [System.Drawing.Color]::FromArgb(0, 0, 255)
$magenta = [System.Drawing.Color]::FromArgb(255, 0, 255)
$script:mode = $Mode
$script:originX = $X
$script:originY = $Y
# Faixas em coordenadas de TELA, como em backdrop-bands.ps1 (janela em y = 40, faixas em 100, 150 e 200).
$bands = @(@{ Top = 140; Period = 4 }, @{ Top = 190; Period = 12 }, @{ Top = 240; Period = 32 })

function Set-Background {
  $form.BackColor = switch ($script:mode) {
    'claro' { [System.Drawing.Color]::FromArgb(245, 245, 245) }
    'escuro' { [System.Drawing.Color]::FromArgb(24, 24, 24) }
    { $_ -like '*inverted' } { $magenta }
    default { $blue }
  }
}
Set-Background

$form.Add_Paint({
  param($sender, $e)
  if ($script:mode -in 'claro', 'escuro') { return }
  $color = if ($script:mode -like '*inverted') { $blue } else { $magenta }
  $brush = New-Object System.Drawing.SolidBrush $color
  try {
    foreach ($b in $bands) {
      $top = $b.Top - $script:originY
      if ($script:mode -like 'step*' -and $b.Period -eq 32) {
        $sx = $StepX - $script:originX
        $e.Graphics.FillRectangle($brush, $sx, $top, $form.Width - $sx, 50)
        continue
      }
      $half = [int]($b.Period / 2)
      # Mesma fase das bandas da 2.1.3, que comecam em x = 40.
      for ($sx = 40 - $script:originX - 2 * $b.Period; $sx -lt $form.Width; $sx += $b.Period) {
        $e.Graphics.FillRectangle($brush, $sx, $top, $half, 50)
      }
    }
  } finally { $brush.Dispose() }
})

if ($ModeFile) {
  $timer = New-Object System.Windows.Forms.Timer
  $timer.Interval = 40
  $timer.Add_Tick({
    try {
      $fs = [IO.File]::Open($ModeFile, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
      try { $wanted = (New-Object IO.StreamReader($fs)).ReadToEnd().Trim() } finally { $fs.Dispose() }
    } catch { return }
    if ($wanted -notin 'claro', 'escuro', 'normal', 'inverted', 'step', 'step-inverted') { return }   # escrita pela metade
    if ($wanted -ne $script:mode) { $script:mode = $wanted; Set-Background; $form.Invalidate() }
  })
  $timer.Start()
}

[System.Windows.Forms.Application]::Run($form)
