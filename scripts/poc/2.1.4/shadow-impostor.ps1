<#
.SYNOPSIS
  PoC 2.1.4 - CONTROLE NEGATIVO: janela de OUTRO processo com o titulo e o lugar da sombra da lab.
.DESCRIPTION
  Nao pega foco e ignora o mouse, como a sombra. Quase invisivel (opacidade 1%), nao altera os pixels: so a
  identidade a denuncia. test-effects.ps1 DEVE reprovar. Nao altera configuracoes; encerre pelo processo.
#>
param([string]$ReadyFile, [int]$X = 42, [int]$Y = 56, [int]$Width = 748, [int]$Height = 348, [double]$Opacity = 0.01)
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @'
public class ImpostorForm214 : System.Windows.Forms.Form {
  protected override bool ShowWithoutActivation { get { return true; } }
  protected override System.Windows.Forms.CreateParams CreateParams {
    get { System.Windows.Forms.CreateParams p = base.CreateParams; p.ExStyle |= 0x08000000 | 0x80 | 0x20; return p; }   // NOACTIVATE | TOOLWINDOW | TRANSPARENT
  }
}
'@
$form = New-Object ImpostorForm214
$form.Text = 'Glass Lab ' + [char]0x2014 + ' sombra (experimental)'
$form.FormBorderStyle = 'None'; $form.StartPosition = 'Manual'; $form.ShowInTaskbar = $false; $form.TopMost = $true
$form.Location = New-Object System.Drawing.Point($X, $Y); $form.Size = New-Object System.Drawing.Size($Width, $Height)
$form.BackColor = [System.Drawing.Color]::Black; $form.Opacity = $Opacity
$form.Add_Shown({ [IO.File]::WriteAllText($ReadyFile, ('0x{0:X}' -f $form.Handle.ToInt64())) })
[System.Windows.Forms.Application]::Run($form)
