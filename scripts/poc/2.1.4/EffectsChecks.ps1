<#
  PoC 2.1.4 - o que conta como cada efeito presente ou ausente, e quais janelas sao aceitas.
  Dot-sourced por test-effects.ps1 e test-effects-checks.ps1.

  Os limites do DESFOQUE sao os da 2.1.3 (BlurSignature.ps1), sem alteracao. Os demais foram fixados
  em 2026-12-24, depois da prova da sombra e ANTES da primeira execucao de test-effects.ps1.
#>
Set-StrictMode -Version 3.0
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

public static class Win214 {
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
  public static long OwnerOf(long h) { return GetWindow((IntPtr)h, 4).ToInt64(); }   // GW_OWNER
}

// UM quadro da tela, em coordenadas de tela. Todas as medidas de um passo saem do mesmo quadro.
public class Frame214 {
  readonly byte[] d; readonly int x0, y0, stride; readonly Bitmap bmp;
  public Frame214(int x, int y, int w, int h) {
    x0 = x; y0 = y; bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb);
    using (Graphics g = Graphics.FromImage(bmp)) g.CopyFromScreen(x, y, 0, 0, bmp.Size);
    BitmapData b = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
    try { stride = b.Stride; d = new byte[stride * h]; Marshal.Copy(b.Scan0, d, 0, d.Length); } finally { bmp.UnlockBits(b); }
  }
  public void Save(string path) { bmp.Save(path, ImageFormat.Png); }
  int At(int x, int y, int c) { return d[(y - y0) * stride + (x - x0) * 4 + 2 - c]; }   // c: 0 R, 1 G, 2 B
  // Mediana de R, G e B na area: alguns pixels alterados nao mudam o resultado (ver Outliers).
  public double[] Median(int x, int y, int w, int h) {
    double[] m = new double[3];
    for (int c = 0; c < 3; c++) {
      List<int> v = new List<int>();
      for (int j = y; j < y + h; j++) for (int i = x; i < x + w; i++) v.Add(At(i, j, c));
      v.Sort(); m[c] = v[v.Count / 2];
    }
    return m;
  }
  public int Outliers(int x, int y, int w, int h, double r, double tol) {
    int n = 0;
    for (int j = y; j < y + h; j++) for (int i = x; i < x + w; i++) if (Math.Abs(At(i, j, 0) - r) > tol) n++;
    return n;
  }
  // As duas medidas da 2.1.3 (Px213.Analyze e Px213.ColumnProfile), no canal R.
  public double Contrast(int x, int y, int w, int h) {
    double s = 0; for (int j = y; j < y + h; j++) for (int i = x; i < x + w - 1; i++) s += Math.Abs(At(i, j, 0) - At(i + 1, j, 0));
    return s / ((w - 1) * h);
  }
  public double Lum(int x, int y, int w, int h) {
    double s = 0; for (int j = y; j < y + h; j++) for (int i = x; i < x + w; i++) s += 0.2126 * At(i, j, 0) + 0.7152 * At(i, j, 1) + 0.0722 * At(i, j, 2);
    return s / (w * h);
  }
  public double[] Columns(int x, int y, int w, int h) {
    double[] c = new double[w]; for (int i = 0; i < w; i++) { for (int j = y; j < y + h; j++) c[i] += At(x + i, j, 0); c[i] /= h; }
    return c;
  }
  static double Lin(int v) { double s = v / 255.0; return s <= 0.04045 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4); }
  // Contraste WCAG entre o pixel mais claro (nucleo da letra) e o mais escuro da area.
  public double TextContrast(int x, int y, int w, int h) {
    double lo = 1, hi = 0;
    for (int j = y; j < y + h; j++) for (int i = x; i < x + w; i++) {
      double l = 0.2126 * Lin(At(i, j, 0)) + 0.7152 * Lin(At(i, j, 1)) + 0.0722 * Lin(At(i, j, 2));
      if (l < lo) lo = l; if (l > hi) hi = l;
    }
    return (hi + 0.05) / (lo + 0.05);
  }
}
'@

$script:FxLimits = [pscustomobject]@{
  Tint = 0.65; TintColor = 9.0          # #09090b, canal R
  BorderAlpha = 0.10; BorderTopAlpha = 0.25
  ShadowAlpha = 0.45; ShadowOffset = 14.0; ShadowSigma = 18.0   # desfoque de 36px = desvio de 18px
  LevelTol = 4.0                        # tonalizacao e borda, em niveis de 0 a 255
  ShadowTolLight = 5.0; ShadowTolDark = 3.0; ShadowOffTol = 2.0
  MinDelta = 8.0                        # abaixo disso, ligado e desligado sao indistinguiveis: nao serve de prova
  TextMin = 4.5                         # WCAG AA
  BlurContrastMax = 0.5                 # 2.1.3
}

# Distribuicao normal acumulada (Abramowitz e Stegun 26.2.17; erro < 1e-7).
function Get-NormalCdf([double]$z) {
  $t = 1 / (1 + 0.2316419 * [math]::Abs($z))
  $p = [math]::Exp(-$z * $z / 2) / [math]::Sqrt(2 * [math]::PI) * $t * (0.319381530 + $t * (-0.356563782 + $t * (1.781477937 + $t * (-1.821255978 + $t * 1.330274429))))
  if ($z -ge 0) { 1 - $p } else { $p }
}

# Nivel esperado a $Distance px da borda da lab, longe dos cantos, sobre um fundo liso.
function Get-ShadowLevel([double]$Background, [string]$Side, [double]$Distance) {
  $l = $script:FxLimits
  $shift = switch ($Side) { 'baixo' { $l.ShadowOffset } 'cima' { -$l.ShadowOffset } default { 0.0 } }
  $Background * (1 - $l.ShadowAlpha * (Get-NormalCdf (($shift - $Distance) / $l.ShadowSigma)))
}

function Get-TintedLevel([double]$Untinted) { $Untinted * (1 - $script:FxLimits.Tint) + $script:FxLimits.TintColor * $script:FxLimits.Tint }
function Get-BorderLevel([double]$Inside, [string]$Side) {
  $a = if ($Side -eq 'cima') { $script:FxLimits.BorderTopAlpha } else { $script:FxLimits.BorderAlpha }
  $Inside * (1 - $a) + 255 * $a
}

<#
  Ordem Z aceita, do topo para o fundo: [sombra do proprio app] > lab > fundo de teste.
  Entries: objetos com Hwnd, Pid, Title e Owner (HWND da dona), so das janelas que cruzam a area medida.

  So e "a sombra do app" a janela que cumpre TUDO: PID do app iniciado pelo teste, titulo exato, a lab como
  dona, e ser a unica. Titulo igual em outro processo, ou outra janela do mesmo app, e janela estranha.
  Devolve Foreign (janelas estranhas), Shadow (HWND ou 0) e Order (lab e fundo na ordem certa).
#>
function Test-EffectsStack($Entries, [int64]$Lab, [int64]$Backdrop, [uint32]$AppPid, [string]$ShadowTitle) {
  $list = @($Entries | Where-Object { $null -ne $_ }); $foreign = @(); $shadow = [int64]0; $labAt = -1; $bdAt = -1
  for ($i = 0; $i -lt $list.Count -and $bdAt -lt 0; $i++) {
    $e = $list[$i]
    if ($e.Hwnd -eq $Lab) { $labAt = $i }
    elseif ($e.Hwnd -eq $Backdrop) { $bdAt = $i }
    elseif ($labAt -lt 0 -and $shadow -eq 0 -and $e.Pid -eq $AppPid -and $e.Title -ceq $ShadowTitle -and $e.Owner -eq $Lab) { $shadow = [int64]$e.Hwnd }
    else { $foreign += $e }
  }
  [pscustomobject]@{ Foreign = $foreign; Shadow = $shadow; Order = ($labAt -ge 0 -and $bdAt -gt $labAt) }
}

# Falhas que reprovam a medicao da intensidade: TODAS, menos a guarda "nenhuma medida distingue" da tonalizacao
# com 0%, em que ligado e desligado sao iguais por definicao.
function Select-StrengthFailures($Failures, [int]$Percent) {
  @($Failures | Where-Object { $null -ne $_ -and -not ($Percent -eq 0 -and $_.Code -eq 'TONALIZACAO' -and $_.Detail -like 'nenhuma medida*') })
}

# Um controle so vale se reprovou por $Code. Ordem Z invalida anula a medicao inteira: fora do controle que a
# provoca, ela nunca e aceita ao lado da causa esperada. Com -Only, nenhuma outra causa e aceita.
function Test-RejectionCodes([string[]]$Codes, [string]$Code, [switch]$Only) {
  ($Codes -ccontains $Code) -and (-not $Only -or $Codes.Count -eq 1) -and ($Code -ceq 'ORDEM-Z' -or $Codes -cnotcontains 'ORDEM-Z')
}
